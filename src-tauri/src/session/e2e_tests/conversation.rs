/*!
 * SOURCE OF TRUTH KEYWORDS: conversation_e2e, MessageUpserted, final_linked,
 *   cancel_marker_e2e, ConversationFeed
 * WHAT:  End-to-end tests of the conversation feed behind the real session
 *        actor: a delivered recording becomes a stack of final messages whose
 *        words join into the paste, and a cancelled one leaves a wordless
 *        marker.
 * WHY:   The unit tests in conversation/tests.rs drive the feed by hand; only
 *        the actor shows that every exit — delivery and Escape — actually
 *        reaches it through LiveText, and that delivery's History row is there
 *        for the final message to link to.
 * WHERE: Child of session/e2e_tests.rs. Guards conversation/feed.rs and the
 *        LiveText::emit hook in session/live_transcript.rs.
 */

use std::sync::Arc;
use std::time::Duration;

use crate::ports::TranscriptionEngine;
use crate::session::machine::SessionEvent;
use crate::types::{ConversationMessage, MessageKind, TARGET_SAMPLE_RATE};

use super::slow_engine::SlowEngine;
use super::{build, run_session, Harness};

const PHRASES: &[&str] = &["alpha bravo charlie", "delta echo foxtrot", "golf hotel india"];

fn speech() -> Option<Vec<f32>> {
    let sentence = crate::testing::synthesise_speech(
        "I am dictating a long thought so that the conversation has several chunks.",
        "conversation",
    )?;
    let speech_len = TARGET_SAMPLE_RATE as usize * 20;
    Some(sentence.iter().copied().cycle().take(speech_len).collect())
}

/// Waits for the upsert that ends the session: anything but a live message.
async fn last_upsert(harness: &Harness) -> Option<ConversationMessage> {
    for _ in 0..100 {
        let found = harness
            .events
            .messages
            .lock()
            .iter()
            .rev()
            .find(|m| m.kind != MessageKind::TranscriptLive)
            .cloned();
        if found.is_some() {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    None
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_delivered_recording_becomes_final_messages_that_join_into_the_paste() {
    let Some(samples) = speech() else {
        eprintln!("skipped: could not synthesise speech");
        return;
    };
    let engine = Arc::new(SlowEngine::new(Duration::from_millis(50), PHRASES));
    let (harness, rx) =
        build(samples, Arc::clone(&engine) as Arc<dyn TranscriptionEngine>).expect("harness");

    run_session(&harness, rx, Duration::from_millis(1500)).await;

    let delivered = harness.injector.delivered.lock().clone().expect("nothing was pasted");
    let final_upsert = last_upsert(&harness).await.expect("no final message was upserted");
    assert_eq!(final_upsert.kind, MessageKind::TranscriptFinal);

    let thread = harness
        .ctx
        .conversations
        .thread(&harness.db, &final_upsert.conversation_id)
        .expect("thread read")
        .expect("conversation exists");
    assert!(
        thread.messages.iter().all(|m| m.kind == MessageKind::TranscriptFinal),
        "every segment settled: {thread:#?}"
    );
    assert!(
        thread.messages.iter().any(|m| m.id == final_upsert.id),
        "the live bubbles became the final ones"
    );
    let joined: String = thread.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(joined, delivered, "the segments are spans of the History row");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancelled_recording_leaves_a_marker_and_no_words() {
    let Some(samples) = speech() else {
        eprintln!("skipped: could not synthesise speech");
        return;
    };
    let engine = Arc::new(SlowEngine::new(Duration::from_millis(300), PHRASES));
    let (harness, rx) =
        build(samples, Arc::clone(&engine) as Arc<dyn TranscriptionEngine>).expect("harness");

    let (decode_tx, decode_rx) = tokio::sync::mpsc::channel(16);
    let worker = crate::pipeline::worker::AsrWorker::spawn(
        Arc::clone(&harness.ctx.ports.engine),
        decode_tx,
    )
    .expect("worker");
    let actor = crate::session::SessionActor::new(
        harness.ctx.clone(),
        worker,
        decode_rx,
        crate::session::SessionSettings::defaults(),
    );
    tokio::spawn(actor.run(rx));

    let session = &harness.ctx.session;
    session.send(SessionEvent::StartRequested).await.expect("start");
    for _ in 0..100 {
        if !harness.events.messages.lock().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        harness.events.messages.lock().iter().any(|m| !m.text.is_empty()),
        "the fixture must show live words before the cancel, or this proves nothing"
    );

    session.send(SessionEvent::CancelArmed).await.expect("armed");
    session.send(SessionEvent::CancelExpired).await.expect("expired");

    let marker = last_upsert(&harness).await.expect("no marker was upserted");
    assert_eq!(marker.kind, MessageKind::TranscriptCancelled);
    assert!(marker.text.is_empty());

    let thread = harness
        .ctx
        .conversations
        .thread(&harness.db, &marker.conversation_id)
        .expect("thread read")
        .expect("conversation exists");
    assert_eq!(thread.messages.len(), 1);
    assert_eq!(thread.messages[0].kind, MessageKind::TranscriptCancelled);
    assert!(thread.messages[0].text.is_empty(), "Escape means gone");
}
