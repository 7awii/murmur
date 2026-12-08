/*!
 * SOURCE OF TRUTH KEYWORDS: EngineAnnouncer, announce, prepare_and_announce,
 *   spawn_prepare, engine_state, EngineReady, EngineFailed,
 *   re_prepare_after_download
 * WHAT:  The one place the engine's readiness is announced: it updates the
 *        AppState cache, pushes EngineStateChanged, and tells the session
 *        machine (EngineReady / EngineFailed) — in that order, every time.
 * WHY:   Three listeners need the same fact, and announcing it from one
 *        function is what stops them disagreeing. The cache is written FIRST
 *        so the actor's reconcile-on-press (SessionActor::sync_engine_state)
 *        can never read an older state than the event it is about to receive.
 *
 *        It works on an EngineAnnouncer — exactly the ports it needs, handed
 *        out by SessionContext::engine_announcer — rather than on the context
 *        itself, the same way LiveText does, so this domain file never imports
 *        the boundary. The machine is reached through `notify` (a `try_send`
 *        on the actor's inbox) for the same reason: SessionHandle lives in
 *        ipc/context.rs. `try_send`, because this runs on plain threads and in
 *        async code alike, and `blocking_send` panics inside a runtime. A full
 *        inbox cannot strand a recording: the actor re-reads the cache on the
 *        next press, and a stopped recording's warm-up wait is bounded.
 * WHERE: Called by bootstrap::prepare_engine and ipc/commands/models.rs
 *        download_model; the e2e warm-up tests drive it directly.
 */

use std::sync::Arc;

use parking_lot::Mutex;

use crate::error::{AppError, AppResult};
use crate::ports::{EventSink, TranscriptionEngine};
use crate::types::EngineState;

use super::machine::SessionEvent;

/**
 * SOURCE OF TRUTH KEYWORDS: EngineAnnouncer
 * WHAT:  What announcing engine readiness needs: the engine, the event sink,
 *        the shared engine-state cache and a way to tell the session actor.
 * WHY:   Owned (Arcs), not borrowed like LiveText, because spawn_prepare moves
 *        it onto its own thread for the length of a model load.
 * WHERE: Built by SessionContext::engine_announcer in ipc/context.rs.
 */
#[derive(Clone)]
pub struct EngineAnnouncer {
    pub engine: Arc<dyn TranscriptionEngine>,
    pub events: Arc<dyn EventSink>,
    pub cache: Arc<Mutex<EngineState>>,
    /// Delivers an event to the session actor without blocking; false if the
    /// inbox was full or gone.
    pub notify: Arc<dyn Fn(SessionEvent) -> bool + Send + Sync>,
}

impl EngineAnnouncer {
    /// Publishes one engine state to the cache, the windows and the machine.
    pub fn announce(&self, state: EngineState) {
        *self.cache.lock() = state.clone();
        self.events.engine_state_changed(&state);

        let event = match &state {
            EngineState::Loading => return,
            EngineState::Ready => SessionEvent::EngineReady,
            EngineState::Failed { code, message } => {
                SessionEvent::EngineFailed(AppError::new(*code, message.clone()).recoverable())
            }
        };
        if !(self.notify)(event) {
            tracing::warn!(?state, "the session inbox was full; the next press will reconcile");
        }
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: prepare_and_announce
     * WHAT:  Announces Loading, runs `prepare`, announces Ready or Failed.
     * WHY:   BLOCKING — `prepare` is a model load. Call it from a dedicated
     *        thread only (see spawn_prepare), never from the tokio runtime.
     * WHERE: bootstrap's warm-up thread, and spawn_prepare.
     */
    pub fn prepare_and_announce(&self) -> AppResult<()> {
        self.announce(EngineState::Loading);
        match self.engine.prepare() {
            Ok(()) => {
                self.announce(EngineState::Ready);
                Ok(())
            }
            Err(err) => {
                self.announce(EngineState::failed(&err));
                Err(err)
            }
        }
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: spawn_prepare, re_prepare_after_download
     * WHAT:  Runs prepare_and_announce on its own thread, if the engine is not
     *        already warm.
     * WHY:   The engine's model path is fixed at launch, so a first run that
     *        had no model on disk could never become ready: bootstrap's warm-up
     *        had already given up, and nothing prepared again after
     *        onboarding's download — dictation stayed dead until a restart.
     * WHERE: download_model, once the active model is verified on disk.
     */
    pub fn spawn_prepare(self) {
        if self.engine.is_ready() {
            self.announce(EngineState::Ready);
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("murmur-engine-prepare".into())
            .spawn(move || {
                if let Err(err) = self.prepare_and_announce() {
                    tracing::warn!(error = %err, "the engine could not be prepared");
                }
            });
        if let Err(err) = spawned {
            tracing::error!(error = %err, "could not spawn the engine prepare thread");
        }
    }
}
