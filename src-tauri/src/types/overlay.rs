/*!
 * SOURCE OF TRUTH KEYWORDS: OverlayKey, OverlayAnchor, OverlayMaterial,
 *   OverlayPosition, ScreenArea, overlay_position_setting, floating_window,
 *   ChatHold, ChatHoverView
 * WHAT:  The vocabulary of floating overlay windows: which one, where it sits
 *        by default, what glass it wears, and a remembered position.
 * WHY:   Types live here and nowhere else (CLAUDE.md §4). The registry
 *        declares each overlay with these; the overlay owner acts on them;
 *        later IPC (the bubble's double-click opening the chat) names an
 *        overlay by OverlayKey, never by a window-label string.
 * WHERE: registry/overlays.rs declares; overlay.rs (boundary) creates, shows,
 *        hides, places and remembers.
 */

use serde::{Deserialize, Serialize};
use specta::Type;

/// One floating window. Adding an overlay is a registry entry with a new key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OverlayKey {
    /// The recording indicator. Placed by the session, never dragged.
    Pill,
    /// The always-available floating bubble (ticket #13).
    Bubble,
    /// The small chat window showing the live transcript (ticket #14).
    Chat,
}

/**
 * WHAT:  Where an overlay first appears, before the user has moved it.
 * WHY:   Every anchor is resolved against the active display's WORK AREA (the
 *        screen minus the Dock and menu bar), never its full frame — a fixed
 *        offset from the screen edge put the pill inside a large Dock.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayAnchor {
    /// Centred near the bottom. The pill's own placement lives with the pill.
    BottomCenter,
    BottomRight,
    Center,
}

/// The NSVisualEffectView material behind an overlay's glass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMaterial {
    Hud,
    Popover,
}

/**
 * SOURCE OF TRUTH KEYWORDS: OverlayPosition, overlay_position_setting
 * WHAT:  A remembered top-left position in logical points, global desktop
 *        coordinates.
 * WHY:   Points, not pixels: a position saved on a 2x display and restored
 *        on a 1x one must land in the same place. Stored as "x,y" text in an
 *        internal setting; parsing is strict, so a hand-edited or corrupt
 *        value is ignored (the overlay falls back to its anchor) rather than
 *        placing a window at NaN.
 */
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayPosition {
    pub x: f64,
    pub y: f64,
}

impl OverlayPosition {
    pub fn to_setting(self) -> String {
        format!("{:.1},{:.1}", self.x, self.y)
    }

    pub fn from_setting(raw: &str) -> Option<Self> {
        let (x, y) = raw.trim().split_once(',')?;
        let x: f64 = x.trim().parse().ok()?;
        let y: f64 = y.trim().parse().ok()?;
        (x.is_finite() && y.is_finite()).then_some(Self { x, y })
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: ScreenArea, work_area_points
 * WHAT:  A rectangle in logical points, global desktop coordinates — in
 *        practice a display's work area (the screen minus Dock and menu bar).
 * WHERE: Built by overlay.rs from Tauri's Monitor; used by its clamping.
 */
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenArea {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ScreenArea {
    pub fn contains(&self, point: OverlayPosition) -> bool {
        point.x >= self.x
            && point.y >= self.y
            && point.x < self.x + self.width
            && point.y < self.y + self.height
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: ChatHold, chat_hold, hold_chat_open
 * WHAT:  Something in the chat window that must keep a hover-opened chat open
 *        while it lasts, reported by the chat webview.
 * WHY:   The hover owner (overlay/hover.rs) sees the pointer, not the page:
 *        only the page knows a menu is open. The correction field is NOT here —
 *        set_chat_text_input already tells Rust, and the hover owner listens to
 *        that one report rather than a second copy of it.
 * WHERE: set_chat_hold (ipc/commands/chat_hover.rs), from src/app/chat/Chat.tsx.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChatHold {
    /// The header's dictation menu is open; its list can reach past the window.
    Menu,
}

/**
 * SOURCE OF TRUTH KEYWORDS: ChatHoverView, chat_pinned, open_on_hover_view
 * WHAT:  What the chat header draws about hover: whether hover-to-open is on
 *        (`chat.open_on_hover`) and whether the chat is pinned open.
 * WHY:   Rust owns both; the header's pin draws this and asks Rust to change
 *        it, never keeping its own copy. The pin is session state, not a
 *        preference: it is in memory and starts off at every launch, like the
 *        chat itself starts closed.
 * WHERE: get_chat_hover and ChatHoverChanged; read by src/app/chat.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChatHoverView {
    pub enabled: bool,
    pub pinned: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_survives_the_round_trip_through_its_setting() {
        let position = OverlayPosition {
            x: 1412.5,
            y: -233.0,
        };
        assert_eq!(
            OverlayPosition::from_setting(&position.to_setting()),
            Some(position)
        );
    }

    #[test]
    fn a_corrupt_position_is_ignored_rather_than_used() {
        for raw in ["", "12", "a,b", "NaN,4", "inf,2", "1,2,3"] {
            assert_eq!(
                OverlayPosition::from_setting(raw),
                None,
                "{raw:?} must not parse"
            );
        }
    }
}
