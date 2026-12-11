/*!
 * SOURCE OF TRUTH KEYWORDS: review_before_paste, insert_text, discard_pending,
 *   Pending, Discarded, TextInsertion, InsertText, explicit_insert
 * WHAT:  What happens to a dictation held for review — and to any text the
 *        user explicitly inserts: paste it into the app it was meant for, or
 *        discard it without pasting.
 * WHY:   With delivery.review_before_paste on, delivery.rs writes the History
 *        row Pending and pastes nothing. These are the only two ways out of
 *        Pending, and both check it first, so a double click cannot paste a
 *        dictation twice or revive a discarded one.
 *
 *        insert_text is deliberately not about dictations: it pastes ANY text
 *        into a target through the same injector.deliver the worker uses, so
 *        a later AI reply's Insert is this function with no session. The
 *        session, when given, is what gets settled.
 *
 *        Insert is an explicit request, so it pastes even when auto-paste is
 *        off — that setting is about pasting WITHOUT being asked. Timing and
 *        clipboard restore still come from the target app's settings.
 * WHERE: Called by ipc/commands/review.rs (insert_text, discard_pending).
 */

use crate::error::{AppError, AppResult};
use crate::ports::injector::{FrontmostApp, InjectionRequest};
use crate::services;
use crate::session::settings_view::SessionSettings;
use crate::session::voice_commands::CommandView;
use crate::types::{DeliveryKind, SessionId, TextInsertion};

/// The words a stale Insert or Discard is answered with.
fn already_settled() -> AppError {
    AppError::invalid_input("That dictation has already been inserted or discarded.")
}

/// Ok when the session exists and is still waiting for review.
fn ensure_pending(view: &CommandView<'_>, session_id: &SessionId) -> AppResult<()> {
    match services::sessions::get_session(view.db, session_id)? {
        Some(row) if row.delivery == DeliveryKind::Pending => Ok(()),
        Some(_) => Err(already_settled()),
        None => Err(AppError::not_found("That dictation")),
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: insert_text
 * WHAT:  Pastes `text` into `target` (or only copies it, when pasting is not
 *        possible) and, for a held dictation, records where it landed.
 * WHY:   A real paste is recorded in the ledger so "delete that" can take an
 *        inserted dictation back like any other.
 */
pub fn insert_text(
    view: &CommandView<'_>,
    settings: &SessionSettings,
    text: &str,
    target: Option<FrontmostApp>,
    session_id: Option<&SessionId>,
) -> AppResult<TextInsertion> {
    if let Some(session_id) = session_id {
        ensure_pending(view, session_id)?;
    }

    let outcome = view.injector.deliver(&InjectionRequest {
        text: text.to_string(),
        auto_paste: true,
        restore_clipboard: settings.restore_clipboard,
        paste_delay_ms: settings.paste_delay_ms,
        clipboard_restore_delay_ms: settings.clipboard_restore_delay_ms,
        target: target.clone(),
    })?;

    if let Some(session_id) = session_id {
        if let (DeliveryKind::Pasted, Some(app)) = (outcome.delivery, target.as_ref()) {
            view.ledger.record_pasted_text(session_id, app, text);
        }
        services::sessions::set_delivery(view.db, session_id, outcome.delivery)?;
        view.conversations
            .refresh_session(view.db, view.events, session_id)?;
    }

    Ok(TextInsertion {
        delivery: outcome.delivery,
        reason: outcome.reason,
    })
}

/**
 * SOURCE OF TRUTH KEYWORDS: discard_pending
 * WHAT:  Settles a held dictation as Discarded. Nothing is pasted or copied.
 * WHY:   Marked rather than deleted: the words stay in History, where the user
 *        can still find and copy them, and the chat shows what became of them.
 */
pub fn discard_pending(view: &CommandView<'_>, session_id: &SessionId) -> AppResult<()> {
    ensure_pending(view, session_id)?;
    services::sessions::set_delivery(view.db, session_id, DeliveryKind::Discarded)?;
    view.conversations
        .refresh_session(view.db, view.events, session_id)
}
