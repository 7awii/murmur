/*!
 * SOURCE OF TRUTH KEYWORDS: parse_inline, classify_link, InlineBuilder,
 *   emphasis, strong, code_span, autolink, markdown_escape
 * WHAT:  Turns one block's text into inline runs: `**bold**`, `*italic*` /
 *        `_italic_`, `` `code` ``, `[label](url)`, `<https://…>` and `\`
 *        escapes. Everything else is literal text.
 * WHY:   Hand-written for the subset our own documents use rather than pulling
 *        a Markdown library into the crate. Unclosed or unknown syntax falls
 *        back to literal text, so a typo in an article degrades to a visible
 *        asterisk, never to a broken page. `_` only opens emphasis at a word
 *        boundary so `snake_case_names` stay as written.
 * WHERE: Called by content/markdown/mod.rs for headings, paragraphs and list
 *        items; output type lives in types/markdown.rs.
 */

use crate::types::{MarkdownInline, MarkdownLink};

/// Accumulates inline runs, merging adjacent text.
#[derive(Default)]
struct InlineBuilder {
    out: Vec<MarkdownInline>,
    text: String,
}

impl InlineBuilder {
    fn push_char(&mut self, c: char) {
        self.text.push(c);
    }

    fn push_str(&mut self, s: &str) {
        self.text.push_str(s);
    }

    fn flush(&mut self) {
        if !self.text.is_empty() {
            self.out.push(MarkdownInline::Text {
                text: std::mem::take(&mut self.text),
            });
        }
    }

    fn push_node(&mut self, node: MarkdownInline) {
        // Plain text coming back from a rejected link merges with ours.
        if let MarkdownInline::Text { text } = node {
            self.text.push_str(&text);
            return;
        }
        self.flush();
        self.out.push(node);
    }

    fn finish(mut self) -> Vec<MarkdownInline> {
        self.flush();
        self.out
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: article_id_is_valid, help_article_id
 * WHAT:  Whether a string may be a Help article id: lowercase letters, digits
 *        and dashes.
 * WHY:   The one rule for ids — the same check judges `help:<id>` links here
 *        and every article's front matter in content/help, so a valid id can
 *        always be linked.
 */
pub fn article_id_is_valid(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/**
 * SOURCE OF TRUTH KEYWORDS: classify_link
 * WHAT:  Decides what a link target is allowed to be.
 * WHY:   The only place a URL is judged. web and mail open in the system
 *        browser; `help:<id>` is an in-app article. Anything else returns None
 *        and the caller keeps the label as plain text.
 */
pub fn classify_link(href: &str) -> Option<MarkdownLink> {
    let href = href.trim();
    let lower = href.to_ascii_lowercase();
    if let Some(id) = href.strip_prefix("help:") {
        return article_id_is_valid(id).then(|| MarkdownLink::Help {
            article_id: id.to_string(),
        });
    }
    let external = (lower.starts_with("https://") || lower.starts_with("http://"))
        && href.len() > "https://".len()
        || lower.starts_with("mailto:") && href.len() > "mailto:".len();
    (external && !href.chars().any(char::is_whitespace)).then(|| MarkdownLink::External {
        url: href.to_string(),
    })
}

/// Length of the run of `c` starting at `at`.
fn run_len(chars: &[char], at: usize, c: char) -> usize {
    chars[at..].iter().take_while(|&&x| x == c).count()
}

/// Index of the next run of exactly `len` backticks at or after `from`.
fn closing_backticks(chars: &[char], from: usize, len: usize) -> Option<usize> {
    let mut j = from;
    while j < chars.len() {
        if chars[j] == '`' {
            let run = run_len(chars, j, '`');
            if run == len {
                return Some(j);
            }
            j += run;
        } else {
            j += 1;
        }
    }
    None
}

/// Whether a delimiter run of `len` at `at` may open emphasis.
fn can_open(chars: &[char], at: usize, len: usize, c: char) -> bool {
    let next_ok = chars
        .get(at + len)
        .is_some_and(|next| !next.is_whitespace());
    let prev_ok = c != '_' || at == 0 || !chars[at - 1].is_alphanumeric();
    next_ok && prev_ok
}

/// Index of the delimiter run of exactly `len` that closes one opened before
/// `from`, skipping escapes and code spans.
fn closing_delimiter(chars: &[char], from: usize, c: char, len: usize) -> Option<usize> {
    let mut j = from;
    while j < chars.len() {
        match chars[j] {
            '\\' => j += 2,
            '`' => {
                let run = run_len(chars, j, '`');
                j = closing_backticks(chars, j + run, run).map_or(j + run, |end| end + run);
            }
            x if x == c => {
                let run = run_len(chars, j, c);
                let after = chars.get(j + run);
                let closes = run == len
                    && j > from
                    && !chars[j - 1].is_whitespace()
                    && (c != '_' || after.is_none_or(|a| !a.is_alphanumeric()));
                if closes {
                    return Some(j);
                }
                j += run;
            }
            _ => j += 1,
        }
    }
    None
}

/// Index of the `]` matching the `[` at `open`.
fn closing_bracket(chars: &[char], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut j = open;
    while j < chars.len() {
        match chars[j] {
            '\\' => {
                j += 2;
                continue;
            }
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// `[label](href)` at `open`: (label, href, index after the link).
fn link_at(chars: &[char], open: usize) -> Option<(String, String, usize)> {
    let close = closing_bracket(chars, open)?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = chars[close + 2..].iter().position(|&c| c == ')')? + close + 2;
    let label: String = chars[open + 1..close].iter().collect();
    let target: String = chars[close + 2..end].iter().collect();
    // An optional "title" after the URL is accepted and ignored.
    let href = target.split_whitespace().next().unwrap_or_default().to_string();
    Some((label, href, end + 1))
}

/// `<https://…>` at `open`: (url, index after it).
fn autolink_at(chars: &[char], open: usize) -> Option<(String, usize)> {
    let end = chars[open + 1..].iter().position(|&c| c == '>')? + open + 1;
    let url: String = chars[open + 1..end].iter().collect();
    classify_link(&url).and_then(|link| match link {
        MarkdownLink::External { .. } => Some((url, end + 1)),
        MarkdownLink::Help { .. } => None,
    })
}

/**
 * SOURCE OF TRUTH KEYWORDS: parse_inline
 * WHAT:  Text → inline runs.
 */
pub fn parse_inline(text: &str) -> Vec<MarkdownInline> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = InlineBuilder::default();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' if chars.get(i + 1).is_some_and(|n| n.is_ascii_punctuation()) => {
                out.push_char(chars[i + 1]);
                i += 2;
            }
            '`' => {
                let run = run_len(&chars, i, '`');
                match closing_backticks(&chars, i + run, run) {
                    Some(end) => {
                        let raw: String = chars[i + run..end].iter().collect();
                        let code = match raw.strip_prefix(' ').and_then(|r| r.strip_suffix(' ')) {
                            Some(inner) if !inner.trim().is_empty() => inner.to_string(),
                            _ => raw,
                        };
                        out.push_node(MarkdownInline::Code { text: code });
                        i = end + run;
                    }
                    None => {
                        out.push_str(&"`".repeat(run));
                        i += run;
                    }
                }
            }
            '*' | '_' => {
                let run = run_len(&chars, i, c);
                let strong = (run >= 2 && can_open(&chars, i, 2, c))
                    .then(|| closing_delimiter(&chars, i + 2, c, 2))
                    .flatten();
                if let Some(end) = strong {
                    let inner: String = chars[i + 2..end].iter().collect();
                    out.push_node(MarkdownInline::Strong {
                        children: parse_inline(&inner),
                    });
                    i = end + 2;
                    continue;
                }
                let emphasis = can_open(&chars, i, 1, c)
                    .then(|| closing_delimiter(&chars, i + 1, c, 1))
                    .flatten();
                if let Some(end) = emphasis {
                    let inner: String = chars[i + 1..end].iter().collect();
                    out.push_node(MarkdownInline::Emphasis {
                        children: parse_inline(&inner),
                    });
                    i = end + 1;
                    continue;
                }
                // Not emphasis: keep the whole run literally.
                for _ in 0..run {
                    out.push_char(c);
                }
                i += run;
            }
            '[' => match link_at(&chars, i) {
                Some((label, href, next)) => {
                    let children = parse_inline(&label);
                    match classify_link(&href) {
                        Some(to) => out.push_node(MarkdownInline::Link { to, children }),
                        // Unsafe or unknown target: the words stay, the link goes.
                        None => children.into_iter().for_each(|child| out.push_node(child)),
                    }
                    i = next;
                }
                None => {
                    out.push_char(c);
                    i += 1;
                }
            },
            '<' => match autolink_at(&chars, i) {
                Some((url, next)) => {
                    out.push_node(MarkdownInline::Link {
                        to: MarkdownLink::External { url: url.clone() },
                        children: vec![MarkdownInline::Text { text: url }],
                    });
                    i = next;
                }
                None => {
                    out.push_char(c);
                    i += 1;
                }
            },
            _ => {
                out.push_char(c);
                i += 1;
            }
        }
    }
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> MarkdownInline {
        MarkdownInline::Text { text: s.to_string() }
    }

    #[test]
    fn plain_text_stays_one_run() {
        assert_eq!(parse_inline("hello world"), vec![text("hello world")]);
    }

    #[test]
    fn bold_italic_and_code() {
        assert_eq!(
            parse_inline("a **b** *c* _d_ `e`"),
            vec![
                text("a "),
                MarkdownInline::Strong { children: vec![text("b")] },
                text(" "),
                MarkdownInline::Emphasis { children: vec![text("c")] },
                text(" "),
                MarkdownInline::Emphasis { children: vec![text("d")] },
                text(" "),
                MarkdownInline::Code { text: "e".to_string() },
            ]
        );
    }

    #[test]
    fn emphasis_nests_inside_strong() {
        assert_eq!(
            parse_inline("**a *b* c**"),
            vec![MarkdownInline::Strong {
                children: vec![
                    text("a "),
                    MarkdownInline::Emphasis { children: vec![text("b")] },
                    text(" c"),
                ]
            }]
        );
    }

    #[test]
    fn unclosed_or_spaced_delimiters_are_literal() {
        assert_eq!(parse_inline("2 * 3 = 6"), vec![text("2 * 3 = 6")]);
        assert_eq!(parse_inline("**never closed"), vec![text("**never closed")]);
        assert_eq!(parse_inline("`open"), vec![text("`open")]);
    }

    #[test]
    fn underscores_inside_words_are_not_emphasis() {
        assert_eq!(
            parse_inline("set last_seen_version here"),
            vec![text("set last_seen_version here")]
        );
    }

    #[test]
    fn code_spans_keep_their_contents_raw() {
        assert_eq!(
            parse_inline("`**not bold**`"),
            vec![MarkdownInline::Code { text: "**not bold**".to_string() }]
        );
        assert_eq!(
            parse_inline("`` a ` b ``"),
            vec![MarkdownInline::Code { text: "a ` b".to_string() }]
        );
    }

    #[test]
    fn escapes_produce_the_literal_character() {
        assert_eq!(parse_inline(r"\*not italic\*"), vec![text("*not italic*")]);
    }

    #[test]
    fn web_links_and_help_links_are_classified() {
        assert_eq!(
            parse_inline("see [the site](https://example.com) or [help](help:hotkey)"),
            vec![
                text("see "),
                MarkdownInline::Link {
                    to: MarkdownLink::External { url: "https://example.com".to_string() },
                    children: vec![text("the site")],
                },
                text(" or "),
                MarkdownInline::Link {
                    to: MarkdownLink::Help { article_id: "hotkey".to_string() },
                    children: vec![text("help")],
                },
            ]
        );
    }

    #[test]
    fn unsafe_link_targets_keep_only_their_label() {
        assert_eq!(
            parse_inline("[click](javascript:alert(1)) now"),
            vec![text("click) now")]
        );
        assert_eq!(parse_inline("[file](file:///etc/passwd)"), vec![text("file")]);
        assert_eq!(parse_inline("[rel](./other.md)"), vec![text("rel")]);
    }

    #[test]
    fn autolinks_only_accept_web_urls() {
        assert_eq!(
            parse_inline("<https://github.com>"),
            vec![MarkdownInline::Link {
                to: MarkdownLink::External { url: "https://github.com".to_string() },
                children: vec![text("https://github.com")],
            }]
        );
        assert_eq!(parse_inline("<b>hi</b>"), vec![text("<b>hi</b>")]);
    }

    #[test]
    fn arabic_text_passes_through_untouched() {
        assert_eq!(
            parse_inline("قل **امسح ذلك**"),
            vec![
                text("قل "),
                MarkdownInline::Strong { children: vec![text("امسح ذلك")] },
            ]
        );
    }

    #[test]
    fn help_ids_must_be_slugs() {
        assert!(classify_link("help:Bad Id").is_none());
        assert!(classify_link("help:").is_none());
        assert!(classify_link("mailto:").is_none());
        assert!(classify_link("https://").is_none());
    }
}
