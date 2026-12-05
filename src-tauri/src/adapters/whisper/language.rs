/*!
 * SOURCE OF TRUTH KEYWORDS: pick_among, my_languages, AutoAmong,
 *   restricted_language_detection, lang_detect, language_probabilities
 * WHAT:  Chooses the most likely language from whisper's detection scores,
 *        considering only the languages the user speaks.
 * WHY:   Whisper scores all 99 languages, and on a short or accented fragment
 *        its top answer can be one the user never speaks — then it decodes
 *        their Arabic as if it were Persian, or translates it. Restricting the
 *        choice to the user's own languages removes that whole class of wrong
 *        answer. It costs nothing extra: auto mode runs this same detection
 *        pass inside `full()`; doing it here first and then decoding pinned is
 *        one detection either way.
 * WHERE: adapters/whisper/engine.rs, for LanguageHint::AutoAmong.
 */

use crate::types::LanguageCode;

/// The allowed language with the highest probability, or None when no
/// allowed language is one whisper knows (the caller then auto-detects).
pub fn pick_among(probabilities: &[f32], allowed: &[LanguageCode]) -> Option<LanguageCode> {
    allowed
        .iter()
        .filter_map(|language| {
            let id = whisper_rs::get_lang_id(language.as_str())?;
            let probability = *probabilities.get(usize::try_from(id).ok()?)?;
            Some((language, probability))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(language, _)| language.clone())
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

    #[test]
    fn a_language_outside_the_users_set_is_never_chosen() {
        // Whisper's top answer is Persian; the user speaks Arabic and English.
        let probabilities = scores(&[("fa", 0.6), ("ar", 0.3), ("en", 0.1)]);
        let allowed = [LanguageCode("ar".into()), LanguageCode("en".into())];
        assert_eq!(
            pick_among(&probabilities, &allowed),
            Some(LanguageCode("ar".into()))
        );
    }

    #[test]
    fn the_likeliest_of_the_users_languages_wins() {
        let probabilities = scores(&[("ar", 0.2), ("en", 0.7)]);
        let allowed = [LanguageCode("ar".into()), LanguageCode("en".into())];
        assert_eq!(
            pick_among(&probabilities, &allowed),
            Some(LanguageCode("en".into()))
        );
    }

    #[test]
    fn an_unknown_code_is_ignored_rather_than_chosen() {
        let probabilities = scores(&[("en", 0.5)]);
        assert_eq!(
            pick_among(&probabilities, &[LanguageCode("xx".into())]),
            None
        );
    }
}
