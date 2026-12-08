/*!
 * SOURCE OF TRUTH KEYWORDS: thread, get_thread, resolve_message,
 *   ConversationThread, final_text_link, refresh_session
 * WHAT:  Reads one conversation back as a ConversationThread: persisted
 *        messages oldest first, with the live segments of a session still
 *        decoding appended last.
 * WHY:   A TranscriptFinal row carries no words — they are read from the
 *        History row its session_id names (see feed.rs, rule 3). When that row
 *        is gone, deleted or purged from History, the message is left out
 *        rather than shown as an empty bubble: the user removed those words.
 *        A stacked segment reads only its span of that text; a span that no
 *        longer fits the text (never expected — a word fixed from the chat
 *        edits that text and moves the spans with it, correct.rs) is left out
 *        the same way rather than slicing mid-character.
 * WHERE: Called by ipc/commands/conversations.rs (get_conversation).
 */

use crate::db::Database;
use crate::error::AppResult;
use crate::services::conversation_messages::{self, StoredMessage};
use crate::services::{conversations, sessions};
use crate::ports::events::EventSink;
use crate::types::{ConversationId, ConversationMessage, ConversationThread, MessageKind, SessionId};

use super::feed::ConversationFeed;

impl ConversationFeed {
    /// None when no conversation has that id.
    pub fn thread(&self, db: &Database, id: &ConversationId) -> AppResult<Option<ConversationThread>> {
        let Some(conversation) = conversations::get_conversation(db, id)? else {
            return Ok(None);
        };

        let mut messages = Vec::new();
        for stored in conversation_messages::list_messages(db, id)? {
            if let Some(message) = resolve_message(db, stored)? {
                messages.push(message);
            }
        }
        messages.extend(self.live_messages(id));

        Ok(Some(ConversationThread {
            conversation,
            messages,
        }))
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: resolve_message, final_text_link
 * WHAT:  A stored row -> the message a view renders, or None when its words
 *        no longer exist.
 */
pub(super) fn resolve_message(db: &Database, stored: StoredMessage) -> AppResult<Option<ConversationMessage>> {
    let (text, delivery, target_app) = match stored.kind {
        MessageKind::TranscriptFinal => {
            let linked = match &stored.session_id {
                Some(session_id) => sessions::get_session(db, session_id)?,
                None => None,
            };
            let delivery = linked.as_ref().map(|summary| summary.delivery);
            let target_app = linked.as_ref().and_then(|summary| summary.app_bundle_id.clone());
            let words = match (linked.and_then(|summary| summary.final_text), stored.span) {
                (Some(text), None) => Some(text),
                (Some(text), Some(span)) => usize::try_from(span.start)
                    .ok()
                    .zip(usize::try_from(span.end).ok())
                    .and_then(|(start, end)| text.get(start..end))
                    .map(str::to_string),
                (None, _) => None,
            };
            match words {
                Some(text) if !text.trim().is_empty() => (text, delivery, target_app),
                _ => return Ok(None),
            }
        }
        MessageKind::TranscriptCancelled | MessageKind::TranscriptLive => (String::new(), None, None),
        MessageKind::User | MessageKind::Ai => (stored.text.unwrap_or_default(), None, None),
    };

    Ok(Some(ConversationMessage {
        id: stored.id,
        conversation_id: stored.conversation_id,
        kind: stored.kind,
        text,
        session_id: stored.session_id,
        language: stored.language,
        created_at: stored.created_at,
        delivery,
        target_app,
    }))
}

impl ConversationFeed {
    /**
     * SOURCE OF TRUTH KEYWORDS: refresh_session, session_messages_changed
     * WHAT:  Re-reads every message of a session and pushes each through
     *        MessageUpserted.
     * WHY:   A message's delivery is read from its History row, so a change to
     *        that row (a voice command marking it Deleted) reaches open views
     *        only if someone re-announces the messages. One place, so every
     *        such change announces the same way.
     * WHERE: session/voice_commands.rs after marking a dictation Deleted.
     */
    pub fn refresh_session(
        &self,
        db: &Database,
        events: &dyn EventSink,
        session_id: &SessionId,
    ) -> AppResult<()> {
        for stored in conversation_messages::list_session_messages(db, session_id)? {
            if let Some(message) = resolve_message(db, stored)? {
                events.message_upserted(&message);
            }
        }
        Ok(())
    }
}
