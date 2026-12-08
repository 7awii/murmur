/*!
 * SOURCE OF TRUTH KEYWORDS: voice_commands_tests, detect_command_table,
 *   grapheme_count_tests, decide_erase_rules, FakeKeyboard
 * WHAT:  Table tests for voice-command detection, grapheme counting and the
 *        erase rules, plus the command run end to end against a fake keyboard
 *        and a real in-memory database.
 * WHY:   The erase rules decide whether Murmur presses Backspace in someone's
 *        document; each one is pinned here, not only in a happy path.
 * WHERE: Compiled into the crate's tests by session/mod.rs.
 */

use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::last_delivery::DeliveryLedger;
use super::voice_commands::*;
use crate::conversation::ConversationFeed;
use crate::db::Database;
use crate::error::{AppResult, ErrorCode};
use crate::ports::events::NullEventSink;
use crate::ports::injector::{FrontmostApp, InjectionOutcome, InjectionRequest, TextInjector};
use crate::services::sessions::{self, NewSession, SessionResult};
use crate::types::{
    DeliveryKind, EraseDecision, EraseRefusal, LastDelivery, SessionCommand, SessionId,
    SessionOutcome, ERASE_WINDOW,
};

pub(super) const NOTES: &str = "com.apple.Notes";

// ── detection ────────────────────────────────────────────────────────────

#[test]
fn whole_dictations_that_are_commands_are_detected() {
    let table: &[(&str, Option<SessionCommand>)] = &[
        ("Delete that.", Some(SessionCommand::Erase)),
        ("delete that", Some(SessionCommand::Erase)),
        ("  Scratch that!  ", Some(SessionCommand::Erase)),
        ("Undo.", Some(SessionCommand::Undo)),
        ("امسح ذلك", Some(SessionCommand::Erase)),
        ("احذف ذلك.", Some(SessionCommand::Erase)),
        ("إحذف ذلك", Some(SessionCommand::Erase)),
        ("تَرَاجَعْ", Some(SessionCommand::Undo)),
        ("تراجع؟", Some(SessionCommand::Undo)),
        // A command inside a sentence is speech, not a command.
        ("Please delete that file.", None),
        ("I want to undo the change.", None),
        ("لا تمسح ذلك", None),
        ("", None),
        ("Delete", None),
    ];
    for (spoken, expected) in table {
        assert_eq!(detect_command(spoken), *expected, "for {spoken:?}");
    }
}

// ── grapheme counting ────────────────────────────────────────────────────

#[test]
fn graphemes_count_what_one_backspace_removes() {
    let table: &[(&str, usize)] = &[
        ("Hello.", 6),
        ("a\nb", 3),
        // Skin-toned thumbs up: two code points, one character.
        ("👍🏽", 1),
        // A flag is two regional indicators; a family is a ZWJ sequence.
        ("🇪🇬", 1),
        ("👨‍👩‍👧", 1),
        // Arabic with diacritics: each mark rides on its letter.
        ("مَرْحَبًا", 5),
        ("مرحبا، كيف حالك؟", 16),
        ("", 0),
    ];
    for (text, expected) in table {
        assert_eq!(grapheme_count(text), *expected, "for {text:?}");
    }
}

// ── erase rules ──────────────────────────────────────────────────────────

fn pasted(at: Instant) -> LastDelivery {
    LastDelivery {
        session_id: SessionId("s1".into()),
        target_bundle_id: NOTES.into(),
        target_name: "Notes".into(),
        grapheme_count: 12,
        delivered_at: at,
    }
}

#[test]
fn a_recent_paste_into_the_app_still_in_front_is_erased() {
    let now = Instant::now();
    let last = pasted(now);
    assert_eq!(
        decide_erase(Some(last.clone()), Some(NOTES), now + Duration::from_secs(5)),
        EraseDecision::Act(last)
    );
}

#[test]
fn nothing_on_record_is_refused() {
    assert_eq!(
        decide_erase(None, Some(NOTES), Instant::now()),
        EraseDecision::Refuse(EraseRefusal::NothingPasted)
    );
}

#[test]
fn a_paste_older_than_the_window_is_refused() {
    let now = Instant::now();
    assert_eq!(
        decide_erase(Some(pasted(now)), Some(NOTES), now + ERASE_WINDOW + Duration::from_secs(1)),
        EraseDecision::Refuse(EraseRefusal::TooLate)
    );
    // Exactly at the edge is still inside it.
    assert!(matches!(
        decide_erase(Some(pasted(now)), Some(NOTES), now + ERASE_WINDOW),
        EraseDecision::Act(_)
    ));
}

#[test]
fn another_app_in_front_is_refused_and_named() {
    let now = Instant::now();
    let refused = EraseDecision::Refuse(EraseRefusal::AppChanged {
        target_name: "Notes".into(),
    });
    assert_eq!(decide_erase(Some(pasted(now)), Some("com.apple.Safari"), now), refused);
    assert_eq!(decide_erase(Some(pasted(now)), None, now), refused);
}

// ── the command, end to end ──────────────────────────────────────────────

/// Records keystrokes and pastes instead of sending them; `front` is the app
/// in front. Shared with review_tests.rs.
pub(super) struct FakeKeyboard {
    front: &'static str,
    pub(super) erased: Mutex<Vec<usize>>,
    pub(super) undone: Mutex<usize>,
    pub(super) pasted: Mutex<Vec<InjectionRequest>>,
}

impl FakeKeyboard {
    pub(super) fn in_front(front: &'static str) -> Self {
        Self {
            front,
            erased: Mutex::new(Vec::new()),
            undone: Mutex::new(0),
            pasted: Mutex::new(Vec::new()),
        }
    }
}

impl TextInjector for FakeKeyboard {
    fn can_inject(&self) -> bool {
        true
    }
    fn frontmost_app(&self) -> Option<FrontmostApp> {
        Some(FrontmostApp {
            bundle_id: self.front.into(),
            name: self.front.into(),
            is_self: false,
        })
    }
    fn last_external_app(&self) -> Option<FrontmostApp> {
        None
    }
    fn deliver(&self, request: &InjectionRequest) -> AppResult<InjectionOutcome> {
        self.pasted.lock().push(request.clone());
        Ok(InjectionOutcome {
            delivery: DeliveryKind::Pasted,
            reason: None,
            clipboard_write_ms: 0.0,
        })
    }
    fn erase(&self, count: usize) -> AppResult<()> {
        self.erased.lock().push(count);
        Ok(())
    }
    fn undo(&self) -> AppResult<()> {
        *self.undone.lock() += 1;
        Ok(())
    }
}

/// A finished dictation for Notes, its words delivered as `delivery`.
pub(super) fn finished_session(db: &Database, delivery: DeliveryKind) -> AppResult<SessionId> {
    let id = SessionId("s1".into());
    sessions::create_session(
        db,
        &NewSession {
            id: id.clone(),
            started_at: 1,
            engine_id: "whisper".into(),
            model_id: "turbo".into(),
            app_bundle_id: Some(NOTES.into()),
        },
    )?;
    sessions::finalize_session(
        db,
        &id,
        &SessionResult {
            ended_at: 2,
            outcome: SessionOutcome::Delivered,
            duration_ms: 1,
            language: Some("en".into()),
            raw_text: Some("hello there".into()),
            final_text: Some("Hello there.".into()),
            word_count: Some(2),
            delivery,
            error_code: None,
            error_message: None,
        },
    )?;
    Ok(id)
}

fn run(
    db: &Database,
    keyboard: &FakeKeyboard,
    ledger: &DeliveryLedger,
    command: SessionCommand,
) -> AppResult<SessionId> {
    let conversations = ConversationFeed::new();
    run_session_command(
        &CommandView {
            db,
            injector: keyboard,
            events: &NullEventSink,
            conversations: &conversations,
            ledger,
        },
        command,
    )
}

#[test]
fn delete_that_erases_the_paste_and_marks_it_deleted_once() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let id = finished_session(&db, DeliveryKind::Pasted)?;
    let ledger = DeliveryLedger::new();
    ledger.record_paste(pasted(Instant::now()));
    let keyboard = FakeKeyboard::in_front(NOTES);

    assert_eq!(run(&db, &keyboard, &ledger, SessionCommand::Erase)?, id);
    assert_eq!(*keyboard.erased.lock(), vec![12]);
    assert_eq!(
        sessions::get_session(&db, &id)?.map(|row| row.delivery),
        Some(DeliveryKind::Deleted)
    );

    // Taken back once: a second "delete that" must not reach further back.
    let again = run(&db, &keyboard, &ledger, SessionCommand::Erase);
    assert!(matches!(again, Err(err) if err.code == ErrorCode::VoiceCommandRefused));
    assert_eq!(keyboard.erased.lock().len(), 1);
    Ok(())
}

#[test]
fn undo_sends_command_z_instead_of_backspaces() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    finished_session(&db, DeliveryKind::Pasted)?;
    let ledger = DeliveryLedger::new();
    ledger.record_paste(pasted(Instant::now()));
    let keyboard = FakeKeyboard::in_front(NOTES);

    run(&db, &keyboard, &ledger, SessionCommand::Undo)?;
    assert_eq!(*keyboard.undone.lock(), 1);
    assert!(keyboard.erased.lock().is_empty());
    Ok(())
}

#[test]
fn a_refused_command_presses_nothing_and_keeps_the_record() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let id = finished_session(&db, DeliveryKind::Pasted)?;
    let ledger = DeliveryLedger::new();
    ledger.record_paste(pasted(Instant::now()));
    let keyboard = FakeKeyboard::in_front("com.apple.Safari");

    let refused = run(&db, &keyboard, &ledger, SessionCommand::Erase);
    assert!(
        matches!(&refused, Err(err) if err.message.contains("no longer in Notes")),
        "got {refused:?}"
    );
    assert!(keyboard.erased.lock().is_empty());
    assert!(ledger.peek_last().is_some(), "back in Notes, it can be retried");
    assert_eq!(
        sessions::get_session(&db, &id)?.map(|row| row.delivery),
        Some(DeliveryKind::Pasted)
    );
    Ok(())
}
