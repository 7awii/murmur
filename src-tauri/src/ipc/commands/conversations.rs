/*!
 * SOURCE OF TRUTH KEYWORDS: list_conversations, get_conversation,
 *   list_conversation_page, ListConversationsInput, ConversationIdInput,
 *   ConversationPageInput
 * WHAT:  Reading conversations: the list, newest-updated first, one thread,
 *        and pages of the continuous feed of every dictation.
 * WHY:   Read-only and concurrent. Everything that changes a conversation
 *        arrives as ConversationUpdated / MessageUpserted, so a view fetches
 *        once on mount and then follows the events.
 * WHERE: Consumed by src/lib/use-conversations.ts.
 */

use tauri::State;

use crate::error::AppError;
use crate::ipc::context::AppState;
use crate::ipc::factory::{execute, CommandSpec, Validate};
use crate::registry::CapabilityKey;
use crate::services::conversations;
use crate::types::numeric::TsNumber;
use crate::types::{
    Conversation, ConversationCursor, ConversationId, ConversationPage, ConversationThread,
};

/// Bounded so a caller cannot ask for the whole table and stall the UI.
const MAX_PAGE: i64 = 500;

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct ListConversationsInput {
    #[specta(type = TsNumber)]
    pub limit: i64,
}

impl Validate for ListConversationsInput {
    fn validate(&self) -> Result<(), String> {
        if self.limit <= 0 || self.limit > MAX_PAGE {
            return Err(format!("Limit must be between 1 and {MAX_PAGE}."));
        }
        Ok(())
    }
}

const LIST: CommandSpec = CommandSpec::new("list_conversations", CapabilityKey::Conversations);

#[tauri::command]
#[specta::specta]
pub async fn list_conversations(
    state: State<'_, AppState>,
    input: ListConversationsInput,
) -> Result<Vec<Conversation>, AppError> {
    execute(&state, LIST, input, |ctx, input| async move {
        conversations::list_conversations(ctx.db(), input.limit)
    })
    .await
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct ConversationIdInput {
    pub id: ConversationId,
}

impl Validate for ConversationIdInput {
    fn validate(&self) -> Result<(), String> {
        if self.id.as_str().trim().is_empty() {
            return Err("A conversation id is required.".into());
        }
        Ok(())
    }
}

/**
 * WHAT:  One conversation and its messages, including the live message of a
 *        session still decoding.
 * WHY:   NotFound rather than an Option, for the reason get_history_entry gives:
 *        specta inlines an Option in return position and duplicates the shape.
 */
const GET: CommandSpec = CommandSpec::new("get_conversation", CapabilityKey::Conversations);

#[tauri::command]
#[specta::specta]
pub async fn get_conversation(
    state: State<'_, AppState>,
    input: ConversationIdInput,
) -> Result<ConversationThread, AppError> {
    execute(&state, GET, input, |ctx, input| async move {
        ctx.state
            .conversations
            .thread(ctx.db(), &input.id)?
            .ok_or_else(|| AppError::not_found("That conversation"))
    })
    .await
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct ConversationPageInput {
    /// Where the previous page ended; None for the newest page.
    pub before: Option<ConversationCursor>,
    #[specta(type = TsNumber)]
    pub limit: i64,
}

impl Validate for ConversationPageInput {
    fn validate(&self) -> Result<(), String> {
        if self.limit <= 0 || self.limit > MAX_PAGE {
            return Err(format!("Limit must be between 1 and {MAX_PAGE}."));
        }
        if self
            .before
            .as_ref()
            .is_some_and(|cursor| cursor.id.as_str().trim().is_empty())
        {
            return Err("A page cursor needs a conversation id.".into());
        }
        Ok(())
    }
}

/**
 * WHAT:  One page of the continuous chat: whole conversations, oldest first,
 *        ending just before `before`, with the cursor for the page before it.
 * WHY:   The chat window reads every dictation as one feed and loads older
 *        pages as the reader scrolls up; see conversation/page.rs.
 */
const PAGE: CommandSpec = CommandSpec::new("list_conversation_page", CapabilityKey::Conversations);

#[tauri::command]
#[specta::specta]
pub async fn list_conversation_page(
    state: State<'_, AppState>,
    input: ConversationPageInput,
) -> Result<ConversationPage, AppError> {
    execute(&state, PAGE, input, |ctx, input| async move {
        ctx.state
            .conversations
            .page(ctx.db(), input.before.as_ref(), input.limit)
    })
    .await
}
