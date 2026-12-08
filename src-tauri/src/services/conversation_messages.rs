/*!
 * SOURCE OF TRUTH KEYWORDS: insert_message, list_messages, StoredMessage,
 *   row_to_stored_message, session_has_messages, TextSpan, get_message,
 *   list_session_messages, set_message_span
 * WHAT:  Pure SQLite access to the conversation_messages table. One verb per
 *        function.
 * WHY:   Returns a StoredMessage — the row as written, with `text` optional —
 *        rather than the view type, because a transcript row carries no words
 *        and resolving them from History is the domain's linking rule, not
 *        SQL this service should know.
 * WHERE: Called by conversation/feed.rs (insert), conversation/thread.rs
 *        (list), conversation/page.rs (session_has_messages) and
 *        conversation/correct.rs (get, list by session, set span).
 */

use rusqlite::{params, Row};

use crate::db::Database;
use crate::error::AppResult;
use crate::types::{ConversationId, LanguageCode, MessageId, MessageKind, SessionId};

/**
 * SOURCE OF TRUTH KEYWORDS: StoredMessage
 * WHAT:  One conversation_messages row.
 * WHY:   `text` is None for transcript messages; see 003_conversations.sql.
 *        `span` is the byte range of the session's final text a stacked
 *        segment shows; None means all of it (004_message_spans.sql).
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
    pub span: Option<TextSpan>,
}

/// A byte range of a session's final text: start inclusive, end exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextSpan {
    pub start: i64,
    pub end: i64,
}

pub fn insert_message(db: &Database, message: &StoredMessage) -> AppResult<()> {
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO conversation_messages
                 (id, conversation_id, kind, text, session_id, language, created_at,
                  span_start, span_end)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                message.id.as_str(),
                message.conversation_id.as_str(),
                message.kind.as_str(),
                message.text,
                message.session_id.as_ref().map(|id| id.as_str()),
                message.language.as_ref().map(|l| l.as_str()),
                message.created_at,
                message.span.map(|span| span.start),
                message.span.map(|span| span.end),
            ],
        )?;
        Ok(())
    })
}

/// Oldest first; rowid breaks ties so equal timestamps keep insertion order.
pub fn list_messages(db: &Database, conversation_id: &ConversationId) -> AppResult<Vec<StoredMessage>> {
    db.with_connection(|conn| {
        let mut stmt = conn.prepare(&format!(
            "{SELECT_COLUMNS} WHERE conversation_id = ?1 ORDER BY created_at ASC, rowid ASC"
        ))?;
        let rows = stmt.query_map(params![conversation_id.as_str()], row_to_stored_message)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    })
}

const SELECT_COLUMNS: &str = "SELECT id, conversation_id, kind, text, session_id, language, \
     created_at, span_start, span_end FROM conversation_messages";

pub fn get_message(db: &Database, id: &MessageId) -> AppResult<Option<StoredMessage>> {
    db.with_connection(|conn| {
        let mut stmt = conn.prepare(&format!("{SELECT_COLUMNS} WHERE id = ?1"))?;
        let mut rows = stmt.query(params![id.as_str()])?;
        match rows.next()? {
            Some(row) => Ok(Some(row_to_stored_message(row)?)),
            None => Ok(None),
        }
    })
}

/// Every message naming this session, oldest first — a session's stacked
/// segments share one final text, so an edit to one moves the spans of the rest.
pub fn list_session_messages(db: &Database, session_id: &SessionId) -> AppResult<Vec<StoredMessage>> {
    db.with_connection(|conn| {
        let mut stmt = conn.prepare(&format!(
            "{SELECT_COLUMNS} WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC"
        ))?;
        let rows = stmt.query_map(params![session_id.as_str()], row_to_stored_message)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    })
}

pub fn set_message_span(db: &Database, id: &MessageId, span: Option<TextSpan>) -> AppResult<()> {
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE conversation_messages SET span_start = ?2, span_end = ?3 WHERE id = ?1",
            params![
                id.as_str(),
                span.map(|span| span.start),
                span.map(|span| span.end)
            ],
        )?;
        Ok(())
    })
}

/// Whether any message already names this session.
pub fn session_has_messages(db: &Database, session_id: &SessionId) -> AppResult<bool> {
    db.with_connection(|conn| {
        let found: i64 = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM conversation_messages WHERE session_id = ?1)",
            params![session_id.as_str()],
            |row| row.get(0),
        )?;
        Ok(found != 0)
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
        span: match (row.get::<_, Option<i64>>(7)?, row.get::<_, Option<i64>>(8)?) {
            (Some(start), Some(end)) => Some(TextSpan { start, end }),
            _ => None,
        },
    })
}
