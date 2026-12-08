/*!
 * SOURCE OF TRUTH KEYWORDS: voice_commands, SESSION_COMMANDS, detect_command,
 *   normalise_command, grapheme_count, decide_erase, run_session_command,
 *   CommandView, delete_that, undo_that
 * WHAT:  Dictations that are instructions about the previous dictation —
 *        "delete that", "undo", "امسح ذلك", "تراجع". Detects them, decides
 *        whether the last paste may still be taken back, and takes it back.
 * WHY:   Only a WHOLE dictation is a command. "Scratch that" inside a sentence
 *        is a spoken self-correction and belongs to the enhancement rules
 *        (adapters/rules/text.rs, CORRECTION_CUES); a dictation that is nothing
 *        but the phrase has nothing to correct, so it must mean the last one.
 *
 *        The phrases are matched against EVERY language's table, not only the
 *        detected one: a two-word utterance is exactly where language detection
 *        misfires, and none of these phrases is an ordinary whole sentence in
 *        another language. Adding a language is a row in SESSION_COMMANDS.
 *
 *        Erasing types Backspace into whatever is in front, so the rules are
 *        strict and pure (decide_erase): the app must still be the one pasted
 *        into, and the paste must be under ERASE_WINDOW old. Anything else is
 *        a notice, never a keystroke — deleting the wrong words is far worse
 *        than deleting none.
 *
 *        It takes a borrowed CommandView rather than a SessionContext so this
 *        module needs nothing from ipc/ (layering.rs).
 * WHERE: Called by session/delivery.rs before a dictation is pasted.
 */

use std::time::Instant;

use unicode_segmentation::UnicodeSegmentation;

use crate::conversation::ConversationFeed;
use crate::db::Database;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::ports::events::EventSink;
use crate::ports::injector::TextInjector;
use crate::services;
use crate::session::last_delivery::DeliveryLedger;
use crate::types::{
    DeliveryKind, EraseDecision, EraseRefusal, LastDelivery, SessionCommand, SessionId,
    ERASE_WINDOW,
};

const ENGLISH_SESSION_COMMANDS: &[(&str, SessionCommand)] = &[
    ("delete that", SessionCommand::Erase),
    ("scratch that", SessionCommand::Erase),
    ("undo", SessionCommand::Undo),
];

/// Written without diacritics and with a bare alef: normalise_command reduces
/// what Whisper wrote to the same form.
const ARABIC_SESSION_COMMANDS: &[(&str, SessionCommand)] = &[
    ("امسح ذلك", SessionCommand::Erase),
    ("احذف ذلك", SessionCommand::Erase),
    ("تراجع", SessionCommand::Undo),
];

/// Base language subtag -> that language's command phrases.
const SESSION_COMMANDS: &[(&str, &[(&str, SessionCommand)])] = &[
    ("en", ENGLISH_SESSION_COMMANDS),
    ("ar", ARABIC_SESSION_COMMANDS),
];

/**
 * SOURCE OF TRUTH KEYWORDS: normalise_command
 * WHAT:  Text -> the bare phrase: lower case, no punctuation, no Arabic
 *        diacritics or tatweel, one alef form, single spaces.
 * WHY:   Whisper writes "Delete that." and "تَرَاجَعْ؟" for the same intent.
 */
pub fn normalise_command(text: &str) -> String {
    let bare: String = text
        .chars()
        .filter(|c| !matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}'))
        .map(|c| match c {
            'أ' | 'إ' | 'آ' => 'ا',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    bare.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The command a whole dictation is, if it is one.
pub fn detect_command(text: &str) -> Option<SessionCommand> {
    let phrase = normalise_command(text);
    SESSION_COMMANDS
        .iter()
        .flat_map(|(_, table)| table.iter())
        .find(|(candidate, _)| *candidate == phrase)
        .map(|(_, command)| *command)
}

/// User-perceived characters: what one Backspace removes. An emoji with a
/// skin tone or a flag is one, not four.
pub fn grapheme_count(text: &str) -> usize {
    text.graphemes(true).count()
}

/**
 * SOURCE OF TRUTH KEYWORDS: decide_erase
 * WHAT:  The last paste, the app now in front and the time -> act or refuse.
 * WHY:   Pure, so every rule is table-tested without a keyboard.
 */
pub fn decide_erase(
    last: Option<LastDelivery>,
    frontmost_bundle_id: Option<&str>,
    now: Instant,
) -> EraseDecision {
    let Some(last) = last else {
        return EraseDecision::Refuse(EraseRefusal::NothingPasted);
    };
    if now.saturating_duration_since(last.delivered_at) > ERASE_WINDOW {
        return EraseDecision::Refuse(EraseRefusal::TooLate);
    }
    if frontmost_bundle_id != Some(last.target_bundle_id.as_str()) {
        return EraseDecision::Refuse(EraseRefusal::AppChanged {
            target_name: last.target_name,
        });
    }
    EraseDecision::Act(last)
}

/// The words the pill shows for a refusal.
fn refusal_notice(refusal: &EraseRefusal) -> AppError {
    let message = match refusal {
        EraseRefusal::NothingPasted => {
            "Nothing to delete: Murmur has not pasted anything it can take back.".to_string()
        }
        EraseRefusal::TooLate => {
            "Nothing was deleted: the last dictation is more than 2 minutes old.".to_string()
        }
        EraseRefusal::AppChanged { target_name } => {
            format!("Nothing was deleted: you are no longer in {target_name}.")
        }
    };
    AppError::new(ErrorCode::VoiceCommandRefused, message)
}

/**
 * SOURCE OF TRUTH KEYWORDS: CommandView
 * WHAT:  A borrowed view of what carrying out a command needs.
 * WHERE: Built by SessionContext::command_view in ipc/context.rs.
 */
pub struct CommandView<'a> {
    pub db: &'a Database,
    pub injector: &'a dyn TextInjector,
    pub events: &'a dyn EventSink,
    pub conversations: &'a ConversationFeed,
    pub ledger: &'a DeliveryLedger,
}

/**
 * SOURCE OF TRUTH KEYWORDS: run_session_command
 * WHAT:  Takes the last paste back and marks its History row and chat
 *        messages Deleted; Err(notice) when it may not or could not.
 * WHY:   The record is consumed only once the keystrokes were sent, so a
 *        refused or failed attempt can be retried by saying it again.
 */
pub fn run_session_command(view: &CommandView<'_>, command: SessionCommand) -> AppResult<SessionId> {
    let front = view.injector.frontmost_app();
    let decision = decide_erase(
        view.ledger.peek_last(),
        front.as_ref().map(|app| app.bundle_id.as_str()),
        Instant::now(),
    );
    let last = match decision {
        EraseDecision::Act(last) => last,
        EraseDecision::Refuse(refusal) => return Err(refusal_notice(&refusal)),
    };

    match command {
        SessionCommand::Erase => view.injector.erase(last.grapheme_count)?,
        SessionCommand::Undo => view.injector.undo()?,
    }
    view.ledger.take_last();

    services::sessions::set_delivery(view.db, &last.session_id, DeliveryKind::Deleted)?;
    view.conversations
        .refresh_session(view.db, view.events, &last.session_id)?;
    Ok(last.session_id)
}
