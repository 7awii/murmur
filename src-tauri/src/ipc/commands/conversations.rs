/*!
 * SOURCE OF TRUTH KEYWORDS: list_conversations, get_conversation,
 *   list_conversation_page, ListConversationsInput, ConversationIdInput,
 *   ConversationPageInput, correct_message, CorrectMessageInput
 * WHAT:  Reading conversations: the list, newest-updated first, one thread,
 *        and pages of the continuous feed of every dictation — plus fixing a
 *        word of a finished message.
 * WHY:   Reads are concurrent. Everything that changes a conversation
 *        arrives as ConversationUpdated / MessageUpserted, so a view fetches
 *        once on mount and then follows the events — a correction included.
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
    Conversation, ConversationCursor, ConversationId, ConversationMessage, ConversationPage,
    ConversationThread, MessageId,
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

/// Matches the dictionary's limit: a correction is a term, not a paragraph.
const MAX_CORRECTION_LEN: usize = 120;

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct CorrectMessageInput {
    pub message_id: MessageId,
    /// Where `heard` starts in the message's text, in UTF-16 units (JS indices).
    #[specta(type = TsNumber)]
    pub at: i64,
    /// The words exactly as the message shows them.
    pub heard: String,
    /// What they should have been.
    pub correct: String,
}

impl Validate for CorrectMessageInput {
    fn validate(&self) -> Result<(), String> {
        if self.message_id.as_str().trim().is_empty() {
            return Err("A message id is required.".into());
        }
        if self.at < 0 {
            return Err("Pick a word in the message.".into());
        }
        if self.heard.trim().is_empty() {
            return Err("Pick a word in the message.".into());
        }
        if self.correct.trim().is_empty() {
            return Err("Enter what it should say instead.".into());
        }
        if self.heard.len() > MAX_CORRECTION_LEN || self.correct.len() > MAX_CORRECTION_LEN {
            return Err(format!("Keep corrections under {MAX_CORRECTION_LEN} characters."));
        }
        if self.correct.contains(['\n', '\r']) {
            return Err("A correction is a single line.".into());
        }
        Ok(())
    }
}

/**
 * WHAT:  Replaces the picked words of a final message with the correction, in
 *        the History text it reads from, and returns the message as rendered.
 * WHY:   Exclusive: two corrections racing on one session would each compute
 *        spans from the text the other is replacing. The rules live in
 *        conversation/correct.rs; the dictionary half of the chat's
 *        fix-a-word reuses create_dictionary_entry.
 * WHERE: The chat window's WordCorrection popover.
 */
const CORRECT: CommandSpec =
    CommandSpec::new("correct_message", CapabilityKey::Conversations).exclusive();

#[tauri::command]
#[specta::specta]
pub async fn correct_message(
    state: State<'_, AppState>,
    input: CorrectMessageInput,
) -> Result<ConversationMessage, AppError> {
    execute(&state, CORRECT, input, |ctx, input| async move {
        let at = usize::try_from(input.at)
            .map_err(|_| AppError::invalid_input("Pick a word in the message."))?;
        ctx.state.conversations.correct_message(
            ctx.db(),
            ctx.ports().events.as_ref(),
            &input.message_id,
            at,
            &input.heard,
            input.correct.trim(),
        )
    })
    .await
}
