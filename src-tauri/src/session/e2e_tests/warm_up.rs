/*!
 * SOURCE OF TRUTH KEYWORDS: WarmingEngine, warm_up_e2e, queued_first_press,
 *   stop_before_ready, ready_mid_recording, no_failed_row
 * WHAT:  End-to-end tests of a press made while the engine is still warming:
 *        the real actor, chunker and delivery worker, with a fake engine that
 *        becomes ready only after a delay.
 * WHY:   The bug: the first press after launch was refused with "still
 *        starting up", wrote a failed History row, and the words were lost.
 *        Before THAT, the worker answered not_ready and dropped every chunk.
 *        Only the whole pipeline can show the fix — every chunk held, released
 *        in order through a three-deep queue without loss, decoded once ready,
 *        delivered exactly once, and no failed row.
 * WHERE: Child of session/e2e_tests.rs, reusing its harness. Guards
 *        session/warmup.rs and the actor's held-audio paths.
 */

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::ports::engine::TranscribeRequest;
use crate::ports::TranscriptionEngine;
use crate::types::{
    AudioChunk, EngineCapabilities, EngineId, EngineState, LanguageSupport,
    SessionOutcome, SessionState, TranscriptSegment, TARGET_SAMPLE_RATE,
};

use super::{build, run_session, Harness};

/**
 * SOURCE OF TRUTH KEYWORDS: WarmingEngine
 * WHAT:  An engine whose `prepare` takes `warm_for`, and which decodes chunk N
 *        to the word `word{N}`.
 * WHY:   Numbered words make "all audio decoded and delivered once, in order"
 *        checkable from the pasted text alone. Any decode attempted before
 *        `prepare` finished is counted — the actor must never send one.
 */
struct WarmingEngine {
    warm_for: Duration,
    ready: AtomicBool,
    decoded_before_ready: AtomicUsize,
    /// (start_ms, end_ms) of every decoded chunk, in decode order.
    seen: Mutex<Vec<(u64, u64)>>,
}

impl WarmingEngine {
    fn new(warm_for: Duration) -> Self {
        Self {
            warm_for,
            ready: AtomicBool::new(false),
            decoded_before_ready: AtomicUsize::new(0),
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl TranscriptionEngine for WarmingEngine {
    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities {
            id: EngineId("warming-fake".into()),
            display_name: "Warming fake".into(),
            languages: LanguageSupport::All,
            features: vec![],
            realtime_factor: 4.0,
            // The 4-8s chunk window, so the fixture closes many chunks.
            slow_hardware: true,
            requires_download: false,
            runs_offline: true,
        }
    }
    fn prepare(&self) -> AppResult<()> {
        std::thread::sleep(self.warm_for);
        self.ready.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }
    fn transcribe(
        &self,
        chunk: &AudioChunk,
        _request: &TranscribeRequest,
    ) -> AppResult<Vec<TranscriptSegment>> {
        if !self.is_ready() {
            self.decoded_before_ready.fetch_add(1, Ordering::SeqCst);
            return Err(AppError::new(ErrorCode::EngineNotReady, "still loading"));
        }
        let index = {
            let mut seen = self.seen.lock();
            seen.push((chunk.start_ms, chunk.end_ms));
            seen.len() - 1
        };
        // Slower than the queue can absorb a backlog in one go, so the release
        // has to go round more than once.
        std::thread::sleep(Duration::from_millis(40));
        Ok(vec![TranscriptSegment {
            text: format!("word{index}."),
            start_ms: chunk.start_ms,
            end_ms: chunk.end_ms,
            language: None,
            language_settled: false,
        }])
    }
}

/// ~40s of speech broken by pauses, so the chunker closes several interior
/// chunks — more than the worker's queue of three can take at once.
fn many_chunks_of_speech() -> Option<Vec<f32>> {
    let sentence = crate::testing::synthesise_speech(
        "This is the very first thing I said after opening the app.",
        "warm-up",
    )?;
    let pause = vec![0.0_f32; TARGET_SAMPLE_RATE as usize / 2];
    let mut samples = Vec::new();
    while samples.len() < TARGET_SAMPLE_RATE as usize * 40 {
        samples.extend_from_slice(&sentence);
        samples.extend_from_slice(&pause);
    }
    Some(samples)
}

/// Every decoded chunk's word reached the paste exactly once, in order.
fn assert_everything_delivered_once(harness: &Harness, engine: &WarmingEngine) {
    assert_eq!(
        engine.decoded_before_ready.load(Ordering::SeqCst),
        0,
        "no chunk may reach the engine before it is ready"
    );
    let decoded = engine.seen.lock().clone();
    assert!(
        decoded.len() > 3,
        "the fixture must hold more chunks than the worker queue, or this proves nothing: {decoded:?}"
    );
    // A chunk lost between hold and decode leaves a gap; one decoded out of
    // order goes backwards. Seams overlap slightly, so `<=` rather than `==`.
    assert_eq!(decoded.first().map(|c| c.0), Some(0), "the first words were decoded");
    for pair in decoded.windows(2) {
        assert!(
            pair[1].0 <= pair[0].1 && pair[1].0 >= pair[0].0,
            "chunks decoded with a gap or out of order: {decoded:?}"
        );
    }

    // Lower-cased: the enhancement rules capitalise each sentence.
    let delivered = harness
        .injector
        .delivered
        .lock()
        .clone()
        .unwrap_or_default()
        .to_lowercase();
    let mut from = 0;
    for index in 0..decoded.len() {
        let word = format!("word{index}");
        let Some(at) = delivered[from..].find(&word) else {
            panic!("{word} missing or out of order in the paste: {delivered:?}");
        };
        from += at + word.len();
    }
    assert_eq!(
        harness.events.deliveries.lock().len(),
        1,
        "one recording, one delivery"
    );

    let rows = crate::services::sessions::list_sessions(&harness.db, 10, 0).expect("list");
    assert_eq!(rows.len(), 1, "exactly one session row");
    assert_eq!(rows[0].outcome, SessionOutcome::Delivered, "{:?}", rows[0].error_message);
    assert!(
        !harness
            .events
            .states
            .lock()
            .iter()
            .any(|s| matches!(s, SessionState::Failed { .. })),
        "an early press is not a failure"
    );
}

fn saw_warming(harness: &Harness, warming: bool) -> bool {
    harness
        .events
        .states
        .lock()
        .iter()
        .any(|s| matches!(s, SessionState::Recording { warming: w, .. } if *w == warming))
}

/**
 * SOURCE OF TRUTH KEYWORDS: stop_before_ready_e2e
 * Press, speak, release — all before the engine is ready. The words wait for
 * it, then decode and paste.
 */
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_recording_stopped_before_the_engine_is_ready_is_still_delivered() {
    let Some(samples) = many_chunks_of_speech() else {
        eprintln!("skipped: could not synthesise speech");
        return;
    };
    let engine = Arc::new(WarmingEngine::new(Duration::from_secs(3)));
    let (harness, rx) =
        build(samples, Arc::clone(&engine) as Arc<dyn TranscriptionEngine>).expect("harness");
    harness.ctx.engine_announcer().spawn_prepare();

    run_session(&harness, rx, Duration::from_millis(1_500)).await;

    assert!(saw_warming(&harness, true), "the pill must say it is warming up");
    assert!(!saw_warming(&harness, false), "the engine was not ready during this recording");
    assert_eq!(
        *harness.events.engine_states.lock(),
        vec![EngineState::Loading, EngineState::Ready]
    );
    assert_everything_delivered_once(&harness, &engine);
}

/**
 * SOURCE OF TRUTH KEYWORDS: ready_mid_recording_e2e
 * The engine becomes ready while the person is still talking: the held
 * backlog drains first, newer audio queues behind it, nothing is lost.
 */
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_engine_becoming_ready_mid_recording_loses_nothing() {
    let Some(samples) = many_chunks_of_speech() else {
        eprintln!("skipped: could not synthesise speech");
        return;
    };
    let engine = Arc::new(WarmingEngine::new(Duration::from_millis(800)));
    let (harness, rx) =
        build(samples, Arc::clone(&engine) as Arc<dyn TranscriptionEngine>).expect("harness");
    harness.ctx.engine_announcer().spawn_prepare();

    run_session(&harness, rx, Duration::from_millis(2_500)).await;

    assert!(saw_warming(&harness, true), "it started warm-less");
    assert!(saw_warming(&harness, false), "Ready must clear the warming flag mid-recording");
    assert_everything_delivered_once(&harness, &engine);
}

/**
 * SOURCE OF TRUTH KEYWORDS: engine_failed_e2e
 * An engine that has failed is a real failure: the press is refused with the
 * engine's own reason, no microphone opens and no row is written.
 */
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_press_after_an_engine_failure_says_why_and_records_nothing() {
    let engine = Arc::new(WarmingEngine::new(Duration::ZERO));
    let (harness, rx) =
        build(vec![0.0; 16], Arc::clone(&engine) as Arc<dyn TranscriptionEngine>).expect("harness");
    let missing = AppError::new(
        ErrorCode::ModelMissing,
        "The transcription model has not been downloaded yet.",
    );
    harness
        .ctx
        .engine_announcer()
        .announce(EngineState::failed(&missing));

    run_session(&harness, rx, Duration::from_millis(200)).await;

    assert!(
        harness.events.states.lock().iter().any(|s| matches!(
            s,
            SessionState::Failed {
                code: ErrorCode::ModelMissing,
                ..
            }
        )),
        "the press must surface the engine's reason"
    );
    let rows = crate::services::sessions::list_sessions(&harness.db, 10, 0).expect("list");
    assert!(rows.is_empty(), "nothing was recorded, so nothing is in History");
}
