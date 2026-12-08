/*!
 * SOURCE OF TRUTH KEYWORDS: thread, get_thread, resolve_message,
 *   ConversationThread, final_text_link
 * WHAT:  Reads one conversation back as a ConversationThread: persisted
 *        messages oldest first, with the live message of a session still
 *        decoding appended last.
 * WHY:   A TranscriptFinal row carries no words — they are read from the
 *        History row its session_id names (see feed.rs, rule 3). When that row
 *        is gone, deleted or purged from History, the message is left out
 *        rather than shown as an empty bubble: the user removed those words.
 * WHERE: Called by ipc/commands/conversations.rs (get_conversation).
 */

use crate::db::Database;
use crate::error::AppResult;
use crate::services::conversation_messages::{self, StoredMessage};
use crate::services::{conversations, sessions};
use crate::types::{ConversationId, ConversationMessage, ConversationThread, MessageKind};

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
        if let Some(live) = self.live_message(id) {
            messages.push(live);
        }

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
fn resolve_message(db: &Database, stored: StoredMessage) -> AppResult<Option<ConversationMessage>> {
    let text = match stored.kind {
        MessageKind::TranscriptFinal => {
            let linked = match &stored.session_id {
                Some(session_id) => sessions::get_session(db, session_id)?
                    .and_then(|summary| summary.final_text),
                None => None,
            };
            match linked {
                Some(text) if !text.trim().is_empty() => text,
                _ => return Ok(None),
            }
        }
        MessageKind::TranscriptCancelled | MessageKind::TranscriptLive => String::new(),
        MessageKind::User | MessageKind::Ai => stored.text.unwrap_or_default(),
    };

    Ok(Some(ConversationMessage {
        id: stored.id,
        conversation_id: stored.conversation_id,
        kind: stored.kind,
        text,
        session_id: stored.session_id,
        language: stored.language,
        created_at: stored.created_at,
    }))
}
