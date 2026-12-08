/*!
 * SOURCE OF TRUTH KEYWORDS: SlowEngine, slow_decode_e2e, interior_decode_dropped,
 *   decodes_in_flight, silent_tail, intel_mac_empty_paste
 * WHAT:  End-to-end tests that drive the real session actor with an engine
 *        slower than the person speaking it.
 * WHY:   The whisper-backed suite in the parent module runs on an M-series
 *        machine where a chunk decodes in ~100ms, so a stop can never overtake
 *        a decode there. On an Intel Mac one chunk takes longer than it took to
 *        say, and a recording that ended on a pause was delivered EMPTY: the
 *        stop had no tail to wait for, finished at once, and the interior chunk
 *        that held every word came back to nothing and was dropped. Only a
 *        deliberately slow engine reproduces that on a fast machine.
 *
 *        The engine is faked here, unlike the parent module, because the bug is
 *        about TIMING, not recognition — and a fake needs no model download, so
 *        this runs on a clean checkout instead of skipping.
 * WHERE: Child of session/e2e_tests.rs, reusing its harness. Guards
 *        SessionActor::in_flight and hand_off_to_delivery.
 */

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use crate::error::AppResult;
use crate::ports::engine::TranscribeRequest;
use crate::ports::TranscriptionEngine;
use crate::types::{
    AudioChunk, ChunkKind, EngineCapabilities, EngineId, LanguageSupport, TranscriptSegment,
    TARGET_SAMPLE_RATE,
};

use super::{build, run_session};

/**
 * SOURCE OF TRUTH KEYWORDS: SlowEngine, scripted_phrases
 * WHAT:  An engine that returns one scripted segment per chunk after `delay`:
 *        the Nth decode answers `phrases[N % len]`.
 * WHY:   Stands in for whisper on a machine whose realtime factor is below
 *        one — the measured 0.38–0.77 on an i9 MacBook Pro. Scripted rather
 *        than fixed so the live-transcript tests can tell which decode an event
 *        came from; a test that only needs words passes one phrase.
 * WHERE: Used here and by the sibling live_transcript tests.
 */
pub(super) struct SlowEngine {
    pub(super) delay: Duration,
    pub(super) phrases: &'static [&'static str],
    /// The kind of every chunk decoded, so a test can prove its scenario
    /// actually happened rather than passing because it never did.
    pub(super) seen: Mutex<Vec<ChunkKind>>,
}

impl SlowEngine {
    pub(super) fn new(delay: Duration, phrases: &'static [&'static str]) -> Self {
        Self {
            delay,
            phrases,
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl TranscriptionEngine for SlowEngine {
    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities {
            id: EngineId("slow-fake".into()),
            display_name: "Slow fake".into(),
            languages: LanguageSupport::All,
            features: vec![],
            realtime_factor: 0.5,
            slow_hardware: true,
            requires_download: false,
            runs_offline: true,
        }
    }
    fn prepare(&self) -> AppResult<()> {
        Ok(())
    }
    fn is_ready(&self) -> bool {
        true
    }
    fn transcribe(
        &self,
        chunk: &AudioChunk,
        _request: &TranscribeRequest,
    ) -> AppResult<Vec<TranscriptSegment>> {
        let decoded = {
            let mut seen = self.seen.lock();
            seen.push(chunk.kind);
            seen.len() - 1
        };
        std::thread::sleep(self.delay);
        let phrase = self
            .phrases
            .get(decoded % self.phrases.len().max(1))
            .copied()
            .unwrap_or_default();
        Ok(vec![TranscriptSegment {
            text: phrase.into(),
            start_ms: chunk.start_ms,
            end_ms: chunk.end_ms,
            language: None,
            language_settled: false,
        }])
    }
}

/// Speech for exactly the chunker's minimum length, then a long silence: the
/// interior chunk closes on that silence and leaves nothing speech-bearing
/// behind, so the stop has no tail to decode.
fn speech_then_pause() -> Option<Vec<f32>> {
    let sentence = crate::testing::synthesise_speech(
        "I am dictating a long thought and then I pause before I let go of the key.",
        "slow-engine",
    )?;
    let speech_len = TARGET_SAMPLE_RATE as usize * 8;
    let mut samples: Vec<f32> = sentence.iter().copied().cycle().take(speech_len).collect();
    samples.extend(std::iter::repeat_n(0.0_f32, TARGET_SAMPLE_RATE as usize * 3));
    Some(samples)
}

/**
 * SOURCE OF TRUTH KEYWORDS: a_pause_before_stop_keeps_the_words
 * WHAT:  Speak, pause, stop while the only chunk is still decoding: its words
 *        must still be delivered and stored.
 * WHY:   The regression for the Intel-Mac empty paste. Before the fix this
 *        delivered nothing and stored an empty "delivered" row.
 */
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pause_before_stop_keeps_the_words_still_decoding() {
    let Some(samples) = speech_then_pause() else {
        eprintln!("skipped: could not synthesise speech");
        return;
    };
    let engine = Arc::new(SlowEngine::new(
        Duration::from_secs(5),
        &["Every word I said before the pause."],
    ));

    let (harness, rx) =
        build(samples, Arc::clone(&engine) as Arc<dyn TranscriptionEngine>).expect("harness");
    // Long enough for the actor to drain all the replayed audio (so the chunk
    // has closed), short enough that the stop lands while it is still decoding
    // — and the decode still returns inside the default finalize timeout.
    run_session(&harness, rx, Duration::from_secs(3)).await;

    assert_eq!(
        *engine.seen.lock(),
        vec![ChunkKind::Interior],
        "the fixture must yield one interior chunk and no tail, or this test proves nothing"
    );

    let delivered = harness.injector.delivered.lock().clone();
    assert!(
        delivered
            .as_deref()
            .is_some_and(|text| text.to_lowercase().contains("before the pause")),
        "the interior chunk's words were dropped because the stop did not wait for them: {delivered:?}"
    );

    let rows = crate::services::sessions::list_sessions(&harness.db, 10, 0).expect("list");
    assert_eq!(rows.len(), 1, "exactly one session should be recorded");
    assert!(
        rows[0].final_text.as_deref().is_some_and(|t| !t.trim().is_empty()),
        "history stored an empty transcript for a recording that had words"
    );
}
