/*!
 * SOURCE OF TRUTH KEYWORDS: chat_hover, open_on_hover, apply_hover_setting,
 *   track_bubble, set_chat_pinned, set_chat_hold, chat_hover_view,
 *   hover_tracking_loop, mouseLocation, pressedMouseButtons
 * WHAT:  The one owner of "the chat opens when the pointer rests on the bubble
 *        and closes when it has left both". Samples the pointer against the two
 *        overlay frames, feeds the pure timing machine (hover_intent.rs) and
 *        shows/hides the chat through the overlay owner. Also owns the pin and
 *        the holds that keep a hover-opened chat open.
 * WHY:   Here, in Rust, because this is the only place that can see BOTH
 *        windows: the bubble and the chat are separate webviews, and neither
 *        page knows where the pointer is over the other. And the pointer has to
 *        be read from AppKit, not from the pages: both windows are
 *        non-activating panels of an app that is never frontmost, and WebKit's
 *        mouse tracking is not dependable in an inactive, non-key window — the
 *        hover has to work while the user's document app is in front. So the
 *        pointer is polled (NSEvent.mouseLocation, a class read that needs no
 *        event delivery) against the two NSWindow frames — same screen
 *        coordinate space, no conversion — on the MAIN thread, every
 *        HOVER_TICK, and ONLY while the bubble is shown and the setting is on.
 *        Nothing here activates Murmur or makes a panel key: showing goes
 *        through show_overlay, which orders a non-activating panel front
 *        without key status.
 *        NSEvent.pressedMouseButtons stands in for "selecting text" and
 *        "dragging the bubble or the chat": while any button is down the chat
 *        neither opens nor closes.
 * WHERE: apply_setting and track_bubble from bootstrap (launch, every settings
 *        change, every bubble show/hide); set_pinned / set_hold / view from
 *        ipc/commands/chat_hover.rs; set_text_input from
 *        ipc/commands/overlays.rs (set_chat_text_input).
 */

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use super::hover_intent::{HoverAction, HoverIntent, HoverSample};
use crate::ipc::context::AppState;
use crate::ipc::events::ChatHoverChanged;
use crate::registry::{self, keys};
use crate::services;
use crate::types::{ChatHold, ChatHoverView, OverlayKey, SettingValue};

/// How often the pointer is sampled while tracking. Fine enough for the
/// 350/600 ms delays, coarse enough to cost nothing.
const HOVER_TICK: Duration = Duration::from_millis(50);

/// `chat.open_on_hover`, cached: the loop must not read the database per tick.
static ENABLED: AtomicBool = AtomicBool::new(true);
/// Whether the bubble is on screen; tracking runs only while it is.
static BUBBLE_SHOWN: AtomicBool = AtomicBool::new(false);
static PINNED: AtomicBool = AtomicBool::new(false);
/// The correction field is open (set_chat_text_input).
static TEXT_INPUT: AtomicBool = AtomicBool::new(false);
static HOLDS: LazyLock<Mutex<HashSet<ChatHold>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
static MACHINE: LazyLock<Mutex<HoverIntent>> = LazyLock::new(|| Mutex::new(HoverIntent::default()));
/// Bumped on every reconcile; a loop that sees a newer value stops.
static LOOP_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The stored toggle, else the registry default, else on.
fn enabled_from(stored: Option<SettingValue>, declared: Option<SettingValue>) -> bool {
    !matches!(stored.or(declared), Some(SettingValue::Bool(false)))
}

/**
 * SOURCE OF TRUTH KEYWORDS: apply_hover_setting
 * WHAT:  Reloads `chat.open_on_hover` into the cache, starts or stops tracking,
 *        and tells the chat header.
 * WHERE: bootstrap::watch_settings_for_rebinds, at launch and on change.
 */
pub fn apply_setting(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let stored = services::settings::get_setting(&state.db, keys::CHAT_OPEN_ON_HOVER)
        .ok()
        .flatten();
    let declared = registry::setting_def(keys::CHAT_OPEN_ON_HOVER).map(|def| def.default.clone());
    ENABLED.store(enabled_from(stored, declared), Ordering::Relaxed);
    reconcile(app);
    publish(app);
}

/**
 * SOURCE OF TRUTH KEYWORDS: track_bubble
 * WHAT:  The bubble was shown or hidden; tracking follows it.
 * WHERE: bootstrap::apply_bubble_visibility.
 */
pub fn track_bubble(app: &AppHandle, shown: bool) {
    BUBBLE_SHOWN.store(shown, Ordering::Relaxed);
    reconcile(app);
}

/// The header's pin. Publishes the change so every view of it agrees.
pub fn set_pinned(app: &AppHandle, pinned: bool) {
    PINNED.store(pinned, Ordering::Relaxed);
    publish(app);
}

/// The chat page reports something that must keep it open (see ChatHold).
pub fn set_hold(hold: ChatHold, active: bool) {
    let mut holds = HOLDS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if active {
        holds.insert(hold);
    } else {
        holds.remove(&hold);
    }
}

/// The correction field opened or closed; a hover chat never closes under it.
pub fn set_text_input(active: bool) {
    TEXT_INPUT.store(active, Ordering::Relaxed);
}

/// What the chat header draws.
pub fn view() -> ChatHoverView {
    ChatHoverView {
        enabled: ENABLED.load(Ordering::Relaxed),
        pinned: PINNED.load(Ordering::Relaxed),
    }
}

fn held() -> bool {
    PINNED.load(Ordering::Relaxed)
        || TEXT_INPUT.load(Ordering::Relaxed)
        || !HOLDS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_empty()
}

fn publish(app: &AppHandle) {
    if let Err(err) = (ChatHoverChanged { hover: view() }).emit(app) {
        tracing::warn!(error = %err, "could not emit ChatHoverChanged");
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: hover_tracking_loop
 * WHAT:  Stops any running tracking loop and starts a fresh one if the bubble
 *        is shown and the setting is on.
 * WHY:   A generation, not a handle: the loop checks it each tick and ends
 *        itself, so a stop never races a tick already queued on the main thread
 *        into acting on a stale decision — the tick re-checks it too.
 */
fn reconcile(app: &AppHandle) {
    let generation = LOOP_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let wanted = ENABLED.load(Ordering::Relaxed) && BUBBLE_SHOWN.load(Ordering::Relaxed);
    tracing::info!(wanted, generation, "chat hover tracking reconciled");
    if !wanted {
        return;
    }
    *MACHINE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = HoverIntent::default();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(HOVER_TICK).await;
            if LOOP_GENERATION.load(Ordering::SeqCst) != generation {
                break;
            }
            let handle = app.clone();
            if let Err(err) = app.run_on_main_thread(move || tick(&handle, generation)) {
                tracing::warn!(error = %err, "chat hover: could not schedule a sample");
                break;
            }
        }
    });
}

/// One sample, on the main thread: AppKit reads, then the machine decides.
fn tick(app: &AppHandle, generation: u64) {
    if LOOP_GENERATION.load(Ordering::SeqCst) != generation {
        return;
    }
    let Some(sample) = sample(app) else {
        return;
    };
    let action = MACHINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .step(sample);
    match action {
        HoverAction::Open => {
            tracing::info!("chat hover: rested on the bubble, opening the chat");
            super::show_overlay(app, OverlayKey::Chat);
        }
        HoverAction::Close => {
            tracing::info!("chat hover: pointer left both windows, closing the chat");
            super::hide_overlay(app, OverlayKey::Chat, None);
        }
        HoverAction::None => {}
    }
}

#[cfg(target_os = "macos")]
fn sample(app: &AppHandle) -> Option<HoverSample> {
    use objc2_app_kit::NSEvent;
    use objc2_foundation::{NSPoint, NSRect};

    /// Inside `rect` grown by `margin` on every side.
    fn inside(rect: NSRect, point: NSPoint, margin: f64) -> bool {
        point.x >= rect.origin.x - margin
            && point.y >= rect.origin.y - margin
            && point.x < rect.origin.x + rect.size.width + margin
            && point.y < rect.origin.y + rect.size.height + margin
    }

    let bubble = super::overlay_window(app, OverlayKey::Bubble)
        .and_then(|window| super::ns_window(&window))?;
    let chat = super::overlay_window(app, OverlayKey::Chat)
        .and_then(|window| super::ns_window(&window))?;
    // Screen coordinates, bottom-left origin — the same space as frame().
    let pointer = NSEvent::mouseLocation();
    let bubble_visible = bubble.isVisible();
    let chat_visible = chat.isVisible();
    Some(HoverSample {
        now: std::time::Instant::now(),
        over_bubble: bubble_visible && inside(bubble.frame(), pointer, 0.0),
        // The chat counts the gap to the bubble as its own, so crossing from
        // one to the other never starts the close delay (anchor.rs).
        over_chat: chat_visible && inside(chat.frame(), pointer, super::anchor::gap()),
        chat_visible,
        button_down: NSEvent::pressedMouseButtons() != 0,
        held: held(),
    })
}

#[cfg(not(target_os = "macos"))]
fn sample(app: &AppHandle) -> Option<HoverSample> {
    let _ = (app, held());
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The registry declares the setting user-facing and on by default, and
    /// the reader honours both the default and a stored "off".
    #[test]
    fn open_on_hover_is_a_user_setting_that_defaults_on() {
        let def = registry::setting_def(keys::CHAT_OPEN_ON_HOVER).expect("declared");
        assert!(!def.internal, "a preference the user toggles in Settings");
        assert_eq!(def.default, SettingValue::Bool(true));
        let declared = Some(def.default.clone());
        assert!(enabled_from(None, declared.clone()), "on until the user turns it off");
        assert!(!enabled_from(Some(SettingValue::Bool(false)), declared.clone()));
        assert!(enabled_from(Some(SettingValue::Bool(true)), declared));
    }

    #[test]
    fn every_hold_keeps_the_chat_open_until_released() {
        assert!(!held());
        set_hold(ChatHold::Menu, true);
        assert!(held(), "a menu is open");
        set_hold(ChatHold::Menu, false);
        set_text_input(true);
        assert!(held(), "the correction field is open");
        set_text_input(false);
        assert!(!held());
    }
}
