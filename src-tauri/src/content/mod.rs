/*!
 * SOURCE OF TRUTH KEYWORDS: content, bundled_markdown, markdown, changelog,
 *   help_center
 * WHAT:  Text the app ships with — parsed from Markdown at build time into
 *        typed documents.
 * WHY:   Infrastructure layer: it knows about nothing but `types`, so the
 *        registry (which validates help-article ids) and the error module
 *        (which maps codes to articles) can both read it without an upward
 *        import.
 * WHERE: Read by ipc/commands/changelog.rs and ipc/commands/help.rs, and by
 *        registry validation (help_article ids).
 */

pub mod changelog;
pub mod help;
pub mod markdown;
