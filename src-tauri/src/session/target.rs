/*!
 * SOURCE OF TRUTH KEYWORDS: delivery_target, choose_delivery_target,
 *   paste_target, last_external_app, frontmost_at_start
 * WHAT:  Which app a recording's words are pasted back into: the app in front
 *        when the recording started, unless that was Murmur itself, in which
 *        case the last other app the user was in.
 * WHY:   The paste used to go to whatever was frontmost at the END. With the
 *        chat window or Settings open, Murmur was often in front by then, so
 *        the words landed in Murmur and never reached the field they were
 *        spoken for (user log, 2026-12-08: frontmost=com.webprodigies.murmur
 *        at many bubble clicks). Chosen once, at the start, because that is the
 *        moment the user's intent is unambiguous.
 * WHERE: SessionActor::persist_row at session start; the choice travels on
 *        PendingDelivery to the InjectionRequest.
 */

use crate::ports::FrontmostApp;

pub fn choose_delivery_target(
    at_start: Option<FrontmostApp>,
    last_external: Option<FrontmostApp>,
) -> Option<FrontmostApp> {
    at_start
        .filter(|app| !app.is_self)
        .or(last_external)
        .filter(|app| !app.is_self)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(bundle_id: &str, is_self: bool) -> FrontmostApp {
        FrontmostApp {
            bundle_id: bundle_id.into(),
            name: bundle_id.into(),
            is_self,
        }
    }

    #[test]
    fn the_app_in_front_at_the_start_is_the_target() {
        let notes = app("com.apple.Notes", false);
        assert_eq!(
            choose_delivery_target(Some(notes.clone()), Some(app("com.apple.Safari", false))),
            Some(notes)
        );
    }

    #[test]
    fn murmur_in_front_at_the_start_falls_back_to_the_last_other_app() {
        let safari = app("com.apple.Safari", false);
        assert_eq!(
            choose_delivery_target(
                Some(app("com.webprodigies.murmur", true)),
                Some(safari.clone())
            ),
            Some(safari),
            "the chat window or Settings in front must not become the paste target"
        );
    }

    #[test]
    fn murmur_is_never_a_target_even_with_nothing_to_fall_back_to() {
        assert_eq!(
            choose_delivery_target(Some(app("com.webprodigies.murmur", true)), None),
            None
        );
        assert_eq!(
            choose_delivery_target(None, Some(app("com.webprodigies.murmur", true))),
            None
        );
    }

    #[test]
    fn with_nothing_known_at_the_start_the_last_other_app_is_used() {
        let notes = app("com.apple.Notes", false);
        assert_eq!(
            choose_delivery_target(None, Some(notes.clone())),
            Some(notes)
        );
    }
}
