/*!
 * SOURCE OF TRUTH KEYWORDS: correct_message, splice_correction, Splice,
 *   fix_a_word, utf16_to_byte, shift_spans, word_correction
 * WHAT:  Replaces one picked word or phrase of a final transcript message with
 *        the user's correction, in the History text that message reads from.
 * WHY:   History owns the words (feed.rs, rule 4): a message stores only its
 *        session and a byte span of sessions.final_text. So a fix is an edit
 *        of that text, and every stacked segment of the same session after the
 *        edit has its span moved by the change in length — otherwise the next
 *        bubble would slice mid-word or be dropped by thread.rs.
 *
 *        The webview reports where the word is as a UTF-16 offset into the
 *        message text (what JS strings index by); it is converted to a byte
 *        offset here and the text there must still equal `heard`. A mismatch
 *        means the text moved under the user and is refused rather than
 *        guessed at.
 * WHERE: Called by ipc/commands/conversations.rs (correct_message). Writes via
 *        services::sessions::update_final_text and
 *        services::conversation_messages::set_message_span; emits
 *        MessageUpserted so the chat bubble settles in place.
 */

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::ports::events::EventSink;
use crate::services::conversation_messages::{self, TextSpan};
use crate::services::sessions;
use crate::types::{ConversationMessage, MessageId, MessageKind};

use super::feed::ConversationFeed;
use super::thread::resolve_message;

const STALE: &str = "That message changed — pick the word again.";

/**
 * SOURCE OF TRUTH KEYWORDS: Splice
 * WHAT:  The result of a correction: the new full text, where the replaced
 *        range ended in the OLD text, and how many bytes the text grew by.
 */
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Splice {
    pub(super) text: String,
    pub(super) edit_end: i64,
    pub(super) delta: i64,
}

/**
 * SOURCE OF TRUTH KEYWORDS: splice_correction
 * WHAT:  (full text, message span, UTF-16 offset in the message, heard,
 *        correct) -> Splice, or InvalidInput when `heard` is not at that
 *        offset inside the span.
 * WHY:   Pure so every boundary case — multibyte text, stacked spans, stale
 *        offsets — is tested without a database.
 */
pub(super) fn splice_correction(
    full: &str,
    span: Option<TextSpan>,
    at_utf16: usize,
    heard: &str,
    correct: &str,
) -> AppResult<Splice> {
    let (start, end) = match span {
        Some(span) => (
            usize::try_from(span.start).map_err(|_| AppError::invalid_input(STALE))?,
            usize::try_from(span.end).map_err(|_| AppError::invalid_input(STALE))?,
        ),
        None => (0, full.len()),
    };
    let message = full.get(start..end).ok_or_else(|| AppError::invalid_input(STALE))?;
    let offset = utf16_to_byte(message, at_utf16).ok_or_else(|| AppError::invalid_input(STALE))?;
    let from = start + offset;
    let to = from + heard.len();
    if to > end || full.get(from..to) != Some(heard) {
        return Err(AppError::invalid_input(STALE));
    }
    let mut text = String::with_capacity(full.len() + correct.len());
    text.push_str(&full[..from]);
    text.push_str(correct);
    text.push_str(&full[to..]);
    Ok(Splice {
        text,
        edit_end: to as i64,
        delta: correct.len() as i64 - heard.len() as i64,
    })
}

/// A UTF-16 offset -> the byte offset of the same position; None when it
/// falls inside a character or past the end.
fn utf16_to_byte(text: &str, at_utf16: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units == at_utf16 {
            return Some(byte);
        }
        if units > at_utf16 {
            return None;
        }
        units += ch.len_utf16();
    }
    (units == at_utf16).then_some(text.len())
}

impl ConversationFeed {
    /**
     * SOURCE OF TRUTH KEYWORDS: correct_message
     * WHAT:  Applies one correction to a stored final message and returns the
     *        message as a view now renders it.
     * WHY:   Only TranscriptFinal messages have History words to fix; live
     *        text is still being rewritten by the decoder and is refused.
     */
    pub fn correct_message(
        &self,
        db: &Database,
        events: &dyn EventSink,
        message_id: &MessageId,
        at_utf16: usize,
        heard: &str,
        correct: &str,
    ) -> AppResult<ConversationMessage> {
        let stored = conversation_messages::get_message(db, message_id)?
            .ok_or_else(|| AppError::not_found("That message"))?;
        let session_id = match (&stored.kind, &stored.session_id) {
            (MessageKind::TranscriptFinal, Some(session_id)) => session_id.clone(),
            _ => return Err(AppError::invalid_input("Only a finished dictation can be corrected.")),
        };
        let full = sessions::get_session(db, &session_id)?
            .and_then(|summary| summary.final_text)
            .ok_or_else(|| AppError::not_found("That transcript"))?;

        let splice = splice_correction(&full, stored.span, at_utf16, heard, correct)?;
        let word_count = splice.text.split_whitespace().count() as i64;
        sessions::update_final_text(db, &session_id, &splice.text, word_count)?;

        for sibling in conversation_messages::list_session_messages(db, &session_id)? {
            let Some(span) = sibling.span else { continue };
            let moved = if sibling.id == stored.id {
                TextSpan { start: span.start, end: span.end + splice.delta }
            } else if span.start >= splice.edit_end {
                TextSpan { start: span.start + splice.delta, end: span.end + splice.delta }
            } else {
                continue;
            };
            conversation_messages::set_message_span(db, &sibling.id, Some(moved))?;
        }

        let updated = conversation_messages::get_message(db, message_id)?
            .ok_or_else(|| AppError::not_found("That message"))?;
        let message = resolve_message(db, updated)?
            .ok_or_else(|| AppError::not_found("That message"))?;
        events.message_upserted(&message);
        Ok(message)
    }
}
