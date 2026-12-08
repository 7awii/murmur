/*!
 * SOURCE OF TRUTH KEYWORDS: review_tests, pending_to_insert, pending_to_discard,
 *   already_settled
 * WHAT:  The two ways out of Pending — Insert and Discard — against a fake
 *        keyboard and a real in-memory database.
 * WHY:   Each pins a promise the chat's buttons make: Insert pastes into the
 *        app the dictation was for and can be taken back by "delete that";
 *        Discard pastes nothing; neither can settle a dictation twice.
 * WHERE: Compiled into the crate's tests by session/mod.rs.
 */

use super::last_delivery::DeliveryLedger;
use super::review::{discard_pending, insert_text};
use super::settings_view::SessionSettings;
use super::voice_commands::CommandView;
use super::voice_commands_tests::{finished_session, FakeKeyboard, NOTES};
use crate::conversation::ConversationFeed;
use crate::db::Database;
use crate::error::{AppResult, ErrorCode};
use crate::ports::events::NullEventSink;
use crate::ports::injector::FrontmostApp;
use crate::services::sessions;
use crate::types::{DeliveryKind, SessionId};

fn notes() -> FrontmostApp {
    FrontmostApp {
        bundle_id: NOTES.into(),
        name: "Notes".into(),
        is_self: false,
    }
}

fn delivery_of(db: &Database, id: &SessionId) -> AppResult<Option<DeliveryKind>> {
    Ok(sessions::get_session(db, id)?.map(|row| row.delivery))
}

#[test]
fn inserting_a_pending_dictation_pastes_it_into_its_app_and_settles_it() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let id = finished_session(&db, DeliveryKind::Pending)?;
    let keyboard = FakeKeyboard::in_front(NOTES);
    let ledger = DeliveryLedger::new();
    let conversations = ConversationFeed::new();
    let view = CommandView {
        db: &db,
        injector: &keyboard,
        events: &NullEventSink,
        conversations: &conversations,
        ledger: &ledger,
    };
    let mut settings = SessionSettings::defaults();
    // Insert is an explicit request: it pastes even with auto-paste off.
    settings.auto_paste = false;

    let inserted = insert_text(&view, &settings, "Hello there.", Some(notes()), Some(&id))?;

    assert_eq!(inserted.delivery, DeliveryKind::Pasted);
    let pasted = keyboard.pasted.lock();
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].text, "Hello there.");
    assert!(pasted[0].auto_paste);
    assert_eq!(pasted[0].target.as_ref().map(|app| app.bundle_id.as_str()), Some(NOTES));
    assert_eq!(delivery_of(&db, &id)?, Some(DeliveryKind::Pasted));
    assert_eq!(
        ledger.peek_last().map(|last| (last.session_id, last.grapheme_count)),
        Some((id.clone(), 12)),
        "an inserted dictation can be taken back with \"delete that\""
    );

    // A second click finds it settled and pastes nothing.
    drop(pasted);
    let again = insert_text(&view, &settings, "Hello there.", Some(notes()), Some(&id));
    assert!(matches!(again, Err(err) if err.code == ErrorCode::InvalidInput));
    assert_eq!(keyboard.pasted.lock().len(), 1);
    Ok(())
}

#[test]
fn discarding_a_pending_dictation_pastes_nothing_and_cannot_be_inserted_after() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let id = finished_session(&db, DeliveryKind::Pending)?;
    let keyboard = FakeKeyboard::in_front(NOTES);
    let ledger = DeliveryLedger::new();
    let conversations = ConversationFeed::new();
    let view = CommandView {
        db: &db,
        injector: &keyboard,
        events: &NullEventSink,
        conversations: &conversations,
        ledger: &ledger,
    };

    discard_pending(&view, &id)?;
    assert_eq!(delivery_of(&db, &id)?, Some(DeliveryKind::Discarded));
    assert!(keyboard.pasted.lock().is_empty());
    assert!(ledger.peek_last().is_none());

    let insert = insert_text(&view, &SessionSettings::defaults(), "Hello there.", Some(notes()), Some(&id));
    assert!(matches!(insert, Err(err) if err.code == ErrorCode::InvalidInput));
    assert!(matches!(discard_pending(&view, &id), Err(err) if err.code == ErrorCode::InvalidInput));
    assert!(keyboard.pasted.lock().is_empty());
    Ok(())
}

#[test]
fn a_dictation_that_was_already_pasted_cannot_be_settled() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let id = finished_session(&db, DeliveryKind::Pasted)?;
    let keyboard = FakeKeyboard::in_front(NOTES);
    let ledger = DeliveryLedger::new();
    let conversations = ConversationFeed::new();
    let view = CommandView {
        db: &db,
        injector: &keyboard,
        events: &NullEventSink,
        conversations: &conversations,
        ledger: &ledger,
    };

    assert!(discard_pending(&view, &id).is_err());
    assert_eq!(delivery_of(&db, &id)?, Some(DeliveryKind::Pasted));
    Ok(())
}

#[test]
fn text_with_no_dictation_is_inserted_without_touching_history() -> AppResult<()> {
    // The AI reply's Insert: any text, a target, no session.
    let db = Database::open_in_memory()?;
    let keyboard = FakeKeyboard::in_front(NOTES);
    let ledger = DeliveryLedger::new();
    let conversations = ConversationFeed::new();
    let view = CommandView {
        db: &db,
        injector: &keyboard,
        events: &NullEventSink,
        conversations: &conversations,
        ledger: &ledger,
    };

    let inserted = insert_text(&view, &SessionSettings::defaults(), "A reply.", Some(notes()), None)?;
    assert_eq!(inserted.delivery, DeliveryKind::Pasted);
    assert_eq!(keyboard.pasted.lock().len(), 1);
    assert!(ledger.peek_last().is_none());
    Ok(())
}

#[test]
fn review_before_paste_is_off_unless_chosen() {
    assert!(!SessionSettings::defaults().review_before_paste);
}
