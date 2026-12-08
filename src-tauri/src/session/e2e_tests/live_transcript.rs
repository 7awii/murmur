/*!
 * SOURCE OF TRUTH KEYWORDS: live_transcript_e2e, TranscriptUpdated,
 *   LiveTranscript, ordered_updates, final_equals_delivered, no_text_after_cancel
 * WHAT:  End-to-end tests of the live-transcript stream: the real session
 *        actor, chunker and enhancement rules, with the scripted slow engine.
 * WHY:   The contract has three halves and each fails differently. Updates
 *        out of decode order would scramble what the user reads; a final event
 *        that differs from the paste would show one sentence and deliver
 *        another; and a decode landing after Escape would bring words back on
 *        screen that the user just threw away. Only the real actor can show the
 *        last one, because the race is between its inbox and the ASR worker.
 *
 *        The engine is faked for the same reason as in slow_engine: the subject
 *        is ordering and routing, not recognition, so it runs on a clean
 *        checkout instead of skipping for want of a model.
 * WHERE: Child of session/e2e_tests.rs. Guards session/live_transcript.rs and
 *        its call sites in session/actor.rs and session/delivery.rs.
 */

use std::sync::Arc;
use std::time::Duration;

use crate::ports::TranscriptionEngine;
use crate::session::machine::SessionEvent;
use crate::types::{LiveTranscript, TARGET_SAMPLE_RATE};

use super::slow_engine::SlowEngine;
use super::{build, run_session, Harness};

/// One phrase per decode, so every event can be traced back to its decode.
const PHRASES: &[&str] = &[
    "alpha bravo charlie",
    "delta echo foxtrot",
    "golf hotel india",
    "juliet kilo lima",
    "mike november oscar",
];

/// Enough continuous speech for several interior chunks on slow-hardware
/// limits, so a session produces more than one decode before it stops.
fn long_speech() -> Option<Vec<f32>> {
    let sentence = crate::testing::synthesise_speech(
        "I am dictating a long thought so that the live transcript has several chunks to show.",
        "live-transcript",
    )?;
    let speech_len = TARGET_SAMPLE_RATE as usize * 20;
    Some(sentence.iter().copied().cycle().take(speech_len).collect())
}

fn letters_only(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn transcripts(harness: &Harness) -> Vec<LiveTranscript> {
    harness.events.transcripts.lock().clone()
}

/**
 * SOURCE OF TRUTH KEYWORDS: ordered_updates, final_equals_delivered
 * WHAT:  One update per decode, in decode order, each a growing snapshot; then
 *        exactly one final event whose text is what was pasted.
 */
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn updates_follow_each_decode_and_the_final_text_is_what_was_pasted() {
    let Some(samples) = long_speech() else {
        eprintln!("skipped: could not synthesise speech");
        return;
    };
    let engine = Arc::new(SlowEngine::new(Duration::from_millis(50), PHRASES));
    let (harness, rx) =
        build(samples, Arc::clone(&engine) as Arc<dyn TranscriptionEngine>).expect("harness");

    run_session(&harness, rx, Duration::from_millis(1500)).await;

    let decodes = engine.seen.lock().len();
    assert!(decodes >= 2, "the fixture must decode more than one chunk, or ordering is unproven");

    let events = transcripts(&harness);
    let (last, updates) = events.split_last().expect("no live transcript events at all");

    assert_eq!(updates.len(), decodes, "expected exactly one update per decode: {events:#?}");
    for (index, update) in updates.iter().enumerate() {
        assert!(!update.is_final, "only the last event may be final: {update:#?}");
        assert_eq!(
            update.latest_segment.as_deref(),
            Some(PHRASES[index % PHRASES.len()]),
            "updates arrived out of decode order"
        );
        // A snapshot of everything so far, not a delta.
        let expected: Vec<&str> = PHRASES.iter().take(index + 1).copied().collect();
        assert_eq!(letters_only(&update.text), expected.join(" "));
    }

    assert!(last.is_final, "the stream must end with a final event: {last:#?}");
    assert_eq!(last.latest_segment, None);
    let delivered = harness.injector.delivered.lock().clone().expect("nothing was pasted");
    assert_eq!(last.text, delivered, "the final event must be exactly what was pasted");

    let session_id = &last.session_id;
    assert!(events.iter().all(|e| &e.session_id == session_id), "one session, one id");
}

/**
 * SOURCE OF TRUTH KEYWORDS: no_text_after_cancel
 * WHAT:  Cancel while decodes are still queued: the stream ends with one empty
 *        final event, and the decodes that land afterwards publish nothing.
 */
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancelled_recording_publishes_nothing_after_its_empty_final_event() {
    let Some(samples) = long_speech() else {
        eprintln!("skipped: could not synthesise speech");
        return;
    };
    let engine = Arc::new(SlowEngine::new(Duration::from_millis(700), PHRASES));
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

    // Cancel as soon as the first decode has been published, while the rest
    // are still queued behind the slow engine.
    for _ in 0..100 {
        if !transcripts(&harness).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!transcripts(&harness).is_empty(), "no decode was published before the cancel");

    session.send(SessionEvent::CancelArmed).await.expect("armed");
    session.send(SessionEvent::CancelExpired).await.expect("expired");

    // Long enough for every queued decode to come back.
    tokio::time::sleep(Duration::from_millis(2500)).await;

    let events = transcripts(&harness);
    let last = events.last().expect("events were asserted above");
    assert!(
        last.is_final && last.text.is_empty(),
        "a cancelled session must end on an empty final event: {events:#?}"
    );
    assert_eq!(events.iter().filter(|e| e.is_final).count(), 1);

    let published = events.len() - 1;
    let decodes = engine.seen.lock().len();
    assert!(
        decodes > published,
        "the fixture must leave decodes landing after the cancel, or this proves nothing \
         ({decodes} decodes, {published} published)"
    );
    assert!(harness.injector.delivered.lock().is_none(), "a cancelled recording was pasted");
}
