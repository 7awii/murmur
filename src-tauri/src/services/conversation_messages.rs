/*!
 * SOURCE OF TRUTH KEYWORDS: insert_message, list_messages, StoredMessage,
 *   row_to_stored_message
 * WHAT:  Pure SQLite access to the conversation_messages table. One verb per
 *        function.
 * WHY:   Returns a StoredMessage — the row as written, with `text` optional —
 *        rather than the view type, because a transcript row carries no words
 *        and resolving them from History is the domain's linking rule, not
 *        SQL this service should know.
 * WHERE: Called by conversation/feed.rs (insert) and conversation/thread.rs
 *        (list).
 */

use rusqlite::{params, Row};

use crate::db::Database;
use crate::error::AppResult;
use crate::types::{ConversationId, LanguageCode, MessageId, MessageKind, SessionId};

/**
 * SOURCE OF TRUTH KEYWORDS: StoredMessage
 * WHAT:  One conversation_messages row.
 * WHY:   `text` is None for transcript messages; see 003_conversations.sql.
 * WHERE: Written by the feed; read back by conversation/thread.rs.
 */
#[derive(Debug, Clone, PartialEq)]
pub struct StoredMessage {
    pub id: MessageId,
    pub conversation_id: ConversationId,
    pub kind: MessageKind,
    pub text: Option<String>,
    pub session_id: Option<SessionId>,
    pub language: Option<LanguageCode>,
    pub created_at: i64,
}

pub fn insert_message(db: &Database, message: &StoredMessage) -> AppResult<()> {
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO conversation_messages
                 (id, conversation_id, kind, text, session_id, language, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                message.id.as_str(),
                message.conversation_id.as_str(),
                message.kind.as_str(),
                message.text,
                message.session_id.as_ref().map(|id| id.as_str()),
                message.language.as_ref().map(|l| l.as_str()),
                message.created_at,
            ],
        )?;
        Ok(())
    })
}

/// Oldest first; rowid breaks ties so equal timestamps keep insertion order.
pub fn list_messages(db: &Database, conversation_id: &ConversationId) -> AppResult<Vec<StoredMessage>> {
    db.with_connection(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, conversation_id, kind, text, session_id, language, created_at
               FROM conversation_messages
              WHERE conversation_id = ?1
              ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![conversation_id.as_str()], row_to_stored_message)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    })
}

fn row_to_stored_message(row: &Row<'_>) -> rusqlite::Result<StoredMessage> {
    let kind: String = row.get(2)?;
    let session_id: Option<String> = row.get(4)?;
    let language: Option<String> = row.get(5)?;
    Ok(StoredMessage {
        id: MessageId(row.get(0)?),
        conversation_id: ConversationId(row.get(1)?),
        // An unknown kind was written by a newer build. Reading it as a
        // cancelled marker shows nothing rather than words we cannot vouch for.
        kind: MessageKind::from_stored(&kind).unwrap_or(MessageKind::TranscriptCancelled),
        text: row.get(3)?,
        session_id: session_id.map(SessionId),
        language: language.map(LanguageCode),
        created_at: row.get(6)?,
    })
}
