/*!
 * SOURCE OF TRUTH KEYWORDS: DeliveryWorker, PendingDelivery, FinishedRecording,
 *   run_delivery_worker, ordered_delivery, background_delivery, record_paste,
 *   voice_command_dispatch
 * WHAT:  Everything that happens to a recording AFTER the user has stopped
 *        talking: the trailing decode, enhancement, the paste, the History row.
 * WHY:   This module exists so that none of it happens while the user is
 *        waiting. Capture and delivery used to be one state machine, which
 *        meant the person was held at the machine's pace — the pill stayed on
 *        screen for as long as the model took, and the next recording was
 *        refused until the previous one had finished pasting. Splitting them at
 *        the stop boundary is what makes the app feel immediate: the FSM is
 *        back at Idle before the tail has even been submitted.
 *
 *        DELIVERIES ARE SEQUENTIAL, and that is the second reason this is a
 *        module rather than a detached task per recording. If two recordings
 *        are in flight, their text MUST arrive in the order it was spoken —
 *        dictate a sentence, dictate the next, and getting them back reversed
 *        is worse than waiting. A single consumer reading one channel gives
 *        that ordering by construction, with no locking and nothing to reason
 *        about. Spawning a task per delivery would have been simpler to write
 *        and would have raced two pastes into the same text field.
 *
 *        It also means a slow decode delays only the deliveries behind it,
 *        never the microphone.
 * WHERE: Fed by SessionActor when a recording finishes; runs as one task
 *        spawned alongside the actor.
 */

use std::sync::Arc;
use std::time::Instant;

use tokio::sync::mpsc;

use crate::error::AppError;
use crate::ipc::context::SessionContext;
use crate::pipeline::assembler::Assembler;
use crate::ports::injector::InjectionRequest;
use crate::session::machine::SessionEvent;
use crate::session::delivery_record::{persist, Outcome};
use crate::session::live_transcript;
use crate::session::settings_view::SessionSettings;
use crate::session::voice_commands;
use crate::telemetry::latency::LatencyRecorder;
use crate::types::{
    DeliveryKind, LanguageCode, LatencyStage, SessionId,
};

/**
 * SOURCE OF TRUTH KEYWORDS: PendingDelivery
 * WHAT:  A recording whose capture has ended but whose trailing fragment is
 *        still being decoded.
 * WHY:   Held by the actor, keyed by session id, because decode results arrive
 *        on one shared channel and have to be routed back to the recording they
 *        belong to. Before deliveries could overlap there was only ever one
 *        candidate and the actor's own fields were enough; now a result can
 *        arrive for a recording that ended two recordings ago.
 * WHERE: Created by SessionActor on HandOffToDelivery; becomes a
 *        FinishedRecording when its tail decodes.
 */
pub struct PendingDelivery {
    pub session_id: SessionId,
    pub assembler: Assembler,
    pub settings: SessionSettings,
    pub detected_language: Option<LanguageCode>,
    pub latency: Arc<LatencyRecorder>,
    /// Wall clock from the start of capture, for the History row's duration.
    pub started_at: Option<Instant>,
    /// From the stop keypress, for the "stop to pasted" metric.
    pub finalize_started: Option<Instant>,
    /**
     * True when the microphone produced pure digital silence for the whole
     * recording. Carried rather than recomputed because the chunker that
     * measured it has already been reset for the next recording.
     */
    pub heard_nothing_at_all: bool,
    pub peak_amplitude: f32,
    /// The app the words are pasted back into, chosen at the start
    /// (session/target.rs).
    pub target: Option<crate::ports::FrontmostApp>,
}

/// A recording with everything decoded, queued for its turn to be delivered.
pub struct FinishedRecording {
    pub pending: PendingDelivery,
}

/**
 * SOURCE OF TRUTH KEYWORDS: run_delivery_worker
 * WHAT:  The single sequential consumer. Reads finished recordings in the order
 *        they finished and delivers them one at a time.
 * WHY:   See the module WHY — ordering is the reason this is one task and not
 *        one task each. It awaits each delivery fully before taking the next,
 *        so two pastes can never interleave into the same field.
 * WHERE: Spawned once by bootstrap, alongside the session actor.
 */
pub async fn run_delivery_worker(ctx: SessionContext, mut rx: mpsc::Receiver<FinishedRecording>) {
    while let Some(job) = rx.recv().await {
        deliver(&ctx, job.pending).await;
    }
    tracing::info!("delivery worker stopped");
}

/**
 * SOURCE OF TRUTH KEYWORDS: deliver, background_failure
 * WHAT:  Turns one finished recording into pasted text and a History row.
 * WHY:   Failures here are reported very differently from capture failures,
 *        and the difference is the point of the split. This runs while the user
 *        may already be recording again, so it must never take the screen. It
 *        asks the FSM to show something only when nothing is in progress; the
 *        row and the log carry it otherwise.
 * WHERE: Called only by run_delivery_worker, one at a time.
 */
async fn deliver(ctx: &SessionContext, pending: PendingDelivery) {
    let PendingDelivery {
        session_id,
        assembler,
        settings,
        detected_language,
        latency,
        started_at,
        finalize_started,
        heard_nothing_at_all,
        peak_amplitude,
        target,
    } = pending;

    let raw = {
        let _timer = latency.stage_timer(LatencyStage::Assemble);
        assembler.finish()
    };

    if raw.trim().is_empty() {
        // An empty transcript has two very different causes and they must not
        // be reported the same way. Pure digital silence means the capture path
        // is broken and the user has to be told; saying nothing means they said
        // nothing, which is not a complaint worth making.
        if heard_nothing_at_all {
            tracing::warn!(
                peak_amplitude,
                "the microphone delivered no signal for the whole session"
            );
            report_failure(ctx, AppError::microphone_silent()).await;
            persist(
                &ctx.db,
                &session_id,
                &latency,
                Outcome::failed(AppError::microphone_silent()),
                started_at,
                None,
            );
            ctx.live_text().publish_discarded(&session_id);
            return;
        }

        persist(
            &ctx.db,
            &session_id,
            &latency,
            Outcome::nothing_said(),
            started_at,
            None,
        );
        ctx.live_text().publish_discarded(&session_id);
        return;
    }

    let language = live_transcript::resolve_language(&assembler, detected_language.as_ref());

    let final_text = {
        let _timer = latency.stage_timer(LatencyStage::Enhance);
        ctx.live_text().render_text(&raw, &settings, language.clone())
    };

    // A whole dictation that is "delete that" / "undo" acts on the previous
    // paste and is never pasted itself. Matched on the raw words, before the
    // correction rules can treat "scratch that" as a cue. Gated by the same
    // setting as the other spoken commands.
    if let Some(command) = settings
        .spoken_commands
        .then(|| voice_commands::detect_command(&raw))
        .flatten()
    {
        if let Err(notice) = voice_commands::run_session_command(&ctx.command_view(), command) {
            tracing::info!(reason = %notice.message, "voice command not carried out");
            report_failure(ctx, notice).await;
        }
        persist(
            &ctx.db,
            &session_id,
            &latency,
            Outcome::delivered(DeliveryKind::Command),
            started_at,
            Some((raw, final_text.clone(), language.clone())),
        );
        ctx.live_text().publish_final(&session_id, final_text, language);
        return;
    }

    // Review before paste: nothing is pasted. The row is written Pending and
    // the chat shows the dictation with Insert / Copy / Discard (review.rs).
    if settings.review_before_paste {
        persist(
            &ctx.db,
            &session_id,
            &latency,
            Outcome::delivered(DeliveryKind::Pending),
            started_at,
            Some((raw, final_text.clone(), language.clone())),
        );
        ctx.live_text().publish_final(&session_id, final_text, language);
        return;
    }

    let paste_target = target.clone();

    let outcome = {
        let _timer = latency.stage_timer(LatencyStage::Inject);
        ctx.ports.injector.deliver(&InjectionRequest {
            text: final_text.clone(),
            auto_paste: settings.auto_paste,
            restore_clipboard: settings.restore_clipboard,
            paste_delay_ms: settings.paste_delay_ms,
            clipboard_restore_delay_ms: settings.clipboard_restore_delay_ms,
            target,
        })
    };

    let delivery = match outcome {
        Ok(outcome) => {
            if let Some(reason) = &outcome.reason {
                tracing::info!(reason, "delivery degraded to clipboard only");
            }
            latency.record(LatencyStage::ClipboardWrite, outcome.clipboard_write_ms);
            outcome.delivery
        }
        Err(err) => {
            tracing::warn!(error = %err, "delivery failed");
            report_failure(ctx, err).await;
            DeliveryKind::None
        }
    };

    // "Stop to pasted" — the headline number, and the only stage that spans
    // from a keypress to text on screen. Recorded here because this is the
    // moment it ends.
    if let Some(started) = finalize_started {
        latency.record(
            LatencyStage::TotalFinalize,
            started.elapsed().as_secs_f64() * 1000.0,
        );
    }

    // Only a real paste into a known app can be taken back by "delete that".
    if let (DeliveryKind::Pasted, Some(app)) = (delivery, paste_target) {
        ctx.ledger.record_pasted_text(&session_id, &app, &final_text);
    }

    let word_count = final_text.split_whitespace().count() as u32;
    ctx.ports.events.transcript_delivered(word_count, delivery);

    // NO SOUND HERE, deliberately. The stop chime plays the instant capture
    // ends, in the actor's emit_state — see FeedbackSound::Stop. Delivery can
    // land a second or two later, and a confirmation that arrives after the
    // thing it confirms is not a confirmation. A second chime at paste time
    // would be worse than the bug it replaced.

    persist(
        &ctx.db,
        &session_id,
        &latency,
        Outcome::delivered(delivery),
        started_at,
        Some((raw, final_text.clone(), language.clone())),
    );
    // After persist, not before: the conversation feed links a final message
    // to this History row instead of copying its words, so the row has to
    // exist by the time anyone hears the session ended (conversation/feed.rs).
    ctx.live_text().publish_final(&session_id, final_text, language);
}

/**
 * SOURCE OF TRUTH KEYWORDS: report_failure, never_interrupt_a_recording
 * WHAT:  Surfaces a background failure on the pill, but only when the pill is
 *        free.
 * WHY:   The whole reason delivery moved to the background is that the user
 *        carries on. Taking the screen to report a recording they finished ten
 *        seconds ago — while they are speaking into the next one — would undo
 *        that. The FSM refuses the event unless it is Idle, so this is a hint
 *        rather than a command, and it is deliberately not retried.
 * WHERE: Called from deliver on the two failure paths.
 */
async fn report_failure(ctx: &SessionContext, err: AppError) {
    let _ = ctx.session.send(SessionEvent::DeliveryFailed(err)).await;
}
