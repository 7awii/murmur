/*!
 * SOURCE OF TRUTH KEYWORDS: anchor_beside, place_anchored, follow_anchor,
 *   anchored_to, chat_attached_to_bubble, bubble_chat_gap, anchor_gap
 * WHAT:  Places an overlay that the registry anchors to another (the chat to
 *        the bubble) right beside it, and keeps it there while the anchor is
 *        dragged.
 * WHY:   The chat and the bubble read as ONE object (ticket #36): the chat
 *        opens attached to the bubble, a --bubble-chat-gap away, and follows
 *        it. So the chat has no position of its own — it is derived from the
 *        bubble's every time, never remembered, which leaves one owner for
 *        "where is the chat". Placement is pure (anchor_beside) so the edge
 *        flips are tested without a display: above the bubble with right
 *        edges aligned (the bubble lives bottom-right by default), else below;
 *        growing leftwards, else rightwards; finally clamped into the work
 *        area by the owner's clamp_to_area. Geometry is in Tauri's logical
 *        points, top-left origin, like every other placement in the owner.
 * WHERE: place from overlay::show_on_main for an entry with `anchored_to`;
 *        follow from overlay::create for every overlay something anchors to;
 *        gap from overlay/hover.rs (the gap counts as "over us").
 */

use std::sync::LazyLock;

use tauri::{AppHandle, WebviewWindow, WindowEvent};

use super::{clamp_to_area, overlay_window, work_areas};
use crate::registry::overlays::{OverlayDef, OVERLAYS};
use crate::types::{OverlayPosition, ScreenArea};

static GAP: LazyLock<f64> = LazyLock::new(|| crate::tray::design_token("--bubble-chat-gap"));

/// The space between an overlay and the one anchored to it, in points.
pub fn gap() -> f64 {
    *GAP
}

/**
 * SOURCE OF TRUTH KEYWORDS: anchor_beside
 * WHAT:  The top-left of a `size` window attached to `anchor` inside `area`.
 * WHY:   Above if it fits, else below if it fits, else whichever side is
 *        roomier; right-aligned to the anchor if that stays on screen, else
 *        left-aligned. The clamp is the last word for a window bigger than the
 *        room on either side.
 */
pub fn anchor_beside(
    anchor: ScreenArea,
    size: (f64, f64),
    area: ScreenArea,
    gap: f64,
) -> OverlayPosition {
    let (width, height) = size;
    let above = anchor.y - gap - height;
    let below = anchor.y + anchor.height + gap;
    let room_above = anchor.y - area.y;
    let room_below = area.y + area.height - (anchor.y + anchor.height);
    let y = if above >= area.y {
        above
    } else if below + height <= area.y + area.height || room_below > room_above {
        below
    } else {
        above
    };
    let right_aligned = anchor.x + anchor.width - width;
    let x = if right_aligned >= area.x {
        right_aligned
    } else {
        anchor.x
    };
    clamp_to_area(OverlayPosition { x, y }, size, area)
}

/// A window's frame in logical points, or None if it cannot say.
fn frame_of(window: &WebviewWindow) -> Option<ScreenArea> {
    let scale = window.scale_factor().ok()?;
    let position = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    Some(ScreenArea {
        x: f64::from(position.x) / scale,
        y: f64::from(position.y) / scale,
        width: f64::from(size.width) / scale,
        height: f64::from(size.height) / scale,
    })
}

/**
 * SOURCE OF TRUTH KEYWORDS: place_anchored
 * WHAT:  Moves `window` (entry `def`) beside its anchor. False when the anchor
 *        is not on screen, so the caller can fall back to the entry's anchor
 *        point.
 * WHERE: overlay::show_on_main, and follow below on every anchor move.
 */
pub fn place(app: &AppHandle, window: &WebviewWindow, def: &OverlayDef) -> bool {
    let Some(anchor_window) = def.anchored_to.and_then(|key| overlay_window(app, key)) else {
        return false;
    };
    if !anchor_window.is_visible().unwrap_or(false) {
        return false;
    }
    let (Some(anchor), Some(own)) = (frame_of(&anchor_window), frame_of(window)) else {
        return false;
    };
    let areas = work_areas(app);
    let centre = OverlayPosition {
        x: anchor.x + anchor.width / 2.0,
        y: anchor.y + anchor.height / 2.0,
    };
    let Some(area) = areas
        .iter()
        .find(|area| area.contains(centre))
        .or_else(|| areas.first())
    else {
        return false;
    };
    let spot = anchor_beside(anchor, (own.width, own.height), *area, gap());
    if let Err(err) = window.set_position(tauri::LogicalPosition::new(spot.x, spot.y)) {
        tracing::warn!(overlay = def.label, error = %err, "could not attach the overlay to its anchor");
        return false;
    }
    true
}

/**
 * SOURCE OF TRUTH KEYWORDS: follow_anchor
 * WHAT:  On every move of `anchor_window`, re-places each visible overlay the
 *        registry anchors to it.
 * WHY:   A drag reports a move per frame on the main thread; following each one
 *        is what makes the two windows travel as one.
 */
pub fn follow(app: &AppHandle, anchor_window: &WebviewWindow, anchor_def: &OverlayDef) {
    let dependents: Vec<&'static OverlayDef> = OVERLAYS
        .iter()
        .filter(|def| def.anchored_to == Some(anchor_def.key))
        .collect();
    if dependents.is_empty() {
        return;
    }
    let app = app.clone();
    anchor_window.on_window_event(move |event| {
        if !matches!(event, WindowEvent::Moved(_)) {
            return;
        }
        for def in &dependents {
            if let Some(window) = overlay_window(&app, def.key) {
                if window.is_visible().unwrap_or(false) {
                    place(&app, &window, def);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: ScreenArea = ScreenArea { x: 0.0, y: 25.0, width: 1792.0, height: 956.0 };
    const CHAT: (f64, f64) = (360.0, 420.0);
    const GAP_PT: f64 = 8.0;

    fn bubble_at(x: f64, y: f64) -> ScreenArea {
        ScreenArea { x, y, width: 56.0, height: 56.0 }
    }

    #[test]
    fn the_gap_is_the_design_token() {
        assert_eq!(gap(), GAP_PT);
    }

    /// The default bubble spot, bottom-right: the chat sits above it, right
    /// edges aligned, one gap away.
    #[test]
    fn with_room_the_chat_sits_above_the_bubble_right_aligned() {
        let bubble = bubble_at(1720.0, 909.0);
        let spot = anchor_beside(bubble, CHAT, SCREEN, GAP_PT);
        assert_eq!(spot, OverlayPosition { x: 1720.0 + 56.0 - 360.0, y: 909.0 - GAP_PT - 420.0 });
    }

    #[test]
    fn near_the_top_it_flips_below() {
        let bubble = bubble_at(1000.0, 60.0);
        let spot = anchor_beside(bubble, CHAT, SCREEN, GAP_PT);
        assert_eq!(spot.y, 60.0 + 56.0 + GAP_PT);
    }

    #[test]
    fn near_the_left_edge_it_grows_rightwards() {
        let bubble = bubble_at(20.0, 800.0);
        let spot = anchor_beside(bubble, CHAT, SCREEN, GAP_PT);
        assert_eq!(spot.x, 20.0, "left edges aligned");
        assert_eq!(spot.y, 800.0 - GAP_PT - 420.0);
    }

    /// Neither side fits a short screen: the roomier side wins and the clamp
    /// keeps the whole chat on the work area.
    #[test]
    fn on_a_short_screen_it_stays_inside_the_work_area() {
        let short = ScreenArea { x: 0.0, y: 25.0, width: 1280.0, height: 600.0 };
        let bubble = bubble_at(600.0, 300.0);
        let spot = anchor_beside(bubble, CHAT, short, GAP_PT);
        assert!(spot.y >= short.y && spot.y + CHAT.1 <= short.y + short.height);
        assert!(spot.x >= short.x && spot.x + CHAT.0 <= short.x + short.width);
    }

    /// The gap is the only space between the two, so the hover region (both
    /// frames plus the gap) is continuous.
    #[test]
    fn the_chat_touches_the_bubble_across_exactly_one_gap() {
        let bubble = bubble_at(1720.0, 909.0);
        let spot = anchor_beside(bubble, CHAT, SCREEN, GAP_PT);
        assert_eq!(bubble.y - (spot.y + CHAT.1), GAP_PT);
    }
}
