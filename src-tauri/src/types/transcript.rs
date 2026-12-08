/*!
 * SOURCE OF TRUTH KEYWORDS: TranscriptSegment, LanguageHint, LanguageCode,
 *   Transcript, join_segments, LiveTranscript
 * WHAT:  What the engine returns for a chunk, and how those pieces name their
 *        language.
 * WHY:   A segment keeps its own time span so the assembler can de-duplicate
 *        the deliberate 200ms overlap between chunks. Without the spans the
 *        only way to join is string matching, which either loses a word split
 *        across a boundary or doubles it.
 * WHERE: Returned by TranscriptionEngine::transcribe; consumed by
 *        pipeline/assembler.rs and then the TextEnhancer.
 */

use serde::{Deserialize, Serialize};
use specta::Type;

use super::numeric::TsNumber;
use super::session::SessionId;

/// A BCP-47-ish code as Whisper uses it: "en", "hi", "ar", "zh".
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub struct LanguageCode(pub String);

impl LanguageCode {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for LanguageCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: LanguageHint
 * WHAT:  Whether to auto-detect the language or pin it.
 * WHY:   Auto-detect costs a beat on the first window and occasionally misfires
 *        between similar languages, so pinning is both faster and more accurate
 *        for someone who always dictates in one language. Both are supported
 *        because neither is right for everyone.
 * WHERE: Passed into every transcribe call; sourced from settings, optionally
 *        overridden per app profile.
 */
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LanguageHint {
    #[default]
    Auto,
    Pinned {
        language: LanguageCode,
    },
    /// Detect, but only ever answer with one of these — the user's own
    /// languages. Whisper scores all 99; a bilingual Arabic/English speaker
    /// should never be told they spoke Persian or Urdu.
    AutoAmong {
        languages: Vec<LanguageCode>,
    },
}

impl LanguageHint {
    /// True when the engine still has to work out the language itself.
    pub fn detects(&self) -> bool {
        !matches!(self, Self::Pinned { .. })
    }
}


/**
 * SOURCE OF TRUTH KEYWORDS: TranscriptSegment
 * WHAT:  One decoded span of speech.
 * WHERE: Accumulated per session, then joined by pipeline/assembler.rs.
 */
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct TranscriptSegment {
    pub text: String,
    #[specta(type = TsNumber)]
    pub start_ms: u64,
    #[specta(type = TsNumber)]
    pub end_ms: u64,
    pub language: Option<LanguageCode>,
    /// True when `language` is certain enough to pin the rest of the recording
    /// to: it was given (pinned), or a detection was decisive and its decode
    /// was not rejected as a hallucination. See LanguageVerdict.
    #[serde(default)]
    pub language_settled: bool,
}

/**
 * SOURCE OF TRUTH KEYWORDS: LanguageVerdict, language_settled,
 *   detection_confidence, language_share, language_margin
 * WHAT:  The language a detection pass chose for one chunk, its share of the
 *        probability among the candidates, its lead over the runner-up, and
 *        whether that is decisive enough to lock the recording to.
 * WHY:   Choosing and locking are different decisions. A chunk must always be
 *        decoded in SOME language, but locking a whole recording on a close
 *        call is what turned an accented English dictation into Arabic: the
 *        decoder, told "ar", renders English speech as Arabic text. Carrying
 *        `settled` separately lets an unsure chunk decode with its best guess
 *        while the next chunk re-detects on more audio.
 * WHERE: Produced by adapters/whisper/language.rs::judge_among; folded into
 *        TranscriptSegment::language_settled by adapters/whisper/engine.rs.
 */
#[derive(Debug, Clone, PartialEq)]
pub struct LanguageVerdict {
    pub language: LanguageCode,
    /// Probability of `language` renormalised over the candidates only.
    pub share: f32,
    /// `share` minus the runner-up's share; 1.0 with a single candidate.
    pub margin: f32,
    pub settled: bool,
}

/**
 * SOURCE OF TRUTH KEYWORDS: Transcript
 * WHAT:  The assembled result of a session, before and after enhancement.
 * WHY:   Carrying both is what makes an accuracy complaint diagnosable: if raw
 *        is right and final is wrong, the bug is in our rules, not the model.
 * WHERE: Built by pipeline/assembler.rs, enhanced by the TextEnhancer port, and
 *        persisted whole by services/sessions.rs.
 */
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
pub struct Transcript {
    pub raw_text: String,
    pub final_text: String,
    pub language: Option<LanguageCode>,
    pub word_count: u32,
}

/**
 * SOURCE OF TRUTH KEYWORDS: LiveTranscript, live_text, is_final,
 *   latest_segment, transcript_updated
 * WHAT:  The text a session has committed so far, pushed after every decode,
 *        and once more — with `is_final` — when the session ends.
 * WHY:   `text` is the WHOLE committed transcript, re-joined and re-enhanced
 *        from scratch each time, never a delta to append. A delta stream would
 *        make every subscriber re-implement the seam de-duplication and the
 *        enhancement rules, and a dropped event would corrupt the text for the
 *        rest of the session; a snapshot is self-healing.
 *
 *        Every session ends with exactly ONE final event. On delivery its text
 *        is exactly what was pasted; on cancel, failure or silence it is EMPTY,
 *        because nothing will be delivered and Escape means gone — a UI still
 *        holding the words after Escape would contradict that.
 * WHERE: Built by session/live_transcript.rs; carried by the EventSink port as
 *        ipc::events::TranscriptUpdated; read by src/lib/use-live-transcript.ts.
 */
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LiveTranscript {
    pub session_id: SessionId,
    /// Everything committed so far, after joining and enhancement.
    pub text: String,
    /// The raw text the decode that triggered this event contributed. None on
    /// the final event, which is not a decode.
    pub latest_segment: Option<String>,
    pub language: Option<LanguageCode>,
    pub is_final: bool,
}
