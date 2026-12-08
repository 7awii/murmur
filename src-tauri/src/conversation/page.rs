/*!
 * SOURCE OF TRUTH KEYWORDS: backfill_history, page, ConversationPage,
 *   continuous_feed, history_backfill, BACKFILL_BATCH
 * WHAT:  The continuous chat's two reads: one-off linking of History sessions
 *        that predate conversations, and pages of whole conversations from the
 *        newest backwards.
 * WHY:   The chat window is one feed of every dictation. Sessions recorded
 *        before conversations existed have History rows but no conversation;
 *        the backfill gives each one a conversation dated when it was spoken
 *        and one final message that LINKS to the History row — never a copy of
 *        its words, which History keeps owning (feed.rs, rule 4). It is
 *        idempotent: a session that already has a message is skipped, so it
 *        is safe to run on every launch and finishes in one query per old
 *        session the first time, nothing after. Failed and orphaned sessions
 *        have no words and are left out, as they are from the chat.
 *
 *        Pages are keyset pages (types::ConversationCursor) so a dictation
 *        arriving while the reader scrolls up cannot shift the boundary.
 *        Conversations whose words were all deleted from History come back
 *        with no messages and are dropped from the page.
 * WHERE: backfill_history runs once at launch (bootstrap.rs); page serves
 *        the list_conversation_page command (ipc/commands/conversations.rs).
 */

use crate::db::Database;
use crate::error::AppResult;
use crate::services::conversation_messages::{self, StoredMessage};
use crate::services::{conversations, sessions};
use crate::types::{
    Conversation, ConversationCursor, ConversationId, ConversationKind, ConversationPage,
    MessageId, MessageKind, SessionId, SessionSummary,
};

use super::feed::ConversationFeed;

/// History rows read per query while backfilling.
const BACKFILL_BATCH: i64 = 200;

impl ConversationFeed {
    /// Links every wordful History session with no conversation; returns how
    /// many it linked.
    pub fn backfill_history(&self, db: &Database) -> AppResult<usize> {
        let mut linked = 0;
        let mut offset = 0;
        loop {
            let batch = sessions::list_sessions(db, BACKFILL_BATCH, offset)?;
            for session in &batch {
                if link_session(db, session)? {
                    linked += 1;
                }
            }
            if (batch.len() as i64) < BACKFILL_BATCH {
                return Ok(linked);
            }
            offset += BACKFILL_BATCH;
        }
    }

    /// Up to `limit` conversations before `before` (the newest when None),
    /// oldest first, each with its messages resolved.
    pub fn page(
        &self,
        db: &Database,
        before: Option<&ConversationCursor>,
        limit: i64,
    ) -> AppResult<ConversationPage> {
        let mut listed = conversations::list_conversations_before(db, before, limit + 1)?;
        let has_more = listed.len() as i64 > limit;
        listed.truncate(usize::try_from(limit).unwrap_or(0));
        let older = if has_more {
            listed.last().map(|oldest| ConversationCursor {
                created_at: oldest.created_at,
                id: oldest.id.clone(),
            })
        } else {
            None
        };

        let mut threads = Vec::new();
        for conversation in listed.iter().rev() {
            if let Some(thread) = self.thread(db, &conversation.id)? {
                if !thread.messages.is_empty() {
                    threads.push(thread);
                }
            }
        }
        Ok(ConversationPage { threads, older })
    }
}

/// One History session -> its conversation, unless it has one or no words.
fn link_session(db: &Database, session: &SessionSummary) -> AppResult<bool> {
    let has_words = session
        .final_text
        .as_deref()
        .is_some_and(|text| !text.trim().is_empty());
    let id = SessionId(session.id.as_str().to_string());
    if !has_words || conversation_messages::session_has_messages(db, &id)? {
        return Ok(false);
    }

    let kind = ConversationKind::Dictation;
    let conversation = Conversation {
        id: ConversationId::new(),
        kind,
        title: kind.default_title().to_string(),
        created_at: session.started_at_ms,
        updated_at: session.ended_at_ms.unwrap_or(session.started_at_ms),
    };
    conversations::create_conversation(db, &conversation)?;
    conversation_messages::insert_message(
        db,
        &StoredMessage {
            id: MessageId::new(),
            conversation_id: conversation.id,
            kind: MessageKind::TranscriptFinal,
            text: None,
            session_id: Some(id),
            language: session.language.clone().map(crate::types::LanguageCode),
            created_at: session.started_at_ms,
            span: None,
        },
    )?;
    Ok(true)
}
