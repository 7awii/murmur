/*!
 * SOURCE OF TRUTH KEYWORDS: pill_words, PillWords, observe_transcript,
 *   pill_has_words, show_live_words, apply_pill_words_setting, pill_tail,
 *   stale_session, PillWordsChanged
 * WHAT:  Decides which live words belong on the pill right now, from the
 *        TranscriptUpdated stream and the `pill.show_live_words` setting, and
 *        pushes that decision as PillWordsChanged. The pill's width follows the
 *        same decision through tray::refit_pill.
 * WHY:   One owner for one rule. The transcript stream carries every session,
 *        and deliveries overlap recordings: the previous recording's tail
 *        decodes can arrive after the next pill has appeared. The pill must not
 *        show, or widen for, words the user finished seconds ago. Deciding it
 *        here, once, means the view draws what Rust decided and the window
 *        width cannot disagree with the words drawn inside it.
 *
 *        Sessions are first heard from in recording order (one FIFO decode
 *        worker), so a session heard before this appearance is older; the
 *        first unheard session after appearance is this one. Cancel, failure
 *        and silence end on an EMPTY final event — the words clear at once,
 *        because Escape means gone. A delivered final keeps them: the pill is
 *        already leaving and shrinking it mid-exit would be noise.
 *
 *        The setting is cached in an atomic rather than read per event: decodes
 *        arrive several times a second and the pill has a hard frame budget.
 * WHERE: observe_transcript from adapters/events.rs (TauriEventSink); on_appearance
 *        and has_words from tray::fit_pill_to_state; apply_setting from
 *        bootstrap::watch_settings_for_rebinds (launch and every change).
 */

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::ipc::context::AppState;
use crate::ipc::events::PillWordsChanged;
use crate::registry::{self, keys};
use crate::services;
use crate::types::{LiveTranscript, SettingValue};

/// How much of the live text is sent to the pill. It shows a few words of one
/// line; the rest would be clipped by its fade anyway, and a long dictation
/// should not re-send paragraphs several times a second.
const PILL_TAIL_CHARS: usize = 120;

/// How many session ids are remembered as heard. Only the last couple can ever
/// overlap a new recording; the cap just keeps the set from growing forever.
const SEEN_SESSIONS_CAP: usize = 16;

static ENABLED: AtomicBool = AtomicBool::new(true);
static STATE: Mutex<PillWords> = Mutex::new(PillWords::new());

/**
 * SOURCE OF TRUTH KEYWORDS: PillWords
 * WHAT:  The pure state behind the decision: sessions heard so far, the
 *        session this appearance follows, and the words currently shown.
 * WHY:   Pure so the overlap and cancel rules are unit-tested without a window.
 */
#[derive(Debug)]
struct PillWords {
    seen: VecDeque<String>,
    current: Option<String>,
    words: Option<String>,
}

impl PillWords {
    const fn new() -> Self {
        Self {
            seen: VecDeque::new(),
            current: None,
            words: None,
        }
    }

    /// A new appearance: nothing shown, and no session adopted yet.
    fn reset(&mut self) -> bool {
        self.current = None;
        self.words.take().is_some()
    }

    /// Applies one transcript event; true when the shown words changed.
    fn observe(&mut self, enabled: bool, transcript: &LiveTranscript) -> bool {
        let id = transcript.session_id.as_str();
        let heard_before = self.seen.iter().any(|s| s == id);
        if !heard_before {
            self.seen.push_back(id.to_string());
            if self.seen.len() > SEEN_SESSIONS_CAP {
                self.seen.pop_front();
            }
        }

        if self.current.is_none() && !heard_before && !transcript.is_final {
            self.current = Some(id.to_string());
        }
        if self.current.as_deref() != Some(id) {
            return false;
        }

        let next = if !enabled || transcript.text.trim().is_empty() {
            None
        } else if transcript.is_final {
            // Delivered: the pill is leaving; keep what it already shows.
            return false;
        } else {
            Some(pill_tail(&transcript.text))
        };
        self.set(next)
    }

    /// The setting was turned off: clear at once.
    fn disable(&mut self) -> bool {
        self.set(None)
    }

    fn set(&mut self, next: Option<String>) -> bool {
        if self.words == next {
            return false;
        }
        self.words = next;
        true
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: pill_tail
 * WHAT:  The last PILL_TAIL_CHARS of the text, starting on a word boundary.
 * WHY:   Counted in chars, not bytes, so Arabic and other multi-byte scripts
 *        are never cut inside a character.
 */
fn pill_tail(text: &str) -> String {
    let text = text.trim();
    let count = text.chars().count();
    if count <= PILL_TAIL_CHARS {
        return text.to_string();
    }
    let tail: String = text.chars().skip(count - PILL_TAIL_CHARS).collect();
    // Drop the partial first word, unless the tail is one unbroken run (CJK).
    match tail.split_once(char::is_whitespace) {
        Some((_, rest)) if !rest.trim().is_empty() => rest.trim_start().to_string(),
        _ => tail,
    }
}

/// Whether the pill is showing words, so its window takes the words width.
pub fn has_words() -> bool {
    STATE.lock().map(|s| s.words.is_some()).unwrap_or(false)
}

/**
 * SOURCE OF TRUTH KEYWORDS: on_appearance
 * WHAT:  Starts a fresh appearance: clears the words and forgets the session.
 * WHERE: tray::fit_pill_to_state, in its `appearing` branch, before the frame
 *        is computed — so a new pill always arrives at its compact width.
 */
pub fn on_appearance(app: &AppHandle) {
    let changed = STATE.lock().map(|mut s| s.reset()).unwrap_or(false);
    if changed {
        emit(app, None);
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: observe_transcript
 * WHAT:  Feeds one TranscriptUpdated into the decision; on a change, emits the
 *        new words and refits the pill window.
 * WHERE: TauriEventSink::transcript_updated.
 */
pub fn observe_transcript(app: &AppHandle, transcript: &LiveTranscript) {
    let enabled = ENABLED.load(Ordering::Relaxed);
    let words = STATE.lock().ok().and_then(|mut s| {
        s.observe(enabled, transcript).then(|| s.words.clone())
    });
    if let Some(words) = words {
        publish(app, words);
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: apply_pill_words_setting, show_live_words
 * WHAT:  Reloads `pill.show_live_words` (stored value, else the registry
 *        default) into the cache; turning it off clears the pill at once.
 * WHERE: bootstrap::watch_settings_for_rebinds, at launch and on change.
 */
pub fn apply_setting(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let stored = services::settings::get_setting(&state.db, keys::PILL_SHOW_LIVE_WORDS)
        .ok()
        .flatten();
    let declared = registry::setting_def(keys::PILL_SHOW_LIVE_WORDS).map(|def| def.default.clone());
    let enabled = matches!(stored.or(declared), Some(SettingValue::Bool(true)));
    ENABLED.store(enabled, Ordering::Relaxed);

    if !enabled && STATE.lock().map(|mut s| s.disable()).unwrap_or(false) {
        publish(app, None);
    }
}

/// The words changed: the window width first, then the view.
fn publish(app: &AppHandle, words: Option<String>) {
    crate::tray::refit_pill(app);
    emit(app, words);
}

fn emit(app: &AppHandle, words: Option<String>) {
    if let Err(err) = (PillWordsChanged { words }).emit(app) {
        tracing::warn!(error = %err, "could not emit the pill's words");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SessionId;

    fn event(session: &str, text: &str, is_final: bool) -> LiveTranscript {
        LiveTranscript {
            session_id: SessionId(session.to_string()),
            text: text.to_string(),
            latest_segment: None,
            language: None,
            is_final,
        }
    }

    #[test]
    fn this_appearances_words_are_shown() {
        let mut pill = PillWords::new();
        assert!(pill.observe(true, &event("a", "hello there", false)));
        assert_eq!(pill.words.as_deref(), Some("hello there"));
    }

    #[test]
    fn the_previous_recordings_tail_never_reaches_the_next_pill() {
        let mut pill = PillWords::new();
        pill.observe(true, &event("a", "first", false));
        pill.reset();
        // a's tail decode and final arrive while b is being spoken.
        assert!(!pill.observe(true, &event("a", "first sentence", false)));
        assert!(!pill.observe(true, &event("a", "first sentence", true)));
        assert_eq!(pill.words, None);
        assert!(pill.observe(true, &event("b", "second", false)));
        assert_eq!(pill.words.as_deref(), Some("second"));
    }

    #[test]
    fn cancel_clears_the_words_at_once() {
        let mut pill = PillWords::new();
        pill.observe(true, &event("a", "throw this away", false));
        assert!(pill.observe(true, &event("a", "", true)));
        assert_eq!(pill.words, None);
    }

    #[test]
    fn a_delivered_final_keeps_the_words_while_the_pill_leaves() {
        let mut pill = PillWords::new();
        pill.observe(true, &event("a", "keep me", false));
        assert!(!pill.observe(true, &event("a", "Keep me.", true)));
        assert_eq!(pill.words.as_deref(), Some("keep me"));
    }

    #[test]
    fn with_the_setting_off_nothing_is_shown() {
        let mut pill = PillWords::new();
        assert!(!pill.observe(false, &event("a", "hidden", false)));
        assert_eq!(pill.words, None);
        pill.observe(true, &event("a", "shown", false));
        assert!(pill.disable());
        assert_eq!(pill.words, None);
    }

    #[test]
    fn the_tail_starts_on_a_word_and_never_splits_a_character() {
        let long = "مرحبا ".repeat(40);
        let tail = pill_tail(&long);
        assert!(tail.chars().count() <= PILL_TAIL_CHARS);
        assert!(tail.starts_with('م'));
        assert_eq!(pill_tail("short words"), "short words");
    }
}
