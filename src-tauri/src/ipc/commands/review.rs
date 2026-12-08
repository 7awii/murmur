/*!
 * SOURCE OF TRUTH KEYWORDS: insert_text, discard_pending, InsertTextInput,
 *   DiscardPendingInput, review_commands, explicit_insert
 * WHAT:  The chat's Insert and Discard: paste text into the app it was meant
 *        for, or settle a held dictation without pasting it.
 * WHY:   Exclusive, so a double click cannot paste twice. The rules — only a
 *        Pending dictation can be settled, Insert pastes even with auto-paste
 *        off — live in session/review.rs; this file only shapes the input.
 *        `target` is a bundle id the frontend read off the message
 *        (ConversationMessage::target_app), which is the app chosen when the
 *        recording started (session/target.rs) and so never Murmur itself.
 * WHERE: The chat window's PendingReview actions; insert_text is also the
 *        door a future AI reply's Insert goes through.
 */

use tauri::State;

use crate::error::AppError;
use crate::ipc::context::AppState;
use crate::ipc::factory::{execute, CommandSpec, Validate};
use crate::ports::FrontmostApp;
use crate::registry::CapabilityKey;
use crate::session::review;
use crate::session::SessionSettings;
use crate::types::{SessionId, TextInsertion};

/// A paste is a dictation or a reply, not a document.
const MAX_INSERT_LEN: usize = 100_000;

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct InsertTextInput {
    pub text: String,
    /// Bundle id of the app to paste into; None pastes into whatever is in
    /// front unless that is Murmur.
    pub target: Option<String>,
    /// The held dictation this text settles, if it is one.
    pub session_id: Option<SessionId>,
}

impl Validate for InsertTextInput {
    fn validate(&self) -> Result<(), String> {
        if self.text.trim().is_empty() {
            return Err("There is nothing to insert.".into());
        }
        if self.text.len() > MAX_INSERT_LEN {
            return Err(format!("Keep inserted text under {MAX_INSERT_LEN} characters."));
        }
        if self.target.as_ref().is_some_and(|target| target.trim().is_empty()) {
            return Err("The app to insert into has no name.".into());
        }
        if self.session_id.as_ref().is_some_and(|id| id.as_str().trim().is_empty()) {
            return Err("A dictation id is required.".into());
        }
        Ok(())
    }
}

const INSERT: CommandSpec = CommandSpec::new("insert_text", CapabilityKey::Conversations).exclusive();

#[tauri::command]
#[specta::specta]
pub async fn insert_text(
    state: State<'_, AppState>,
    input: InsertTextInput,
) -> Result<TextInsertion, AppError> {
    execute(&state, INSERT, input, |ctx, input| async move {
        let settings = SessionSettings::load_for_app(ctx.db(), input.target.as_deref());
        let target = input.target.map(|bundle_id| FrontmostApp {
            name: bundle_id.clone(),
            bundle_id,
            is_self: false,
        });
        review::insert_text(
            &ctx.state.command_view(),
            &settings,
            &input.text,
            target,
            input.session_id.as_ref(),
        )
    })
    .await
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct DiscardPendingInput {
    pub session_id: SessionId,
}

impl Validate for DiscardPendingInput {
    fn validate(&self) -> Result<(), String> {
        if self.session_id.as_str().trim().is_empty() {
            return Err("A dictation id is required.".into());
        }
        Ok(())
    }
}

const DISCARD: CommandSpec =
    CommandSpec::new("discard_pending", CapabilityKey::Conversations).exclusive();

#[tauri::command]
#[specta::specta]
pub async fn discard_pending(
    state: State<'_, AppState>,
    input: DiscardPendingInput,
) -> Result<(), AppError> {
    execute(&state, DISCARD, input, |ctx, input| async move {
        review::discard_pending(&ctx.state.command_view(), &input.session_id)
    })
    .await
}
