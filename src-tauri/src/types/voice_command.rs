/*!
 * SOURCE OF TRUTH KEYWORDS: SessionCommand, LastDelivery, EraseDecision,
 *   EraseRefusal, delete_that, undo_that, voice_command, ERASE_WINDOW
 * WHAT:  The vocabulary of a dictation that is an instruction rather than
 *        words: which command it was, what the last paste was, and whether
 *        that paste may still be taken back.
 * WHY:   Kept apart from the session vocabulary because none of it crosses
 *        IPC — a command never reaches the UI as a type, only as its effect
 *        (a History row and chat message marked Deleted, or a notice).
 *        `delivered_at` is an Instant, not a wall clock, so the two-minute
 *        window cannot be stretched or shrunk by the clock changing.
 * WHERE: Detected and decided by session/voice_commands.rs; LastDelivery is
 *        held by session/last_delivery.rs (DeliveryLedger).
 */

use std::time::{Duration, Instant};

use super::session::SessionId;

/// How long after a paste "delete that" may still take it back. Past this the
/// user has very likely typed beside it, and Backspace would eat their words.
pub const ERASE_WINDOW: Duration = Duration::from_secs(120);

/**
 * SOURCE OF TRUTH KEYWORDS: SessionCommand
 * WHAT:  A whole dictation recognised as a command about the previous one.
 * WHY:   Erase types Backspace once per character pasted; Undo sends ⌘Z and
 *        lets the app undo its own paste — the better choice in an app with
 *        rich text, where the character count can be wrong.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCommand {
    Erase,
    Undo,
}

/**
 * SOURCE OF TRUTH KEYWORDS: LastDelivery
 * WHAT:  The most recent dictation that was actually pasted.
 * WHY:   Only a real paste is recorded: text left on the clipboard was never
 *        typed anywhere, so there is nothing to take back.
 */
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastDelivery {
    pub session_id: SessionId,
    pub target_bundle_id: String,
    /// For the notice: "you are no longer in Notes".
    pub target_name: String,
    /// User-perceived characters, the unit one Backspace removes.
    pub grapheme_count: usize,
    pub delivered_at: Instant,
}

/**
 * SOURCE OF TRUTH KEYWORDS: EraseRefusal
 * WHAT:  Why a delete/undo command was not carried out.
 * WHERE: Turned into the notice by session/voice_commands.rs.
 */
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EraseRefusal {
    /// No paste is on record (none yet, clipboard-only, or already taken back).
    NothingPasted,
    /// The paste is older than ERASE_WINDOW.
    TooLate,
    /// Another app is in front; keystrokes would land there instead.
    AppChanged { target_name: String },
}

/// The outcome of the pure erase rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EraseDecision {
    Act(LastDelivery),
    Refuse(EraseRefusal),
}
