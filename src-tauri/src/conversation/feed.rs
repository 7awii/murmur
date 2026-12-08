/*!
 * SOURCE OF TRUTH KEYWORDS: ConversationFeed, observe, LiveThread,
 *   open_conversation, finish_session, TranscriptLive, TranscriptCancelled,
 *   stacked_segments
 * WHAT:  Subscribes to the live transcript stream and keeps one conversation
 *        per dictation session: a stack of in-memory TranscriptLive messages,
 *        one per spoken segment, that become persisted segments when the
 *        session ends.
 * WHY:   Four rules decide the shape:
 *
 *        1. No disk write per decode. Live text is a snapshot re-sent after
 *           every chunk (types::LiveTranscript), so it is held here and only
 *           the conversation row is written, once, on the first event.
 *        2. A pause never replaces words. Each decode that adds words is its
 *           own message, stacked under the ones before (stack.rs). The user
 *           saw one bubble being rewritten after every pause and read it as
 *           their words disappearing.
 *        3. Escape means gone. A session that ends on an EMPTY final event —
 *           cancel, failure or silence, the stream draws no line between them —
 *           leaves ONE TranscriptCancelled marker with no words and no
 *           language. Every other bubble of it is withdrawn (sent with empty
 *           text) and nothing of its live text is kept.
 *        4. History owns the words. A finished segment stores no text, only
 *           its session id and its byte span of sessions.final_text; the thread
 *           reads the words back (thread.rs). Storing a copy here would leave
 *           the words behind when the user deletes or purges that History
 *           entry. Delivery writes the History row before it publishes the
 *           final event, so the link resolves the moment a view hears about it.
 *
 *        Each live message keeps its id and created_at when it becomes final,
 *        so a view settles the bubbles in place instead of adding new ones.
 * WHERE: Called by session/live_transcript.rs on every LiveTranscript it
 *        publishes. Emits ConversationUpdated / MessageUpserted through
 *        ports::events::EventSink.
 */

use std::collections::HashMap;

use parking_lot::Mutex;

use crate::db::Database;
use crate::error::AppResult;
use crate::ports::events::EventSink;
use crate::services::conversation_messages::{self, StoredMessage, TextSpan};
use crate::services::{conversations, sessions};
use crate::telemetry::now_ms;
use crate::types::{
    Conversation, ConversationId, ConversationKind, ConversationMessage, LiveTranscript,
    MessageId, MessageKind, SessionId,
};

use super::stack::LiveStack;

/// A session still decoding: its conversation and its stack of live messages.
pub(super) struct LiveThread {
    pub(super) conversation: Conversation,
    pub(super) stack: LiveStack,
}

/**
 * SOURCE OF TRUTH KEYWORDS: ConversationFeed
 * WHAT:  The owner of conversation state that is not on disk yet.
 * WHY:   Shared behind one Arc by AppState and SessionContext, so the commands
 *        that read a thread see the same live messages the actor is updating.
 * WHERE: Constructed in AppState::new / SessionContext::new.
 */
#[derive(Default)]
pub struct ConversationFeed {
    pub(super) live: Mutex<HashMap<SessionId, LiveThread>>,
}

impl ConversationFeed {
    pub fn new() -> Self {
        Self::default()
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: observe
     * WHAT:  Folds one LiveTranscript event into the session's conversation.
     * WHY:   Fire-and-forget like the EventSink it rides beside: a database
     *        error is logged, never raised into the recording loop.
     * WHERE: LiveText::publish_progress and LiveText::publish_final.
     */
    pub fn observe(&self, db: &Database, events: &dyn EventSink, transcript: &LiveTranscript) {
        let outcome = if transcript.is_final {
            self.finish_session(db, events, transcript)
        } else {
            self.update_live(db, events, transcript)
        };
        if let Err(err) = outcome {
            tracing::warn!(error = %err, "could not update the session's conversation");
        }
    }

    fn update_live(
        &self,
        db: &Database,
        events: &dyn EventSink,
        transcript: &LiveTranscript,
    ) -> AppResult<()> {
        let mut live = self.live.lock();
        let thread = match live.get_mut(&transcript.session_id) {
            Some(thread) => thread,
            None => {
                let conversation = open_conversation(db, events)?;
                live.entry(transcript.session_id.clone())
                    .or_insert(LiveThread {
                        conversation,
                        stack: LiveStack::default(),
                    })
            }
        };
        let conversation_id = thread.conversation.id.clone();
        let after = thread
            .stack
            .messages
            .last()
            .map_or(thread.conversation.created_at, |m| m.created_at);
        let changed = thread
            .stack
            .apply(&transcript.text, || ConversationMessage {
                id: MessageId::new(),
                conversation_id,
                kind: MessageKind::TranscriptLive,
                text: String::new(),
                session_id: Some(transcript.session_id.clone()),
                language: None,
                // Strictly after the previous segment, so the stack sorts stably.
                created_at: now_ms().max(after + 1),
                delivery: None,
                target_app: None,
            });
        for mut message in changed {
            if !message.text.is_empty() {
                message.language = transcript.language.clone();
            }
            events.message_upserted(&message);
        }
        for message in &mut thread.stack.messages {
            message.language = transcript.language.clone();
        }
        Ok(())
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: finish_session
     * WHAT:  Persists what a finished session leaves: its segments as spans of
     *        the delivered text, or one wordless cancelled marker.
     * WHY:   A session that never decoded still gets its conversation here, so
     *        "one conversation per dictation session" holds for an instant
     *        Escape too.
     */
    fn finish_session(
        &self,
        db: &Database,
        events: &dyn EventSink,
        transcript: &LiveTranscript,
    ) -> AppResult<()> {
        let taken = self.live.lock().remove(&transcript.session_id);
        let (mut conversation, stack) = match taken {
            Some(thread) => (thread.conversation, thread.stack),
            None => (open_conversation(db, events)?, LiveStack::default()),
        };

        let (kept, withdrawn) = if transcript.text.trim().is_empty() {
            let mut segments = stack.withdraw_all(MessageKind::TranscriptCancelled);
            let marker = if segments.is_empty() {
                blank_message(&conversation, transcript, MessageKind::TranscriptCancelled)
            } else {
                segments.remove(0)
            };
            store(db, &marker, None)?;
            (vec![marker], segments)
        } else {
            self.settle_words(db, &conversation, transcript, stack)?
        };

        conversation.updated_at = now_ms().max(conversation.updated_at);
        conversations::touch_conversation(db, &conversation.id, conversation.updated_at)?;
        for message in kept.iter().chain(&withdrawn) {
            events.message_upserted(message);
        }
        events.conversation_updated(&conversation);
        Ok(())
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: settle_words
     * WHAT:  A delivered session's stack -> persisted segments (kept) and the
     *        bubbles a view must drop (withdrawn, empty text).
     * WHY:   A segment the final text left blank is withdrawn rather than
     *        stored; if none survive — or the session never decoded live —
     *        the whole text is kept as one message, so no delivered word is
     *        ever missing from the conversation.
     */
    fn settle_words(
        &self,
        db: &Database,
        conversation: &Conversation,
        transcript: &LiveTranscript,
        stack: LiveStack,
    ) -> AppResult<(Vec<ConversationMessage>, Vec<ConversationMessage>)> {
        let (spans, mut withdrawn) = if stack.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            stack.settle(&transcript.text)
        };
        // Read once from the History row, as a thread read would (thread.rs).
        let row = sessions::get_session(db, &transcript.session_id)?;
        let delivery = row.as_ref().map(|row| row.delivery);
        let target_app = row.and_then(|row| row.app_bundle_id);
        let mut kept = Vec::new();
        for (mut message, start, end) in spans {
            message.kind = MessageKind::TranscriptFinal;
            if message.text.trim().is_empty() {
                message.text.clear();
                withdrawn.push(message);
                continue;
            }
            message.language = transcript.language.clone();
            message.delivery = delivery;
            message.target_app = target_app.clone();
            let span = TextSpan {
                start: start as i64,
                end: end as i64,
            };
            store(db, &message, Some(span))?;
            kept.push(message);
        }
        if kept.is_empty() {
            let mut whole = blank_message(conversation, transcript, MessageKind::TranscriptFinal);
            whole.text = transcript.text.clone();
            whole.language = transcript.language.clone();
            whole.delivery = delivery;
            whole.target_app = target_app;
            store(db, &whole, None)?;
            kept.push(whole);
        }
        for message in &mut withdrawn {
            message.kind = MessageKind::TranscriptFinal;
        }
        Ok((kept, withdrawn))
    }

    /// The live messages of a conversation still decoding.
    pub(super) fn live_messages(&self, id: &ConversationId) -> Vec<ConversationMessage> {
        self.live
            .lock()
            .values()
            .find(|thread| &thread.conversation.id == id)
            .map(|thread| thread.stack.messages.clone())
            .unwrap_or_default()
    }
}

/// A message of the session with no words yet, dated with its conversation.
fn blank_message(
    conversation: &Conversation,
    transcript: &LiveTranscript,
    kind: MessageKind,
) -> ConversationMessage {
    ConversationMessage {
        id: MessageId::new(),
        conversation_id: conversation.id.clone(),
        kind,
        text: String::new(),
        session_id: Some(transcript.session_id.clone()),
        language: None,
        created_at: conversation.created_at,
        delivery: None,
        target_app: None,
    }
}

/// Persists a message's row. Never its words: see rule 4.
fn store(db: &Database, message: &ConversationMessage, span: Option<TextSpan>) -> AppResult<()> {
    conversation_messages::insert_message(
        db,
        &StoredMessage {
            id: message.id.clone(),
            conversation_id: message.conversation_id.clone(),
            kind: message.kind,
            text: None,
            session_id: message.session_id.clone(),
            language: message.language.clone(),
            created_at: message.created_at,
            span,
        },
    )
}

/// Writes a new dictation conversation and announces it.
fn open_conversation(db: &Database, events: &dyn EventSink) -> AppResult<Conversation> {
    let now = now_ms();
    let kind = ConversationKind::Dictation;
    let conversation = Conversation {
        id: ConversationId::new(),
        kind,
        title: kind.default_title().to_string(),
        created_at: now,
        updated_at: now,
    };
    conversations::create_conversation(db, &conversation)?;
    events.conversation_updated(&conversation);
    Ok(conversation)
}
