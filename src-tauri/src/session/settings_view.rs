/*!
 * SOURCE OF TRUTH KEYWORDS: SessionSettings, load, read_bool, read_number,
 *   read_choice, effective_setting, rank_by_history
 * WHAT:  A typed snapshot of every setting one recording session needs.
 * WHY:   Read ONCE at session start rather than queried per chunk. Two reasons,
 *        and the second is the important one:
 *          - The pipeline touches these on the latency-critical path, and a
 *            SQLite round trip per chunk would be measurable.
 *          - Settings changing mid-recording would mean a session behaved one
 *            way at the start and another at the end. A snapshot makes each
 *            session internally consistent, which is also what makes a bug
 *            report reproducible.
 *
 *        Every read falls back to the registry's declared default, so a setting
 *        that has never been written — which is every setting on a fresh
 *        install — resolves without a special case.
 * WHERE: Built by the session actor; refreshed when SettingsChanged fires.
 */

use crate::db::Database;
use crate::registry::{self, keys};
use crate::services;
use crate::types::{CaptureMode, LanguageCode, LanguageCount, SettingValue, TranscriptOutput};

/// Guard against a stored value that would make the app unusable.
const MIN_COUNTDOWN_MS: u64 = 1_000;
const MAX_COUNTDOWN_MS: u64 = 30_000;

#[derive(Debug, Clone)]
pub struct SessionSettings {
    pub model_id: String,
    /// None means auto-detect. An explicit choice always beats detection.
    pub language: Option<LanguageCode>,
    /// With `language` on auto, detection picks only among these. Empty means
    /// any language. Ordered most-used first: the order is the tie-breaker
    /// for a close detection (see adapters/whisper/language.rs).
    pub my_languages: Vec<LanguageCode>,
    /// Text in the spoken language, or translated to English. Per-app via a
    /// profile like any other setting.
    pub output: TranscriptOutput,
    pub input_device: Option<String>,
    pub capture_mode: CaptureMode,
    pub cancel_countdown_ms: u64,
    /// Escape destroys the recording at once rather than arming a countdown.
    pub discard_on_escape: bool,
    pub finalize_timeout_ms: u64,
    pub auto_paste: bool,
    /// Hold the dictation as Pending in the chat instead of pasting it.
    pub review_before_paste: bool,
    pub restore_clipboard: bool,
    /// Milliseconds. Per-app, which is why they live here and travel on the
    /// InjectionRequest rather than being held by the injector.
    pub paste_delay_ms: u64,
    pub clipboard_restore_delay_ms: u64,
    pub strip_fillers: bool,
    pub spoken_commands: bool,
    pub apply_corrections: bool,
    pub normalise_punctuation: bool,
    pub capitalise_sentences: bool,
    pub audio_feedback: bool,
}

impl SessionSettings {
    /// Every setting resolved against the registry defaults. Takes the
    /// database rather than AppState because bootstrap needs this BEFORE
    /// AppState exists — the actor it configures is what AppState points at.
    pub fn load(db: &Database) -> Self {
        Self::from_stored(&services::settings::get_all_settings(db).unwrap_or_default())
            .with_history_order(db)
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: load_for_app, per_app_profile
     * WHAT:  Global settings with the frontmost app's profile layered on top.
     * WHY:   Layering, not replacing. A profile is sparse — it names only what
     *        it changes — so everything it does not mention keeps following the
     *        global setting. That is what stops an app profile created today
     *        from silently freezing every other preference at today's value.
     *
     *        Applied at session START and never mid-session, so a session's
     *        behaviour is decided once by the app that had focus when the
     *        hotkey fired. Switching apps while talking must not change the
     *        rules halfway through.
     * WHERE: Called by the session actor when a recording begins.
     */
    pub fn load_for_app(db: &Database, bundle_id: Option<&str>) -> Self {
        let mut stored = services::settings::get_all_settings(db).unwrap_or_default();

        if let Some(bundle_id) = bundle_id {
            match services::profiles::get_profile(db, bundle_id) {
                Ok(Some(profile)) => {
                    tracing::debug!(bundle_id, overrides = profile.overrides.len(), "applying app profile");
                    stored.extend(profile.overrides);
                }
                Ok(None) => {}
                Err(err) => tracing::warn!(error = %err, bundle_id, "could not read app profile"),
            }
        }

        Self::from_stored(&stored).with_history_order(db)
    }

    /**
     * WHAT:  Re-orders `my_languages` by how often each was the language of a
     *        delivered recording.
     * WHY:   A close language detection needs a tie-breaker, and the user's own
     *        history is the only honest prior: someone with 53 English
     *        recordings and 6 Arabic ones is more likely speaking English when
     *        the model cannot tell. A failed read keeps the user's own order
     *        rather than failing the recording.
     */
    fn with_history_order(mut self, db: &Database) -> Self {
        match services::stats::language_breakdown(db) {
            Ok(counts) => rank_by_history(&mut self.my_languages, &counts),
            Err(err) => tracing::warn!(error = %err, "could not read language history"),
        }
        self
    }

    fn from_stored(stored: &Stored) -> Self {
        let language = match read_choice(stored, keys::LANGUAGE) {
            // "auto" is a sentinel, not a language code.
            Some(code) if code != crate::types::AUTO_LANGUAGE => Some(LanguageCode(code)),
            _ => None,
        };

        let input_device = match read_choice(stored, keys::INPUT_DEVICE) {
            Some(id) if id != "default" && !id.is_empty() => Some(id),
            _ => None,
        };

        let capture_mode = match read_choice(stored, keys::CAPTURE_MODE).as_deref() {
            Some("instant") => CaptureMode::Instant,
            _ => CaptureMode::OnDemand,
        };

        Self {
            model_id: read_choice(stored, keys::TRANSCRIPTION_MODEL)
                .unwrap_or_else(|| crate::adapters::http_models::DEFAULT_MODEL_ID.to_string()),
            language,
            my_languages: read_choices(stored, keys::MY_LANGUAGES)
                .into_iter()
                .map(LanguageCode)
                .collect(),
            output: read_choice(stored, keys::OUTPUT_LANGUAGE)
                .map(|value| TranscriptOutput::from_setting(&value))
                .unwrap_or_default(),
            input_device,
            capture_mode,
            cancel_countdown_ms: read_number(stored, keys::CANCEL_COUNTDOWN_MS)
                .unwrap_or(3_000.0)
                .clamp(MIN_COUNTDOWN_MS as f64, MAX_COUNTDOWN_MS as f64)
                as u64,
            discard_on_escape: read_bool(stored, keys::DISCARD_ON_ESCAPE).unwrap_or(false),
            finalize_timeout_ms: read_number(stored, keys::FINALIZE_TIMEOUT_MS).unwrap_or(8_000.0)
                as u64,
            auto_paste: read_bool(stored, keys::AUTO_PASTE).unwrap_or(true),
            review_before_paste: read_bool(stored, keys::REVIEW_BEFORE_PASTE).unwrap_or(false),
            restore_clipboard: read_bool(stored, keys::RESTORE_CLIPBOARD).unwrap_or(true),
            paste_delay_ms: read_number(stored, keys::PASTE_DELAY_MS).unwrap_or(40.0).max(0.0)
                as u64,
            clipboard_restore_delay_ms: read_number(stored, keys::CLIPBOARD_RESTORE_DELAY_MS)
                .unwrap_or(150.0)
                .max(0.0) as u64,
            strip_fillers: read_bool(stored, keys::STRIP_FILLERS).unwrap_or(false),
            spoken_commands: read_bool(stored, keys::SPOKEN_COMMANDS).unwrap_or(true),
            apply_corrections: read_bool(stored, keys::APPLY_CORRECTIONS).unwrap_or(false),
            normalise_punctuation: read_bool(stored, keys::NORMALISE_PUNCTUATION).unwrap_or(true),
            capitalise_sentences: read_bool(stored, keys::CAPITALISE_SENTENCES).unwrap_or(true),
            audio_feedback: read_bool(stored, keys::AUDIO_FEEDBACK).unwrap_or(true),
        }
    }
}

type Stored = std::collections::HashMap<String, SettingValue>;

/// Most-used first; a stable sort, so unused languages keep the user's order.
fn rank_by_history(languages: &mut [LanguageCode], counts: &[LanguageCount]) {
    let uses = |language: &LanguageCode| {
        counts
            .iter()
            .find(|count| count.language == language.as_str())
            .map_or(0, |count| count.session_count)
    };
    languages.sort_by_key(|language| std::cmp::Reverse(uses(language)));
}

/// Real speech decodes slower than the probe predicts: the probe is a tone that
/// emits few tokens, and the first decode after launch is colder still. On an
/// i9 MacBook Pro (probe 0.75x) the first 3s tail took 15.9s, 3.9x the
/// prediction, so the prediction is multiplied by five.
const DECODE_HEADROOM: f64 = 5.0;
/// Fixed slack for queueing, assembly and the hop back to the actor.
const FIXED_HEADROOM_MS: f64 = 2_000.0;
/// However slow the machine, a recording finishes within two minutes.
const MAX_ADAPTIVE_FINALIZE_MS: u64 = 120_000;

/**
 * SOURCE OF TRUTH KEYWORDS: adaptive_finalize_ms, finalize_deadline,
 *   finalize_timeout_scaling, realtime_factor_deadline, slow_mac_timeout
 * WHAT:  The finalize deadline for one recording: the user's
 *        `transcription.finalize_timeout_ms`, stretched to what this machine
 *        needs to decode the audio still outstanding.
 * WHY:   The setting's 8s default assumes Apple Silicon, where the tail decodes
 *        in ~100ms. On an Intel Mac a decode runs slower than the speech it
 *        decodes, so a fixed 8s cut off every dictation longer than a few words
 *        and delivered nothing. Derived from the realtime factor measured at
 *        engine prepare rather than a per-machine table, so it follows the
 *        hardware it is actually on. Never shorter than the user's setting, so
 *        an explicit longer timeout is honoured; never longer than the cap, so
 *        a hung decode still ends. An unmeasured factor (0.0) derives nothing.
 * WHERE: The session actor's hand_off_to_delivery, with this recording's
 *        `settings.finalize_timeout_ms`.
 */
pub fn adaptive_finalize_ms(setting_ms: u64, realtime_factor: f32, audio_to_decode_ms: u64) -> u64 {
    if !realtime_factor.is_finite() || realtime_factor <= 0.0 {
        return setting_ms;
    }
    let decode_ms = audio_to_decode_ms as f64 / f64::from(realtime_factor);
    let derived = (decode_ms * DECODE_HEADROOM + FIXED_HEADROOM_MS).ceil() as u64;
    setting_ms.max(derived.min(MAX_ADAPTIVE_FINALIZE_MS))
}

/**
 * WHAT:  A stored value if present and the right shape, otherwise the
 *        registry's declared default.
 * WHY:   Falling back to the DECLARATION rather than to a literal means the
 *        default lives in exactly one place — the registry — and adding a
 *        setting never requires remembering to mirror its default here.
 */
fn effective_setting(stored: &Stored, key: &str) -> Option<SettingValue> {
    stored
        .get(key)
        .cloned()
        .or_else(|| registry::setting_def(key).map(|def| def.default.clone()))
}

fn read_bool(stored: &Stored, key: &str) -> Option<bool> {
    match effective_setting(stored, key)? {
        SettingValue::Bool(value) => Some(value),
        _ => None,
    }
}

fn read_number(stored: &Stored, key: &str) -> Option<f64> {
    match effective_setting(stored, key)? {
        SettingValue::Number(value) => Some(value),
        _ => None,
    }
}

fn read_choices(stored: &Stored, key: &str) -> Vec<String> {
    match effective_setting(stored, key) {
        Some(SettingValue::Choices(values)) => values,
        _ => Vec::new(),
    }
}

fn read_choice(stored: &Stored, key: &str) -> Option<String> {
    match effective_setting(stored, key)? {
        SettingValue::Choice(value) | SettingValue::Text(value) => Some(value),
        _ => None,
    }
}

impl SessionSettings {
    /// Pure registry defaults, with no database read at all.
    pub fn defaults() -> Self {
        Self::from_stored(&Stored::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> Stored {
        Stored::new()
    }

    #[test]
    fn my_languages_are_ranked_most_used_first() {
        let mut languages = vec![
            LanguageCode("ar".into()),
            LanguageCode("fr".into()),
            LanguageCode("en".into()),
        ];
        let counts = [
            LanguageCount { language: "en".into(), session_count: 53 },
            LanguageCount { language: "ar".into(), session_count: 6 },
        ];
        rank_by_history(&mut languages, &counts);
        assert_eq!(
            languages,
            vec![
                LanguageCode("en".into()),
                LanguageCode("ar".into()),
                LanguageCode("fr".into()),
            ]
        );
    }

    #[test]
    fn a_fast_machine_keeps_the_users_finalize_timeout() {
        // Apple Silicon: 35x realtime, a 5s tail derives ~2.7s — the 8s stands.
        assert_eq!(adaptive_finalize_ms(8_000, 35.0, 5_000), 8_000);
    }

    #[test]
    fn a_slow_machine_gets_the_time_its_decode_needs() {
        // Intel: 0.5x realtime, 5s of audio predicts 10s; x5 and +2s.
        assert_eq!(adaptive_finalize_ms(8_000, 0.5, 5_000), 52_000);
    }

    #[test]
    fn the_adaptive_timeout_is_capped_and_never_below_the_setting() {
        assert_eq!(
            adaptive_finalize_ms(8_000, 0.05, 60_000),
            MAX_ADAPTIVE_FINALIZE_MS
        );
        // An explicit longer setting is honoured even on fast hardware.
        assert_eq!(adaptive_finalize_ms(30_000, 35.0, 5_000), 30_000);
    }

    #[test]
    fn an_unmeasured_engine_falls_back_to_the_setting() {
        assert_eq!(adaptive_finalize_ms(8_000, 0.0, 5_000), 8_000);
        assert_eq!(adaptive_finalize_ms(8_000, f32::NAN, 5_000), 8_000);
    }

    #[test]
    fn an_unwritten_setting_resolves_to_its_registry_default() {
        // A fresh install has no rows at all, so this is the normal path.
        let stored = empty();
        assert_eq!(read_bool(&stored, keys::AUTO_PASTE), Some(true));
        assert_eq!(read_bool(&stored, keys::STRIP_FILLERS), Some(false));
        assert_eq!(read_number(&stored, keys::CANCEL_COUNTDOWN_MS), Some(3000.0));
    }

    #[test]
    fn a_stored_value_beats_the_default() {
        let mut stored = empty();
        stored.insert(keys::AUTO_PASTE.to_string(), SettingValue::Bool(false));
        assert_eq!(read_bool(&stored, keys::AUTO_PASTE), Some(false));
    }

    #[test]
    fn a_value_of_the_wrong_shape_is_ignored_rather_than_crashing() {
        // Written by an older build, or corrupted. The caller's own fallback
        // takes over rather than the app refusing to record.
        let mut stored = empty();
        stored.insert(
            keys::AUTO_PASTE.to_string(),
            SettingValue::Text("yes".into()),
        );
        assert_eq!(read_bool(&stored, keys::AUTO_PASTE), None);
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: paste_delays_reach_session_settings
     * WHAT:  Both paste delays load into SessionSettings, defaulted and stored.
     * WHY:   These two were declared, rendered, saved and read by nothing for
     *        as long as they have existed — the injector held its own timing
     *        and the only route in was a builder no code called. This asserts
     *        the first half of the route that replaced it; the second half —
     *        that the adapter uses what it is handed — is
     *        `the_paste_timing_comes_from_the_request`.
     */
    #[test]
    fn the_paste_delays_load_into_the_session_settings() {
        let defaults = SessionSettings::from_stored(&empty());
        assert_eq!(defaults.paste_delay_ms, 40);
        assert_eq!(defaults.clipboard_restore_delay_ms, 150);

        let mut stored = empty();
        stored.insert(keys::PASTE_DELAY_MS.to_string(), SettingValue::Number(120.0));
        stored.insert(
            keys::CLIPBOARD_RESTORE_DELAY_MS.to_string(),
            SettingValue::Number(400.0),
        );

        let tuned = SessionSettings::from_stored(&stored);
        assert_eq!(tuned.paste_delay_ms, 120);
        assert_eq!(tuned.clipboard_restore_delay_ms, 400);
    }

    /**
     * WHAT:  A negative delay cannot become an enormous one.
     * WHY:   `as u64` on a negative f64 saturates to 0 in Rust, but relying on
     *        that is relying on a cast's edge case. A hand-edited database with
     *        -1 must mean "no delay", never 18 quintillion milliseconds.
     */
    #[test]
    fn a_negative_paste_delay_clamps_to_zero() {
        let mut stored = empty();
        stored.insert(keys::PASTE_DELAY_MS.to_string(), SettingValue::Number(-5.0));
        assert_eq!(SessionSettings::from_stored(&stored).paste_delay_ms, 0);
    }

    #[test]
    fn an_unknown_key_has_no_default_and_no_value() {
        assert_eq!(read_bool(&empty(), "not.a.setting"), None);
    }

    #[test]
    fn the_auto_language_sentinel_is_not_treated_as_a_language_code() {
        // "auto" must become None, or we would pin a language literally called
        // "auto" and get nothing back from the engine.
        let mut stored = empty();
        stored.insert(
            keys::LANGUAGE.to_string(),
            SettingValue::Choice("auto".into()),
        );
        let resolved = match read_choice(&stored, keys::LANGUAGE) {
            Some(code) if code != crate::types::AUTO_LANGUAGE => Some(LanguageCode(code)),
            _ => None,
        };
        assert!(resolved.is_none());
    }

    /// Original by default; a stored choice — or a profile layered over the
    /// globals the way `load_for_app` does — switches the session to English.
    #[test]
    fn the_output_choice_loads_from_globals_and_app_profiles() {
        assert_eq!(SessionSettings::from_stored(&empty()).output, TranscriptOutput::Original);

        let english = || SettingValue::Choice(TranscriptOutput::English.setting_value().into());
        let mut stored = empty();
        stored.insert(keys::OUTPUT_LANGUAGE.to_string(), english());
        assert_eq!(SessionSettings::from_stored(&stored).output, TranscriptOutput::English);

        let mut layered = empty();
        layered.insert(
            keys::OUTPUT_LANGUAGE.to_string(),
            SettingValue::Choice(TranscriptOutput::Original.setting_value().into()),
        );
        layered.extend([(keys::OUTPUT_LANGUAGE.to_string(), english())]);
        assert!(SessionSettings::from_stored(&layered).output.translates());
    }
}
