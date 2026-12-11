/*!
 * SOURCE OF TRUTH KEYWORDS: OVERLAYS, OverlayDef, overlay_def, overlay_for_label,
 *   floating_windows_registry, pill_overlay, bubble_overlay, chat_overlay,
 *   anchored_to
 * WHAT:  The table of floating overlay windows: one entry per window, with
 *        everything the overlay owner needs to create, show and place it.
 * WHY:   These windows used to be declared three times — a block in
 *        tauri.conf.json, a label constant in bootstrap, and a grant in the
 *        capability file — with per-window code wherever one needed special
 *        treatment. Now a floating window is an entry here and nothing else:
 *        the owner (overlay.rs) creates the window from it at startup, applies
 *        the Spaces behaviour on every show, and reads the remembered
 *        position from the entry's setting. The pill, the bubble and the chat
 *        window are all entries; none of them is a pattern of its own.
 * WHERE: Read by overlay.rs; checked against capabilities/default.json and
 *        vite.config.ts by the tests below.
 */

use crate::types::{OverlayAnchor, OverlayKey, OverlayMaterial};

use super::keys;

/**
 * SOURCE OF TRUTH KEYWORDS: OverlayDef
 * WHAT:  One floating window, fully described.
 */
#[derive(Debug, Clone, Copy)]
pub struct OverlayDef {
    pub key: OverlayKey,
    /// The Tauri window label; also the capability grant.
    pub label: &'static str,
    /// The HTML entry Vite builds for it.
    pub page: &'static str,
    /// Size in points when created. An entry may resize itself (the pill
    /// adopts its design tokens); this is the first frame.
    pub size: (f64, f64),
    /// Where it appears when it has no remembered position.
    pub anchor: OverlayAnchor,
    /// The user can drag it, and where they leave it is remembered.
    pub draggable: bool,
    /**
     * It takes clicks (the bubble, the chat). Every overlay is non-focusable
     * so it can never take keyboard focus from the app the user is dictating
     * into; one that takes no clicks (the pill) also ignores the cursor.
     */
    pub accepts_clicks: bool,
    /**
     * SOURCE OF TRUTH KEYWORDS: non_activating_overlay
     * Clicking or dragging it never activates Murmur. A click on a normal
     * window of an inactive app activates that app — pulling the user out of
     * the document they are dictating into, so the paste lands in Murmur
     * instead. Such an overlay becomes a non-activating NSPanel (overlay.rs,
     * make_non_activating). Every overlay that takes clicks must declare it.
     */
    pub non_activating: bool,
    /**
     * SOURCE OF TRUTH KEYWORDS: accepts_text_input, text_input_overlay
     * It holds a text field (the chat's word correction). A borderless panel
     * refuses key status, so such an overlay is swapped to a panel class that
     * accepts it, and becomes key ONLY while a field asks for it
     * (overlay/text_input.rs). Requires `non_activating`, so typing never
     * activates Murmur.
     */
    pub accepts_text_input: bool,
    pub material: OverlayMaterial,
    /// The design token its glass is rounded by (tokens.css).
    pub radius_token: &'static str,
    /// The internal setting its remembered position is stored under.
    pub position_setting: Option<&'static str>,
    /**
     * SOURCE OF TRUTH KEYWORDS: anchored_to, anchored_overlay
     * The overlay it is attached to: placed beside that one on every show and
     * moved with it while it is dragged (overlay/anchor.rs), so the two read as
     * one object. An anchored overlay has no position of its own — it is
     * neither draggable nor remembered.
     */
    pub anchored_to: Option<OverlayKey>,
}

pub static OVERLAYS: &[OverlayDef] = &[
    OverlayDef {
        key: OverlayKey::Pill,
        label: "pill",
        page: "pill.html",
        size: (176.0, 36.0),
        anchor: OverlayAnchor::BottomCenter,
        draggable: false,
        accepts_clicks: false,
        non_activating: false,
        accepts_text_input: false,
        material: OverlayMaterial::Hud,
        radius_token: "--radius-pill",
        position_setting: None,
        anchored_to: None,
    },
    OverlayDef {
        key: OverlayKey::Bubble,
        label: "bubble",
        page: "bubble.html",
        size: (56.0, 56.0),
        anchor: OverlayAnchor::BottomRight,
        draggable: true,
        accepts_clicks: true,
        non_activating: true,
        accepts_text_input: false,
        material: OverlayMaterial::Hud,
        radius_token: "--radius-bubble",
        position_setting: Some(keys::OVERLAY_BUBBLE_POSITION),
        anchored_to: None,
    },
    OverlayDef {
        key: OverlayKey::Chat,
        label: "chat",
        page: "chat.html",
        size: (360.0, 420.0),
        // Only if the bubble is missing; normally anchored_to places it.
        anchor: OverlayAnchor::Center,
        draggable: false,
        accepts_clicks: true,
        non_activating: true,
        accepts_text_input: true,
        material: OverlayMaterial::Popover,
        radius_token: "--radius-window",
        position_setting: None,
        anchored_to: Some(OverlayKey::Bubble),
    },
];

/// The entry for an overlay. Every key has one; the test below holds that.
pub fn overlay_def(key: OverlayKey) -> Option<&'static OverlayDef> {
    OVERLAYS.iter().find(|def| def.key == key)
}

/// The entry for a window label, for window events that only carry a label.
pub fn overlay_for_label(label: &str) -> Option<&'static OverlayDef> {
    OVERLAYS.iter().find(|def| def.label == label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_overlay_key_has_exactly_one_entry() {
        for key in [OverlayKey::Pill, OverlayKey::Bubble, OverlayKey::Chat] {
            assert_eq!(
                OVERLAYS.iter().filter(|def| def.key == key).count(),
                1,
                "{key:?}"
            );
        }
        let mut labels: Vec<&str> = OVERLAYS.iter().map(|def| def.label).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(
            labels.len(),
            OVERLAYS.len(),
            "overlay labels must be unique"
        );
    }

    /// A text field in a panel that could activate Murmur would pull the user
    /// out of the app they are dictating into the moment they typed.
    #[test]
    fn every_text_input_overlay_is_non_activating() {
        for def in OVERLAYS.iter().filter(|def| def.accepts_text_input) {
            assert!(def.non_activating && def.accepts_clicks, "{}", def.label);
        }
    }

    /// A window Tauri has not granted anything to renders and then silently
    /// drops every core call — the "rail that navigates nowhere" bug.
    #[test]
    fn every_overlay_is_granted_a_capability_and_built_by_vite() {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../../capabilities/default.json"))
                .expect("capabilities/default.json parses");
        let granted: Vec<&str> = capability["windows"]
            .as_array()
            .expect("the capability lists windows")
            .iter()
            .filter_map(|w| w.as_str())
            .collect();
        let vite = include_str!("../../../vite.config.ts");

        for def in OVERLAYS {
            assert!(
                granted.contains(&def.label),
                "`{}` has no capability grant",
                def.label
            );
            assert!(
                vite.contains(def.page),
                "`{}` is not a Vite entry",
                def.page
            );
        }
    }

    /// Draggable overlays remember where they were left; fixed ones do not.
    #[test]
    fn draggable_overlays_and_only_they_have_a_position_setting() {
        for def in OVERLAYS {
            assert_eq!(
                def.draggable,
                def.position_setting.is_some(),
                "{:?}",
                def.key
            );
            if let Some(key) = def.position_setting {
                let setting = super::super::setting_def(key).expect("position setting declared");
                assert!(setting.internal, "`{key}` is app state, not a preference");
            }
        }
    }

    /// An anchored overlay follows its anchor: it cannot also be dragged or
    /// remember a place of its own, and its anchor must be one that moves.
    #[test]
    fn anchored_overlays_have_no_position_of_their_own() {
        for def in OVERLAYS {
            let Some(anchor) = def.anchored_to else { continue };
            assert!(!def.draggable && def.position_setting.is_none(), "{:?}", def.key);
            assert_ne!(anchor, def.key, "{:?} is anchored to itself", def.key);
            let anchor = overlay_def(anchor).expect("the anchor is an overlay");
            assert!(anchor.anchored_to.is_none(), "anchors do not chain");
        }
        assert_eq!(
            overlay_def(OverlayKey::Chat).and_then(|def| def.anchored_to),
            Some(OverlayKey::Bubble),
            "the chat is attached to the bubble (ticket #36)"
        );
    }

    /// An overlay that takes clicks must never activate Murmur when clicked.
    #[test]
    fn every_clickable_overlay_is_non_activating() {
        for def in OVERLAYS {
            if def.accepts_clicks {
                assert!(
                    def.non_activating,
                    "{:?} takes clicks but would activate Murmur",
                    def.key
                );
            }
        }
    }
}
