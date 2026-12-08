/*!
 * SOURCE OF TRUTH KEYWORDS: detect_language, lang_detect, stale_audio_ctx,
 *   exp_n_audio_ctx, DETECTION_SETUP_MS, detection_encoder_context
 * WHAT:  Runs whisper's language detector on one chunk with a KNOWN encoder
 *        context and judges the scores among the candidates.
 * WHY:   whisper.cpp's detector (`lang_detect`, and the one inside `full()`)
 *        runs the encoder with the state's `exp_n_audio_ctx` — which is only
 *        ever set by `full()`, so it holds whatever the PREVIOUS decode on this
 *        pooled state used. On an Intel Mac every decode shrinks the context
 *        to its own chunk (DecodeProfile::for_chunk), so a recording's first
 *        detection scored its audio through a context sized for some earlier,
 *        unrelated fragment: truncated, or padded far past the speech. That is
 *        where English came back as "ar".
 *        There is no API to set the context directly, so a `full()` call with
 *        a 100ms duration does it: whisper.cpp computes the mel, sets
 *        `exp_n_audio_ctx` from the params, and its main loop exits before the
 *        first encode because `seek + 10 frames >= seek_end`. It costs one mel
 *        computation — which `lang_detect` needed anyway. The live test
 *        `detection_does_not_depend_on_the_previous_decode` pins this
 *        behaviour; if a whisper.cpp upgrade changes it, that test goes red.
 * WHERE: adapters/whisper/engine.rs::transcribe, for Auto and AutoAmong.
 */

use std::ffi::c_int;

use whisper_rs::WhisperState;

use super::language::judge_among;
use super::params::{build_full_params, DecodeProfile};
use crate::types::{LanguageCode, LanguageVerdict};

/// Short enough that whisper.cpp's main loop exits before encoding (it stops
/// when fewer than 10 mel frames remain), long enough to pass its own
/// "input is too short" guard, which returns BEFORE the context is set.
const DETECTION_SETUP_MS: c_int = 100;

/// Any concrete language: it only stops the setup call from running its own
/// detection over the stale context. Nothing is decoded with it.
const SETUP_LANGUAGE: &str = "en";

/**
 * WHAT:  The verdict for this chunk among `candidates`, or None to let whisper
 *        decode unpinned (detection failed, or no candidate is known).
 * WHY:   The encoder context is the one this chunk's own decode will use, so
 *        detection and decode see the audio through the same window.
 */
pub fn detect_language(
    state: &mut WhisperState,
    samples: &[f32],
    profile: DecodeProfile,
    candidates: &[LanguageCode],
    n_threads: c_int,
) -> Option<LanguageVerdict> {
    let mut setup = build_full_params(
        profile,
        samples.len(),
        Some(SETUP_LANGUAGE),
        None,
        // Setup never decodes text, so the output choice is irrelevant here.
        false,
        n_threads,
    );
    setup.set_duration_ms(DETECTION_SETUP_MS);

    let threads = usize::try_from(n_threads).unwrap_or(1).max(1);
    let scored = state
        .full(setup, samples)
        .and_then(|()| state.lang_detect(0, threads));
    match scored {
        Ok((_, probabilities)) => judge_among(&probabilities, candidates),
        Err(err) => {
            tracing::warn!(?err, "language detection failed; letting whisper detect");
            None
        }
    }
}
