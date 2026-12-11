/*!
 * SOURCE OF TRUTH KEYWORDS: get_chat_hover, set_chat_pinned, set_chat_hold,
 *   ChatPinInput, ChatHoldInput, chat_hover_commands, pin_chat
 * WHAT:  The chat window's side of hover-to-open: read whether hover is on and
 *        whether the chat is pinned, pin or unpin it, and report a menu that
 *        must keep it open.
 * WHY:   Thin on purpose — the rules live in overlay/hover.rs (the one owner
 *        of chat visibility-by-pointer) and its pure machine; these only carry
 *        the page's facts to it. Separate from overlays.rs, which owns the
 *        bubble's gestures and is near the one-responsibility size limit.
 * WHERE: Called by src/app/chat (useChatHover, Chat.tsx).
 */

use tauri::State;

use crate::error::AppError;
use crate::ipc::context::AppState;
use crate::ipc::factory::{execute, CommandSpec, Validate};
use crate::overlay::hover;
use crate::registry::CapabilityKey;
use crate::types::{ChatHold, ChatHoverView};

const GET: CommandSpec = CommandSpec::new("get_chat_hover", CapabilityKey::Overlays);

/// The header's one read on mount; ChatHoverChanged carries every change.
#[tauri::command]
#[specta::specta]
pub async fn get_chat_hover(state: State<'_, AppState>) -> Result<ChatHoverView, AppError> {
    execute(&state, GET, (), |_ctx, ()| async move { Ok(hover::view()) }).await
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct ChatPinInput {
    pub pinned: bool,
}

impl Validate for ChatPinInput {
    fn validate(&self) -> Result<(), String> {
        Ok(())
    }
}

const PIN: CommandSpec = CommandSpec::new("set_chat_pinned", CapabilityKey::Overlays);

/// The header's pin: a pinned chat is never closed by the pointer leaving.
#[tauri::command]
#[specta::specta]
pub async fn set_chat_pinned(state: State<'_, AppState>, input: ChatPinInput) -> Result<(), AppError> {
    execute(&state, PIN, input, |ctx, input| async move {
        hover::set_pinned(&ctx.state.app, input.pinned);
        Ok(())
    })
    .await
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct ChatHoldInput {
    pub hold: ChatHold,
    pub active: bool,
}

impl Validate for ChatHoldInput {
    fn validate(&self) -> Result<(), String> {
        Ok(())
    }
}

const HOLD: CommandSpec = CommandSpec::new("set_chat_hold", CapabilityKey::Overlays);

/// Something in the page (a menu) opened or closed; while open, leaving does
/// not close a hover-opened chat.
#[tauri::command]
#[specta::specta]
pub async fn set_chat_hold(state: State<'_, AppState>, input: ChatHoldInput) -> Result<(), AppError> {
    execute(&state, HOLD, input, |_ctx, input| async move {
        hover::set_hold(input.hold, input.active);
        Ok(())
    })
    .await
}
