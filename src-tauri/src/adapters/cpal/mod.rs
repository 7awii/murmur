/*!
 * SOURCE OF TRUTH KEYWORDS: cpal_adapter, CpalAudioSource, Resampler16k,
 *   spawn_drain, capture_ring
 * WHAT:  The microphone AudioSource backed by cpal / CoreAudio, plus the
 *        format-neutral capture plumbing (ring, drain thread, resampler).
 * WHY:   The ring/drain/resample half is shared with the system-audio source
 *        in adapters/macos/system_audio, which reuses it rather than keeping a
 *        second copy of the realtime-safety rules.
 * WHERE: CpalAudioSource is built by bootstrap as Ports.audio (dictation).
 */

pub mod drain;
pub mod resample;
pub mod source;

pub use source::CpalAudioSource;
