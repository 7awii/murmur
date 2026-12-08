/*!
 * SOURCE OF TRUTH KEYWORDS: judge_among, my_languages, AutoAmong,
 *   restricted_language_detection, SETTLE_SHARE, CLOSE_MARGIN, tie_breaker,
 *   language_probabilities
 * WHAT:  Turns whisper's detection scores into a LanguageVerdict: the language
 *        to decode this chunk in, chosen only among the candidates, and
 *        whether the call was decisive enough to lock the recording to.
 * WHY:   Whisper scores all 99 languages, and on a short or accented fragment
 *        its top answer can be one the user never speaks — then it decodes
 *        their Arabic as if it were Persian. Restricting the choice to the
 *        user's own languages removes that class of wrong answer.
 *        The second half matters as much: whisper's language token is also the
 *        OUTPUT language. Pinned to "ar", it renders English speech as Arabic
 *        text (and finishes with "وشكرا لكم على المشاهدة"), so a close call
 *        must neither win on a coin flip nor be locked for the whole
 *        recording. A close call goes to the earliest-listed candidate —
 *        the caller lists the user's most-used language first — and is never
 *        `settled`, so the next chunk detects again on more audio.
 * WHERE: adapters/whisper/detection.rs, for LanguageHint::Auto and AutoAmong.
 */

use crate::types::{LanguageCode, LanguageVerdict};

/// A detection must give its language at least this share of the candidates'
/// probability before the recording is locked to it. Below it the chunk still
/// decodes in the chosen language, but the next chunk detects again.
pub const SETTLE_SHARE: f32 = 0.8;

/// Candidates within this share of the leader are a tie: the earliest-listed
/// one (the user's most-used language) is chosen, and nothing is locked.
pub const CLOSE_MARGIN: f32 = 0.2;

/**
 * WHAT:  The verdict among `candidates`, in the caller's preference order, or
 *        None when no candidate is a language whisper knows (the caller then
 *        decodes unpinned).
 * WHY:   Shares are renormalised over the candidates so "0.8" means the same
 *        thing with two candidates as with ninety-nine.
 */
pub fn judge_among(probabilities: &[f32], candidates: &[LanguageCode]) -> Option<LanguageVerdict> {
    let scored: Vec<(&LanguageCode, f32)> = candidates
        .iter()
        .filter_map(|language| {
            let id = whisper_rs::get_lang_id(language.as_str())?;
            let probability = *probabilities.get(usize::try_from(id).ok()?)?;
            Some((language, probability.max(0.0)))
        })
        .collect();
    let total: f32 = scored.iter().map(|(_, p)| p).sum();
    let share = |p: f32| if total > 0.0 { p / total } else { 0.0 };

    let (leader, top) = scored
        .iter()
        .map(|(language, p)| (*language, share(*p)))
        // Strictly greater, so an exact tie keeps the earlier-listed language.
        .fold(None, |best: Option<(&LanguageCode, f32)>, (language, s)| match best {
            Some((_, best_share)) if best_share >= s => best,
            _ => Some((language, s)),
        })?;
    let runner_up = scored
        .iter()
        .filter(|(language, _)| *language != leader)
        .map(|(_, p)| share(*p))
        .fold(0.0_f32, f32::max);
    let margin = if scored.len() == 1 { 1.0 } else { top - runner_up };

    if margin < CLOSE_MARGIN {
        // A tie: the user's most-used language among the close ones.
        let (language, p) = scored
            .iter()
            .find(|(_, p)| share(*p) > top - CLOSE_MARGIN)
            .map(|(language, p)| (*language, share(*p)))
            .unwrap_or((leader, top));
        return Some(LanguageVerdict {
            language: language.clone(),
            share: p,
            margin,
            settled: false,
        });
    }

    Some(LanguageVerdict {
        language: leader.clone(),
        share: top,
        margin,
        settled: top >= SETTLE_SHARE,
    })
}

/// Every language whisper knows, for plain `Auto`: the same judgement, with
/// no restriction.
pub fn all_languages() -> Vec<LanguageCode> {
    (0..=whisper_rs::get_lang_max_id())
        .filter_map(whisper_rs::get_lang_str)
        .map(|code| LanguageCode(code.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scores(pairs: &[(&str, f32)]) -> Vec<f32> {
        let mut probabilities = vec![0.0; whisper_rs::get_lang_max_id() as usize + 1];
        for (code, probability) in pairs {
            let id = whisper_rs::get_lang_id(code).expect("a whisper language") as usize;
            probabilities[id] = *probability;
        }
        probabilities
    }

    fn codes(list: &[&str]) -> Vec<LanguageCode> {
        list.iter().map(|code| LanguageCode((*code).into())).collect()
    }

    #[test]
    fn a_language_outside_the_users_set_is_never_chosen() {
        // Whisper's top answer is Persian; the user speaks Arabic and English.
        let probabilities = scores(&[("fa", 0.6), ("ar", 0.3), ("en", 0.02)]);
        let verdict = judge_among(&probabilities, &codes(&["ar", "en"])).expect("a verdict");
        assert_eq!(verdict.language, LanguageCode("ar".into()));
        assert!(verdict.settled, "ar holds ~94% of the user's languages");
    }

    #[test]
    fn a_decisive_lead_wins_and_settles() {
        let probabilities = scores(&[("ar", 0.05), ("en", 0.9)]);
        let verdict = judge_among(&probabilities, &codes(&["ar", "en"])).expect("a verdict");
        assert_eq!(verdict.language, LanguageCode("en".into()));
        assert!(verdict.settled);
    }

    /// The reported bug's shape: English with an accent, Arabic scored a hair
    /// higher. A coin flip must not decide the recording's language.
    #[test]
    fn a_close_call_goes_to_the_most_used_language_and_does_not_settle() {
        let probabilities = scores(&[("ar", 0.47), ("en", 0.43)]);
        let verdict = judge_among(&probabilities, &codes(&["en", "ar"])).expect("a verdict");
        assert_eq!(verdict.language, LanguageCode("en".into()));
        assert!(!verdict.settled);

        // The same scores for someone who mostly dictates Arabic.
        let verdict = judge_among(&probabilities, &codes(&["ar", "en"])).expect("a verdict");
        assert_eq!(verdict.language, LanguageCode("ar".into()));
        assert!(!verdict.settled);
    }

    /// The tie-breaker is ONLY a tie-breaker: genuine Arabic from a mostly
    /// English user must still come back Arabic.
    #[test]
    fn history_never_overrides_a_clear_lead() {
        let probabilities = scores(&[("ar", 0.7), ("en", 0.3)]);
        let verdict = judge_among(&probabilities, &codes(&["en", "ar"])).expect("a verdict");
        assert_eq!(verdict.language, LanguageCode("ar".into()));
        assert!(!verdict.settled, "70% is a lead, not a lock");
    }

    #[test]
    fn a_single_candidate_is_its_own_verdict() {
        let probabilities = scores(&[("en", 0.5)]);
        let verdict = judge_among(&probabilities, &codes(&["en"])).expect("a verdict");
        assert_eq!(verdict.language, LanguageCode("en".into()));
        assert!(verdict.settled);
    }

    #[test]
    fn an_unknown_code_is_ignored_rather_than_chosen() {
        let probabilities = scores(&[("en", 0.5)]);
        assert_eq!(judge_among(&probabilities, &codes(&["xx"])), None);
    }

    #[test]
    fn plain_auto_considers_every_language() {
        let all = all_languages();
        assert!(all.len() > 90);
        let probabilities = scores(&[("fr", 0.95), ("en", 0.05)]);
        let verdict = judge_among(&probabilities, &all).expect("a verdict");
        assert_eq!(verdict.language, LanguageCode("fr".into()));
        assert!(verdict.settled);
    }
}
