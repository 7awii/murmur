/*!
 * SOURCE OF TRUTH KEYWORDS: set_overlay_text_input, TextInputPanel,
 *   panel_class_for, canBecomeKeyWindow, key_only_for_input, hand_key_back
 * WHAT:  Lets an overlay that holds a text field (registry: accepts_text_input)
 *        become the key window while that field is open, and hands keyboard
 *        focus back to the app in front when it closes.
 * WHY:   Overlays are borderless panels, and a borderless window answers
 *        canBecomeKeyWindow = NO — a field in one never receives a keystroke.
 *        And WKWebView does not ask a panel to become key on click, so
 *        becomesKeyOnlyIfNeeded alone never makes it key either. So:
 *          - such an overlay is swapped to TextInputPanel, an NSPanel
 *            subclass with NO instance variables (the class-swap size check in
 *            make_non_activating still holds) that only says YES to key;
 *          - the field asks explicitly (makeKeyWindow) when it opens. The
 *            panel is non-activating, so Murmur never becomes the active app
 *            and the paste target is untouched;
 *          - on close the app in front is activated again, which gives its own
 *            window key status back. Murmur in front (Settings open) is left
 *            alone: re-activating ourselves would be the very jump we avoid.
 * WHERE: panel_class_for from make_non_activating; set_overlay_text_input
 *        from ipc/commands/overlays.rs (set_chat_text_input).
 */

use tauri::AppHandle;

use crate::registry::overlays::{overlay_def, OverlayDef};
use crate::types::OverlayKey;

#[cfg(target_os = "macos")]
objc2::define_class!(
    // SAFETY: NSPanel may be subclassed; the one override has NSWindow's
    // signature and no instance variables are added.
    #[unsafe(super(objc2_app_kit::NSPanel, objc2_app_kit::NSWindow, objc2_app_kit::NSResponder, objc2::runtime::NSObject))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "MurmurTextInputPanel"]
    struct TextInputPanel;

    impl TextInputPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            true
        }
    }
);

/// The class an overlay's window is swapped to.
#[cfg(target_os = "macos")]
pub(super) fn panel_class_for(def: &OverlayDef) -> &'static objc2::runtime::AnyClass {
    use objc2::ClassType;
    if def.accepts_text_input {
        TextInputPanel::class()
    } else {
        objc2_app_kit::NSPanel::class()
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: set_overlay_text_input
 * WHAT:  `active` makes the overlay key so its field takes typing; `!active`
 *        hands keyboard focus back to the app in front.
 * WHY:   Refused (logged) for an overlay the registry does not declare as
 *        taking text, so no other overlay can start taking keystrokes.
 */
pub fn set_overlay_text_input(app: &AppHandle, key: OverlayKey, active: bool) {
    let Some(def) = overlay_def(key).filter(|def| def.accepts_text_input) else {
        tracing::warn!(?key, "text input: overlay does not accept text input");
        return;
    };
    let handle = app.clone();
    if let Err(err) = app.run_on_main_thread(move || on_main(&handle, def, active)) {
        tracing::warn!(?key, error = %err, "could not schedule the text-input change");
    }
}

fn on_main(app: &AppHandle, def: &'static OverlayDef, active: bool) {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        let Some(window) = app.get_webview_window(def.label) else { return };
        let Some(ns_window) = super::ns_window(&window) else { return };
        if active {
            ns_window.makeKeyWindow();
            tracing::info!(overlay = def.label, key = ns_window.isKeyWindow(), "overlay took key for text input");
            return;
        }
        if !ns_window.isKeyWindow() {
            return;
        }
        ns_window.resignKeyWindow();
        let front = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication();
        let current = objc2_app_kit::NSRunningApplication::currentApplication();
        if let Some(front) = front.filter(|front| front.processIdentifier() != current.processIdentifier()) {
            front.activateWithOptions(objc2_app_kit::NSApplicationActivationOptions::empty());
        }
        tracing::info!(overlay = def.label, "overlay handed key back");
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, def, active);
}
