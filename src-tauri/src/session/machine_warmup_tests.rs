/*!
 * SOURCE OF TRUTH KEYWORDS: machine_warmup_tests, warming, EngineReady,
 *   EngineFailed, queued_first_press, start_before_ready, stop_before_ready
 * WHAT:  The machine's half of the warm-up contract: a press before the engine
 *        is ready records (warming) instead of failing, Ready releases what was
 *        held, and a real engine failure still ends things with its reason.
 * WHY:   Split from machine.rs's own tests, which already run past a thousand
 *        lines. The bug these lock shut: an early press went
 *        Arming -> Failed(ENGINE_NOT_READY) and wrote a failed History row.
 * WHERE: Exercises session/machine.rs; the actor side is covered by
 *        e2e_tests/warm_up.rs.
 */

use crate::error::{AppError, ErrorCode};
use crate::types::{EngineState, SessionState};

use super::machine::{Effect, SessionEvent, SessionMachine};

fn loading() -> SessionMachine {
    SessionMachine::new(3_000)
}

fn recording_while_loading() -> SessionMachine {
    let mut m = loading();
    m.handle(SessionEvent::StartRequested).expect("start");
    m.handle(SessionEvent::ArmingComplete).expect("armed");
    m
}

fn missing_model() -> AppError {
    AppError::new(ErrorCode::ModelMissing, "The transcription model has not been downloaded yet.")
}

#[test]
fn a_press_before_the_engine_is_ready_records_and_says_warming() {
    let mut m = loading();
    let start = m.handle(SessionEvent::StartRequested).expect("an early press is legal");
    assert!(start.effects.contains(&Effect::StartCapture), "capture does not wait for the engine");
    assert!(matches!(m.state(), SessionState::Arming));

    m.handle(SessionEvent::ArmingComplete).expect("armed");
    assert_eq!(
        m.state(),
        &SessionState::Recording {
            elapsed_ms: 0,
            warming: true
        }
    );

    m.handle(SessionEvent::Tick {
        elapsed_ms: 700,
        remaining_ms: 0,
    })
    .expect("tick");
    assert_eq!(
        m.state(),
        &SessionState::Recording {
            elapsed_ms: 700,
            warming: true
        },
        "a tick must not lose the warming flag"
    );
}

#[test]
fn a_stop_before_ready_hands_off_and_writes_no_failure() {
    let mut m = recording_while_loading();
    let stop = m.handle(SessionEvent::StopRequested).expect("stop");

    assert!(matches!(m.state(), SessionState::Idle));
    assert!(stop
        .effects
        .iter()
        .any(|e| matches!(e, Effect::HandOffToDelivery { .. })));
    assert!(
        !stop
            .effects
            .iter()
            .any(|e| matches!(e, Effect::PersistOutcome { .. })),
        "an early press is not a failure and must not write a failed row"
    );
}

#[test]
fn ready_mid_recording_clears_warming_and_releases_held_audio() {
    let mut m = recording_while_loading();
    m.handle(SessionEvent::Tick {
        elapsed_ms: 1_200,
        remaining_ms: 0,
    })
    .expect("tick");

    let ready = m.handle(SessionEvent::EngineReady).expect("ready is always legal");
    assert_eq!(
        m.state(),
        &SessionState::Recording {
            elapsed_ms: 1_200,
            warming: false
        }
    );
    assert_eq!(ready.effects, vec![Effect::ReleaseHeldAudio, Effect::EmitState]);
    assert!(m.engine().is_ready());
}

#[test]
fn ready_while_idle_releases_a_stopped_recording_without_showing_anything() {
    let mut m = recording_while_loading();
    m.handle(SessionEvent::StopRequested).expect("stop");

    let ready = m.handle(SessionEvent::EngineReady).expect("ready");
    assert!(matches!(m.state(), SessionState::Idle));
    assert_eq!(ready.effects, vec![Effect::ReleaseHeldAudio]);

    // And the next press records without warming at all.
    m.handle(SessionEvent::StartRequested).expect("start");
    m.handle(SessionEvent::ArmingComplete).expect("armed");
    assert_eq!(
        m.state(),
        &SessionState::Recording {
            elapsed_ms: 0,
            warming: false
        }
    );
}

#[test]
fn a_second_escape_keeps_warming_until_ready() {
    let mut m = recording_while_loading();
    m.handle(SessionEvent::CancelArmed).expect("cancel armed");
    m.handle(SessionEvent::CancelAborted).expect("aborted");
    assert!(matches!(
        m.state(),
        SessionState::Recording { warming: true, .. }
    ));
}

#[test]
fn an_engine_failure_mid_recording_ends_it_with_the_engines_reason() {
    let mut m = recording_while_loading();
    let failed = m
        .handle(SessionEvent::EngineFailed(missing_model()))
        .expect("failure is always legal");

    assert_eq!(
        m.state(),
        &SessionState::Failed {
            code: ErrorCode::ModelMissing,
            message: "The transcription model has not been downloaded yet.".into()
        }
    );
    let stop_at = failed.effects.iter().position(|e| *e == Effect::StopCapture);
    let drop_at = failed.effects.iter().position(|e| *e == Effect::DropHeldAudio);
    assert!(stop_at.is_some() && drop_at.is_some(), "{:?}", failed.effects);
    assert!(
        failed
            .effects
            .iter()
            .any(|e| matches!(e, Effect::PersistOutcome { .. })),
        "a real engine failure is a real failure, and History says so"
    );
}

#[test]
fn a_press_after_the_engine_failed_is_refused_with_no_row_and_no_microphone() {
    let mut m = loading();
    m.handle(SessionEvent::EngineFailed(missing_model()))
        .expect("failure while idle");
    assert!(matches!(m.state(), SessionState::Idle));

    let press = m.handle(SessionEvent::StartRequested).expect("press");
    assert!(matches!(
        m.state(),
        SessionState::Failed {
            code: ErrorCode::ModelMissing,
            ..
        }
    ));
    assert_eq!(press.effects, vec![Effect::EmitState]);
    assert!(m.session_id().is_none(), "no recording, so no row to refer to");

    m.handle(SessionEvent::Reset).expect("the failure dismisses");
    assert!(matches!(m.state(), SessionState::Idle));
}

#[test]
fn engine_failure_while_arming_fails_once_the_device_opens() {
    let mut m = loading();
    m.handle(SessionEvent::StartRequested).expect("start");
    m.handle(SessionEvent::EngineFailed(missing_model()))
        .expect("legal while arming");
    assert!(matches!(m.state(), SessionState::Arming));

    let armed = m.handle(SessionEvent::ArmingComplete).expect("armed");
    assert!(matches!(m.state(), SessionState::Failed { .. }));
    assert_eq!(armed.effects.first(), Some(&Effect::StopCapture));
}

#[test]
fn engine_facts_are_legal_in_every_state() {
    let mut m = recording_while_loading();
    m.handle(SessionEvent::CancelArmed).expect("cancel armed");
    m.handle(SessionEvent::EngineReady)
        .expect("ready during the countdown");
    assert!(matches!(m.state(), SessionState::CancelPending { .. }));

    let mut seeded = loading();
    seeded.set_engine_state(EngineState::Ready);
    seeded
        .handle(SessionEvent::EngineReady)
        .expect("a repeated Ready is harmless");
    assert!(seeded.engine().is_ready());
}
