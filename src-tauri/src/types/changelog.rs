/*!
 * SOURCE OF TRUTH KEYWORDS: ChangelogRelease, ChangelogSection, Changelog,
 *   release_notes, whats_new
 * WHAT:  The changelog as data: releases, newest first, each with its
 *        "Added" / "Changed" / "Fixed" sections as parsed Markdown.
 * WHY:   CHANGELOG.md at the repo root is the ONE source of release notes —
 *        the What's new page, the one-time sheet after an update and the
 *        GitHub release body all read it. These types are what the app reads.
 * WHERE: Built by content/changelog.rs; returned by ipc/commands/changelog.rs;
 *        rendered by app/dashboard/whats-new.
 */

use serde::{Deserialize, Serialize};
use specta::Type;

use super::markdown::MarkdownBlock;

/// One `### Added` / `### Fixed` group of a release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChangelogSection {
    pub title: String,
    pub body: Vec<MarkdownBlock>,
}

/// One `## [x.y.z] - date` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChangelogRelease {
    pub version: String,
    /// The release date as written, or None while it is not released yet.
    pub date: Option<String>,
    pub sections: Vec<ChangelogSection>,
}

/**
 * SOURCE OF TRUTH KEYWORDS: Changelog
 * WHAT:  What the app shows: the running version, then the releases to list —
 *        the running one first, then every older one.
 * WHY:   The running version comes from updates::app_version, the same owner
 *        as the About row and the tray, so the page can never claim a version
 *        that is not the one installed.
 */
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Changelog {
    pub current_version: String,
    pub releases: Vec<ChangelogRelease>,
}
