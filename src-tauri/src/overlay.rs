/*!
 * SOURCE OF TRUTH KEYWORDS: overlay_owner, create_overlays, show_overlay,
 *   hide_overlay, set_overlay_frame, clamp_to_area, anchor_in_area,
 *   remembered_position, overlay_collection_behavior, OVERLAY_WINDOW_LEVEL
 * WHAT:  The one owner of floating overlay windows. Creates every window the
 *        registry declares (registry/overlays.rs), and is the only code that
 *        shows, hides, animates, places or remembers one.
 * WHY:   Generalises the pill fix of ticket #10, which is what every floating
 *        window needs and what each would otherwise re-learn the hard way:
 *          - AppKit only on the MAIN thread. Callers sit on the session
 *            actor's tokio thread; shows and hides done there left the pill
 *            recording without ever reaching the screen.
 *          - Over full-screen apps: canJoinAllSpaces | fullScreenAuxiliary |
 *            stationary | ignoresCycle at the status level, RE-ASSERTED on
 *            every show and logged before/after, then orderFrontRegardless —
 *            the call for an overlay from a background accessory app.
 *          - Never takes keyboard focus: every overlay is non-focusable, so
 *            the app being dictated into keeps it and the paste lands there.
 *          - A late exit animation never hides a newer appearance
 *            (per-overlay generation).
 *          - Positions are resolved against the display's WORK AREA, never
 *            inside the Dock, and a remembered position is clamped back onto
 *            a screen that still exists.
 *        The windows are created here from the registry rather than declared
 *        in tauri.conf.json, so a floating window is one entry, not three.
 * WHERE: create_overlays from bootstrap::setup. show/hide/set_frame from the
 *        pill (tray.rs) and, next, the bubble (#13) and chat (#14).
 */

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::db::Database;
use crate::registry::overlays::{overlay_def, OverlayDef, OVERLAYS};
use crate::services;
use crate::telemetry::now_ms;
use crate::types::{
    OverlayAnchor, OverlayKey, OverlayMaterial, OverlayPosition, ScreenArea, SettingValue,
};

/// NSStatusWindowLevel: above full-screen content when FullScreenAuxiliary is
/// set. Named by value; objc2-app-kit does not re-export the constant.
pub const OVERLAY_WINDOW_LEVEL: isize = 25;

/// Space kept between an anchored overlay and the work area's edge, in points.
const ANCHOR_MARGIN_PT: f64 = 16.0;

/// How long a drag must rest before its position is saved. A drag reports a
/// move per frame; one write when it settles is the one that matters.
const SAVE_AFTER_REST: Duration = Duration::from_millis(400);

/**
 * SOURCE OF TRUTH KEYWORDS: overlay_collection_behavior, full_screen_spaces
 * WHAT:  The Spaces behaviour that lets an overlay appear over another app's
 *        full-screen Space and on every desktop.
 * WHERE: create (once) and show_on_main (every show).
 */
#[cfg(target_os = "macos")]
pub fn overlay_collection_behavior() -> objc2_app_kit::NSWindowCollectionBehavior {
    use objc2_app_kit::NSWindowCollectionBehavior as B;
    B::CanJoinAllSpaces | B::FullScreenAuxiliary | B::Stationary | B::IgnoresCycle
}

// ── Generations: a late exit never hides a newer show ──────────────────────

static GENERATIONS: LazyLock<Mutex<HashMap<OverlayKey, u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn next_generation(key: OverlayKey) -> u64 {
    let mut map = GENERATIONS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let generation = map.entry(key).or_insert(0);
    *generation += 1;
    *generation
}

fn current_generation(key: OverlayKey) -> u64 {
    let map = GENERATIONS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    map.get(&key).copied().unwrap_or(0)
}

/// Whether an exit that began under `started` may still hide the window.
fn exit_is_current(started: u64, now: u64) -> bool {
    started == now
}

// ── Creation ───────────────────────────────────────────────────────────────

/**
 * WHAT:  Creates every overlay the registry declares, hidden.
 * WHY:   Here, from the table, so adding a floating window is a registry
 *        entry. Must run on the main thread (setup does) and before anything
 *        looks a window up by label.
 * WHERE: bootstrap::setup, before the pill is sized.
 */
pub fn create_overlays(app: &AppHandle, db: &Database) {
    for def in OVERLAYS {
        if let Err(err) = create(app, def, db) {
            tracing::warn!(overlay = def.label, error = %err, "could not create overlay window");
        }
    }
}

fn create(app: &AppHandle, def: &'static OverlayDef, db: &Database) -> tauri::Result<()> {
    if app.get_webview_window(def.label).is_some() {
        return Ok(());
    }

    let window = WebviewWindowBuilder::new(app, def.label, WebviewUrl::App(def.page.into()))
        .title("Murmur")
        .inner_size(def.size.0, def.size.1)
        .resizable(false)
        .visible(false)
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(true)
        .focused(false)
        .focusable(false)
        .accept_first_mouse(def.accepts_clicks)
        .build()?;

    if !def.accepts_clicks {
        let _ = window.set_ignore_cursor_events(true);
    }
    apply_glass(&window, def);
    apply_float(&window);
    if def.draggable {
        remember_moves(&window, def, db.clone());
    }
    tracing::info!(
        overlay = def.label,
        draggable = def.draggable,
        "overlay window created"
    );
    Ok(())
}

/// The window's glass: an NSVisualEffectView, rounded by the entry's token,
/// kept active so it does not flatten when Murmur is not frontmost.
fn apply_glass(window: &WebviewWindow, def: &OverlayDef) {
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::{apply_vibrancy, NSVisualEffectMaterial, NSVisualEffectState};
        let material = match def.material {
            OverlayMaterial::Hud => NSVisualEffectMaterial::HudWindow,
            OverlayMaterial::Popover => NSVisualEffectMaterial::Popover,
        };
        let radius = crate::tray::design_token(def.radius_token);
        if let Err(err) = apply_vibrancy(
            window,
            material,
            Some(NSVisualEffectState::Active),
            Some(radius),
        ) {
            tracing::warn!(overlay = def.label, error = %err, "could not apply overlay glass");
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, def);
}

/// Spaces behaviour and level. Main thread only: create runs in setup;
/// show_on_main re-applies it on every show.
fn apply_float(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        ns_window.setCollectionBehavior(overlay_collection_behavior());
        ns_window.setLevel(OVERLAY_WINDOW_LEVEL);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// The window for an overlay, found through its registry entry.
pub fn overlay_window(app: &AppHandle, key: OverlayKey) -> Option<WebviewWindow> {
    overlay_def(key).and_then(|def| app.get_webview_window(def.label))
}

#[cfg(target_os = "macos")]
fn ns_window(window: &WebviewWindow) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    let handle = window.ns_window().ok()?;
    // SAFETY: Tauri's NSWindow for a window that exists. Callers are on the
    // main thread (setup, or a closure queued with run_on_main_thread).
    unsafe { objc2::rc::Retained::retain(handle as *mut objc2_app_kit::NSWindow) }
}

// ── Show / hide ────────────────────────────────────────────────────────────

/**
 * SOURCE OF TRUTH KEYWORDS: show_overlay
 * WHAT:  Shows an overlay over every app, including full-screen ones.
 * WHY:   Queued onto the main thread, whatever thread asks. A draggable
 *        overlay is placed first, at its remembered position clamped to a
 *        display that exists, or at its anchor; the pill is placed by its own
 *        state logic before it asks to be shown.
 * WHERE: tray::set_pill_visible; the bubble and chat next.
 */
pub fn show_overlay(app: &AppHandle, key: OverlayKey) {
    let generation = next_generation(key);
    tracing::info!(?key, generation, "overlay show requested");
    let handle = app.clone();
    if let Err(err) = app.run_on_main_thread(move || show_on_main(&handle, key, generation)) {
        tracing::warn!(?key, error = %err, "could not schedule the overlay show");
    }
}

fn show_on_main(app: &AppHandle, key: OverlayKey, generation: u64) {
    let Some(def) = overlay_def(key) else {
        tracing::warn!(?key, "show: no registry entry");
        return;
    };
    let Some(window) = app.get_webview_window(def.label) else {
        tracing::warn!(?key, "show: no window");
        return;
    };

    if def.draggable {
        place_draggable(app, &window, def);
    }
    if !def.accepts_clicks {
        let _ = window.set_ignore_cursor_events(true);
    }
    if let Err(err) = window.show() {
        tracing::warn!(?key, generation, error = %err, "overlay show failed");
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(ns_window) = ns_window(&window) {
            let wanted = overlay_collection_behavior();
            let before = ns_window.collectionBehavior();
            if before != wanted {
                ns_window.setCollectionBehavior(wanted);
            }
            ns_window.setLevel(OVERLAY_WINDOW_LEVEL);
            ns_window.setAlphaValue(1.0);
            ns_window.orderFrontRegardless();
            let frame = ns_window.frame();
            tracing::info!(
                ?key,
                generation,
                visible = ns_window.isVisible(),
                on_active_space = ns_window.isOnActiveSpace(),
                behavior_before = before.0,
                behavior_after = ns_window.collectionBehavior().0,
                level = ns_window.level(),
                alpha = ns_window.alphaValue(),
                x = frame.origin.x,
                y = frame.origin.y,
                width = frame.size.width,
                height = frame.size.height,
                "overlay shown on main thread"
            );
        }
    }
}

/// How an overlay leaves: a short fade while drifting up (kept) or down
/// (thrown away). None hides at once.
#[derive(Debug, Clone, Copy)]
pub struct ExitMotion {
    /// Points moved; positive rises.
    pub travel: f64,
    pub duration_ms: f64,
}

/**
 * SOURCE OF TRUTH KEYWORDS: hide_overlay, overlay_exit_animation
 * WHAT:  Hides an overlay, optionally with its exit motion.
 * WHY:   NSWindow motion rather than CSS, because the glass is an
 *        NSVisualEffectView sized to the window: only the window can move the
 *        glass and its content together. The hide lands in the animation's
 *        completion, so the generation it started under is checked there — a
 *        newer show in between wins. Alpha is restored afterwards because the
 *        window is reused, never recreated.
 * WHERE: tray::set_pill_visible(false); bubble and chat next.
 */
pub fn hide_overlay(app: &AppHandle, key: OverlayKey, exit: Option<ExitMotion>) {
    let generation = current_generation(key);
    tracing::info!(?key, generation, "overlay hide requested");
    let handle = app.clone();
    if let Err(err) = app.run_on_main_thread(move || hide_on_main(&handle, key, exit, generation)) {
        tracing::warn!(?key, error = %err, "could not schedule the overlay hide");
    }
}

fn hide_on_main(app: &AppHandle, key: OverlayKey, exit: Option<ExitMotion>, generation: u64) {
    let Some(window) = overlay_window(app, key) else {
        return;
    };

    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSAnimatablePropertyContainer, NSAnimationContext};

        let (Some(motion), Some(ns_window)) = (exit, ns_window(&window)) else {
            let _ = window.hide();
            return;
        };

        let mut frame = ns_window.frame();
        // AppKit's y grows upward, so "rises" is a positive delta.
        frame.origin.y += motion.travel;
        let target = ns_window.clone();
        let finished = {
            let window = window.clone();
            let ns_window = ns_window.clone();
            block2::RcBlock::new(move || {
                let now = current_generation(key);
                if exit_is_current(generation, now) {
                    let _ = window.hide();
                    tracing::info!(?key, generation, "overlay hidden on main thread");
                } else {
                    tracing::info!(
                        ?key,
                        generation,
                        now,
                        "overlay exit superseded by a newer show"
                    );
                }
                ns_window.setAlphaValue(1.0);
            })
        };
        // SAFETY: AppKit on the main thread (queued with run_on_main_thread).
        unsafe {
            NSAnimationContext::runAnimationGroup_completionHandler(
                &block2::RcBlock::new(move |context: std::ptr::NonNull<NSAnimationContext>| {
                    context.as_ref().setDuration(motion.duration_ms / 1000.0);
                    let animator = target.animator();
                    animator.setAlphaValue(0.0);
                    animator.setFrame_display(frame, true);
                }),
                Some(&finished),
            );
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (exit, generation);
        let _ = window.hide();
    }
}

// ── Placement ──────────────────────────────────────────────────────────────

/**
 * SOURCE OF TRUTH KEYWORDS: set_overlay_frame, move_size_move
 * WHAT:  Puts an overlay at an absolute frame, in physical pixels.
 * WHY:   Move, size, then move again, each step load-bearing: a physical size
 *        is measured on the display the window currently occupies, so sizing
 *        before the move applies the target display's pixels to the old one;
 *        and resizing pins the top-left, so the position is re-asserted.
 * WHERE: tray::fit_pill_to_state (the pill is placed by session state).
 */
pub fn set_overlay_frame(app: &AppHandle, key: OverlayKey, position: (i32, i32), size: (u32, u32)) {
    let Some(window) = overlay_window(app, key) else {
        return;
    };
    let position = tauri::PhysicalPosition::new(position.0, position.1);
    if let Err(err) = window.set_position(position) {
        tracing::warn!(?key, error = %err, "could not move the overlay");
        return;
    }
    if let Err(err) = window.set_size(tauri::PhysicalSize::new(size.0, size.1)) {
        tracing::warn!(?key, error = %err, "could not size the overlay");
    }
    if let Err(err) = window.set_position(position) {
        tracing::warn!(?key, error = %err, "could not position the overlay");
    }
}

/// A draggable overlay's place: where it was left, clamped onto a display
/// that still exists; otherwise its anchor on the display under the cursor.
fn place_draggable(app: &AppHandle, window: &WebviewWindow, def: &OverlayDef) {
    let areas = work_areas(app);
    let size = window
        .outer_size()
        .ok()
        .zip(window.scale_factor().ok())
        .map(|(size, scale)| {
            (
                f64::from(size.width) / scale,
                f64::from(size.height) / scale,
            )
        })
        .unwrap_or(def.size);
    // try_state, not state: the latter panics if AppState is not managed yet.
    let remembered = def.position_setting.and_then(|key| {
        app.try_state::<crate::ipc::context::AppState>()
            .and_then(|state| load_position(state.db.clone(), key))
    });
    let cursor = app.cursor_position().ok().map(|cursor| {
        let scale = app
            .monitor_from_point(cursor.x, cursor.y)
            .ok()
            .flatten()
            .map(|monitor| monitor.scale_factor())
            .unwrap_or(1.0);
        OverlayPosition {
            x: cursor.x / scale,
            y: cursor.y / scale,
        }
    });

    let Some(position) = resolve_position(remembered, cursor, &areas, size, def.anchor) else {
        tracing::warn!(overlay = def.label, "no display to place the overlay on");
        return;
    };
    if let Err(err) = window.set_position(tauri::LogicalPosition::new(position.x, position.y)) {
        tracing::warn!(overlay = def.label, error = %err, "could not place the overlay");
    }
}

/// Every display's work area, in logical points.
fn work_areas(app: &AppHandle) -> Vec<ScreenArea> {
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|monitor| {
            let scale = monitor.scale_factor();
            let area = monitor.work_area();
            ScreenArea {
                x: f64::from(area.position.x) / scale,
                y: f64::from(area.position.y) / scale,
                width: f64::from(area.size.width) / scale,
                height: f64::from(area.size.height) / scale,
            }
        })
        .collect()
}

/**
 * SOURCE OF TRUTH KEYWORDS: resolve_position, remembered_position_clamped
 * WHAT:  Where a draggable overlay goes: the remembered spot on whichever
 *        display contains it, clamped inside; else the anchor on the display
 *        under the cursor; else the first display.
 * WHY:   Pure, so the cases that matter — a display unplugged since, a spot
 *        half off an edge, nothing remembered — are tested without monitors.
 * WHERE: place_draggable.
 */
fn resolve_position(
    remembered: Option<OverlayPosition>,
    cursor: Option<OverlayPosition>,
    areas: &[ScreenArea],
    size: (f64, f64),
    anchor: OverlayAnchor,
) -> Option<OverlayPosition> {
    if let Some(spot) = remembered {
        let area = areas
            .iter()
            .find(|area| area.contains(spot))
            .or_else(|| areas.first())?;
        return Some(clamp_to_area(spot, size, *area));
    }
    let area = cursor
        .and_then(|point| areas.iter().find(|area| area.contains(point)))
        .or_else(|| areas.first())?;
    Some(anchor_in_area(anchor, size, *area))
}

/**
 * SOURCE OF TRUTH KEYWORDS: clamp_to_area
 * WHAT:  Moves a top-left position so a window of `size` lies inside `area`.
 * WHY:   A remembered position can be stale: the display it was on may be
 *        gone, the Dock may have grown, the resolution may have changed. A
 *        window bigger than the area is pinned to its top-left.
 */
fn clamp_to_area(position: OverlayPosition, size: (f64, f64), area: ScreenArea) -> OverlayPosition {
    let max_x = (area.x + area.width - size.0).max(area.x);
    let max_y = (area.y + area.height - size.1).max(area.y);
    OverlayPosition {
        x: position.x.clamp(area.x, max_x),
        y: position.y.clamp(area.y, max_y),
    }
}

/// The anchor's top-left inside `area`, kept `ANCHOR_MARGIN_PT` from its edges.
fn anchor_in_area(anchor: OverlayAnchor, size: (f64, f64), area: ScreenArea) -> OverlayPosition {
    let centre_x = area.x + (area.width - size.0) / 2.0;
    let bottom_y = area.y + area.height - size.1 - ANCHOR_MARGIN_PT;
    let spot = match anchor {
        OverlayAnchor::BottomCenter => OverlayPosition {
            x: centre_x,
            y: bottom_y,
        },
        OverlayAnchor::BottomRight => OverlayPosition {
            x: area.x + area.width - size.0 - ANCHOR_MARGIN_PT,
            y: bottom_y,
        },
        OverlayAnchor::Center => OverlayPosition {
            x: centre_x,
            y: area.y + (area.height - size.1) / 2.0,
        },
    };
    clamp_to_area(spot, size, area)
}

// ── Remembered positions ───────────────────────────────────────────────────

fn load_position(db: Database, key: &str) -> Option<OverlayPosition> {
    match services::settings::get_setting(&db, key) {
        Ok(Some(SettingValue::Text(raw))) => OverlayPosition::from_setting(&raw),
        _ => None,
    }
}

fn save_position(db: &Database, key: &str, position: OverlayPosition) {
    let value = SettingValue::Text(position.to_setting());
    if let Err(err) = services::settings::set_setting(db, key, &value, now_ms()) {
        tracing::warn!(setting = key, error = %err, "could not remember the overlay position");
    }
}

static PENDING_SAVES: LazyLock<Mutex<HashMap<OverlayKey, u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/**
 * WHAT:  Saves where a draggable overlay is left, once the drag rests.
 * WHY:   A drag reports a move per frame; the write that matters is the last
 *        one. Each move bumps a counter and schedules a save that only runs
 *        if no newer move arrived during SAVE_AFTER_REST.
 */
fn remember_moves(window: &WebviewWindow, def: &'static OverlayDef, db: Database) {
    let Some(setting) = def.position_setting else {
        return;
    };
    let observed = window.clone();
    window.on_window_event(move |event| {
        let WindowEvent::Moved(physical) = event else {
            return;
        };
        let scale = observed.scale_factor().unwrap_or(1.0);
        let position = OverlayPosition {
            x: f64::from(physical.x) / scale,
            y: f64::from(physical.y) / scale,
        };
        let ticket = {
            let mut pending = PENDING_SAVES
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let counter = pending.entry(def.key).or_insert(0);
            *counter += 1;
            *counter
        };
        let db = db.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(SAVE_AFTER_REST).await;
            let latest = PENDING_SAVES
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get(&def.key)
                .copied();
            if latest == Some(ticket) {
                save_position(&db, setting, position);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: ScreenArea = ScreenArea {
        x: 0.0,
        y: 25.0,
        width: 1792.0,
        height: 956.0,
    };

    #[test]
    fn a_position_inside_the_area_is_kept() {
        let spot = OverlayPosition { x: 400.0, y: 300.0 };
        assert_eq!(clamp_to_area(spot, (56.0, 56.0), SCREEN), spot);
    }

    #[test]
    fn a_position_off_an_edge_is_pulled_back_inside() {
        let clamped = clamp_to_area(
            OverlayPosition {
                x: 1780.0,
                y: 990.0,
            },
            (56.0, 56.0),
            SCREEN,
        );
        assert_eq!(
            clamped,
            OverlayPosition {
                x: 1792.0 - 56.0,
                y: 25.0 + 956.0 - 56.0
            }
        );
        let clamped = clamp_to_area(OverlayPosition { x: -40.0, y: 0.0 }, (56.0, 56.0), SCREEN);
        assert_eq!(clamped, OverlayPosition { x: 0.0, y: 25.0 });
    }

    #[test]
    fn a_window_bigger_than_the_area_is_pinned_to_its_top_left() {
        let clamped = clamp_to_area(
            OverlayPosition { x: 300.0, y: 300.0 },
            (4000.0, 4000.0),
            SCREEN,
        );
        assert_eq!(clamped, OverlayPosition { x: 0.0, y: 25.0 });
    }

    /// The display a position was saved on is gone: the overlay comes back
    /// onto one that exists instead of opening off-screen.
    #[test]
    fn a_position_on_an_unplugged_display_lands_on_one_that_exists() {
        let gone = OverlayPosition {
            x: 3000.0,
            y: 400.0,
        };
        let placed = resolve_position(
            Some(gone),
            None,
            &[SCREEN],
            (56.0, 56.0),
            OverlayAnchor::BottomRight,
        )
        .expect("a display exists");
        assert!(SCREEN.contains(placed));
        assert!(placed.x + 56.0 <= SCREEN.x + SCREEN.width);
    }

    #[test]
    fn a_remembered_position_wins_over_the_anchor() {
        let spot = OverlayPosition { x: 120.0, y: 200.0 };
        let placed = resolve_position(
            Some(spot),
            None,
            &[SCREEN],
            (56.0, 56.0),
            OverlayAnchor::Center,
        );
        assert_eq!(placed, Some(spot));
    }

    #[test]
    fn with_nothing_remembered_the_anchor_is_used_inside_the_work_area() {
        let placed = resolve_position(
            None,
            None,
            &[SCREEN],
            (56.0, 56.0),
            OverlayAnchor::BottomRight,
        )
        .expect("placed");
        assert_eq!(
            placed,
            OverlayPosition {
                x: 1792.0 - 56.0 - ANCHOR_MARGIN_PT,
                y: 25.0 + 956.0 - 56.0 - ANCHOR_MARGIN_PT
            }
        );
    }

    #[test]
    fn no_display_means_no_position() {
        assert_eq!(
            resolve_position(None, None, &[], (56.0, 56.0), OverlayAnchor::Center),
            None
        );
    }

    #[test]
    fn a_stale_exit_never_hides_a_newer_overlay() {
        assert!(
            exit_is_current(3, 3),
            "the exit of the current appearance hides it"
        );
        assert!(!exit_is_current(3, 4), "a show after the exit began wins");
    }

    /// The position a drag leaves is the one read back next launch.
    #[test]
    fn a_saved_position_is_read_back() {
        let db = Database::open_in_memory().expect("db");
        let spot = OverlayPosition { x: 640.5, y: 212.0 };
        save_position(&db, crate::registry::keys::OVERLAY_BUBBLE_POSITION, spot);
        assert_eq!(
            load_position(db, crate::registry::keys::OVERLAY_BUBBLE_POSITION),
            Some(spot)
        );
    }
}
