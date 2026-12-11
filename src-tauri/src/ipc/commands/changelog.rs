/*!
 * SOURCE OF TRUTH KEYWORDS: get_changelog, get_whats_new, mark_whats_new_seen,
 *   whats_new_at_launch, last_seen_version, whats_new_sheet
 * WHAT:  The What's new page (every release this build contains, the running
 *        one first), the one-time sheet after an update (releases not seen
 *        yet), and recording that the sheet was seen.
 * WHY:   Rust owns "has the user seen this version": the frontend never
 *        compares versions or writes the record itself. The version comes from
 *        updates::app_version — the one owner — and the notes from
 *        content::changelog, the one loader of CHANGELOG.md.
 *
 *        whats_new_at_launch makes the sheet actually SHOWN once: Murmur opens
 *        no window on a normal launch, so after an update it opens the
 *        dashboard, where the sheet waits until it is dismissed. A fresh
 *        install records the running version instead, so a first-timer goes
 *        through setup without being shown release notes.
 * WHERE: Commands called by app/dashboard/whats-new; whats_new_at_launch is
 *        called by bootstrap::show_first_window.
 */

use tauri::State;

use crate::content::changelog::{changelog_releases, releases_up_to, unseen_releases};
use crate::db::Database;
use crate::error::AppError;
use crate::ipc::commands::updates::app_version;
use crate::ipc::context::AppState;
use crate::ipc::factory::{execute, CommandSpec};
use crate::registry::{keys, CapabilityKey};
use crate::services;
use crate::telemetry::now_ms;
use crate::types::{Changelog, SettingValue};

fn last_seen(db: &Database) -> String {
    match services::settings::get_setting(db, keys::LAST_SEEN_VERSION) {
        Ok(Some(SettingValue::Text(version))) => version,
        _ => String::new(),
    }
}

fn onboarded(db: &Database) -> bool {
    matches!(
        services::settings::get_setting(db, keys::ONBOARDING_COMPLETE),
        Ok(Some(SettingValue::Bool(true)))
    )
}

fn record_seen(db: &Database, version: &str) -> Result<(), AppError> {
    services::settings::set_setting(
        db,
        keys::LAST_SEEN_VERSION,
        &SettingValue::Text(version.to_string()),
        now_ms(),
    )
}

const CHANGELOG: CommandSpec = CommandSpec::new("get_changelog", CapabilityKey::Changelog);

/// The What's new page: this build's release first, then every older one.
#[tauri::command]
#[specta::specta]
pub async fn get_changelog(state: State<'_, AppState>) -> Result<Changelog, AppError> {
    execute(&state, CHANGELOG, (), |ctx, ()| async move {
        let current_version = app_version(&ctx.state.app);
        Ok(Changelog {
            releases: releases_up_to(changelog_releases(), &current_version),
            current_version,
        })
    })
    .await
}

const WHATS_NEW: CommandSpec = CommandSpec::new("get_whats_new", CapabilityKey::Changelog);

/// The one-time sheet: releases since the last one seen, or None.
#[tauri::command]
#[specta::specta]
pub async fn get_whats_new(state: State<'_, AppState>) -> Result<Option<Changelog>, AppError> {
    execute(&state, WHATS_NEW, (), |ctx, ()| async move {
        let current_version = app_version(&ctx.state.app);
        let releases = unseen_releases(
            changelog_releases(),
            &current_version,
            &last_seen(ctx.db()),
            onboarded(ctx.db()),
        );
        Ok((!releases.is_empty()).then_some(Changelog {
            current_version,
            releases,
        }))
    })
    .await
}

const MARK_SEEN: CommandSpec =
    CommandSpec::new("mark_whats_new_seen", CapabilityKey::Changelog).exclusive();

/// Dismissing the sheet: the running version has now been seen.
#[tauri::command]
#[specta::specta]
pub async fn mark_whats_new_seen(state: State<'_, AppState>) -> Result<(), AppError> {
    execute(&state, MARK_SEEN, (), |ctx, ()| async move {
        record_seen(ctx.db(), &app_version(&ctx.state.app))
    })
    .await
}

/**
 * SOURCE OF TRUTH KEYWORDS: whats_new_at_launch
 * WHAT:  At launch: a fresh install records the running version; an updated
 *        one with unseen notes opens the dashboard, where the sheet shows.
 * WHERE: bootstrap::show_first_window, after setup is known to be complete or
 *        not.
 */
pub(crate) fn whats_new_at_launch(app: &tauri::AppHandle, db: &Database, setup_complete: bool) {
    let current = app_version(app);
    if !setup_complete {
        if let Err(err) = record_seen(db, &current) {
            tracing::warn!(error = %err, "could not record the version for a fresh install");
        }
        return;
    }
    let unseen = unseen_releases(changelog_releases(), &current, &last_seen(db), onboarded(db));
    if !unseen.is_empty() {
        tracing::info!(version = %current, "showing what's new after an update");
        crate::tray::show_dashboard(app);
    }
}
