/*!
 * SOURCE OF TRUTH KEYWORDS: parse_article, front_matter, help_front_matter
 * WHAT:  One help/<id>.md file → HelpArticle: the `---` front matter (id, title,
 *        section, order, summary) and the Markdown body below it.
 * WHY:   Front matter is `key: value` lines only — no YAML library, because
 *        the files are ours and the five keys are flat. A file that breaks the
 *        format returns Err with the reason, and the bundled-articles test
 *        turns that into a failing build rather than a missing article.
 * WHERE: Called by content/help/mod.rs for every bundled file.
 */

use crate::content::markdown::{article_id_is_valid, parse_markdown, plain_text};
use crate::types::{HelpArticle, HelpSection};

/**
 * SOURCE OF TRUTH KEYWORDS: parse_article
 * WHAT:  Source text → article, or the reason it is malformed.
 */
pub fn parse_article(source: &str) -> Result<HelpArticle, String> {
    let rest = source
        .strip_prefix("---\n")
        .ok_or("the file must start with a `---` front matter block")?;
    let (header, body) = rest
        .split_once("\n---\n")
        .ok_or("the front matter block is not closed with `---`")?;

    let mut id = None;
    let mut title = None;
    let mut section = None;
    let mut order = None;
    let mut summary = None;
    for line in header.lines().filter(|line| !line.trim().is_empty()) {
        let (key, value) = line
            .split_once(':')
            .ok_or_else(|| format!("front matter line `{line}` is not `key: value`"))?;
        let value = value.trim().to_string();
        match key.trim() {
            "id" => id = Some(value),
            "title" => title = Some(value),
            "summary" => summary = Some(value),
            "order" => {
                order = Some(
                    value
                        .parse::<u32>()
                        .map_err(|_| format!("order `{value}` is not a whole number"))?,
                )
            }
            "section" => {
                section = Some(
                    HelpSection::ALL
                        .into_iter()
                        .find(|s| s.slug() == value)
                        .ok_or_else(|| format!("section `{value}` is not a Help section"))?,
                )
            }
            other => return Err(format!("unknown front matter key `{other}`")),
        }
    }

    let id = id.ok_or("missing `id`")?;
    if !article_id_is_valid(&id) {
        return Err(format!("id `{id}` must be lowercase letters, digits and dashes"));
    }
    let title = title.filter(|t| !t.is_empty()).ok_or("missing `title`")?;
    let summary = summary.filter(|s| !s.is_empty()).ok_or("missing `summary`")?;
    let section = section.ok_or("missing `section`")?;
    let order = order.ok_or("missing `order`")?;
    let body = parse_markdown(body);
    let search_text = format!("{title} {summary} {}", plain_text(&body)).to_lowercase();

    Ok(HelpArticle {
        id,
        title,
        summary,
        section,
        order,
        body,
        search_text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "---\nid: paste-problems\ntitle: My words don't paste\nsection: troubleshooting\norder: 2\nsummary: Why: nothing appeared.\n---\n\nPress **⌘V**.\n";

    #[test]
    fn front_matter_and_body_are_parsed() {
        let article = parse_article(GOOD).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(article.id, "paste-problems");
        assert_eq!(article.section, HelpSection::Troubleshooting);
        assert_eq!(article.order, 2);
        // Only the first colon splits, so a summary may contain one.
        assert_eq!(article.summary, "Why: nothing appeared.");
        assert_eq!(article.body.len(), 1);
        assert!(article.search_text.contains("press ⌘v"));
        assert!(!article.search_text.contains("**"));
    }

    #[test]
    fn malformed_files_say_why() {
        assert!(parse_article("no front matter").is_err());
        assert!(parse_article(&GOOD.replace("troubleshooting", "faq")).is_err());
        assert!(parse_article(&GOOD.replace("order: 2", "order: two")).is_err());
        assert!(parse_article(&GOOD.replace("id: paste-problems", "id: Paste Problems")).is_err());
        assert!(parse_article(&GOOD.replace("summary: Why: nothing appeared.\n", "")).is_err());
        assert!(parse_article(&GOOD.replace("order: 2", "author: me")).is_err());
    }
}
