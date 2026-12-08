/*!
 * SOURCE OF TRUTH KEYWORDS: delivery_record, persist, Outcome,
 *   persist_capture_failure, finalize_row, session_metrics
 * WHAT:  Writes a finished recording's terminal History row and its latency
 *        samples, whatever became of it — delivered, a voice command, nothing
 *        said, or failed.
 * WHY:   Split from delivery.rs so the worker stays about sequencing and this
 *        stays about the row. It takes the Database, not a SessionContext, so
 *        it needs nothing from ipc/ (layering.rs).
 * WHERE: session/delivery.rs (every exit of deliver) and session/actor.rs
 *        (capture-side failures).
 */

use std::time::Instant;

use crate::db::Database;
use crate::error::AppError;
use crate::services;
use crate::telemetry::latency::{now_ms, LatencyRecorder};
use crate::types::{DeliveryKind, LanguageCode, SessionId, SessionOutcome};

/**
 * SOURCE OF TRUTH KEYWORDS: persist_capture_failure
 * WHAT:  Writes the terminal row for a session that never reached delivery —
 *        the microphone was refused, the engine was not ready, the recording
 *        was abandoned before any audio was captured.
 * WHY:   These rows still belong in History. A failure that leaves no trace is
 *        a failure the user cannot report and we cannot diagnose, and "nothing
 *        appeared and nothing was written down" is the single worst outcome
 *        this app has.
 * WHERE: Called by the actor on the PersistOutcome effect, which now only
 *        fires for capture-side failures.
 */
pub fn persist_capture_failure(
    db: &Database,
    session_id: &SessionId,
    latency: &LatencyRecorder,
    code: crate::error::ErrorCode,
    message: String,
    started_at: Option<Instant>,
) {
    persist(
        db,
        session_id,
        latency,
        Outcome {
            outcome: SessionOutcome::Failed,
            delivery: DeliveryKind::None,
            error_code: Some(format!("{code:?}")),
            error_message: Some(message),
        },
        started_at,
        None,
    );
}

/// The three shapes a finished recording can take in History.
pub(super) struct Outcome {
    outcome: SessionOutcome,
    delivery: DeliveryKind,
    error_code: Option<String>,
    error_message: Option<String>,
}

impl Outcome {
    pub(super) fn delivered(delivery: DeliveryKind) -> Self {
        Self {
            outcome: SessionOutcome::Delivered,
            delivery,
            error_code: None,
            error_message: None,
        }
    }

    pub(super) fn nothing_said() -> Self {
        Self {
            outcome: SessionOutcome::Delivered,
            delivery: DeliveryKind::None,
            error_code: None,
            error_message: None,
        }
    }

    pub(super) fn failed(err: AppError) -> Self {
        Self {
            outcome: SessionOutcome::Failed,
            delivery: DeliveryKind::None,
            error_code: Some(format!("{:?}", err.code)),
            error_message: Some(err.message),
        }
    }
}

/**
 * WHAT:  Writes the terminal row and the session's latency samples.
 * WHY:   Every exit from `deliver` goes through here, including the ones that
 *        deliver nothing. A recording that produced no text is still a
 *        recording that happened, and History that quietly omits it is History
 *        the user cannot trust.
 */
pub(super) fn persist(
    db: &Database,
    session_id: &SessionId,
    latency: &LatencyRecorder,
    outcome: Outcome,
    started_at: Option<Instant>,
    text: Option<(String, String, Option<LanguageCode>)>,
) {
    let duration_ms = started_at
        .map(|start| start.elapsed().as_millis() as i64)
        .unwrap_or_default();

    let (raw_text, final_text, language) = match text {
        Some((raw, final_text, language)) => (
            Some(raw),
            Some(final_text),
            language.map(|l| l.as_str().to_string()),
        ),
        None => (None, None, None),
    };

    let word_count = final_text
        .as_ref()
        .map(|text| text.split_whitespace().count() as i64);

    let result = services::sessions::SessionResult {
        ended_at: now_ms(),
        outcome: outcome.outcome,
        duration_ms,
        language,
        raw_text,
        final_text,
        word_count,
        delivery: outcome.delivery,
        error_code: outcome.error_code,
        error_message: outcome.error_message,
    };

    if let Err(err) = services::sessions::finalize_session(db, session_id, &result) {
        tracing::error!(error = %err, "could not persist the session outcome");
    }

    let samples = latency.take_samples();
    if !samples.is_empty() {
        if let Err(err) =
            services::metrics::record_metrics(db, session_id, &samples, now_ms())
        {
            tracing::warn!(error = %err, "could not record session metrics");
        }
    }
}
