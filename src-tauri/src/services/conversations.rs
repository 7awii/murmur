/*!
 * SOURCE OF TRUTH KEYWORDS: create_conversation, touch_conversation,
 *   get_conversation, list_conversations, list_conversations_before,
 *   row_to_conversation
 * WHAT:  Pure SQLite access to the conversations table. One verb per function.
 * WHY:   No rules here — when a conversation is created or touched is decided
 *        by conversation/feed.rs. Keeping this table's SQL in one file is what
 *        lets the feed and the IPC commands share it without either inheriting
 *        the other's decisions.
 * WHERE: Called by conversation/feed.rs (create, touch) and
 *        conversation/thread.rs (get, list) and conversation/page.rs
 *        (list_conversations_before, create for the History backfill).
 */

use rusqlite::{params, Row};

use crate::db::Database;
use crate::error::AppResult;
use crate::types::{Conversation, ConversationCursor, ConversationId, ConversationKind};

pub fn create_conversation(db: &Database, conversation: &Conversation) -> AppResult<()> {
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO conversations (id, kind, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                conversation.id.as_str(),
                conversation.kind.as_str(),
                conversation.title,
                conversation.created_at,
                conversation.updated_at,
            ],
        )?;
        Ok(())
    })
}

/// Moves a conversation's `updated_at` forward.
pub fn touch_conversation(db: &Database, id: &ConversationId, updated_at: i64) -> AppResult<()> {
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE conversations SET updated_at = ?2 WHERE id = ?1",
            params![id.as_str(), updated_at],
        )?;
        Ok(())
    })
}

pub fn get_conversation(db: &Database, id: &ConversationId) -> AppResult<Option<Conversation>> {
    db.with_connection(|conn| {
        let mut stmt = conn.prepare(&format!("{SELECT_COLUMNS} WHERE id = ?1"))?;
        let mut rows = stmt.query(params![id.as_str()])?;
        match rows.next()? {
            Some(row) => Ok(Some(row_to_conversation(row)?)),
            None => Ok(None),
        }
    })
}

/// Most recently updated first; rowid breaks ties so equal timestamps keep
/// creation order.
pub fn list_conversations(db: &Database, limit: i64) -> AppResult<Vec<Conversation>> {
    db.with_connection(|conn| {
        let mut stmt = conn.prepare(&format!(
            "{SELECT_COLUMNS} ORDER BY updated_at DESC, rowid DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit], row_to_conversation)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    })
}

/**
 * SOURCE OF TRUTH KEYWORDS: list_conversations_before, keyset_page
 * WHAT:  Up to `limit` conversations created before `before` (or the newest
 *        when None), newest first.
 * WHY:   Keyset on (created_at, id) — the order the continuous feed reads in —
 *        so a dictation arriving while the reader pages back cannot shift the
 *        page boundary.
 */
pub fn list_conversations_before(
    db: &Database,
    before: Option<&ConversationCursor>,
    limit: i64,
) -> AppResult<Vec<Conversation>> {
    db.with_connection(|conn| {
        let (created_at, id) = match before {
            Some(cursor) => (cursor.created_at, cursor.id.as_str().to_string()),
            None => (i64::MAX, String::new()),
        };
        let mut stmt = conn.prepare(&format!(
            "{SELECT_COLUMNS}
              WHERE created_at < ?1 OR (created_at = ?1 AND id < ?2) OR ?3
              ORDER BY created_at DESC, id DESC LIMIT ?4"
        ))?;
        let rows = stmt.query_map(
            params![created_at, id, before.is_none(), limit],
            row_to_conversation,
        )?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    })
}

/// Column order here is the contract `row_to_conversation` reads by index.
const SELECT_COLUMNS: &str =
    "SELECT id, kind, title, created_at, updated_at FROM conversations";

fn row_to_conversation(row: &Row<'_>) -> rusqlite::Result<Conversation> {
    let kind: String = row.get(1)?;
    Ok(Conversation {
        id: ConversationId(row.get(0)?),
        // An unknown kind was written by a newer build; Dictation is the only
        // kind this build can render.
        kind: ConversationKind::from_stored(&kind).unwrap_or(ConversationKind::Dictation),
        title: row.get(2)?,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
    })
}
