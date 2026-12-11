/*!
 * SOURCE OF TRUTH KEYWORDS: HoverIntent, HoverSample, HoverAction,
 *   hover_open_delay, hover_close_delay, open_on_hover, chat_hover_timing,
 *   opened_by_hover, hover_rearm
 * WHAT:  The pure timing rules behind "hover the bubble to open the chat,
 *        leave both to close it": one pointer sample in, Open / Close / nothing
 *        out.
 * WHY:   Pure and clock-free (the caller passes `now`), so every timing rule
 *        is unit-tested without a window or a pointer. The rules:
 *          - Resting on the bubble for HOVER_OPEN_DELAY opens the chat, once
 *            per visit: the pointer has to leave the bubble before hover can
 *            open it again — otherwise closing the chat with a double-click or
 *            the bubble's menu would reopen it under the resting pointer.
 *          - A press on the bubble cancels the pending open for that visit: a
 *            click is dictation, a press-and-move is a drag; neither asked for
 *            the chat.
 *          - Only a chat THIS opened closes on leave. A chat opened on
 *            purpose (double-click) stays until ×, Escape or another
 *            double-click, as it always has.
 *          - It closes once the pointer has been outside BOTH windows for
 *            HOVER_CLOSE_DELAY, and never while `held` (pinned, correction
 *            field or a menu open — the caller folds those in) or while a
 *            mouse button is down (selecting text, dragging either window).
 *          - A chat that was closed some other way is forgotten, so a later
 *            explicit open is not mistaken for a hover open.
 * WHERE: Driven by overlay/hover.rs, which samples the pointer on the main
 *        thread and carries out the action through the overlay owner.
 */

use std::time::{Duration, Instant};

/// How long the pointer rests on the bubble before the chat opens.
pub const HOVER_OPEN_DELAY: Duration = Duration::from_millis(350);

/// How long the pointer stays outside both windows before the chat closes.
pub const HOVER_CLOSE_DELAY: Duration = Duration::from_millis(600);

/// One look at the pointer and the two windows.
#[derive(Debug, Clone, Copy)]
pub struct HoverSample {
    pub now: Instant,
    pub over_bubble: bool,
    pub over_chat: bool,
    pub chat_visible: bool,
    /// Any mouse button is down: a click, a drag, a text selection.
    pub button_down: bool,
    /// Something keeps the chat open: the pin, the correction field, a menu.
    pub held: bool,
}

/// What the caller should do after a sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoverAction {
    None,
    Open,
    Close,
}

/**
 * SOURCE OF TRUTH KEYWORDS: HoverIntent
 * WHAT:  The machine's memory between samples.
 */
#[derive(Debug, Clone)]
pub struct HoverIntent {
    /// When the pointer arrived on the bubble, for the open delay.
    over_bubble_since: Option<Instant>,
    /// When the pointer left both windows, for the close delay.
    outside_since: Option<Instant>,
    /// Hover may open the chat on this visit to the bubble.
    armed: bool,
    /// The chat that is showing was opened by hover.
    opened_by_hover: bool,
}

impl Default for HoverIntent {
    fn default() -> Self {
        Self {
            over_bubble_since: None,
            outside_since: None,
            armed: true,
            opened_by_hover: false,
        }
    }
}

impl HoverIntent {
    pub fn step(&mut self, sample: HoverSample) -> HoverAction {
        if !sample.chat_visible {
            // Closed by ×, Escape, double-click or the menu: not ours any more.
            self.opened_by_hover = false;
            self.outside_since = None;
        }

        if sample.over_bubble {
            self.outside_since = None;
            if sample.button_down {
                self.armed = false;
            }
            let since = *self.over_bubble_since.get_or_insert(sample.now);
            let rested = sample.now.saturating_duration_since(since) >= HOVER_OPEN_DELAY;
            if self.armed && rested && !sample.chat_visible {
                self.armed = false;
                self.opened_by_hover = true;
                return HoverAction::Open;
            }
            return HoverAction::None;
        }

        // Off the bubble: the next visit may open again.
        self.over_bubble_since = None;
        if !sample.button_down {
            self.armed = true;
        }

        if !sample.chat_visible || !self.opened_by_hover {
            return HoverAction::None;
        }
        if sample.over_chat || sample.held || sample.button_down {
            self.outside_since = None;
            return HoverAction::None;
        }
        let since = *self.outside_since.get_or_insert(sample.now);
        if sample.now.saturating_duration_since(since) >= HOVER_CLOSE_DELAY {
            self.opened_by_hover = false;
            self.outside_since = None;
            return HoverAction::Close;
        }
        HoverAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    /// A scripted pointer: where it is, and what the windows are doing.
    struct Script {
        start: Instant,
        machine: HoverIntent,
        chat_visible: bool,
    }

    #[derive(Clone, Copy, Default)]
    struct At {
        bubble: bool,
        chat: bool,
        button: bool,
        held: bool,
    }

    const BUBBLE: At = At { bubble: true, chat: false, button: false, held: false };
    const CHAT: At = At { bubble: false, chat: true, button: false, held: false };
    const AWAY: At = At { bubble: false, chat: false, button: false, held: false };

    impl Script {
        fn new() -> Self {
            Self {
                start: Instant::now(),
                machine: HoverIntent::default(),
                chat_visible: false,
            }
        }

        /// One sample at `ms` after the start; applies the action like the
        /// runtime does, and returns it.
        fn at(&mut self, ms: u64, at: At) -> HoverAction {
            let action = self.machine.step(HoverSample {
                now: self.start + MS(ms),
                over_bubble: at.bubble,
                over_chat: at.chat,
                chat_visible: self.chat_visible,
                button_down: at.button,
                held: at.held,
            });
            match action {
                HoverAction::Open => self.chat_visible = true,
                HoverAction::Close => self.chat_visible = false,
                HoverAction::None => {}
            }
            action
        }
    }

    #[test]
    fn resting_on_the_bubble_opens_the_chat_after_the_delay() {
        let mut s = Script::new();
        assert_eq!(s.at(0, BUBBLE), HoverAction::None);
        assert_eq!(s.at(300, BUBBLE), HoverAction::None, "too soon: passing over is not intent");
        assert_eq!(s.at(350, BUBBLE), HoverAction::Open);
        assert_eq!(s.at(500, BUBBLE), HoverAction::None, "opens once");
    }

    #[test]
    fn passing_over_the_bubble_does_not_open_it() {
        let mut s = Script::new();
        s.at(0, BUBBLE);
        s.at(200, AWAY);
        assert_eq!(s.at(400, BUBBLE), HoverAction::None, "the dwell restarts on return");
        assert_eq!(s.at(750, BUBBLE), HoverAction::Open);
    }

    #[test]
    fn a_click_on_the_bubble_does_not_open_the_chat() {
        let mut s = Script::new();
        s.at(0, BUBBLE);
        s.at(100, At { button: true, ..BUBBLE });
        assert_eq!(s.at(900, BUBBLE), HoverAction::None, "the click was dictation, not the chat");
        s.at(1000, AWAY);
        s.at(1100, BUBBLE);
        assert_eq!(s.at(1450, BUBBLE), HoverAction::Open, "the next visit may open again");
    }

    #[test]
    fn leaving_both_windows_closes_the_chat_after_the_delay() {
        let mut s = Script::new();
        s.at(0, BUBBLE);
        s.at(350, BUBBLE);
        assert_eq!(s.at(400, AWAY), HoverAction::None);
        assert_eq!(s.at(900, AWAY), HoverAction::None, "too soon");
        assert_eq!(s.at(1000, AWAY), HoverAction::Close);
    }

    #[test]
    fn moving_from_the_bubble_to_the_chat_keeps_it_open() {
        let mut s = Script::new();
        s.at(0, BUBBLE);
        s.at(350, BUBBLE);
        s.at(400, AWAY);
        s.at(700, CHAT);
        assert_eq!(s.at(5000, CHAT), HoverAction::None);
        s.at(5100, AWAY);
        assert_eq!(s.at(5600, AWAY), HoverAction::None, "the clock restarted on leaving");
        assert_eq!(s.at(5700, AWAY), HoverAction::Close);
    }

    #[test]
    fn a_held_chat_never_closes_on_leave() {
        let mut s = Script::new();
        s.at(0, BUBBLE);
        s.at(350, BUBBLE);
        let held = At { held: true, ..AWAY };
        s.at(400, held);
        assert_eq!(s.at(10_000, held), HoverAction::None, "pinned / correcting / menu open");
        s.at(10_100, AWAY);
        assert_eq!(s.at(10_700, AWAY), HoverAction::Close, "released: the delay starts then");
    }

    #[test]
    fn a_pressed_button_outside_never_closes_it() {
        let mut s = Script::new();
        s.at(0, BUBBLE);
        s.at(350, BUBBLE);
        let selecting = At { button: true, ..AWAY };
        s.at(400, selecting);
        assert_eq!(s.at(3000, selecting), HoverAction::None, "a selection or drag ran outside");
    }

    #[test]
    fn a_chat_opened_on_purpose_is_not_closed_by_leaving() {
        let mut s = Script::new();
        s.chat_visible = true; // the double-click opened it
        s.at(0, AWAY);
        assert_eq!(s.at(5000, AWAY), HoverAction::None);
    }

    #[test]
    fn a_chat_closed_while_on_the_bubble_is_not_reopened_by_the_resting_pointer() {
        let mut s = Script::new();
        s.at(0, BUBBLE);
        s.at(350, BUBBLE);
        s.chat_visible = false; // double-click or the bubble's menu closed it
        assert_eq!(s.at(2000, BUBBLE), HoverAction::None);
        s.at(2100, AWAY);
        s.at(2200, BUBBLE);
        assert_eq!(s.at(2550, BUBBLE), HoverAction::Open);
    }

    #[test]
    fn a_hover_chat_closed_by_hand_then_reopened_on_purpose_stays() {
        let mut s = Script::new();
        s.at(0, BUBBLE);
        s.at(350, BUBBLE);
        s.chat_visible = false; // ×
        s.at(400, AWAY);
        s.chat_visible = true; // then a double-click
        assert_eq!(s.at(5000, AWAY), HoverAction::None);
    }
}
