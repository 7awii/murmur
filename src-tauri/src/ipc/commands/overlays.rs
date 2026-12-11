/*!
 * SOURCE OF TRUTH KEYWORDS: bubble_click, hide_bubble, open_settings, close_chat,
 *   set_chat_text_input, ChatTextInputInput,
 *   ClickGate, BubbleClickInput, double_click_interval, bubble_gestures
 * WHAT:  The floating bubble's actions: a click starts or stops dictation, a
 *        double-click opens or closes the chat window, and its menu hides the
 *        bubble, closes the chat or opens Settings. close_chat also serves the
 *        chat window's own × and Escape.
 * WHY:   Through the command factory like every other command, so validation,
 *        tracing and errors have one implementation. The single/double-click
 *        decision lives here rather than in the webview because it is the part
 *        worth testing and the frontend has no test runner: the webview reports
 *        each click with the browser's click count, and the gate decides.
 *        A single click has to WAIT one double-click interval before it acts —
 *        otherwise the first click of every double-click would start a
 *        recording the second one was never meant to make.
 * WHERE: Called by src/app/bubble/Bubble.tsx and src/app/chat/Chat.tsx.
 */

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, State};

use crate::error::AppError;
use crate::ipc::context::AppState;
use crate::ipc::factory::{execute, CommandSpec, Validate};
use crate::registry::{self, keys, CapabilityKey};
use crate::services;
use crate::telemetry::now_ms;
use crate::types::{OverlayKey, SettingValue};

/// Used when the system cannot say: AppKit's own default.
const FALLBACK_DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// How long after a click the frontmost app is checked again.
const FOCUS_CHECK_DELAY: Duration = Duration::from_millis(300);

/**
 * SOURCE OF TRUTH KEYWORDS: ClickGate
 * WHAT:  Decides whether a single click is still a single click once the
 *        double-click interval has passed.
 * WHY:   Every click takes a ticket. A single click acts only if its ticket
 *        is still the latest when the interval ends — any later click, single
 *        or double, means the user was not done clicking.
 */
#[derive(Default)]
pub struct ClickGate {
    latest: AtomicU64,
}

/// What a click turned out to be.
#[derive(Debug, PartialEq, Eq)]
pub enum Gesture {
    /// Act now: the second click of a double-click.
    Double,
    /// Wait one interval, then act if `still_single(ticket)`.
    PendingSingle(u64),
}

impl ClickGate {
    pub fn press(&self, click_count: u8) -> Gesture {
        let ticket = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        if click_count >= 2 {
            Gesture::Double
        } else {
            Gesture::PendingSingle(ticket)
        }
    }

    pub fn still_single(&self, ticket: u64) -> bool {
        self.latest.load(Ordering::SeqCst) == ticket
    }
}

static BUBBLE_CLICKS: std::sync::LazyLock<ClickGate> = std::sync::LazyLock::new(ClickGate::default);

/// The user's double-click interval (System Settings › Mouse), not a guess.
fn double_click_interval() -> Duration {
    #[cfg(target_os = "macos")]
    {
        let seconds = objc2_app_kit::NSEvent::doubleClickInterval();
        if seconds.is_finite() && seconds > 0.0 {
            return Duration::from_secs_f64(seconds);
        }
    }
    FALLBACK_DOUBLE_CLICK
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct BubbleClickInput {
    /// The browser's click count (MouseEvent.detail): 1, then 2 on a double.
    pub count: u8,
}

impl Validate for BubbleClickInput {
    fn validate(&self) -> Result<(), String> {
        if self.count == 0 || self.count > 3 {
            return Err("A click count is 1, 2 or 3.".into());
        }
        Ok(())
    }
}

const CLICK: CommandSpec = CommandSpec::new("bubble_click", CapabilityKey::Overlays);

/**
 * WHAT:  One click on the bubble.
 * WHY:   Logs the frontmost app at the click and again shortly after: the two
 *        must match, which is the proof that the bubble is a non-activating
 *        panel and the paste target kept focus.
 * WHERE: Bubble.tsx, on every primary-button click.
 */
#[tauri::command]
#[specta::specta]
pub async fn bubble_click(
    state: State<'_, AppState>,
    input: BubbleClickInput,
) -> Result<(), AppError> {
    execute(&state, CLICK, input, |ctx, input| async move {
        let app = ctx.state.app.clone();
        crate::overlay::log_frontmost_app(&app, "bubble click: at the click");
        {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(FOCUS_CHECK_DELAY).await;
                crate::overlay::log_frontmost_app(&app, "bubble click: after");
            });
        }

        match BUBBLE_CLICKS.press(input.count) {
            Gesture::Double => {
                tracing::info!("bubble double-click: toggling the chat window");
                crate::overlay::toggle_overlay(&app, OverlayKey::Chat);
            }
            Gesture::PendingSingle(ticket) => {
                let state = ctx.state.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(double_click_interval()).await;
                    if BUBBLE_CLICKS.still_single(ticket) {
                        tracing::info!("bubble click: toggling dictation");
                        crate::bootstrap::toggle_dictation(&state).await;
                    }
                });
            }
        }
        Ok(())
    })
    .await
}

const HIDE: CommandSpec = CommandSpec::new("hide_bubble", CapabilityKey::Overlays);

/**
 * WHAT:  "Hide bubble" from the bubble's menu.
 * WHY:   Turns `bubble.enabled` off rather than hiding the window, so the
 *        setting stays the one thing that decides whether the bubble exists —
 *        and the Settings toggle brings it back. The settings watcher in
 *        bootstrap hides it on the change.
 */
#[tauri::command]
#[specta::specta]
pub async fn hide_bubble(state: State<'_, AppState>) -> Result<(), AppError> {
    execute(&state, HIDE, (), |ctx, ()| async move {
        services::settings::set_setting(
            ctx.db(),
            keys::BUBBLE_ENABLED,
            &SettingValue::Bool(false),
            now_ms(),
        )?;
        super::settings::announce(&ctx.state.app, Some(keys::BUBBLE_ENABLED.to_string()));
        Ok(())
    })
    .await
}

const CLOSE_CHAT: CommandSpec = CommandSpec::new("close_chat", CapabilityKey::Overlays);

/**
 * WHAT:  Closes the chat window: its ×, Escape inside it, and "Close chat" in
 *        the bubble's menu.
 * WHY:   Through the overlay owner's hide, the only hide path an overlay has.
 *        Its open/closed state is not remembered: the chat starts closed at
 *        every launch.
 */
#[tauri::command]
#[specta::specta]
pub async fn close_chat(state: State<'_, AppState>) -> Result<(), AppError> {
    execute(&state, CLOSE_CHAT, (), |ctx, ()| async move {
        crate::overlay::hide_overlay(&ctx.state.app, OverlayKey::Chat, None);
        Ok(())
    })
    .await
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct ChatTextInputInput {
    /// True while a field in the chat is open for typing.
    pub active: bool,
}

impl Validate for ChatTextInputInput {
    fn validate(&self) -> Result<(), String> {
        Ok(())
    }
}

const CHAT_TEXT_INPUT: CommandSpec =
    CommandSpec::new("set_chat_text_input", CapabilityKey::Overlays);

/**
 * WHAT:  The chat's word-correction field opened (active) or closed.
 * WHY:   The chat panel is never key on its own, so its field would receive no
 *        keystrokes; it becomes key only while the field is open and hands
 *        focus back on close — never activating Murmur (overlay/text_input.rs).
 * WHERE: src/app/chat/_components/WordCorrection.tsx.
 */
#[tauri::command]
#[specta::specta]
pub async fn set_chat_text_input(
    state: State<'_, AppState>,
    input: ChatTextInputInput,
) -> Result<(), AppError> {
    execute(&state, CHAT_TEXT_INPUT, input, |ctx, input| async move {
        crate::overlay::set_overlay_text_input(&ctx.state.app, OverlayKey::Chat, input.active);
        // An open field also keeps a hover-opened chat from closing on leave.
        crate::overlay::hover::set_text_input(input.active);
        Ok(())
    })
    .await
}

const SETTINGS: CommandSpec = CommandSpec::new("open_settings", CapabilityKey::Overlays);

/**
 * WHAT:  "Open Settings" from the bubble's menu: the dashboard, on Settings.
 * WHY:   The route comes from the Settings capability's nav entry in the
 *        registry, and the dashboard routes by its URL hash, which is
 *        addressable from outside the frontend (see use-hash-route.ts).
 */
#[tauri::command]
#[specta::specta]
pub async fn open_settings(state: State<'_, AppState>) -> Result<(), AppError> {
    execute(&state, SETTINGS, (), |ctx, ()| async move {
        let app = ctx.state.app.clone();
        open_dashboard_settings(&app);
        Ok(())
    })
    .await
}

fn open_dashboard_settings(app: &AppHandle) {
    crate::tray::show_dashboard(app);
    let route = registry::capability(CapabilityKey::Settings)
        .and_then(|capability| capability.nav.as_ref())
        .map(|nav| nav.route.clone());
    let (Some(route), Some(window)) = (
        route,
        app.get_webview_window(crate::bootstrap::DASHBOARD_WINDOW),
    ) else {
        return;
    };
    let script = format!("window.location.hash = {:?};", format!("/{route}"));
    if let Err(err) = window.eval(&script) {
        tracing::warn!(error = %err, "could not route the dashboard to Settings");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_click_is_a_single_click() {
        let gate = ClickGate::default();
        let Gesture::PendingSingle(ticket) = gate.press(1) else {
            panic!("a first click waits");
        };
        assert!(gate.still_single(ticket), "nothing followed it, so it acts");
    }

    #[test]
    fn the_first_click_of_a_double_click_never_acts() {
        let gate = ClickGate::default();
        let Gesture::PendingSingle(first) = gate.press(1) else {
            panic!("a first click waits");
        };
        assert_eq!(
            gate.press(2),
            Gesture::Double,
            "the second click acts at once"
        );
        assert!(
            !gate.still_single(first),
            "the first click must not also toggle dictation"
        );
    }

    #[test]
    fn two_separate_single_clicks_each_act() {
        let gate = ClickGate::default();
        let Gesture::PendingSingle(first) = gate.press(1) else {
            panic!("waits");
        };
        assert!(gate.still_single(first));
        let Gesture::PendingSingle(second) = gate.press(1) else {
            panic!("waits");
        };
        assert!(gate.still_single(second));
    }

    #[test]
    fn a_click_count_is_validated() {
        assert!(BubbleClickInput { count: 0 }.validate().is_err());
        assert!(BubbleClickInput { count: 1 }.validate().is_ok());
        assert!(BubbleClickInput { count: 2 }.validate().is_ok());
        assert!(BubbleClickInput { count: 9 }.validate().is_err());
    }
}
