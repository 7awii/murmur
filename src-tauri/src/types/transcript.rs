/*!
 * SOURCE OF TRUTH KEYWORDS: TranscriptSegment, LanguageHint, LanguageCode,
 *   Transcript, join_segments, LiveTranscript, TranscriptOutput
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

use super::engine::{EngineCapabilities, EngineFeature};
use super::numeric::TsNumber;
use super::session::SessionId;

/// A BCP-47-ish code as Whisper uses it: "en", "hi", "ar", "zh".
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub struct LanguageCode(pub String);

impl LanguageCode {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: primary_subtag, language_table_key
     * WHAT:  The base language of the code, lower-cased: "en" for "en-US".
     * WHY:   Per-language tables (spoken commands, session commands) are keyed
     *        by the base language, so a regional tag must find the same row.
     * WHERE: adapters/rules/spoken_commands.rs, session/voice_commands.rs.
     */
    pub fn primary(&self) -> String {
        self.0
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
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
 * SOURCE OF TRUTH KEYWORDS: TranscriptOutput, translate_to_english,
 *   output_language, text_language, translates, ENGLISH_OUTPUT_LANGUAGE
 * WHAT:  Whether the transcript is in the language spoken or translated to
 *        English — the parsed `transcription.output` setting.
 * WHY:   Translation changes the language of the TEXT but not of the SPEECH,
 *        and the two are consumed by different readers. Detection, the
 *        per-recording lock and the stats breakdown need the source language
 *        (whisper's translate task still needs the source token to decode);
 *        the hallucination blocklist and the enhancer rules read the text, so
 *        they need English. `text_language` is the one place that mapping
 *        lives, so no reader re-derives it.
 * WHERE: Parsed by session/settings_view.rs, carried on ports::TranscribeRequest
 *        to adapters/whisper/engine.rs (params + blocklist), and applied to the
 *        enhancer by session/live_transcript.rs::enhance_context. The setting's
 *        option values come from `setting_value` in registry/mod.rs.
 */
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TranscriptOutput {
    /// Text in the language that was spoken.
    #[default]
    Original,
    /// Whisper's translate task: any language in, English text out.
    English,
}

/// The language translated text is in. Whisper's translate task only targets English.
pub const ENGLISH_OUTPUT_LANGUAGE: &str = "en";

impl TranscriptOutput {
    pub const ALL: [Self; 2] = [Self::Original, Self::English];

    /// The stored setting value. The registry declares its options from this.
    pub fn setting_value(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::English => "english",
        }
    }

    /// A stored value back to the choice; anything unknown keeps the original
    /// language, because silently translating is the worse failure.
    pub fn from_setting(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|output| output.setting_value() == value)
            .unwrap_or_default()
    }

    pub fn translates(self) -> bool {
        self == Self::English
    }

    /// The choice an engine can honour: translation falls back to the original
    /// language when the loaded model cannot translate, so the text, the
    /// blocklist and the enhancer rules all agree on what language it is.
    pub fn supported_by(self, engine: &EngineCapabilities) -> Self {
        if engine.has(EngineFeature::Translate) {
            self
        } else {
            Self::Original
        }
    }

    /// The language of the decoded TEXT, given the detected SOURCE language.
    pub fn text_language(self, source: Option<LanguageCode>) -> Option<LanguageCode> {
        match self {
            Self::Original => source,
            Self::English => Some(LanguageCode(ENGLISH_OUTPUT_LANGUAGE.to_string())),
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn ar() -> Option<LanguageCode> {
        Some(LanguageCode("ar".into()))
    }

    #[test]
    fn the_original_language_is_the_default_and_the_fallback() {
        assert_eq!(TranscriptOutput::default(), TranscriptOutput::Original);
        assert_eq!(TranscriptOutput::from_setting("nonsense"), TranscriptOutput::Original);
        assert!(!TranscriptOutput::Original.translates());
    }

    #[test]
    fn every_output_round_trips_through_its_setting_value() {
        for output in TranscriptOutput::ALL {
            assert_eq!(TranscriptOutput::from_setting(output.setting_value()), output);
        }
        assert!(TranscriptOutput::from_setting("english").translates());
    }

    /// Translated text is English whatever was spoken; untranslated text is in
    /// the source language, including "unknown".
    #[test]
    fn text_language_is_english_only_when_translating() {
        assert_eq!(TranscriptOutput::Original.text_language(ar()), ar());
        assert_eq!(TranscriptOutput::Original.text_language(None), None);
        let english = Some(LanguageCode(ENGLISH_OUTPUT_LANGUAGE.into()));
        assert_eq!(TranscriptOutput::English.text_language(ar()), english);
        assert_eq!(TranscriptOutput::English.text_language(None), english);
    }

    #[test]
    fn translation_falls_back_to_the_original_on_an_engine_that_cannot() {
        let mut engine = EngineCapabilities {
            id: super::super::engine::EngineId("test".into()),
            display_name: "Test".into(),
            languages: super::super::engine::LanguageSupport::All,
            features: Vec::new(),
            realtime_factor: 0.0,
            slow_hardware: false,
            requires_download: false,
            runs_offline: true,
        };
        assert_eq!(TranscriptOutput::English.supported_by(&engine), TranscriptOutput::Original);
        engine.features.push(EngineFeature::Translate);
        assert_eq!(TranscriptOutput::English.supported_by(&engine), TranscriptOutput::English);
        assert_eq!(TranscriptOutput::Original.supported_by(&engine), TranscriptOutput::Original);
    }
}
