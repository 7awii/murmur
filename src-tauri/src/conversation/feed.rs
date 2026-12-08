/*!
 * SOURCE OF TRUTH KEYWORDS: ConversationFeed, observe, LiveThread,
 *   open_conversation, finish_session, TranscriptLive, TranscriptCancelled
 * WHAT:  Subscribes to the live transcript stream and keeps one conversation
 *        per dictation session: one in-memory TranscriptLive message updated in
 *        place while decoding, then one persisted message when the session ends.
 * WHY:   Three rules decide the shape:
 *
 *        1. No disk write per decode. Live text is a snapshot re-sent after
 *           every chunk (types::LiveTranscript), so it is held here and only
 *           the conversation row is written, once, on the first event.
 *        2. Escape means gone. A session that ends on an EMPTY final event —
 *           cancel, failure or silence, the stream draws no line between them —
 *           leaves a TranscriptCancelled marker with no words and no language.
 *           The live text held in memory is dropped with the entry.
 *        3. History owns the words. A TranscriptFinal row stores no text, only
 *           its session id; the thread reads sessions.final_text back
 *           (thread.rs). Storing a copy here would leave the words behind when
 *           the user deletes or purges that History entry. Delivery writes the
 *           History row before it publishes the final event, so the link
 *           resolves the moment a view hears about it.
 *
 *        The live message keeps its id and created_at when it becomes final, so
 *        a view replaces the bubble instead of adding a second one.
 * WHERE: Called by session/live_transcript.rs on every LiveTranscript it
 *        publishes. Emits ConversationUpdated / MessageUpserted through
 *        ports::events::EventSink.
 */

use std::collections::HashMap;

use parking_lot::Mutex;

use crate::db::Database;
use crate::error::AppResult;
use crate::ports::events::EventSink;
use crate::services::conversation_messages::{self, StoredMessage};
use crate::services::conversations;
use crate::telemetry::now_ms;
use crate::types::{
    Conversation, ConversationId, ConversationKind, ConversationMessage, LiveTranscript,
    MessageId, MessageKind, SessionId,
};

/// A session still decoding: its conversation and its one live message.
pub(super) struct LiveThread {
    pub(super) conversation: Conversation,
    pub(super) message: ConversationMessage,
}

/**
 * SOURCE OF TRUTH KEYWORDS: ConversationFeed
 * WHAT:  The owner of conversation state that is not on disk yet.
 * WHY:   Shared behind one Arc by AppState and SessionContext, so the commands
 *        that read a thread see the same live message the actor is updating.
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
                let message = ConversationMessage {
                    id: MessageId::new(),
                    conversation_id: conversation.id.clone(),
                    kind: MessageKind::TranscriptLive,
                    text: String::new(),
                    session_id: Some(transcript.session_id.clone()),
                    language: None,
                    created_at: conversation.created_at,
                };
                live.entry(transcript.session_id.clone())
                    .or_insert(LiveThread { conversation, message })
            }
        };
        thread.message.text = transcript.text.clone();
        thread.message.language = transcript.language.clone();
        events.message_upserted(&thread.message);
        Ok(())
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: finish_session
     * WHAT:  Persists the one message a finished session leaves: its final
     *        transcript link, or a wordless cancelled marker.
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
        let (mut conversation, id, created_at) = match taken {
            Some(thread) => (thread.conversation, thread.message.id, thread.message.created_at),
            None => {
                let conversation = open_conversation(db, events)?;
                let created_at = conversation.created_at;
                (conversation, MessageId::new(), created_at)
            }
        };

        let has_words = !transcript.text.trim().is_empty();
        let (kind, text, language) = if has_words {
            (MessageKind::TranscriptFinal, transcript.text.clone(), transcript.language.clone())
        } else {
            (MessageKind::TranscriptCancelled, String::new(), None)
        };

        conversation_messages::insert_message(
            db,
            &StoredMessage {
                id: id.clone(),
                conversation_id: conversation.id.clone(),
                kind,
                text: None,
                session_id: Some(transcript.session_id.clone()),
                language: language.clone(),
                created_at,
            },
        )?;
        conversation.updated_at = now_ms().max(conversation.updated_at);
        conversations::touch_conversation(db, &conversation.id, conversation.updated_at)?;

        events.message_upserted(&ConversationMessage {
            id,
            conversation_id: conversation.id.clone(),
            kind,
            text,
            session_id: Some(transcript.session_id.clone()),
            language,
            created_at,
        });
        events.conversation_updated(&conversation);
        Ok(())
    }

    /// The live message of a conversation still decoding, if there is one.
    pub(super) fn live_message(&self, id: &ConversationId) -> Option<ConversationMessage> {
        self.live
            .lock()
            .values()
            .find(|thread| &thread.conversation.id == id)
            .map(|thread| thread.message.clone())
    }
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
