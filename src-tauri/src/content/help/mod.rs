/*!
 * SOURCE OF TRUTH KEYWORDS: HELP_SOURCES, help_articles, help_article,
 *   help_center, search_help_articles, help_loader, bundled_help
 * WHAT:  The one loader of the `help/` folder: every article bundled into the
 *        binary at build time, parsed once, and the three questions the app
 *        asks of it — the whole Help center, one article by id, and search.
 * WHY:   Same shape as content/changelog: include_str! means the help a build
 *        shows is the help it was built with — offline, nothing to find at
 *        runtime. include_str! needs a literal path, so HELP_SOURCES lists the
 *        files; `every_file_in_help_is_bundled` fails the build when a file is
 *        added to help/ but not here, and `every_bundled_article_parses` fails
 *        on a malformed one — so a broken or forgotten article can never ship
 *        silently. A file that still fails to parse at runtime is logged and
 *        skipped, never a crash.
 * WHERE: Read by ipc/commands/help.rs, by registry validation (every
 *        capability's help_article must exist) and by error tests (every
 *        ErrorCode's article must exist). Parsing is in ./front_matter.rs.
 */

mod front_matter;

pub use front_matter::parse_article;

use std::sync::LazyLock;

use crate::types::{HelpArticle, HelpCenter, HelpSection, HelpSectionGroup};

/// (file name, contents) for every article, embedded at build time.
pub const HELP_SOURCES: &[(&str, &str)] = &[
    ("install.md", include_str!("../../../../help/install.md")),
    ("first-launch.md", include_str!("../../../../help/first-launch.md")),
    ("permissions.md", include_str!("../../../../help/permissions.md")),
    ("screen-recording.md", include_str!("../../../../help/screen-recording.md")),
    ("choosing-a-model.md", include_str!("../../../../help/choosing-a-model.md")),
    ("hotkey.md", include_str!("../../../../help/hotkey.md")),
    ("dictation.md", include_str!("../../../../help/dictation.md")),
    ("pill.md", include_str!("../../../../help/pill.md")),
    ("bubble.md", include_str!("../../../../help/bubble.md")),
    ("hover-chat.md", include_str!("../../../../help/hover-chat.md")),
    ("chat-window.md", include_str!("../../../../help/chat-window.md")),
    ("copy.md", include_str!("../../../../help/copy.md")),
    ("fix-a-word.md", include_str!("../../../../help/fix-a-word.md")),
    ("languages.md", include_str!("../../../../help/languages.md")),
    ("translate.md", include_str!("../../../../help/translate.md")),
    ("voice-commands.md", include_str!("../../../../help/voice-commands.md")),
    ("review-before-paste.md", include_str!("../../../../help/review-before-paste.md")),
    ("app-profiles.md", include_str!("../../../../help/app-profiles.md")),
    ("warm-up.md", include_str!("../../../../help/warm-up.md")),
    ("privacy.md", include_str!("../../../../help/privacy.md")),
    ("whats-stored.md", include_str!("../../../../help/whats-stored.md")),
    ("accessibility-after-update.md", include_str!("../../../../help/accessibility-after-update.md")),
    ("gatekeeper.md", include_str!("../../../../help/gatekeeper.md")),
    ("paste-problems.md", include_str!("../../../../help/paste-problems.md")),
    ("microphone-problems.md", include_str!("../../../../help/microphone-problems.md")),
    ("model-problems.md", include_str!("../../../../help/model-problems.md")),
    ("transcription-problems.md", include_str!("../../../../help/transcription-problems.md")),
    ("wrong-language.md", include_str!("../../../../help/wrong-language.md")),
    ("hotkey-problems.md", include_str!("../../../../help/hotkey-problems.md")),
    ("something-went-wrong.md", include_str!("../../../../help/something-went-wrong.md")),
    ("tips.md", include_str!("../../../../help/tips.md")),
];

static ARTICLES: LazyLock<Vec<HelpArticle>> = LazyLock::new(|| {
    let mut articles: Vec<HelpArticle> = HELP_SOURCES
        .iter()
        .filter_map(|(file, source)| match parse_article(source) {
            Ok(article) => Some(article),
            Err(reason) => {
                tracing::error!(file, reason, "a bundled help article is malformed");
                None
            }
        })
        .collect();
    articles.sort_by_key(|article| (article.section, article.order));
    articles
});

/// Every article, in page order (section, then `order`).
pub fn help_articles() -> &'static [HelpArticle] {
    &ARTICLES
}

/// One article by its front-matter id.
pub fn help_article(id: &str) -> Option<&'static HelpArticle> {
    ARTICLES.iter().find(|article| article.id == id)
}

/**
 * SOURCE OF TRUTH KEYWORDS: help_center
 * WHAT:  The Help page: every section in order with its articles; a section
 *        with no articles is left out.
 */
pub fn help_center() -> HelpCenter {
    let sections = HelpSection::ALL
        .into_iter()
        .map(|section| HelpSectionGroup {
            section,
            title: section.title().to_string(),
            articles: ARTICLES
                .iter()
                .filter(|article| article.section == section)
                .cloned()
                .collect(),
        })
        .filter(|group| !group.articles.is_empty())
        .collect();
    HelpCenter { sections }
}

/**
 * SOURCE OF TRUTH KEYWORDS: search_help_articles, help_search_rank
 * WHAT:  Articles containing EVERY word of the query, best first: a word in
 *        the title counts most, then the summary, then the body. Ties keep
 *        page order. An empty query matches nothing.
 * WHY:   Matching is on the plain words a reader sees (search_text), and per
 *        word rather than the whole phrase, so "paste not working" finds
 *        "My words don't paste".
 */
pub fn search_help_articles(articles: &[HelpArticle], query: &str) -> Vec<HelpArticle> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u32, &HelpArticle)> = articles
        .iter()
        .filter(|article| words.iter().all(|word| article.search_text.contains(word.as_str())))
        .map(|article| {
            let title = article.title.to_lowercase();
            let summary = article.summary.to_lowercase();
            let score = words
                .iter()
                .map(|word| {
                    if title.contains(word.as_str()) {
                        3
                    } else if summary.contains(word.as_str()) {
                        2
                    } else {
                        1
                    }
                })
                .sum();
            (score, article)
        })
        .collect();
    // Stable sort: equal scores stay in page order.
    hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    hits.into_iter().map(|(_, article)| article.clone()).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::types::{MarkdownBlock, MarkdownInline, MarkdownLink};

    #[test]
    fn every_bundled_article_parses() {
        for (file, source) in HELP_SOURCES {
            let article = parse_article(source).unwrap_or_else(|e| panic!("help/{file}: {e}"));
            assert_eq!(format!("{}.md", article.id), *file, "the file name must be the id");
        }
        assert_eq!(help_articles().len(), HELP_SOURCES.len());
    }

    #[test]
    fn every_file_in_help_is_bundled() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../help");
        let on_disk: HashSet<String> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{dir}: {e}"))
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.ends_with(".md"))
            .collect();
        let bundled: HashSet<String> = HELP_SOURCES.iter().map(|(f, _)| f.to_string()).collect();
        assert_eq!(on_disk, bundled, "help/ and HELP_SOURCES must list the same files");
    }

    #[test]
    fn ids_are_unique_and_every_section_has_articles() {
        let ids: HashSet<&str> = help_articles().iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids.len(), help_articles().len());
        assert_eq!(help_center().sections.len(), HelpSection::ALL.len());
    }

    fn help_links(runs: &[MarkdownInline], out: &mut Vec<String>) {
        for run in runs {
            match run {
                MarkdownInline::Link { to: MarkdownLink::Help { article_id }, .. } => {
                    out.push(article_id.clone())
                }
                MarkdownInline::Strong { children }
                | MarkdownInline::Emphasis { children }
                | MarkdownInline::Link { children, .. } => help_links(children, out),
                MarkdownInline::Text { .. } | MarkdownInline::Code { .. } => {}
            }
        }
    }

    fn block_links(blocks: &[MarkdownBlock], out: &mut Vec<String>) {
        for block in blocks {
            match block {
                MarkdownBlock::Heading { children, .. } | MarkdownBlock::Paragraph { children } => {
                    help_links(children, out)
                }
                MarkdownBlock::List { items, .. } => items.iter().for_each(|i| help_links(i, out)),
                MarkdownBlock::Callout { children, .. } | MarkdownBlock::Quote { children } => {
                    block_links(children, out)
                }
                MarkdownBlock::CodeBlock { .. } | MarkdownBlock::Rule => {}
            }
        }
    }

    #[test]
    fn every_help_link_points_at_an_article() {
        for article in help_articles() {
            let mut links = Vec::new();
            block_links(&article.body, &mut links);
            for id in links {
                assert!(help_article(&id).is_some(), "{} links to missing help:{id}", article.id);
            }
        }
    }

    #[test]
    fn every_error_article_exists() {
        use crate::error::ErrorCode::*;
        // Every variant: the match in ErrorCode::help_article is exhaustive, and
        // this list keeps each answer it gives honest.
        let codes = [
            MicrophoneDenied, AccessibilityDenied, MicrophonePending, AudioDeviceUnavailable,
            AudioDeviceLost, MicrophoneSilent, AudioFormatUnsupported, ModelMissing,
            ModelDownloadFailed, ModelChecksumMismatch, EngineNotReady, EngineUnsupportedLanguage,
            TranscriptionFailed, SessionAlreadyActive, SessionNotFound, IllegalTransition,
            FinalizeTimeout, SecureInputActive, InjectionFailed, ClipboardUnavailable,
            VoiceCommandRefused, HotkeyConflict, HotkeyRegistrationFailed, InvalidInput, NotFound,
            Database, Io, Network, Internal,
        ];
        for code in codes {
            if let Some(id) = code.help_article() {
                let article = help_article(id).unwrap_or_else(|| panic!("{code:?} → missing {id}"));
                assert_eq!(article.id, id);
            }
        }
    }

    #[test]
    fn search_matches_every_word_and_ranks_titles_first() {
        // Both words in the title outrank one ("Review before paste").
        let hits = search_help_articles(help_articles(), "words paste");
        assert_eq!(hits.first().map(|a| a.id.as_str()), Some("paste-problems"));
        assert!(search_help_articles(help_articles(), "   ").is_empty());
        assert!(search_help_articles(help_articles(), "paste zzqqxx").is_empty());
        let hits = search_help_articles(help_articles(), "GATEKEEPER");
        assert!(hits.iter().any(|a| a.id == "gatekeeper"));
    }
}
