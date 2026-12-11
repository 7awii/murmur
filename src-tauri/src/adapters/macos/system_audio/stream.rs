/*!
 * SOURCE OF TRUTH KEYWORDS: SCShareableContent, SCContentFilter,
 *   SCStreamConfiguration, open_stream, close_stream, main_display_filter,
 *   SCK_TIMEOUT, SYSTEM_AUDIO_RATE
 * WHAT:  The ScreenCaptureKit calls: find the main display, configure an
 *        audio-first stream over it, start it, and stop it — each blocking on
 *        its completion handler with a timeout.
 * WHY:   ScreenCaptureKit has no audio-only stream on macOS 13: audio comes
 *        from a display (or window) capture. So the video half is made as
 *        cheap as the API allows — 2x2 pixels at one frame a second, no cursor
 *        — and its frames are ignored. `excludesCurrentProcessAudio` keeps
 *        Murmur's own feedback sounds out of the meeting.
 *
 *        Threads: every call here is asynchronous with its completion handler
 *        on a ScreenCaptureKit queue, never the main queue, so it is safe to
 *        block on the answer from any thread including a Tokio blocking task.
 *        Nothing here touches AppKit. The timeout exists because a completion
 *        handler that never runs (TCC dialog left open, daemon wedged) must not
 *        hang the caller forever.
 * WHERE: system_audio::SystemAudioSource::start and its session teardown.
 */

use std::sync::mpsc::sync_channel;
use std::time::Duration;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AllocAnyThread, Message};
use objc2_core_media::CMTime;
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCShareableContent, SCStream, SCStreamConfiguration,
    SCStreamDelegate, SCStreamOutput, SCStreamOutputType,
};

use crate::error::{AppError, AppResult, ErrorCode};

use super::output::{ExpectedFormat, SystemAudioOutput};

/// How long a ScreenCaptureKit completion handler may take before we give up.
const SCK_TIMEOUT: Duration = Duration::from_secs(5);

/// What we ask ScreenCaptureKit for. 48kHz stereo is its native mix and the
/// format it is documented to honour; the shared drain resamples to 16kHz mono.
pub(super) const SYSTEM_AUDIO_FORMAT: ExpectedFormat = ExpectedFormat {
    sample_rate: 48_000,
    channels: 2,
};

/**
 * SOURCE OF TRUTH KEYWORDS: Sendable
 * WHAT:  Moves a ScreenCaptureKit object across a thread boundary.
 * WHY:   The objc2 bindings do not mark SCK classes Send, but Apple documents
 *        them as usable from any thread; we only ever MOVE them (out of a
 *        completion handler, into a capture session), never share them
 *        concurrently.
 */
pub(super) struct Sendable<T>(pub T);
// SAFETY: see the WHY above — moved, never aliased across threads.
unsafe impl<T> Send for Sendable<T> {}

fn sck_error(message: &'static str, error: *mut NSError) -> AppError {
    let err = AppError::new(ErrorCode::AudioDeviceUnavailable, message);
    // SAFETY: a non-null NSError handed to a completion handler is valid for
    // the duration of the handler.
    match unsafe { error.as_ref() } {
        Some(error) => err.with_detail(error.localizedDescription()),
        None => err,
    }
}

fn timed_out(what: &str) -> AppError {
    AppError::new(
        ErrorCode::AudioDeviceUnavailable,
        "macOS did not answer in time when Murmur asked for system audio.",
    )
    .with_detail(format!("{what} timed out after {SCK_TIMEOUT:?}"))
}

/**
 * SOURCE OF TRUTH KEYWORDS: main_display_filter
 * WHAT:  A content filter for the whole main display, excluding no windows.
 * WHY:   The display is only the carrier for its audio; which display does not
 *        change what is heard, so the main one (or the first, headless) is used.
 */
fn main_display_filter() -> AppResult<Retained<SCContentFilter>> {
    let (tx, rx) = sync_channel::<AppResult<Sendable<Retained<SCDisplay>>>>(1);
    let handler = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        // SAFETY: a non-null content object is valid for the handler's duration.
        let result = match unsafe { content.as_ref() } {
            Some(content) => {
                let displays = unsafe { content.displays() };
                let main_id = core_graphics::display::CGDisplay::main().id;
                displays
                    .iter()
                    .find(|display| unsafe { display.displayID() } == main_id)
                    .or_else(|| displays.firstObject())
                    .map(|display| Sendable(display.retain()))
                    .ok_or_else(|| {
                        AppError::new(
                            ErrorCode::AudioDeviceUnavailable,
                            "Murmur found no display to capture system audio from.",
                        )
                    })
            }
            None => Err(sck_error("Murmur could not reach system audio.", error)),
        };
        let _ = tx.try_send(result);
    });

    // SAFETY: the handler is retained by the framework until it runs.
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&handler) };

    let display = rx
        .recv_timeout(SCK_TIMEOUT)
        .map_err(|_| timed_out("getShareableContent"))??;

    // SAFETY: a display from the shareable content, and an empty exclusion list.
    Ok(unsafe {
        SCContentFilter::initWithDisplay_excludingWindows(
            SCContentFilter::alloc(),
            &display.0,
            &NSArray::new(),
        )
    })
}

/**
 * SOURCE OF TRUTH KEYWORDS: system_audio_configuration, capturesAudio,
 *   excludesCurrentProcessAudio
 * WHAT:  Audio on at SYSTEM_AUDIO_FORMAT, Murmur's own audio excluded, video
 *        as small and as rare as the API allows.
 */
fn configuration() -> Retained<SCStreamConfiguration> {
    // SAFETY: plain property setters on a fresh configuration object.
    unsafe {
        let config = SCStreamConfiguration::new();
        config.setCapturesAudio(true);
        config.setExcludesCurrentProcessAudio(true);
        config.setSampleRate(SYSTEM_AUDIO_FORMAT.sample_rate as isize);
        config.setChannelCount(SYSTEM_AUDIO_FORMAT.channels as isize);
        config.setWidth(2);
        config.setHeight(2);
        config.setShowsCursor(false);
        config.setMinimumFrameInterval(CMTime::new(1, 1));
        config
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: open_stream
 * WHAT:  Builds, wires and starts a stream that delivers into `output`.
 * WHY:   `output` is registered for audio AND screen: with no screen output
 *        ScreenCaptureKit logs an error for every video frame it drops. The
 *        sample handler queue is our own serial queue, so the callback is never
 *        re-entered.
 */
pub(super) fn open_stream(output: &SystemAudioOutput) -> AppResult<Retained<SCStream>> {
    let filter = main_display_filter()?;
    let config = configuration();
    let queue = DispatchQueue::new("app.murmur.system-audio", None);

    let delegate: &ProtocolObject<dyn SCStreamDelegate> = ProtocolObject::from_ref(output);
    let stream_output: &ProtocolObject<dyn SCStreamOutput> = ProtocolObject::from_ref(output);

    // SAFETY: filter and configuration are fully built; the delegate is
    // retained by the capture session for the stream's whole life (SCStream
    // holds it weakly).
    let stream = unsafe {
        SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            &filter,
            &config,
            Some(delegate),
        )
    };

    for kind in [SCStreamOutputType::Audio, SCStreamOutputType::Screen] {
        // SAFETY: our serial queue outlives the registration (dispatch queues
        // are retained by the stream).
        unsafe { stream.addStreamOutput_type_sampleHandlerQueue_error(stream_output, kind, Some(&queue)) }
            .map_err(|error| {
                AppError::new(
                    ErrorCode::AudioDeviceUnavailable,
                    "Murmur could not listen to system audio.",
                )
                .with_detail(error.localizedDescription())
            })?;
    }

    let (tx, rx) = sync_channel::<AppResult<()>>(1);
    let handler = RcBlock::new(move |error: *mut NSError| {
        let result = if error.is_null() {
            Ok(())
        } else {
            Err(sck_error("Murmur could not start capturing system audio.", error))
        };
        let _ = tx.try_send(result);
    });
    // SAFETY: the handler is retained by the framework until it runs.
    unsafe { stream.startCaptureWithCompletionHandler(Some(&handler)) };
    rx.recv_timeout(SCK_TIMEOUT)
        .map_err(|_| timed_out("startCapture"))??;

    Ok(stream)
}

/**
 * SOURCE OF TRUTH KEYWORDS: close_stream
 * WHAT:  Stops a running stream and waits for ScreenCaptureKit to confirm.
 * WHY:   Waiting matters: the drain thread is joined after this, and it may only
 *        stop once no more buffers can arrive. A failed or late stop is logged,
 *        not returned — the caller is tearing down either way.
 */
pub(super) fn close_stream(stream: &SCStream) {
    let (tx, rx) = sync_channel::<Option<String>>(1);
    let handler = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: a non-null NSError is valid for the handler's duration.
        let detail = unsafe { error.as_ref() }.map(|error| error.localizedDescription().to_string());
        let _ = tx.try_send(detail);
    });
    // SAFETY: the handler is retained by the framework until it runs.
    unsafe { stream.stopCaptureWithCompletionHandler(Some(&handler)) };
    match rx.recv_timeout(SCK_TIMEOUT) {
        Ok(None) => {}
        Ok(Some(detail)) => tracing::warn!(%detail, "system audio stream stopped with an error"),
        Err(_) => tracing::warn!("system audio stream did not confirm stopping in time"),
    }
}
