/*!
 * SOURCE OF TRUTH KEYWORDS: HelpSection, HelpArticle, HelpSectionGroup,
 *   HelpCenter, HelpSearchInput, HelpArticleInput, help_center_types
 * WHAT:  The Help center as data: articles (parsed Markdown plus front
 *        matter), grouped into the five sections the Help page shows.
 * WHY:   The `help/` folder at the repo root is the ONE source of help text —
 *        the Help page, the "How to fix" link on an error and the per-feature
 *        `help_article` in the registry all point into it by article id. These
 *        are the types the app reads; the files are parsed once, in Rust.
 * WHERE: Built by content/help; returned by ipc/commands/help.rs; rendered by
 *        app/dashboard/help.
 */

use serde::{Deserialize, Serialize};
use specta::Type;

use super::markdown::MarkdownDoc;

/**
 * SOURCE OF TRUTH KEYWORDS: HelpSection, help_section_title
 * WHAT:  The five sections, in the order the Help page lists them.
 * WHY:   The front matter writes them kebab-case (`getting-started`); the
 *        title lives here so the page never hardcodes copy.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HelpSection {
    GettingStarted,
    Features,
    Privacy,
    Troubleshooting,
    Tips,
}

impl HelpSection {
    pub const ALL: [HelpSection; 5] = [
        HelpSection::GettingStarted,
        HelpSection::Features,
        HelpSection::Privacy,
        HelpSection::Troubleshooting,
        HelpSection::Tips,
    ];

    /// The value written in an article's `section:` front matter.
    pub fn slug(self) -> &'static str {
        match self {
            HelpSection::GettingStarted => "getting-started",
            HelpSection::Features => "features",
            HelpSection::Privacy => "privacy",
            HelpSection::Troubleshooting => "troubleshooting",
            HelpSection::Tips => "tips",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            HelpSection::GettingStarted => "Getting started",
            HelpSection::Features => "Features",
            HelpSection::Privacy => "Permissions & privacy",
            HelpSection::Troubleshooting => "Troubleshooting",
            HelpSection::Tips => "Tips",
        }
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: HelpArticle
 * WHAT:  One article: its front matter and its parsed body.
 * WHY:   `search_text` is the plain words of title, summary and body, built
 *        once at load so search never re-walks the Markdown.
 */
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct HelpArticle {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub section: HelpSection,
    pub order: u32,
    pub body: MarkdownDoc,
    #[serde(skip)]
    pub search_text: String,
}

/// One section of the Help page with its articles in `order`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct HelpSectionGroup {
    pub section: HelpSection,
    pub title: String,
    pub articles: Vec<HelpArticle>,
}

/// The whole Help center, sections in page order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct HelpCenter {
    pub sections: Vec<HelpSectionGroup>,
}

/// `search_help` input: what the reader typed.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct HelpSearchInput {
    pub query: String,
}

/// `open_help` input: the article to show, by front-matter id.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct HelpArticleInput {
    pub article_id: String,
}
