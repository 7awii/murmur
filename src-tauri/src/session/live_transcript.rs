/*!
 * SOURCE OF TRUTH KEYWORDS: live_transcript, LiveText, publish_progress,
 *   publish_final, publish_discarded, render_text, enhance_context,
 *   resolve_language, emit, ConversationFeed
 * WHAT:  The one owner of a session's live text: turns an assembler into
 *        committed text and pushes it through the EventSink as a
 *        types::LiveTranscript — after every decode, and once more at the end.
 * WHY:   The live text and the pasted text must come from the SAME rules, or
 *        the user reads one sentence and receives another. So the joining,
 *        language choice and enhancement that delivery used to do inline live
 *        here, and delivery calls them too. Re-running them on the whole text
 *        each time is safe because every rule is a pure function of the raw
 *        text (ports::enhancer — "same input, same output") and the pass costs
 *        well under a millisecond; running them on deltas would not be safe,
 *        because sentence capitalisation and the seam join both look across
 *        chunk boundaries.
 *
 *        Cancel gets an empty FINAL event rather than silence. The state stream
 *        already says capture stopped, but it says the same thing for a stop
 *        that is about to deliver; only this stream can say "these words are
 *        gone", and Escape means gone. Ending every session — delivered,
 *        cancelled, failed or silent — with exactly one final event also gives
 *        a subscriber one rule instead of four.
 *
 *        It borrows its three dependencies as a LiveText view rather than
 *        taking a SessionContext, because SessionContext lives in ipc/ and this
 *        module must not import upward (layering.rs). The boundary builds the
 *        view with SessionContext::live_text.
 * WHERE: Called by session/actor.rs (handle_decode, destroy, capture failures)
 *        and session/delivery.rs (deliver). Emits via ports::events::EventSink
 *        and hands every event to conversation::ConversationFeed.
 */

use crate::conversation::ConversationFeed;
use crate::db::Database;
use crate::pipeline::assembler::Assembler;
use crate::ports::enhancer::{EnhanceContext, TextEnhancer};
use crate::ports::events::EventSink;
use crate::services;
use crate::session::settings_view::SessionSettings;
use crate::types::{LanguageCode, LiveTranscript, SessionId, TranscriptSegment};

/// The session's language: what the assembler heard first, else what the
/// actor pinned. The same answer delivery stores in History.
pub fn resolve_language(
    assembler: &Assembler,
    detected: Option<&LanguageCode>,
) -> Option<LanguageCode> {
    assembler
        .language()
        .map(|l| LanguageCode(l.to_string()))
        .or_else(|| detected.cloned())
}

/**
 * SOURCE OF TRUTH KEYWORDS: LiveText
 * WHAT:  A borrowed view of what turning text into live text needs: the
 *        database (for the dictionary), the enhancer, the event sink and the
 *        conversation feed that subscribes to this stream.
 * WHERE: Built by SessionContext::live_text in ipc/context.rs.
 */
pub struct LiveText<'a> {
    pub db: &'a Database,
    pub enhancer: &'a dyn TextEnhancer,
    pub events: &'a dyn EventSink,
    pub conversations: &'a ConversationFeed,
}

impl LiveText<'_> {
    /**
     * SOURCE OF TRUTH KEYWORDS: enhance_context
     * WHAT:  The EnhanceContext for a session: its settings snapshot, language
     *        and the enabled dictionary.
     * WHY:   Built from the per-session settings snapshot, never re-read, so a
     *        setting changed mid-recording cannot make the live text and the
     *        paste disagree. `language` is the SOURCE language; the rules get
     *        the language of the TEXT, which is English when translating.
     */
    fn enhance_context(
        &self,
        settings: &SessionSettings,
        language: Option<LanguageCode>,
    ) -> EnhanceContext {
        EnhanceContext {
            language: settings.output.text_language(language),
            dictionary: services::dictionary::enabled_entries(self.db).unwrap_or_default(),
            strip_fillers: settings.strip_fillers,
            expand_spoken_commands: settings.spoken_commands,
            normalise_punctuation: settings.normalise_punctuation,
            capitalise_sentences: settings.capitalise_sentences,
            apply_corrections: settings.apply_corrections,
        }
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: render_text
     * WHAT:  Raw joined text -> the text the user sees and receives.
     * WHY:   Enhancement is polish. If it fails the words are still correct,
     *        and shipping the raw transcript beats shipping nothing.
     * WHERE: deliver (for the paste) and publish_progress (for the live text).
     */
    pub fn render_text(
        &self,
        raw: &str,
        settings: &SessionSettings,
        language: Option<LanguageCode>,
    ) -> String {
        let context = self.enhance_context(settings, language);
        self.enhancer.enhance(raw, &context).unwrap_or_else(|err| {
            tracing::warn!(error = %err, "enhancement failed; using raw text");
            raw.to_string()
        })
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: publish_progress
     * WHAT:  Publishes the committed text after one decode was added to
     *        `assembler`.
     * WHY:   Skipped when the decode contributed no words — a silent chunk or a
     *        failed decode — because an event that changes nothing is noise on
     *        a channel the UI redraws from.
     * WHERE: SessionActor::handle_decode, for the recording being captured and
     *        for a stopped one whose remaining decodes are still arriving.
     */
    pub fn publish_progress(
        &self,
        session_id: &SessionId,
        assembler: &Assembler,
        settings: &SessionSettings,
        detected: Option<&LanguageCode>,
        decoded: &[TranscriptSegment],
    ) {
        let latest = decoded
            .iter()
            .map(|segment| segment.text.trim())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if latest.is_empty() {
            return;
        }

        let language = resolve_language(assembler, detected);
        let text = self.render_text(&assembler.finish(), settings, language.clone());
        self.emit(&LiveTranscript {
            session_id: session_id.clone(),
            text,
            latest_segment: Some(latest),
            language,
            is_final: false,
        });
    }

    /// The session ended and `text` is what was delivered.
    pub fn publish_final(
        &self,
        session_id: &SessionId,
        text: String,
        language: Option<LanguageCode>,
    ) {
        self.emit(&LiveTranscript {
            session_id: session_id.clone(),
            text,
            latest_segment: None,
            language,
            is_final: true,
        });
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: emit
     * WHAT:  The one exit for a LiveTranscript: the window event, then the
     *        conversation feed.
     * WHY:   One exit so no publish path can reach the window and skip the
     *        conversation, or the reverse.
     */
    fn emit(&self, transcript: &LiveTranscript) {
        self.events.transcript_updated(transcript);
        self.conversations.observe(self.db, self.events, transcript);
    }

    /// The session ended without delivering: cancelled, failed or silent. See
    /// the module WHY for why this is an empty final event rather than nothing.
    pub fn publish_discarded(&self, session_id: &SessionId) {
        self.publish_final(session_id, String::new(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::rules::RuleEnhancer;
    use crate::ports::events::NullEventSink;
    use crate::types::TranscriptOutput;

    /**
     * SOURCE OF TRUTH KEYWORDS: translated_text_gets_english_rules
     * WHAT:  An Arabic session translated to English is enhanced with the
     *        English rules; untranslated, the same text is left alone.
     * WHY:   The session's language stays the SOURCE ("ar") for history and
     *        stats, and every English-only rule skips a non-English language.
     *        Without the text_language split, filler stripping and spoken
     *        commands would silently never fire on translated output.
     */
    #[test]
    fn translated_text_is_enhanced_with_the_english_rules() {
        let db = Database::open_in_memory().expect("in-memory db");
        let enhancer = RuleEnhancer::new();
        let conversations = ConversationFeed::new();
        let live = LiveText {
            db: &db,
            enhancer: &enhancer,
            events: &NullEventSink,
            conversations: &conversations,
        };
        let mut settings = SessionSettings::defaults();
        settings.strip_fillers = true;
        let spoken = || Some(LanguageCode("ar".into()));

        settings.output = TranscriptOutput::English;
        let translated = live.render_text("um hello there", &settings, spoken());
        assert!(!translated.to_lowercase().contains("um"), "got {translated:?}");

        settings.output = TranscriptOutput::Original;
        let original = live.render_text("um hello there", &settings, spoken());
        assert!(original.to_lowercase().contains("um"), "got {original:?}");
    }
}
