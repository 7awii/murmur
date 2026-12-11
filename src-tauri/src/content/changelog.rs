/*!
 * SOURCE OF TRUTH KEYWORDS: CHANGELOG_SOURCE, parse_changelog, changelog_releases,
 *   releases_up_to, unseen_releases, version_key, changelog_loader
 * WHAT:  The one loader of CHANGELOG.md: bundled into the binary at build time,
 *        parsed into ChangelogRelease values, plus the two questions the app
 *        asks of it — "what does this build contain" and "what has this user
 *        not seen yet".
 * WHY:   CHANGELOG.md is the single source of release notes. The app embeds it
 *        with include_str!, so the notes a build shows are the notes it was
 *        built with — no file to find at runtime, no network. The release
 *        workflow cuts the GitHub release body from the same `## [x.y.z]`
 *        section, so in-app and GitHub notes cannot disagree.
 *
 *        Releases NEWER than the running version are hidden: a changelog may
 *        already describe the next version while this build is the previous
 *        one, and showing notes for features the user does not have would be
 *        a lie.
 * WHERE: Read by ipc/commands/changelog.rs. Markdown comes from ./markdown.
 */

use std::sync::LazyLock;

use super::markdown::parse_markdown;
use crate::types::{ChangelogRelease, ChangelogSection};

/// CHANGELOG.md, embedded at build time.
pub const CHANGELOG_SOURCE: &str = include_str!("../../../CHANGELOG.md");

static RELEASES: LazyLock<Vec<ChangelogRelease>> =
    LazyLock::new(|| parse_changelog(CHANGELOG_SOURCE));

/// Every release in the bundled changelog, newest first.
pub fn changelog_releases() -> &'static [ChangelogRelease] {
    &RELEASES
}

/**
 * SOURCE OF TRUTH KEYWORDS: version_key
 * WHAT:  "0.3.1" → (0, 3, 1) for ordering. A pre-release suffix is ignored.
 */
pub fn version_key(version: &str) -> Option<(u32, u32, u32)> {
    let core = version.trim().trim_start_matches('v');
    let core = core.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|part| part.parse::<u32>().ok());
    let key = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(key)
}

/// `## [0.3.0] - 2026-12-08` → ("0.3.0", Some("2026-12-08")).
fn release_heading(line: &str) -> Option<(String, Option<String>)> {
    let rest = line.strip_prefix("## [")?;
    let (version, after) = rest.split_once(']')?;
    version_key(version)?;
    let date = after
        .trim()
        .strip_prefix('-')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_string);
    Some((version.to_string(), date))
}

fn push_section(release: &mut ChangelogRelease, title: &str, lines: &mut Vec<&str>) {
    let body = parse_markdown(&lines.join("\n"));
    lines.clear();
    if !body.is_empty() {
        release.sections.push(ChangelogSection {
            title: title.to_string(),
            body,
        });
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: parse_changelog
 * WHAT:  Changelog Markdown → releases in file order (newest first by
 *        convention, asserted by a test). Text above the first release and
 *        `## [Unreleased]` are not releases and are skipped.
 */
pub fn parse_changelog(source: &str) -> Vec<ChangelogRelease> {
    let mut releases = Vec::new();
    let mut current: Option<ChangelogRelease> = None;
    let mut title = String::new();
    let mut lines: Vec<&str> = Vec::new();

    for line in source.lines() {
        if line.starts_with("## ") {
            if let Some(mut release) = current.take() {
                push_section(&mut release, &title, &mut lines);
                releases.push(release);
            }
            lines.clear();
            title.clear();
            current = release_heading(line).map(|(version, date)| ChangelogRelease {
                version,
                date,
                sections: Vec::new(),
            });
        } else if let Some(heading) = line.strip_prefix("### ") {
            if let Some(release) = current.as_mut() {
                push_section(release, &title, &mut lines);
            }
            title = heading.trim().to_string();
        } else if current.is_some() {
            lines.push(line);
        }
    }
    if let Some(mut release) = current.take() {
        push_section(&mut release, &title, &mut lines);
        releases.push(release);
    }
    releases
}

/**
 * SOURCE OF TRUTH KEYWORDS: releases_up_to
 * WHAT:  The releases a build at `current` contains: that version first, then
 *        every older one, newest first. Newer entries are dropped.
 */
pub fn releases_up_to(releases: &[ChangelogRelease], current: &str) -> Vec<ChangelogRelease> {
    let Some(ceiling) = version_key(current) else {
        return Vec::new();
    };
    let mut shown: Vec<ChangelogRelease> = releases
        .iter()
        .filter(|release| version_key(&release.version).is_some_and(|key| key <= ceiling))
        .cloned()
        .collect();
    shown.sort_by_key(|release| std::cmp::Reverse(version_key(&release.version)));
    shown
}

/**
 * SOURCE OF TRUTH KEYWORDS: unseen_releases, last_seen_version
 * WHAT:  The releases to show in the one-time What's new sheet, or nothing.
 * WHY:   Everything after `last_seen` up to `current`, so someone jumping from
 *        0.2.2 to 0.3.1 sees 0.3.0 too. An empty `last_seen` is an install that
 *        predates this record — it gets only the current release, not the
 *        whole history. A user who has not finished setup gets nothing: a
 *        first-timer needs setup, not release notes (bootstrap also records
 *        the version for them so the sheet never appears after setup).
 */
pub fn unseen_releases(
    releases: &[ChangelogRelease],
    current: &str,
    last_seen: &str,
    onboarded: bool,
) -> Vec<ChangelogRelease> {
    if !onboarded || last_seen.trim() == current.trim() {
        return Vec::new();
    }
    let shown = releases_up_to(releases, current);
    match version_key(last_seen) {
        Some(seen) => shown
            .into_iter()
            .filter(|release| version_key(&release.version).is_some_and(|key| key > seen))
            .collect(),
        None => shown
            .into_iter()
            .filter(|release| version_key(&release.version) == version_key(current))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Changelog\n\nIntro text.\n\n## [Unreleased]\n\n- not a release\n\n\
## [0.3.1]\n\n### Added\n\n- **Help.** Articles.\n\n### Changed\n\n- Faster.\n\n\
## [0.3.0] - 2026-12-08\n\n### Fixed\n\n- A bug.\n\n## [0.2.2] - 2026-12-07\n\n### Added\n\n- Version.\n";

    fn versions(releases: &[ChangelogRelease]) -> Vec<&str> {
        releases.iter().map(|r| r.version.as_str()).collect()
    }

    #[test]
    fn versions_dates_and_sections_are_parsed() {
        let releases = parse_changelog(SAMPLE);
        assert_eq!(versions(&releases), vec!["0.3.1", "0.3.0", "0.2.2"]);
        assert_eq!(releases[0].date, None);
        assert_eq!(releases[1].date.as_deref(), Some("2026-12-08"));
        let titles: Vec<&str> = releases[0].sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, vec!["Added", "Changed"]);
        assert!(!releases[0].sections[0].body.is_empty());
    }

    #[test]
    fn version_keys_order_numerically() {
        assert!(version_key("0.10.0") > version_key("0.9.9"));
        assert_eq!(version_key("v0.3.1"), Some((0, 3, 1)));
        assert_eq!(version_key("0.3.1-beta.1"), Some((0, 3, 1)));
        assert_eq!(version_key("Unreleased"), None);
        assert_eq!(version_key("1.2"), None);
    }

    #[test]
    fn the_running_version_comes_first_and_newer_entries_are_hidden() {
        let releases = parse_changelog(SAMPLE);
        assert_eq!(versions(&releases_up_to(&releases, "0.3.0")), vec!["0.3.0", "0.2.2"]);
        assert_eq!(
            versions(&releases_up_to(&releases, "0.3.1")),
            vec!["0.3.1", "0.3.0", "0.2.2"]
        );
    }

    #[test]
    fn whats_new_shows_everything_since_the_last_seen_version() {
        let releases = parse_changelog(SAMPLE);
        assert_eq!(
            versions(&unseen_releases(&releases, "0.3.1", "0.2.2", true)),
            vec!["0.3.1", "0.3.0"]
        );
        assert_eq!(versions(&unseen_releases(&releases, "0.3.1", "0.3.0", true)), vec!["0.3.1"]);
    }

    #[test]
    fn whats_new_is_shown_once_and_never_before_setup() {
        let releases = parse_changelog(SAMPLE);
        assert!(unseen_releases(&releases, "0.3.1", "0.3.1", true).is_empty());
        assert!(unseen_releases(&releases, "0.3.1", "0.3.0", false).is_empty());
    }

    #[test]
    fn an_install_with_no_record_sees_only_the_current_release() {
        let releases = parse_changelog(SAMPLE);
        assert_eq!(versions(&unseen_releases(&releases, "0.3.1", "", true)), vec!["0.3.1"]);
    }

    #[test]
    fn a_version_missing_from_the_changelog_has_nothing_to_show() {
        let releases = parse_changelog(SAMPLE);
        assert!(unseen_releases(&releases, "0.2.5", "", true).is_empty());
    }

    /**
     * WHAT:  The real CHANGELOG.md parses, is newest-first, and documents the
     *        version being built.
     * WHY:   The release workflow cuts the GitHub notes out of the section for
     *        the tagged version and fails without it; this catches a missing
     *        entry on every `cargo test` instead of at tag time.
     */
    #[test]
    fn the_bundled_changelog_is_ordered_and_covers_this_build() {
        let releases = changelog_releases();
        let keys: Vec<_> = releases.iter().filter_map(|r| version_key(&r.version)).collect();
        assert_eq!(keys.len(), releases.len());
        let mut sorted = keys.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(keys, sorted, "CHANGELOG.md must list releases newest first");
        assert!(
            releases.iter().any(|r| r.version == env!("CARGO_PKG_VERSION")),
            "CHANGELOG.md has no entry for {}",
            env!("CARGO_PKG_VERSION")
        );
        assert!(releases.iter().all(|r| !r.sections.is_empty()));
    }
}
