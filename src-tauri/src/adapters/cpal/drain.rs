/*!
 * SOURCE OF TRUTH KEYWORDS: spawn_drain, CaptureRing, RingProducer,
 *   RING_CAPACITY_FRAMES, DRAIN_INTERVAL, overflowed, drain_thread
 * WHAT:  The non-realtime half of every capture: a lock-free ring the realtime
 *        callback writes into, and the thread that drains it — resampling to
 *        16kHz mono and sending Samples / Level / Lost to the capture sink.
 * WHY:   Two sources need exactly this (the microphone through cpal, and
 *        system audio through ScreenCaptureKit), and the rules it encodes are
 *        the ones that are silent when broken: the callback only copies, the
 *        drain thread does everything expensive, overflow is logged rather than
 *        tolerated, and a meter frame is droppable while a sample frame is not.
 *        One copy, so the two sources cannot drift apart on any of them.
 * WHERE: CpalAudioSource::start and SystemAudioSource::start create a ring with
 *        `capture_ring`, hand the producer to their callback and the consumer
 *        to `spawn_drain`.
 */

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use ringbuf::traits::{Consumer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use crate::error::{AppError, AppResult};
use crate::ports::audio::{CaptureEvent, SampleSender};
use crate::types::AudioLevel;

use super::resample::{peak_of, rms_of, Resampler16k};

/**
 * Two seconds of stereo 48kHz headroom. Sized so a scheduling hiccup on the
 * drain thread cannot lose audio, and so that the pre-roll in Instant mode has
 * somewhere to live. Overflow is counted and logged rather than silently
 * tolerated — dropped input is a real defect, not backpressure.
 */
pub const RING_CAPACITY_FRAMES: usize = 48_000 * 2 * 2;

/// How often the drain thread wakes. Short enough that the waveform tracks the
/// voice, long enough that it is not a spin loop.
const DRAIN_INTERVAL: Duration = Duration::from_millis(10);

/// The realtime side of the ring: what a capture callback pushes into.
pub type RingProducer = HeapProd<f32>;
/// The drain side of the ring.
pub type RingConsumer = HeapCons<f32>;

/**
 * SOURCE OF TRUTH KEYWORDS: CaptureRing, capture_ring
 * WHAT:  A fresh ring split into its two halves, plus the overflow flag the
 *        callback sets and the drain thread reports.
 * WHY:   The flag exists because the callback may not log; it is the one
 *        channel by which a dropped buffer becomes visible.
 */
pub struct CaptureRing {
    pub producer: RingProducer,
    pub consumer: RingConsumer,
    pub overflowed: Arc<AtomicBool>,
}

pub fn capture_ring() -> CaptureRing {
    let (producer, consumer) = HeapRb::<f32>::new(RING_CAPACITY_FRAMES).split();
    CaptureRing {
        producer,
        consumer,
        overflowed: Arc::new(AtomicBool::new(false)),
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: spawn_drain
 * WHAT:  Starts the thread that turns interleaved native-rate f32 frames from
 *        `consumer` into CaptureEvents on `sink`, until `stop` is set.
 * WHY:   A named, normal-priority thread: it is allowed to allocate, lock and
 *        log, which is exactly what the realtime callback is not. A resampler
 *        that cannot be built is reported as `Lost` rather than returned,
 *        because by the time it runs the stream is already open and the FSM
 *        handles Lost as "deliver what you have".
 * WHERE: Both capture adapters, right after their stream starts.
 */
pub fn spawn_drain(
    name: &str,
    mut consumer: RingConsumer,
    overflowed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    native_rate: u32,
    channels: u16,
    sink: SampleSender,
) -> AppResult<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let mut resampler = match Resampler16k::new(native_rate, channels) {
                Ok(resampler) => resampler,
                Err(err) => {
                    let _ = sink.try_send(CaptureEvent::Lost(err));
                    return;
                }
            };

            let mut scratch = vec![0.0_f32; 8192];

            while !stop.load(Ordering::Relaxed) {
                let read = consumer.pop_slice(&mut scratch);

                if read == 0 {
                    std::thread::sleep(DRAIN_INTERVAL);
                    continue;
                }

                if overflowed.swap(false, Ordering::Relaxed) {
                    tracing::warn!(
                        "audio ring buffer overflowed — samples were dropped before conversion"
                    );
                }

                if !forward(&mut resampler, &scratch[..read], &sink) {
                    return;
                }
            }

            tracing::debug!(
                pending_frames = resampler.pending_frames(),
                "audio drain thread stopped"
            );
        })
        .map_err(|err| {
            AppError::internal(err).with_detail("could not spawn the audio drain thread")
        })
}

/**
 * SOURCE OF TRUTH KEYWORDS: forward, level_then_samples
 * WHAT:  Resamples one chunk and sends its Level and Samples. False means the
 *        capture is over (a Lost was sent) and the loop must stop.
 * WHY:   Levels are droppable: a missed meter frame is invisible, whereas
 *        blocking here would add latency to the audio path itself. Samples are
 *        not, so a full sink is logged.
 */
fn forward(resampler: &mut Resampler16k, chunk: &[f32], sink: &SampleSender) -> bool {
    match resampler.push(chunk) {
        Ok(samples) if samples.is_empty() => true,
        Ok(samples) => {
            let level = AudioLevel {
                rms: rms_of(&samples),
                peak: peak_of(&samples),
            };
            let _ = sink.try_send(CaptureEvent::Level(level));

            if sink.try_send(CaptureEvent::Samples(samples)).is_err() {
                tracing::warn!("capture consumer is not keeping up");
            }
            true
        }
        Err(err) => {
            let _ = sink.try_send(CaptureEvent::Lost(err));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ringbuf::traits::Producer;

    #[test]
    fn the_ring_holds_at_least_a_second_of_the_worst_case_device() {
        // 48kHz stereo is the common worst case. A drain thread stall shorter
        // than this cannot lose audio.
        let one_second_stereo_48k = 48_000 * 2;
        assert!(
            RING_CAPACITY_FRAMES >= one_second_stereo_48k,
            "the ring buffer is too small to absorb a scheduling hiccup"
        );
    }

    #[test]
    fn the_drain_turns_48k_stereo_into_16k_mono_samples_and_levels() {
        let (sink, mut events) = tokio::sync::mpsc::channel(256);
        let ring = capture_ring();
        let mut producer = ring.producer;
        let stop = Arc::new(AtomicBool::new(false));

        // Half a second of a loud stereo tone at 48kHz.
        let frames = 24_000;
        let tone: Vec<f32> = (0..frames)
            .flat_map(|i| {
                let v = (i as f32 * 0.05).sin() * 0.5;
                [v, v]
            })
            .collect();
        assert_eq!(producer.push_slice(&tone), tone.len());

        let drain = spawn_drain(
            "test-drain",
            ring.consumer,
            ring.overflowed,
            Arc::clone(&stop),
            48_000,
            2,
            sink,
        )
        .expect("drain thread starts");

        let mut mono = 0;
        let mut levels = 0;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while mono < 7_000 && std::time::Instant::now() < deadline {
            match events.try_recv() {
                Ok(CaptureEvent::Samples(samples)) => mono += samples.len(),
                Ok(CaptureEvent::Level(level)) => {
                    assert!(level.peak > 0.1, "a loud tone must meter as loud");
                    levels += 1;
                }
                Ok(CaptureEvent::Lost(err)) => panic!("drain reported loss: {err:?}"),
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }

        stop.store(true, Ordering::Relaxed);
        drain.join().expect("drain thread joins");

        // 0.5 s at 16kHz is 8 000 samples; the resampler may hold back a tail.
        assert!((7_000..=8_000).contains(&mono), "got {mono} mono samples");
        assert!(levels > 0);
    }

    #[test]
    fn an_unusable_native_format_is_reported_as_lost_not_dropped() {
        let (sink, mut events) = tokio::sync::mpsc::channel(4);
        let ring = capture_ring();
        let stop = Arc::new(AtomicBool::new(false));

        let drain = spawn_drain("test-drain", ring.consumer, ring.overflowed, stop, 0, 0, sink)
            .expect("drain thread starts");
        drain.join().expect("drain thread joins");

        assert!(matches!(events.try_recv(), Ok(CaptureEvent::Lost(_))));
    }
}
