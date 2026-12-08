/*!
 * SOURCE OF TRUTH KEYWORDS: EngineState, engine_readiness, warm_up, Loading,
 *   Ready, Failed, engine_state_changed, get_engine_state
 * WHAT:  Whether the transcription engine can decode right now: still loading,
 *        ready, or failed for a stated reason.
 * WHY:   Before this, readiness was only `TranscriptionEngine::is_ready()` — a
 *        bool nothing announced. The session actor had to ASK at the moment of
 *        the hotkey, and the only thing it could do with "not yet" was refuse
 *        the press: a red-ish pill, a failed History row, and a person told to
 *        try again on the first keypress of their life with the app.
 *
 *        A pushed three-way state is what lets an early press start recording
 *        and simply hold its audio until the engine is warm. `Failed` is kept
 *        distinct from `Loading` because the two need opposite answers:
 *        loading means "keep talking, your words are kept", failed means "this
 *        will not transcribe, and here is why" — holding audio for an engine
 *        that is never coming would just lose the words later and more quietly.
 * WHERE: Announced by session/engine_state.rs EngineAnnouncer (from bootstrap's warm-up thread
 *        and after an onboarding download); cached on AppState for
 *        `get_engine_state`; mirrored into the session machine as
 *        EngineReady / EngineFailed.
 */

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::{AppError, ErrorCode};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EngineState {
    /// The model is loading or being verified. Recording still works; decoding
    /// waits.
    Loading,
    /// `prepare` succeeded. Chunks may be decoded.
    Ready,
    /// The engine cannot decode — no model on disk, a corrupt file, a load
    /// error. Carries the reason exactly as the failure produced it.
    Failed { code: ErrorCode, message: String },
}

impl EngineState {
    /// The engine's own error, carried as state.
    pub fn failed(err: &AppError) -> Self {
        EngineState::Failed {
            code: err.code,
            message: err.message.clone(),
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self, EngineState::Ready)
    }

    /// The initial state for an engine whose `prepare` has not been announced:
    /// an engine that is already warm (a test fake, a re-built context) is
    /// Ready, anything else is still Loading.
    pub fn assume(engine_ready: bool) -> Self {
        if engine_ready {
            EngineState::Ready
        } else {
            EngineState::Loading
        }
    }

    /// The error a press should surface when the engine has failed.
    pub fn failure(&self) -> Option<AppError> {
        match self {
            EngineState::Failed { code, message } => {
                Some(AppError::new(*code, message.clone()).recoverable())
            }
            _ => None,
        }
    }
}
