/*!
 * SOURCE OF TRUTH KEYWORDS: SystemAudioSource, SystemAudioSession,
 *   system_audio, ScreenCaptureKit, meeting_other_side, MURMUR_LIVE_SYSTEM_AUDIO
 * WHAT:  An AudioSource that captures what the Mac is PLAYING (the other side
 *        of a call) through ScreenCaptureKit, delivered exactly like the
 *        microphone: 16kHz mono f32 Samples, Level, and Lost.
 * WHY:   Same port, same events, same drain thread (adapters/cpal/drain.rs) as
 *        the microphone, so a meeting is two AudioSources and nothing
 *        downstream knows which is which. Requires macOS 13 (our minimum) and
 *        the Screen & System Audio Recording grant; without the grant `start`
 *        returns the permission error with its deep link before touching
 *        ScreenCaptureKit, so a missing grant never surfaces as an opaque
 *        framework failure.
 *
 *        It is never the dictation source: bootstrap builds it as
 *        Ports.system_audio, beside Ports.audio, for meeting mode to use.
 * WHERE: Built by bootstrap::build_ports; consumed by meetings (ticket #34).
 */

mod output;
mod stream;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use objc2::rc::Retained;
use objc2_screen_capture_kit::SCStream;

use crate::adapters::cpal::drain::{capture_ring, spawn_drain};
use crate::error::{AppError, AppResult};
use crate::ports::audio::{AudioSource, CaptureConfig, CaptureSession, SampleSender};
use crate::types::DeviceInfo;

use super::permissions::screen_recording_granted;
use output::SystemAudioOutput;
use stream::{close_stream, open_stream, Sendable, SYSTEM_AUDIO_FORMAT};

/// The one "device" this source has. Stable so a stored choice never dangles.
const SYSTEM_AUDIO_DEVICE_ID: &str = "system-audio";

pub struct SystemAudioSource;

impl SystemAudioSource {
    pub fn new() -> Self {
        Self
    }

    fn device() -> DeviceInfo {
        DeviceInfo {
            id: SYSTEM_AUDIO_DEVICE_ID.into(),
            name: "System audio".into(),
            is_default: true,
            sample_rate: SYSTEM_AUDIO_FORMAT.sample_rate,
            channels: SYSTEM_AUDIO_FORMAT.channels,
        }
    }
}

impl Default for SystemAudioSource {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioSource for SystemAudioSource {
    fn list_devices(&self) -> AppResult<Vec<DeviceInfo>> {
        Ok(vec![Self::device()])
    }

    fn default_device(&self) -> AppResult<DeviceInfo> {
        Ok(Self::device())
    }

    /// `config` is ignored: there is one system mix, and capture mode is a
    /// microphone pre-roll concept.
    fn start(
        &self,
        _config: &CaptureConfig,
        sink: SampleSender,
    ) -> AppResult<Box<dyn CaptureSession>> {
        if !screen_recording_granted() {
            return Err(AppError::screen_recording_denied());
        }

        let ring = capture_ring();
        let output = SystemAudioOutput::new(
            ring.producer,
            Arc::clone(&ring.overflowed),
            SYSTEM_AUDIO_FORMAT,
            sink.clone(),
        );

        let stop_flag = Arc::new(AtomicBool::new(false));
        // The drain is running before the stream starts, so the first buffer
        // is never waiting on a thread that does not exist yet.
        let drain = spawn_drain(
            "murmur-system-audio-drain",
            ring.consumer,
            ring.overflowed,
            Arc::clone(&stop_flag),
            SYSTEM_AUDIO_FORMAT.sample_rate,
            SYSTEM_AUDIO_FORMAT.channels,
            sink,
        )?;

        let mut session = SystemAudioSession {
            stream: None,
            output: Sendable(output),
            info: Self::device(),
            stop_flag,
            drain: Some(drain),
        };
        // On failure `session` drops here and its teardown joins the drain.
        let stream = open_stream(&session.output.0)?;
        session.stream = Some(Sendable(stream));
        Ok(Box::new(session))
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: SystemAudioSession
 * WHAT:  A running ScreenCaptureKit stream, the object it calls back into, and
 *        the drain thread.
 * WHY:   Mirrors CpalCaptureSession: one idempotent teardown shared by `stop`
 *        and Drop, stream stopped BEFORE the drain is joined so no buffer can
 *        arrive into a ring nobody reads. `output` is held because SCStream
 *        keeps its delegate weakly.
 * WHERE: Returned by SystemAudioSource::start.
 */
struct SystemAudioSession {
    stream: Option<Sendable<Retained<SCStream>>>,
    output: Sendable<Retained<SystemAudioOutput>>,
    info: DeviceInfo,
    stop_flag: Arc<AtomicBool>,
    drain: Option<std::thread::JoinHandle<()>>,
}

impl SystemAudioSession {
    fn teardown(&mut self) {
        if let Some(stream) = self.stream.take() {
            close_stream(&stream.0);
        }
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(drain) = self.drain.take() {
            if drain.join().is_err() {
                tracing::error!("the system audio drain thread panicked");
            }
        }
    }
}

impl Drop for SystemAudioSession {
    fn drop(&mut self) {
        if self.stream.is_some() || self.drain.is_some() {
            tracing::debug!("system audio session dropped without stop; releasing it");
            self.teardown();
        }
    }
}

impl CaptureSession for SystemAudioSession {
    fn device(&self) -> &DeviceInfo {
        &self.info
    }

    fn native_sample_rate(&self) -> u32 {
        SYSTEM_AUDIO_FORMAT.sample_rate
    }

    fn stop(self: Box<Self>) -> AppResult<()> {
        let mut this = self;
        this.teardown();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::ports::audio::CaptureEvent;
    use std::time::{Duration, Instant};

    #[test]
    fn the_one_device_describes_the_configured_format() -> AppResult<()> {
        let source = SystemAudioSource::new();
        let devices = source.list_devices()?;
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, source.default_device()?.id);
        assert_eq!(devices[0].sample_rate, 48_000);
        assert_eq!(devices[0].channels, 2);
        Ok(())
    }

    #[test]
    fn without_the_grant_start_is_the_permission_error() {
        if screen_recording_granted() {
            return; // Covered by the live test on a machine with the grant.
        }
        let (sink, _events) = tokio::sync::mpsc::channel(4);
        match SystemAudioSource::new().start(&CaptureConfig::default(), sink) {
            Ok(_) => panic!("started without Screen Recording"),
            Err(err) => assert_eq!(err.code, ErrorCode::ScreenRecordingDenied),
        }
    }

    /**
     * WHAT:  Captures three seconds of real system audio and asserts samples
     *        arrived, at 16kHz mono rates.
     * WHY:   The only proof the ScreenCaptureKit wiring works. Opt-in because
     *        it needs the Screen & System Audio Recording grant on whatever
     *        launched the test, and sound playing (e.g. `afplay` in a loop).
     * WHERE: MURMUR_LIVE_SYSTEM_AUDIO=1 cargo test live_system_audio -- --nocapture
     */
    #[test]
    fn live_system_audio_capture_delivers_samples() {
        if std::env::var("MURMUR_LIVE_SYSTEM_AUDIO").as_deref() != Ok("1") {
            return;
        }
        let (sink, mut events) = tokio::sync::mpsc::channel(1024);
        let session = SystemAudioSource::new()
            .start(&CaptureConfig::default(), sink)
            .expect("system audio starts — is Screen Recording granted to this terminal?");

        let (mut samples, mut peak) = (0_usize, 0.0_f32);
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            match events.try_recv() {
                Ok(CaptureEvent::Samples(chunk)) => samples += chunk.len(),
                Ok(CaptureEvent::Level(level)) => peak = peak.max(level.peak),
                Ok(CaptureEvent::Lost(err)) => panic!("system audio lost: {err:?}"),
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        session.stop().expect("stops");

        println!("system audio: {samples} samples at 16kHz in 3 s, peak {peak:.3}");
        assert!(samples > 0, "no system audio samples arrived");
        assert!(samples <= 3 * 16_000 + 4_000, "more than 16kHz mono worth of samples");
    }
}
