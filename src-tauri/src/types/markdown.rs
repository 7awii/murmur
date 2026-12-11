/*!
 * SOURCE OF TRUTH KEYWORDS: MarkdownBlock, MarkdownInline, MarkdownLink,
 *   CalloutTone, MarkdownDoc, markdown_ast, callout
 * WHAT:  The typed tree a Markdown document becomes: blocks (headings,
 *        paragraphs, lists, code, callouts, quotes, rules) holding inline runs
 *        (text, bold, italic, code, links).
 * WHY:   Markdown is parsed ONCE, in Rust, into this tree, and the webview only
 *        renders it. Two reasons. Safety: there is no HTML anywhere in the
 *        tree, so nothing a document says can become markup or script — the
 *        renderer only ever creates known elements around plain strings.
 *        Testability: the frontend has no test runner, and a parser is exactly
 *        the code that needs red→green tests. Links are already CLASSIFIED
 *        here (external web page vs. a help article), so the renderer never
 *        decides whether a URL is safe — an unsafe one never becomes a link.
 * WHERE: Produced by content/markdown.rs; carried by ChangelogRelease and
 *        HelpArticle; rendered by components/global/markdown-view.
 */

use serde::{Deserialize, Serialize};
use specta::Type;

/**
 * SOURCE OF TRUTH KEYWORDS: MarkdownLink
 * WHAT:  Where a link goes, already vetted.
 * WHY:   Only http(s) and mailto open outside the app, through the system
 *        opener; `help:<id>` jumps to a Help article. Anything else
 *        (javascript:, file:, relative paths) is not a link at all — its label
 *        is kept as text.
 */
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MarkdownLink {
    /// A web page or mail address, opened in the user's browser / mail app.
    External { url: String },
    /// Another Help article, by its front-matter id.
    Help { article_id: String },
}

/**
 * SOURCE OF TRUTH KEYWORDS: MarkdownInline
 * WHAT:  A run of text inside a block.
 */
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MarkdownInline {
    Text { text: String },
    Strong { children: Vec<MarkdownInline> },
    Emphasis { children: Vec<MarkdownInline> },
    Code { text: String },
    Link { to: MarkdownLink, children: Vec<MarkdownInline> },
}

/**
 * SOURCE OF TRUTH KEYWORDS: CalloutTone, callout
 * WHAT:  The kind of boxed note a `> **Tip:**` style blockquote becomes.
 * WHY:   Help articles lean on these for "watch out for this", so the tone is
 *        modelled and styled from tokens rather than left as a plain quote.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CalloutTone {
    Tip,
    Note,
    Important,
    Warning,
}

/**
 * SOURCE OF TRUTH KEYWORDS: MarkdownBlock
 * WHAT:  One block of a document.
 * WHY:   List items hold inline content only — the subset our documents use —
 *        which keeps the renderer flat and the parser small.
 */
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MarkdownBlock {
    Heading { level: u8, children: Vec<MarkdownInline> },
    Paragraph { children: Vec<MarkdownInline> },
    List { ordered: bool, start: u32, items: Vec<Vec<MarkdownInline>> },
    CodeBlock { language: Option<String>, code: String },
    /// `> **Tip:** …` — the label is removed from the body and carried as `tone`.
    Callout { tone: CalloutTone, children: Vec<MarkdownBlock> },
    Quote { children: Vec<MarkdownBlock> },
    Rule,
}

/**
 * SOURCE OF TRUTH KEYWORDS: MarkdownDoc
 * WHAT:  A parsed document: its blocks in order.
 */
pub type MarkdownDoc = Vec<MarkdownBlock>;
