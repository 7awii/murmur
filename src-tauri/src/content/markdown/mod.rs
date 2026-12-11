/*!
 * SOURCE OF TRUTH KEYWORDS: parse_markdown, plain_text, markdown_parser,
 *   parse_blocks, list_marker, callout_tone, fenced_code
 * WHAT:  Markdown source → MarkdownDoc (types/markdown.rs), for the subset our
 *        own documents use: ATX headings, paragraphs, `-`/`*`/`+` and `1.`
 *        lists, fenced code, `>` quotes, `> **Tip:**` callouts, `---` rules.
 *        Plus `plain_text`, the searchable words of a document.
 * WHY:   One parser for every Markdown surface — the changelog, What's new,
 *        Help and later the notes preview — written here rather than taken
 *        from a library because the subset is small and the content is ours.
 *        Raw HTML is never interpreted: it stays literal text, which is what
 *        makes the rendered output safe by construction. Nested lists are
 *        flattened into one list (the subset has no nesting).
 * WHERE: Called by content/changelog.rs and content/help.rs; inline runs come
 *        from ./inline.rs.
 */

mod inline;

pub use inline::{article_id_is_valid, classify_link, parse_inline};

use crate::types::{CalloutTone, MarkdownBlock, MarkdownDoc, MarkdownInline};

/**
 * SOURCE OF TRUTH KEYWORDS: parse_markdown
 * WHAT:  Parses a whole document.
 */
pub fn parse_markdown(source: &str) -> MarkdownDoc {
    let lines: Vec<&str> = source.lines().collect();
    parse_blocks(&lines)
}

/// `(ordered, start number, item text)` when the line opens a list item.
fn list_marker(line: &str) -> Option<(bool, u32, &str)> {
    let t = line.trim_start();
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(bullet) {
            return Some((false, 1, rest.trim()));
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let rest = &t[digits..];
    let rest = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))?;
    let start = t[..digits].parse().ok()?;
    Some((true, start, rest.trim()))
}

/// `(level, text)` for an ATX heading.
fn heading(trimmed: &str) -> Option<(u8, &str)> {
    let level = trimmed.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    // An optional closing `###` sequence is not part of the text.
    let text = rest.trim().trim_end_matches('#').trim_end();
    u8::try_from(level).ok().map(|level| (level, text))
}

fn is_rule(trimmed: &str) -> bool {
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && ['-', '*', '_']
            .iter()
            .any(|&mark| compact.chars().all(|c| c == mark))
}

/// The fence string (``` or ~~~, three or more) a line opens with.
fn fence(trimmed: &str) -> Option<String> {
    let mark = trimmed.chars().next().filter(|&c| c == '`' || c == '~')?;
    let len = trimmed.chars().take_while(|&c| c == mark).count();
    (len >= 3).then(|| mark.to_string().repeat(len))
}

fn starts_block(line: &str) -> bool {
    let t = line.trim();
    heading(t).is_some()
        || fence(t).is_some()
        || t.starts_with('>')
        || is_rule(t)
        || list_marker(line).is_some()
}

/**
 * SOURCE OF TRUTH KEYWORDS: callout_tone
 * WHAT:  Strips a leading `**Tip:**` / `**Tip**:` label and names its tone.
 */
fn callout_tone(first_line: &str) -> Option<(CalloutTone, String)> {
    let t = first_line.trim_start();
    let rest = t.strip_prefix("**")?;
    let close = rest.find("**")?;
    let label = rest[..close].trim().trim_end_matches(':');
    let after = &rest[close + 2..];
    let after = after.strip_prefix(':').unwrap_or(after);
    // The colon is required, inside or outside the bold, so a quote that just
    // begins with a bold word is still a quote.
    if !rest[..close].trim_end().ends_with(':') && !rest[close + 2..].starts_with(':') {
        return None;
    }
    let tone = match label.to_ascii_lowercase().as_str() {
        "tip" => CalloutTone::Tip,
        "note" => CalloutTone::Note,
        "important" => CalloutTone::Important,
        "warning" | "caution" => CalloutTone::Warning,
        _ => return None,
    };
    Some((tone, after.trim_start().to_string()))
}

fn quote_block(inner: Vec<String>) -> MarkdownBlock {
    let first = inner.iter().position(|l| !l.trim().is_empty());
    if let Some((index, (tone, rest))) =
        first.and_then(|index| callout_tone(&inner[index]).map(|found| (index, found)))
    {
        let mut lines = inner.clone();
        lines[index] = rest;
        let borrowed: Vec<&str> = lines.iter().map(String::as_str).collect();
        return MarkdownBlock::Callout {
            tone,
            children: parse_blocks(&borrowed),
        };
    }
    let borrowed: Vec<&str> = inner.iter().map(String::as_str).collect();
    MarkdownBlock::Quote {
        children: parse_blocks(&borrowed),
    }
}

/// Parses a list starting at `start`; returns the block and the next line.
fn list_block(
    lines: &[&str],
    start: usize,
    ordered: bool,
    first_number: u32,
) -> (MarkdownBlock, usize) {
    let mut items: Vec<String> = Vec::new();
    let mut i = start;
    let mut blank_before = false;

    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            // A blank line only continues the list if another item follows.
            let next = lines[i + 1..].iter().position(|l| !l.trim().is_empty());
            let continues = next.is_some_and(|offset| {
                list_marker(lines[i + 1 + offset]).is_some_and(|(o, _, _)| o == ordered)
            });
            if !continues {
                break;
            }
            blank_before = true;
            i += 1;
            continue;
        }
        match list_marker(line) {
            Some((o, _, text)) if o == ordered => items.push(text.to_string()),
            _ => {
                let indented = line.starts_with(' ') || line.starts_with('\t');
                let lazy = !blank_before && !starts_block(line);
                match items.last_mut() {
                    Some(item) if indented || lazy => {
                        item.push(' ');
                        item.push_str(line.trim());
                    }
                    _ => break,
                }
            }
        }
        blank_before = false;
        i += 1;
    }

    let block = MarkdownBlock::List {
        ordered,
        start: first_number,
        items: items.iter().map(|item| parse_inline(item)).collect(),
    };
    (block, i)
}

/// Parses a fenced code block opening at `start`.
fn code_block(lines: &[&str], start: usize, mark: &str) -> (MarkdownBlock, usize) {
    let info = lines[start].trim()[mark.len()..].trim();
    let language = info.split_whitespace().next().map(str::to_string);
    let mut code: Vec<&str> = Vec::new();
    let fence = mark.chars().next();
    let mut i = start + 1;
    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with(mark) && t.chars().all(|c| Some(c) == fence) {
            i += 1;
            break;
        }
        code.push(lines[i]);
        i += 1;
    }
    (
        MarkdownBlock::CodeBlock {
            language,
            code: code.join("\n"),
        },
        i,
    )
}

fn flush_paragraph(paragraph: &mut Vec<&str>, blocks: &mut Vec<MarkdownBlock>) {
    if paragraph.is_empty() {
        return;
    }
    let text = paragraph.join(" ");
    paragraph.clear();
    blocks.push(MarkdownBlock::Paragraph {
        children: parse_inline(&text),
    });
}

/**
 * SOURCE OF TRUTH KEYWORDS: parse_blocks
 * WHAT:  Lines → blocks. Recursive for quotes and callouts.
 */
fn parse_blocks(lines: &[&str]) -> Vec<MarkdownBlock> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            flush_paragraph(&mut paragraph, &mut blocks);
            i += 1;
        } else if let Some(mark) = fence(trimmed) {
            flush_paragraph(&mut paragraph, &mut blocks);
            let (block, next) = code_block(lines, i, &mark);
            blocks.push(block);
            i = next;
        } else if let Some((level, text)) = heading(trimmed) {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(MarkdownBlock::Heading {
                level,
                children: parse_inline(text),
            });
            i += 1;
        } else if is_rule(trimmed) {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(MarkdownBlock::Rule);
            i += 1;
        } else if trimmed.starts_with('>') {
            flush_paragraph(&mut paragraph, &mut blocks);
            let mut inner = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let rest = &lines[i].trim_start()[1..];
                inner.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
                i += 1;
            }
            blocks.push(quote_block(inner));
        } else if let Some((ordered, number, _)) = list_marker(line) {
            flush_paragraph(&mut paragraph, &mut blocks);
            let (block, next) = list_block(lines, i, ordered, number);
            blocks.push(block);
            i = next;
        } else {
            paragraph.push(trimmed);
            i += 1;
        }
    }
    flush_paragraph(&mut paragraph, &mut blocks);
    blocks
}

/**
 * SOURCE OF TRUTH KEYWORDS: plain_text, searchable_text
 * WHAT:  The words of a document with all markup removed, space-separated.
 * WHY:   Help search matches on what the reader SEES, not on asterisks and
 *        URLs, so search runs over this rather than over the raw source.
 * WHERE: content/help.rs builds each article's search text with it.
 */
pub fn plain_text(blocks: &[MarkdownBlock]) -> String {
    fn inline_text(runs: &[MarkdownInline], out: &mut String) {
        for run in runs {
            match run {
                MarkdownInline::Text { text } | MarkdownInline::Code { text } => out.push_str(text),
                MarkdownInline::Strong { children }
                | MarkdownInline::Emphasis { children }
                | MarkdownInline::Link { children, .. } => inline_text(children, out),
            }
        }
    }
    fn block_text(blocks: &[MarkdownBlock], out: &mut String) {
        for block in blocks {
            match block {
                MarkdownBlock::Heading { children, .. } | MarkdownBlock::Paragraph { children } => {
                    inline_text(children, out)
                }
                MarkdownBlock::List { items, .. } => {
                    for item in items {
                        inline_text(item, out);
                        out.push(' ');
                    }
                }
                MarkdownBlock::CodeBlock { code, .. } => out.push_str(code),
                MarkdownBlock::Callout { children, .. } | MarkdownBlock::Quote { children } => {
                    block_text(children, out)
                }
                MarkdownBlock::Rule => {}
            }
            out.push(' ');
        }
    }
    let mut out = String::new();
    block_text(blocks, &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> MarkdownInline {
        MarkdownInline::Text { text: s.to_string() }
    }

    fn para(s: &str) -> MarkdownBlock {
        MarkdownBlock::Paragraph { children: vec![text(s)] }
    }

    #[test]
    fn headings_paragraphs_and_soft_breaks() {
        let doc = parse_markdown("# Title ##\n\nfirst line\nsecond line\n\n### Small");
        assert_eq!(
            doc,
            vec![
                MarkdownBlock::Heading { level: 1, children: vec![text("Title")] },
                para("first line second line"),
                MarkdownBlock::Heading { level: 3, children: vec![text("Small")] },
            ]
        );
    }

    #[test]
    fn hash_without_space_is_not_a_heading() {
        assert_eq!(parse_markdown("#hashtag"), vec![para("#hashtag")]);
    }

    #[test]
    fn unordered_and_ordered_lists() {
        let doc = parse_markdown("- one\n- two\n  continued\n\n3. three\n4. four");
        assert_eq!(
            doc,
            vec![
                MarkdownBlock::List {
                    ordered: false,
                    start: 1,
                    items: vec![vec![text("one")], vec![text("two continued")]],
                },
                MarkdownBlock::List {
                    ordered: true,
                    start: 3,
                    items: vec![vec![text("three")], vec![text("four")]],
                },
            ]
        );
    }

    #[test]
    fn a_blank_line_between_items_keeps_one_list() {
        let doc = parse_markdown("1. a\n\n2. b\n\nafter");
        assert_eq!(
            doc,
            vec![
                MarkdownBlock::List {
                    ordered: true,
                    start: 1,
                    items: vec![vec![text("a")], vec![text("b")]],
                },
                para("after"),
            ]
        );
    }

    #[test]
    fn a_list_interrupts_a_paragraph() {
        let doc = parse_markdown("Do this:\n- step");
        assert_eq!(
            doc,
            vec![
                para("Do this:"),
                MarkdownBlock::List { ordered: false, start: 1, items: vec![vec![text("step")]] },
            ]
        );
    }

    #[test]
    fn fenced_code_is_kept_verbatim() {
        let doc = parse_markdown("```sh\nxattr -cr **x**\n\n# not a heading\n```\nafter");
        assert_eq!(
            doc,
            vec![
                MarkdownBlock::CodeBlock {
                    language: Some("sh".to_string()),
                    code: "xattr -cr **x**\n\n# not a heading".to_string(),
                },
                para("after"),
            ]
        );
    }

    #[test]
    fn an_unclosed_fence_runs_to_the_end() {
        let doc = parse_markdown("~~~\ncode");
        assert_eq!(
            doc,
            vec![MarkdownBlock::CodeBlock { language: None, code: "code".to_string() }]
        );
    }

    #[test]
    fn tip_and_important_quotes_become_callouts() {
        let doc = parse_markdown("> **Tip:** Hold the key.\n> Really.\n\n> **Important**: Re-allow it.");
        assert_eq!(
            doc,
            vec![
                MarkdownBlock::Callout {
                    tone: CalloutTone::Tip,
                    children: vec![para("Hold the key. Really.")],
                },
                MarkdownBlock::Callout {
                    tone: CalloutTone::Important,
                    children: vec![para("Re-allow it.")],
                },
            ]
        );
    }

    #[test]
    fn a_plain_quote_or_bold_word_stays_a_quote() {
        let doc = parse_markdown("> **Murmur** is fast");
        assert_eq!(
            doc,
            vec![MarkdownBlock::Quote {
                children: vec![MarkdownBlock::Paragraph {
                    children: vec![
                        MarkdownInline::Strong { children: vec![text("Murmur")] },
                        text(" is fast"),
                    ],
                }],
            }]
        );
    }

    #[test]
    fn rules_and_raw_html_stay_safe() {
        let doc = parse_markdown("<script>alert(1)</script>\n\n---");
        assert_eq!(doc, vec![para("<script>alert(1)</script>"), MarkdownBlock::Rule]);
    }

    #[test]
    fn windows_line_endings_parse_the_same() {
        assert_eq!(parse_markdown("# A\r\n\r\nb\r\n"), parse_markdown("# A\n\nb\n"));
    }

    #[test]
    fn plain_text_drops_markup() {
        let doc = parse_markdown("# Fix **a** word\n\n- [Open](https://x.y) `Settings`\n\n> **Tip:** Hi");
        assert_eq!(plain_text(&doc), "Fix a word Open Settings Hi");
    }
}
