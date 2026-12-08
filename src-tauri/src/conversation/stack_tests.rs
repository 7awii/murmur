/*!
 * SOURCE OF TRUTH KEYWORDS: stack_tests, segment_stacking, backfill_history,
 *   conversation_page, copy_all, withdrawn_segment
 * WHAT:  Unit tests of the stacked live segments, the History backfill and
 *        the paged continuous feed, against a real migrated database.
 * WHY:   Each test pins one rule: every decode that adds words becomes its own
 *        message and stays; the stack becomes final in place and its pieces
 *        join back into exactly what History kept; a cancel leaves one marker;
 *        History sessions from before conversations existed appear once; and
 *        the feed pages oldest-to-newest from the newest end.
 * WHERE: Child of conversation/mod.rs. Shares helpers with tests.rs.
 */

use crate::db::Database;
use crate::error::AppResult;
use crate::services::{conversations, sessions};
use crate::types::{ConversationMessage, DeliveryKind, MessageKind, SessionId, SessionOutcome};

use super::tests::{
    deliver_history_row, last, live, only_conversation, stored_texts, CapturingSink,
};
use super::ConversationFeed;

/// The words of every message a view would render, in order.
fn texts(messages: &[ConversationMessage]) -> Vec<String> {
    messages
        .iter()
        .map(|m| m.text.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

#[test]
fn each_decode_stacks_as_its_own_message_until_the_stop() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let sink = CapturingSink::default();
    let feed = ConversationFeed::new();
    let session = SessionId::new();

    feed.observe(&db, &sink, &live(&session, "Hello there."));
    feed.observe(&db, &sink, &live(&session, "Hello there. How are you?"));

    let id = only_conversation(&db)?;
    let thread = feed.thread(&db, &id)?.expect("thread");
    assert_eq!(
        texts(&thread.messages),
        vec!["Hello there.", "How are you?"],
        "a pause must not replace the words before it: {thread:#?}"
    );
    assert!(thread
        .messages
        .iter()
        .all(|m| m.kind == MessageKind::TranscriptLive));
    assert_ne!(thread.messages[0].id, thread.messages[1].id);
    assert!(
        stored_texts(&db)?.is_empty(),
        "a decode must not write a message row"
    );
    let live_ids: Vec<_> = thread.messages.iter().map(|m| m.id.clone()).collect();

    let delivered = "Hello there. How are you?";
    deliver_history_row(&db, &session, delivered)?;
    feed.observe(&db, &sink, &last(&session, delivered));

    let thread = feed.thread(&db, &id)?.expect("thread");
    assert_eq!(
        texts(&thread.messages),
        vec!["Hello there.", "How are you?"]
    );
    assert!(thread
        .messages
        .iter()
        .all(|m| m.kind == MessageKind::TranscriptFinal));
    let final_ids: Vec<_> = thread.messages.iter().map(|m| m.id.clone()).collect();
    assert_eq!(
        final_ids, live_ids,
        "each bubble keeps its id when it becomes final"
    );
    let joined: String = thread.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(
        joined, delivered,
        "copy-all joins back into exactly what History kept"
    );
    assert_eq!(
        stored_texts(&db)?,
        vec![None, None],
        "the words are not stored twice"
    );
    Ok(())
}

#[test]
fn punctuation_added_by_the_next_decode_stays_with_its_sentence() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let sink = CapturingSink::default();
    let feed = ConversationFeed::new();
    let session = SessionId::new();

    feed.observe(&db, &sink, &live(&session, "Hello there"));
    feed.observe(&db, &sink, &live(&session, "Hello there. How are you"));

    let thread = feed.thread(&db, &only_conversation(&db)?)?.expect("thread");
    assert_eq!(texts(&thread.messages), vec!["Hello there.", "How are you"]);
    Ok(())
}

#[test]
fn a_revision_before_the_newest_segment_folds_the_later_ones_in() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let sink = CapturingSink::default();
    let feed = ConversationFeed::new();
    let session = SessionId::new();

    feed.observe(&db, &sink, &live(&session, "one two"));
    feed.observe(&db, &sink, &live(&session, "one two three"));
    // A rule that looks across the seam rewrote words already shown.
    feed.observe(&db, &sink, &live(&session, "One, two, three four"));

    let thread = feed.thread(&db, &only_conversation(&db)?)?.expect("thread");
    assert_eq!(texts(&thread.messages), vec!["One, two, three four"]);
    let withdrawn = sink
        .messages
        .lock()
        .iter()
        .rev()
        .find(|m| m.text.is_empty())
        .cloned();
    assert!(
        withdrawn.is_some(),
        "the folded bubble is withdrawn with empty text"
    );
    Ok(())
}

#[test]
fn a_cancel_after_several_segments_leaves_one_marker() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let sink = CapturingSink::default();
    let feed = ConversationFeed::new();
    let session = SessionId::new();

    feed.observe(&db, &sink, &live(&session, "secret"));
    feed.observe(&db, &sink, &live(&session, "secret words"));
    feed.observe(&db, &sink, &last(&session, ""));

    let thread = feed.thread(&db, &only_conversation(&db)?)?.expect("thread");
    assert_eq!(thread.messages.len(), 1, "{thread:#?}");
    assert_eq!(thread.messages[0].kind, MessageKind::TranscriptCancelled);
    assert_eq!(stored_texts(&db)?, vec![None]);

    // Every live bubble the window holds is told it has no words now.
    let emitted = sink.messages.lock().clone();
    let segment_ids: std::collections::HashSet<_> = emitted.iter().map(|m| m.id.clone()).collect();
    assert_eq!(segment_ids.len(), 2);
    for id in segment_ids {
        let latest = emitted.iter().rev().find(|m| m.id == id).expect("emitted");
        assert!(latest.text.is_empty(), "Escape means gone: {latest:#?}");
        assert_eq!(latest.kind, MessageKind::TranscriptCancelled);
    }
    Ok(())
}

/// A History row written before conversations existed.
fn old_session(
    db: &Database,
    started_at: i64,
    outcome: SessionOutcome,
    text: Option<&str>,
) -> AppResult<SessionId> {
    let id = SessionId::new();
    sessions::create_session(
        db,
        &sessions::NewSession {
            id: id.clone(),
            started_at,
            engine_id: "whisper".into(),
            model_id: "turbo".into(),
            app_bundle_id: None,
        },
    )?;
    sessions::finalize_session(
        db,
        &id,
        &sessions::SessionResult {
            ended_at: started_at + 1_000,
            outcome,
            duration_ms: 1_000,
            language: Some("en".into()),
            raw_text: text.map(Into::into),
            final_text: text.map(Into::into),
            word_count: text.map(|t| t.split_whitespace().count() as i64),
            delivery: DeliveryKind::Pasted,
            error_code: None,
            error_message: None,
        },
    )?;
    Ok(id)
}

#[test]
fn history_from_before_conversations_is_backfilled_once() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let feed = ConversationFeed::new();
    let first = old_session(
        &db,
        1_000,
        SessionOutcome::Delivered,
        Some("First old one."),
    )?;
    let second = old_session(
        &db,
        2_000,
        SessionOutcome::Delivered,
        Some("Second old one."),
    )?;
    old_session(&db, 3_000, SessionOutcome::Failed, None)?;

    // A dictation that already has its conversation is left alone.
    let recent = SessionId::new();
    deliver_history_row(&db, &recent, "Already linked.")?;
    feed.observe(
        &db,
        &CapturingSink::default(),
        &last(&recent, "Already linked."),
    );

    assert_eq!(
        feed.backfill_history(&db)?,
        2,
        "one conversation per wordful old session"
    );
    assert_eq!(
        feed.backfill_history(&db)?,
        0,
        "a second run finds nothing to do"
    );

    let listed = conversations::list_conversations(&db, 10)?;
    assert_eq!(listed.len(), 3);
    let mut backfilled = Vec::new();
    for conversation in &listed {
        let thread = feed.thread(&db, &conversation.id)?.expect("thread");
        assert_eq!(thread.messages.len(), 1, "{thread:#?}");
        if thread.messages[0].session_id.as_ref() != Some(&recent) {
            backfilled.push((conversation.created_at, thread.messages[0].clone()));
        }
    }
    backfilled.sort_by_key(|(created_at, _)| *created_at);
    assert_eq!(
        backfilled[0].0, 1_000,
        "dated when it was spoken, not when backfilled"
    );
    assert_eq!(backfilled[0].1.session_id, Some(first));
    assert_eq!(backfilled[0].1.text, "First old one.");
    assert_eq!(backfilled[1].1.session_id, Some(second));
    assert!(
        stored_texts(&db)?.iter().all(Option::is_none),
        "History stays the owner of the words"
    );
    Ok(())
}

#[test]
fn the_feed_pages_back_from_the_newest_dictation() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let feed = ConversationFeed::new();
    for n in 1..=5_i64 {
        old_session(
            &db,
            n * 1_000,
            SessionOutcome::Delivered,
            Some(&format!("Dictation {n}.")),
        )?;
    }
    feed.backfill_history(&db)?;

    let newest = feed.page(&db, None, 2)?;
    let words = |page: &crate::types::ConversationPage| -> Vec<String> {
        page.threads
            .iter()
            .flat_map(|t| texts(&t.messages))
            .collect()
    };
    assert_eq!(
        words(&newest),
        vec!["Dictation 4.", "Dictation 5."],
        "oldest to newest"
    );
    let older = newest.older.clone().expect("more to load");

    let middle = feed.page(&db, Some(&older), 2)?;
    assert_eq!(words(&middle), vec!["Dictation 2.", "Dictation 3."]);
    let oldest = feed.page(&db, middle.older.as_ref(), 2)?;
    assert_eq!(words(&oldest), vec!["Dictation 1."]);
    assert!(oldest.older.is_none(), "the first dictation ends the feed");
    Ok(())
}
