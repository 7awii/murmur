/*!
 * SOURCE OF TRUTH KEYWORDS: correct_tests, splice_correction_tests,
 *   correct_message_tests, stacked_span_shift, utf16_offset
 * WHAT:  Tests of fixing a word in the chat: the pure splice and the owner
 *        method against a real migrated database.
 * WHY:   Pins the rules in correct.rs — a correction edits History's text,
 *        later stacked segments keep slicing the right words, multibyte text
 *        maps UTF-16 offsets correctly, and stale picks are refused.
 * WHERE: Child of conversation/mod.rs.
 */

use crate::db::Database;
use crate::error::{AppResult, ErrorCode};
use crate::services::conversation_messages::TextSpan;
use crate::services::sessions;
use crate::types::{MessageKind, SessionId};

use super::correct::{splice_correction, Splice};
use super::tests::{deliver_history_row, last, live, only_conversation, CapturingSink};
use super::ConversationFeed;

#[test]
fn a_whole_message_correction_replaces_the_word() -> AppResult<()> {
    let splice = splice_correction("ship it to murmer", None, 11, "murmer", "Murmur")?;
    assert_eq!(
        splice,
        Splice { text: "ship it to Murmur".into(), edit_end: 17, delta: 0 }
    );
    Ok(())
}

#[test]
fn the_offset_is_counted_in_utf16_units_not_bytes() -> AppResult<()> {
    // "café 🎉 " is 8 UTF-16 units but 11 bytes.
    let splice = splice_correction("café 🎉 tauri", None, 8, "tauri", "Tauri")?;
    assert_eq!(splice.text, "café 🎉 Tauri");
    Ok(())
}

#[test]
fn an_offset_inside_a_surrogate_pair_is_refused() {
    let err = splice_correction("🎉 x", None, 1, "x", "y").err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::InvalidInput));
}

#[test]
fn a_stale_pick_is_refused_rather_than_guessed() {
    let err = splice_correction("ship it to Murmur", None, 11, "murmer", "Murmur").err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::InvalidInput));
}

#[test]
fn a_pick_cannot_reach_past_its_own_segment() {
    // The segment is "hello"; "hello world" crosses into the next one.
    let span = Some(TextSpan { start: 0, end: 5 });
    let err = splice_correction("hello world", span, 0, "hello world", "hi").err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::InvalidInput));
}

#[test]
fn the_offset_is_relative_to_the_segment() -> AppResult<()> {
    let span = Some(TextSpan { start: 5, end: 18 });
    let splice = splice_correction("hello world murmer", span, 7, "murmer", "Murmur app")?;
    assert_eq!(splice.text, "hello world Murmur app");
    assert_eq!(splice.edit_end, 18);
    assert_eq!(splice.delta, 4);
    Ok(())
}

/// Two stacked segments of one session, delivered: "hello wurld" / " see you".
fn stacked_session(db: &Database, feed: &ConversationFeed, sink: &CapturingSink) -> AppResult<SessionId> {
    let session = SessionId::new();
    feed.observe(db, sink, &live(&session, "hello wurld"));
    feed.observe(db, sink, &live(&session, "hello wurld see you"));
    deliver_history_row(db, &session, "hello wurld see you")?;
    feed.observe(db, sink, &last(&session, "hello wurld see you"));
    Ok(session)
}

#[test]
fn fixing_an_earlier_segment_moves_the_later_ones() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let sink = CapturingSink::default();
    let feed = ConversationFeed::new();
    let session = stacked_session(&db, &feed, &sink)?;
    let id = only_conversation(&db)?;
    let before = feed.thread(&db, &id)?.expect("thread").messages;
    assert_eq!(before.len(), 2, "two stacked segments");
    assert_eq!(before[1].text, " see you");

    let fixed = feed.correct_message(&db, &sink, &before[0].id, 6, "wurld", "wonderful world")?;
    assert_eq!(fixed.text, "hello wonderful world");

    let after = feed.thread(&db, &id)?.expect("thread").messages;
    assert_eq!(after[0].text, "hello wonderful world");
    assert_eq!(after[1].text, " see you", "the next segment still reads its own words");

    let history = sessions::get_session(&db, &session)?.expect("history row");
    assert_eq!(history.final_text.as_deref(), Some("hello wonderful world see you"));
    assert_eq!(history.raw_text.as_deref(), Some("hello wurld see you"));
    assert_eq!(history.word_count, Some(5));

    let pushed = sink.messages.lock().last().cloned().expect("an upsert");
    assert_eq!(pushed, fixed, "the bubble settles in place through MessageUpserted");
    Ok(())
}

#[test]
fn fixing_a_later_segment_leaves_the_earlier_one() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let sink = CapturingSink::default();
    let feed = ConversationFeed::new();
    stacked_session(&db, &feed, &sink)?;
    let id = only_conversation(&db)?;
    let before = feed.thread(&db, &id)?.expect("thread").messages;

    // " see you": "you" starts at UTF-16 offset 5 inside the segment.
    feed.correct_message(&db, &sink, &before[1].id, 5, "you", "you soon")?;

    let after = feed.thread(&db, &id)?.expect("thread").messages;
    assert_eq!(after[0].text, "hello wurld");
    assert_eq!(after[1].text, " see you soon");
    Ok(())
}

#[test]
fn a_cancelled_marker_cannot_be_corrected() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let sink = CapturingSink::default();
    let feed = ConversationFeed::new();
    let session = SessionId::new();
    feed.observe(&db, &sink, &last(&session, ""));
    let id = only_conversation(&db)?;
    let marker = feed.thread(&db, &id)?.expect("thread").messages[0].clone();
    assert_eq!(marker.kind, MessageKind::TranscriptCancelled);

    let err = feed.correct_message(&db, &sink, &marker.id, 0, "x", "y").err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::InvalidInput));
    Ok(())
}
