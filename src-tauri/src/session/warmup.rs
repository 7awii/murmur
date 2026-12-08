/*!
 * SOURCE OF TRUTH KEYWORDS: HeldAudio, HeldChunk, HELD_AUDIO_MAX_MS, hold,
 *   release, warm_up_buffer, queued_first_press, held_audio
 * WHAT:  The session actor's own bounded buffer of closed chunks that could
 *        not be decoded yet because the engine was still warming, oldest first.
 * WHY:   An early press used to be refused ("Murmur is still starting up"),
 *        and before that it recorded into a worker that answered not_ready and
 *        dropped every chunk. Holding the chunks HERE — never in the ASR
 *        worker's three-deep queue — is what lets the press simply work: the
 *        worker's queue drops on full, and a warm-up's worth of speech is many
 *        times three chunks.
 *
 *        Order is the whole contract. While anything is held, every newer chunk
 *        (including a stopped recording's tail and the next recording's audio)
 *        is held BEHIND it, so the words are decoded in the order they were
 *        spoken. Release offers from the front and stops at the first chunk the
 *        worker cannot take; that chunk is kept, not dropped.
 *
 *        Bounded by audio duration, because the engine may never become ready
 *        and the microphone may stay open. Past the bound the OLDEST chunk goes,
 *        loudly: a bounded loss beats unbounded memory.
 * WHERE: Owned by session/actor.rs (hold in handle_capture and
 *        hand_off_to_delivery, release on ReleaseHeldAudio and as decodes
 *        return, drop on DropHeldAudio). Offers through AsrWorker::offer.
 */

use std::collections::VecDeque;

use crate::pipeline::worker::{AsrWorker, Offered};
use crate::ports::engine::TranscribeRequest;
use crate::types::{AudioChunk, SessionId};

/**
 * SOURCE OF TRUTH KEYWORDS: HELD_AUDIO_MAX_MS
 * Two minutes — the same ceiling as MAX_ADAPTIVE_FINALIZE_MS, the longest any
 * one recording is allowed to take to finish. ~7.7MB of 16kHz f32 at most.
 */
pub const HELD_AUDIO_MAX_MS: u64 = 120_000;

struct HeldChunk {
    chunk: AudioChunk,
    /// Built at hold time from that recording's own settings, so a held tail
    /// from a stopped recording is not decoded with the next one's profile.
    request: TranscribeRequest,
    session_id: SessionId,
}

#[derive(Default)]
pub struct HeldAudio {
    queue: VecDeque<HeldChunk>,
    held_ms: u64,
}

impl HeldAudio {
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Holds a chunk behind everything already held. Returns the session whose
    /// oldest audio had to be dropped to stay inside the bound, if any.
    pub fn hold(
        &mut self,
        chunk: AudioChunk,
        request: TranscribeRequest,
        session_id: SessionId,
    ) -> Option<SessionId> {
        self.held_ms += chunk.duration_ms();
        self.queue.push_back(HeldChunk {
            chunk,
            request,
            session_id,
        });

        let mut dropped = None;
        while self.held_ms > HELD_AUDIO_MAX_MS && self.queue.len() > 1 {
            if let Some(oldest) = self.pop_front() {
                tracing::warn!(
                    session_id = %oldest.session_id,
                    held_ms = self.held_ms,
                    "warm-up buffer full; dropping the oldest held audio"
                );
                dropped = Some(oldest.session_id);
            }
        }
        dropped
    }

    /// How many chunks are still held for this recording.
    pub fn count_for(&self, session_id: &SessionId) -> usize {
        self.queue
            .iter()
            .filter(|held| &held.session_id == session_id)
            .count()
    }

    /// Audio that must decode before this recording's last held chunk is done:
    /// everything held in front of it, plus its own. Sizes its deadline.
    pub fn ms_through(&self, session_id: &SessionId) -> u64 {
        let Some(last) = self
            .queue
            .iter()
            .rposition(|held| &held.session_id == session_id)
        else {
            return 0;
        };
        self.queue
            .iter()
            .take(last + 1)
            .map(|held| held.chunk.duration_ms())
            .sum()
    }

    /// Offers held chunks to the worker, oldest first, until it is full.
    /// Returns the session of every chunk that was queued, in order.
    pub fn release(&mut self, worker: &AsrWorker) -> Vec<SessionId> {
        let mut queued = Vec::new();
        while let Some(held) = self.pop_front() {
            match worker.offer(held.chunk, held.request, held.session_id.clone()) {
                Offered::Queued => queued.push(held.session_id),
                Offered::Full(chunk, request, session_id) => {
                    self.held_ms += chunk.duration_ms();
                    self.queue.push_front(HeldChunk {
                        chunk,
                        request,
                        session_id,
                    });
                    break;
                }
                // The worker is gone and nothing will ever decode this; the
                // recordings it belonged to finish on what they already have.
                Offered::Gone => {}
            }
        }
        queued
    }

    /// Forgets a cancelled or finished recording's held audio.
    pub fn remove_session(&mut self, session_id: &SessionId) {
        self.queue.retain(|held| &held.session_id != session_id);
        self.held_ms = self.queue.iter().map(|held| held.chunk.duration_ms()).sum();
    }

    /// Drops everything, returning each affected recording once, oldest first.
    pub fn drain_sessions(&mut self) -> Vec<SessionId> {
        let mut sessions: Vec<SessionId> = Vec::new();
        for held in self.queue.drain(..) {
            if !sessions.contains(&held.session_id) {
                sessions.push(held.session_id);
            }
        }
        self.held_ms = 0;
        sessions
    }

    fn pop_front(&mut self) -> Option<HeldChunk> {
        let held = self.queue.pop_front()?;
        self.held_ms = self.held_ms.saturating_sub(held.chunk.duration_ms());
        Some(held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ChunkKind;

    fn chunk(start_ms: u64, end_ms: u64) -> AudioChunk {
        AudioChunk {
            samples: vec![0.0; 16],
            start_ms,
            end_ms,
            kind: ChunkKind::Interior,
            speech_ms: 0,
        }
    }

    #[test]
    fn a_recording_counts_and_sizes_only_what_is_in_front_of_it() {
        let (a, b) = (SessionId::new(), SessionId::new());
        let mut held = HeldAudio::default();
        held.hold(chunk(0, 1_000), TranscribeRequest::default(), a.clone());
        held.hold(chunk(1_000, 3_000), TranscribeRequest::default(), a.clone());
        held.hold(chunk(0, 500), TranscribeRequest::default(), b.clone());

        assert_eq!(held.count_for(&a), 2);
        assert_eq!(held.ms_through(&a), 3_000);
        assert_eq!(held.ms_through(&b), 3_500, "b decodes after everything of a");

        held.remove_session(&a);
        assert_eq!(held.count_for(&a), 0);
        assert_eq!(held.ms_through(&b), 500);
        assert_eq!(held.drain_sessions(), vec![b]);
        assert!(held.is_empty());
    }

    #[test]
    fn the_buffer_is_bounded_by_dropping_the_oldest_audio() {
        let (old, new) = (SessionId::new(), SessionId::new());
        let mut held = HeldAudio::default();
        held.hold(chunk(0, HELD_AUDIO_MAX_MS), TranscribeRequest::default(), old.clone());
        let dropped = held.hold(chunk(0, 1_000), TranscribeRequest::default(), new.clone());

        assert_eq!(dropped, Some(old.clone()));
        assert_eq!(held.count_for(&old), 0);
        assert_eq!(held.count_for(&new), 1);
    }
}
