/*!
 * SOURCE OF TRUTH KEYWORDS: get_help_center, search_help, open_help,
 *   help_commands, HELP_QUERY_MAX, how_to_fix
 * WHAT:  The Help page's reads (every section and article, and search), and
 *        `open_help`: bring the dashboard forward on one article.
 * WHY:   Thin on purpose — the articles, their order and the search ranking
 *        are owned by content/help; routing is tray::show_dashboard_at.
 *        `open_help` exists because an error's "How to fix" can be clicked in
 *        a window that is not the dashboard (the chat, onboarding), and only
 *        Rust can bring the dashboard forward from there. The article id is
 *        checked against the bundle at the boundary, so a stale link is an
 *        InvalidInput rather than an empty page.
 * WHERE: Called by app/dashboard/help (HelpView) and by
 *        components/global/error-surface (How to fix).
 */

use tauri::State;

use crate::content::help::{help_article, help_articles, help_center, search_help_articles};
use crate::error::AppError;
use crate::ipc::context::AppState;
use crate::ipc::factory::{execute, CommandSpec, Validate};
use crate::registry::CapabilityKey;
use crate::types::{HelpArticle, HelpArticleInput, HelpCenter, HelpSearchInput};

/// Longer than any title or sentence a reader would type into a search box.
const HELP_QUERY_MAX: usize = 200;

impl Validate for HelpSearchInput {
    fn validate(&self) -> Result<(), String> {
        if self.query.chars().count() > HELP_QUERY_MAX {
            return Err(format!("Search for at most {HELP_QUERY_MAX} characters."));
        }
        Ok(())
    }
}

impl Validate for HelpArticleInput {
    fn validate(&self) -> Result<(), String> {
        if help_article(&self.article_id).is_none() {
            return Err("That help article does not exist.".into());
        }
        Ok(())
    }
}

const CENTER: CommandSpec = CommandSpec::new("get_help_center", CapabilityKey::Help);

/// The Help page: every section, in order, with its articles.
#[tauri::command]
#[specta::specta]
pub async fn get_help_center(state: State<'_, AppState>) -> Result<HelpCenter, AppError> {
    execute(&state, CENTER, (), |_ctx, ()| async move { Ok(help_center()) }).await
}

const SEARCH: CommandSpec = CommandSpec::new("search_help", CapabilityKey::Help);

/// Articles matching every word of the query, best first.
#[tauri::command]
#[specta::specta]
pub async fn search_help(
    state: State<'_, AppState>,
    input: HelpSearchInput,
) -> Result<Vec<HelpArticle>, AppError> {
    execute(&state, SEARCH, input, |_ctx, input| async move {
        Ok(search_help_articles(help_articles(), &input.query))
    })
    .await
}

const OPEN: CommandSpec = CommandSpec::new("open_help", CapabilityKey::Help);

/// "How to fix" from any window: the dashboard, on that article.
#[tauri::command]
#[specta::specta]
pub async fn open_help(state: State<'_, AppState>, input: HelpArticleInput) -> Result<(), AppError> {
    execute(&state, OPEN, input, |ctx, input| async move {
        crate::tray::show_dashboard_at(&ctx.state.app, CapabilityKey::Help, Some(&input.article_id));
        Ok(())
    })
    .await
}
