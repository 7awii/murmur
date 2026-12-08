/*!
 * SOURCE OF TRUTH KEYWORDS: expand_spoken_commands, SPOKEN_COMMANDS,
 *   ENGLISH_SPOKEN_COMMANDS, ARABIC_SPOKEN_COMMANDS, spoken_commands_for,
 *   arabic_punctuation, new_line, new_paragraph
 * WHAT:  The spoken formatting commands ("new line", "comma", "فاصلة") per
 *        language, and the rule that turns them into the characters they name.
 * WHY:   One table per language, chosen by looking the language up in
 *        SPOKEN_COMMANDS — adding a language is a row, never a branch. A
 *        language with no row gets no expansion at all, for the reason the
 *        text.rs module WHY gives: a command word in one language is a real
 *        word in another.
 *
 *        Arabic writes its own comma, question mark and semicolon (، ؟ ؛), so
 *        its table emits those rather than the Latin marks; normalise_punctuation
 *        and ensure_terminal_punctuation know them too.
 * WHERE: Step 2 of RuleEnhancer::enhance (adapters/rules/mod.rs).
 */

use crate::types::LanguageCode;

use super::text::replace_whole_words;

/// Only the unambiguous ones. "period" is deliberately absent as a bare word
/// because it is a real noun — it is handled as "full stop" and "new line"
/// style multi-word phrases only.
const ENGLISH_SPOKEN_COMMANDS: &[(&str, &str)] = &[
    ("new paragraph", "\n\n"),
    ("new line", "\n"),
    ("full stop", "."),
    ("question mark", "?"),
    ("exclamation mark", "!"),
    ("open quote", "\""),
    ("close quote", "\""),
    ("open paren", "("),
    ("close paren", ")"),
    ("semicolon", ";"),
    ("colon", ":"),
    ("comma", ","),
];

/// Modern Standard Arabic. "فاصلة منقوطة" must win over "فاصلة" — the
/// longest-first sort in expand_spoken_commands guarantees it.
const ARABIC_SPOKEN_COMMANDS: &[(&str, &str)] = &[
    ("فقرة جديدة", "\n\n"),
    ("سطر جديد", "\n"),
    ("نقطة", "."),
    ("فاصلة منقوطة", "؛"),
    ("فاصلة", "،"),
    ("علامة استفهام", "؟"),
    ("علامة تعجب", "!"),
    ("نقطتان", ":"),
    ("فتح قوس", "("),
    ("إغلاق قوس", ")"),
];

/**
 * SOURCE OF TRUTH KEYWORDS: SPOKEN_COMMANDS, spoken_commands_for
 * WHAT:  Base language subtag -> that language's command table.
 * WHY:   The single place a language gains spoken commands.
 */
const SPOKEN_COMMANDS: &[(&str, &[(&str, &str)])] = &[
    ("en", ENGLISH_SPOKEN_COMMANDS),
    ("ar", ARABIC_SPOKEN_COMMANDS),
];

fn spoken_commands_for(language: Option<&LanguageCode>) -> &'static [(&'static str, &'static str)] {
    let Some(primary) = language.map(LanguageCode::primary) else {
        return &[];
    };
    SPOKEN_COMMANDS
        .iter()
        .find(|(code, _)| *code == primary)
        .map_or(&[], |(_, table)| table)
}

/**
 * WHAT:  Turns "new line", "comma" and friends into the characters they name.
 * WHY:   Matched longest-first so "new paragraph" is not consumed by "new
 *        line"'s prefix, and only on whole-word boundaries so "commander" is
 *        never rewritten to ",nder".
 * WHERE: Runs before punctuation normalisation, so what it inserts gets tidied.
 */
pub fn expand_spoken_commands(text: &str, language: Option<&LanguageCode>) -> String {
    let mut commands: Vec<&(&str, &str)> = spoken_commands_for(language).iter().collect();
    commands.sort_by_key(|(phrase, _)| std::cmp::Reverse(phrase.len()));

    let mut out = text.to_string();
    for (phrase, replacement) in commands {
        out = replace_whole_words(&out, phrase, replacement, false);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::rules::text::{ensure_terminal_punctuation, normalise_punctuation};

    fn english() -> LanguageCode {
        LanguageCode("en".into())
    }

    fn arabic() -> LanguageCode {
        LanguageCode("ar".into())
    }

    /// Expansion plus the punctuation tidy that follows it in the enhancer.
    fn arabic_pass(text: &str) -> String {
        ensure_terminal_punctuation(&normalise_punctuation(&expand_spoken_commands(
            text,
            Some(&arabic()),
        )))
    }

    #[test]
    fn spoken_commands_expand_longest_first() {
        let out = expand_spoken_commands("hello new paragraph world", Some(&english()));
        assert_eq!(out.trim(), "hello \n\n world".trim());
    }

    #[test]
    fn spoken_commands_do_not_fire_inside_a_longer_word() {
        // "commander" must survive a rule that replaces "comma".
        let out = expand_spoken_commands("the commander said", Some(&english()));
        assert_eq!(out, "the commander said");
    }

    #[test]
    fn spoken_commands_are_skipped_for_languages_without_a_table() {
        let hindi = LanguageCode("hi".into());
        let text = "comma new line";
        assert_eq!(expand_spoken_commands(text, Some(&hindi)), text);
        assert_eq!(expand_spoken_commands(text, None), text);
    }

    #[test]
    fn a_regional_tag_finds_its_base_language_table() {
        let us = LanguageCode("en-US".into());
        assert_eq!(expand_spoken_commands("a comma b", Some(&us)), "a , b");
    }

    #[test]
    fn every_arabic_command_expands_to_arabic_punctuation() {
        let table: &[(&str, &str)] = &[
            ("مرحبا فاصلة كيف حالك علامة استفهام", "مرحبا، كيف حالك؟"),
            ("انتبه علامة تعجب", "انتبه!"),
            ("أولا فاصلة منقوطة ثانيا", "أولا؛ ثانيا."),
            ("الموعد نقطتان غدا", "الموعد: غدا."),
            ("انتهى نقطة", "انتهى."),
            ("قال فتح قوس نعم إغلاق قوس", "قال (نعم)"),
        ];
        for (spoken, written) in table {
            assert_eq!(&arabic_pass(spoken), written, "for {spoken:?}");
        }
    }

    #[test]
    fn arabic_line_commands_insert_newlines() {
        let out = expand_spoken_commands("سطر أول سطر جديد سطر ثان فقرة جديدة نهاية", Some(&arabic()));
        assert_eq!(out, "سطر أول \n سطر ثان \n\n نهاية");
    }

    #[test]
    fn arabic_commands_never_fire_inside_a_longer_word() {
        // "نقطتان" is its own command, and "النقطة" is the noun with an article.
        assert_eq!(arabic_pass("النقطة مهمة"), "النقطة مهمة.");
        assert_eq!(expand_spoken_commands("نقطتان", Some(&arabic())), ":");
    }

    #[test]
    fn arabic_commands_do_not_fire_on_english_and_the_reverse() {
        assert_eq!(expand_spoken_commands("comma", Some(&arabic())), "comma");
        assert_eq!(expand_spoken_commands("فاصلة", Some(&english())), "فاصلة");
    }
}
