/*!
 * SOURCE OF TRUTH KEYWORDS: SystemAudioOutput, SCStreamOutput, SCStreamDelegate,
 *   didOutputSampleBuffer, didStopWithError, interleave_planar, read_audio,
 *   AudioBufferList, CMSampleBuffer
 * WHAT:  The Objective-C object ScreenCaptureKit calls back into: it copies
 *        each audio CMSampleBuffer into the capture ring as interleaved f32,
 *        and reports a stream that stopped on its own as CaptureEvent::Lost.
 * WHY:   Same rule as the microphone callback (see adapters/cpal/source.rs):
 *        the callback only copies. Sample buffers arrive on our own serial
 *        dispatch queue rather than a CoreAudio realtime thread, but a slow
 *        callback still makes ScreenCaptureKit drop buffers, and a dropped
 *        buffer of the other side of a meeting is a missing sentence. So no
 *        allocation, no logging, and a `try_lock` that never waits (the queue
 *        is serial, so it is never contended; failing it is counted as an
 *        overflow rather than blocking).
 *
 *        The format is CHECKED on every buffer against what we configured,
 *        because the drain thread's resampler was built for that format and a
 *        silent mismatch would be wrong-speed audio — an accuracy problem that
 *        looks like a model problem. A mismatch ends the capture as Lost.
 * WHERE: Built by system_audio::SystemAudioSource::start; registered as both
 *        the stream's delegate and its audio (and screen) output.
 */

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_core_audio_types::{
    kAudioFormatFlagIsFloat, kAudioFormatFlagIsNonInterleaved, kAudioFormatLinearPCM,
    AudioBuffer, AudioBufferList,
};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMAudioFormatDescriptionGetStreamBasicDescription, CMBlockBuffer, CMSampleBuffer};
use objc2_foundation::NSError;
use objc2_screen_capture_kit::{SCStream, SCStreamDelegate, SCStreamOutput, SCStreamOutputType};
use ringbuf::traits::Producer;

use crate::adapters::cpal::drain::RingProducer;
use crate::error::{AppError, ErrorCode};
use crate::ports::audio::{CaptureEvent, SampleSender};

/// Planar channels we can read in one buffer list. ScreenCaptureKit gives at
/// most two; the headroom costs a few bytes of stack.
const MAX_BUFFERS: usize = 8;

/// Stack scratch for interleaving, in samples. The callback never allocates.
const INTERLEAVE_CHUNK: usize = 1024;

/// The format the stream was configured with, which the drain was built for.
#[derive(Debug, Clone, Copy)]
pub(super) struct ExpectedFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

pub(super) struct OutputIvars {
    producer: Mutex<RingProducer>,
    overflowed: Arc<AtomicBool>,
    /// Set once a Lost has been sent, so the sink hears about it exactly once.
    lost: AtomicBool,
    expected: ExpectedFormat,
    sink: SampleSender,
}

define_class!(
    // SAFETY: NSObject may be subclassed; the class adds no Objective-C ivars
    // beyond the Rust ivars objc2 manages, and every method below has the
    // exact signature of the protocol method it implements.
    #[unsafe(super(NSObject))]
    #[name = "MurmurSystemAudioOutput"]
    #[ivars = OutputIvars]
    pub(super) struct SystemAudioOutput;

    unsafe impl NSObjectProtocol for SystemAudioOutput {}

    unsafe impl SCStreamOutput for SystemAudioOutput {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn did_output(&self, _stream: &SCStream, sample_buffer: &CMSampleBuffer, kind: SCStreamOutputType) {
            // Screen frames are only subscribed to so ScreenCaptureKit does not
            // log "dropping frame" for every one of them; they are ignored.
            if kind != SCStreamOutputType::Audio {
                return;
            }
            self.on_audio(sample_buffer);
        }
    }

    unsafe impl SCStreamDelegate for SystemAudioOutput {
        #[unsafe(method(stream:didStopWithError:))]
        fn did_stop(&self, _stream: &SCStream, error: &NSError) {
            self.report_lost(
                AppError::new(
                    ErrorCode::AudioDeviceLost,
                    "System audio capture stopped. Murmur kept what it heard.",
                )
                .with_detail(error.localizedDescription()),
            );
        }
    }
);

impl SystemAudioOutput {
    pub(super) fn new(
        producer: RingProducer,
        overflowed: Arc<AtomicBool>,
        expected: ExpectedFormat,
        sink: SampleSender,
    ) -> Retained<Self> {
        let this = Self::alloc().set_ivars(OutputIvars {
            producer: Mutex::new(producer),
            overflowed,
            lost: AtomicBool::new(false),
            expected,
            sink,
        });
        // SAFETY: NSObject's designated initialiser, on a freshly allocated
        // instance whose ivars have just been set.
        unsafe { msg_send![super(this), init] }
    }

    /// The copy-only path. See the module WHY before adding anything here.
    fn on_audio(&self, sample_buffer: &CMSampleBuffer) {
        let ivars = self.ivars();
        let Ok(mut producer) = ivars.producer.try_lock() else {
            ivars.overflowed.store(true, Ordering::Relaxed);
            return;
        };

        let mut short = false;
        // SAFETY: the sample buffer is valid for the duration of this callback
        // and read_audio only reads it.
        let read = unsafe {
            read_audio(sample_buffer, ivars.expected, |chunk| {
                if producer.push_slice(chunk) < chunk.len() {
                    short = true;
                }
            })
        };
        if short {
            ivars.overflowed.store(true, Ordering::Relaxed);
        }
        drop(producer);

        if let Err(reason) = read {
            // Rare and terminal, so the one allocation is acceptable here.
            self.report_lost(
                AppError::new(
                    ErrorCode::AudioFormatUnsupported,
                    "System audio arrived in a format Murmur cannot read.",
                )
                .with_detail(reason),
            );
        }
    }

    fn report_lost(&self, err: AppError) {
        let ivars = self.ivars();
        if !ivars.lost.swap(true, Ordering::SeqCst) {
            let _ = ivars.sink.try_send(CaptureEvent::Lost(err));
        }
    }
}

/// An AudioBufferList with room for MAX_BUFFERS planar channels. The C type
/// is a variable-length struct whose Rust binding declares one buffer.
#[repr(C)]
struct AudioBufferListN {
    number_buffers: u32,
    buffers: [AudioBuffer; MAX_BUFFERS],
}

/**
 * SOURCE OF TRUTH KEYWORDS: read_audio, AudioStreamBasicDescription
 * WHAT:  Hands the samples of one audio sample buffer to `push` as interleaved
 *        f32 frames, after checking the buffer is the format we configured.
 * WHY:   ScreenCaptureKit delivers float32 NON-interleaved (one buffer per
 *        channel); the drain and the resampler expect interleaved. Both
 *        layouts are accepted so a future macOS changing the layout still
 *        works; anything else is refused rather than guessed at.
 * WHERE: SystemAudioOutput::on_audio.
 *
 * # Safety
 * `sample_buffer` must be a valid audio sample buffer for the whole call.
 */
unsafe fn read_audio(
    sample_buffer: &CMSampleBuffer,
    expected: ExpectedFormat,
    push: impl FnMut(&[f32]),
) -> Result<(), &'static str> {
    // SAFETY: (whole body) CoreMedia getters on a valid sample buffer; every
    // pointer they return is checked for null before it is dereferenced.
    let Some(description) = (unsafe { sample_buffer.format_description() }) else {
        return Err("sample buffer has no format description");
    };
    let asbd = unsafe { CMAudioFormatDescriptionGetStreamBasicDescription(&description) };
    let Some(asbd) = (unsafe { asbd.as_ref() }) else {
        return Err("format description is not audio");
    };

    let is_float32_pcm = asbd.mFormatID == kAudioFormatLinearPCM
        && asbd.mFormatFlags & kAudioFormatFlagIsFloat != 0
        && asbd.mBitsPerChannel == 32;
    if !is_float32_pcm {
        return Err("audio is not 32-bit float linear PCM");
    }
    if asbd.mSampleRate.round() as u32 != expected.sample_rate
        || asbd.mChannelsPerFrame != u32::from(expected.channels)
    {
        return Err("audio rate or channel count differs from the configured stream");
    }
    let planar = asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0;

    let mut list = AudioBufferListN {
        number_buffers: 0,
        buffers: [AudioBuffer {
            mNumberChannels: 0,
            mDataByteSize: 0,
            mData: std::ptr::null_mut(),
        }; MAX_BUFFERS],
    };
    let mut block: *mut CMBlockBuffer = std::ptr::null_mut();
    let status = unsafe {
        sample_buffer.audio_buffer_list_with_retained_block_buffer(
            std::ptr::null_mut(),
            (&mut list as *mut AudioBufferListN).cast::<AudioBufferList>(),
            std::mem::size_of::<AudioBufferListN>(),
            None,
            None,
            0,
            &mut block,
        )
    };
    // The block buffer owns the memory the list points into: keep it alive
    // until the samples are copied, then release it.
    let _block = std::ptr::NonNull::new(block).map(|ptr| unsafe { CFRetained::from_raw(ptr) });
    if status != 0 {
        return Err("could not read the audio buffer list");
    }

    let count = (list.number_buffers as usize).min(MAX_BUFFERS);
    let mut channels: [&[f32]; MAX_BUFFERS] = [&[]; MAX_BUFFERS];
    for (slot, buffer) in channels.iter_mut().zip(&list.buffers[..count]) {
        if buffer.mData.is_null() {
            continue;
        }
        let len = buffer.mDataByteSize as usize / std::mem::size_of::<f32>();
        *slot = unsafe { std::slice::from_raw_parts(buffer.mData.cast::<f32>(), len) };
    }

    if planar {
        interleave_planar(&channels[..count], push);
    } else if let Some(interleaved) = channels.first() {
        let mut push = push;
        push(interleaved);
    }
    Ok(())
}

/**
 * SOURCE OF TRUTH KEYWORDS: interleave_planar
 * WHAT:  Interleaves one slice per channel into L R L R ... frames, handed to
 *        `push` in stack-sized chunks of whole frames.
 * WHY:   Whole frames per chunk, always: a chunk ending mid-frame would shift
 *        every following frame by one channel in the drain's downmix. Frames
 *        beyond the shortest channel are dropped rather than zero-filled.
 * WHERE: read_audio, for ScreenCaptureKit's non-interleaved buffers.
 */
pub(super) fn interleave_planar(channels: &[&[f32]], mut push: impl FnMut(&[f32])) {
    let count = channels.len();
    if count == 0 || count > INTERLEAVE_CHUNK {
        return;
    }
    let frames = channels.iter().map(|channel| channel.len()).min().unwrap_or(0);
    let frames_per_chunk = INTERLEAVE_CHUNK / count;

    let mut scratch = [0.0_f32; INTERLEAVE_CHUNK];
    let mut frame = 0;
    while frame < frames {
        let take = frames_per_chunk.min(frames - frame);
        for offset in 0..take {
            for (channel, samples) in channels.iter().enumerate() {
                scratch[offset * count + channel] = samples[frame + offset];
            }
        }
        push(&scratch[..take * count]);
        frame += take;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planar_stereo_is_interleaved_left_then_right() {
        let left = [1.0, 2.0, 3.0];
        let right = [-1.0, -2.0, -3.0];
        let mut out = Vec::new();
        interleave_planar(&[&left, &right], |chunk| out.extend_from_slice(chunk));
        assert_eq!(out, vec![1.0, -1.0, 2.0, -2.0, 3.0, -3.0]);
    }

    #[test]
    fn chunks_always_end_on_a_whole_frame() {
        // Three channels do not divide the scratch size evenly; every chunk
        // must still be a multiple of three or the downmix shifts.
        let a = vec![0.5_f32; 5_000];
        let b = vec![0.25_f32; 5_000];
        let c = vec![0.125_f32; 5_000];
        let mut total = 0;
        interleave_planar(&[&a, &b, &c], |chunk| {
            assert_eq!(chunk.len() % 3, 0);
            for frame in chunk.chunks(3) {
                assert_eq!(frame, &[0.5, 0.25, 0.125]);
            }
            total += chunk.len();
        });
        assert_eq!(total, 15_000);
    }

    #[test]
    fn a_short_channel_bounds_the_frame_count() {
        let left = [1.0, 2.0, 3.0];
        let right = [9.0];
        let mut out = Vec::new();
        interleave_planar(&[&left, &right], |chunk| out.extend_from_slice(chunk));
        assert_eq!(out, vec![1.0, 9.0]);
    }

    #[test]
    fn mono_passes_through() {
        let mono = [0.1, 0.2];
        let mut out = Vec::new();
        interleave_planar(&[&mono], |chunk| out.extend_from_slice(chunk));
        assert_eq!(out, vec![0.1, 0.2]);
    }
}
