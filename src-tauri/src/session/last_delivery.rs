/*!
 * SOURCE OF TRUTH KEYWORDS: DeliveryLedger, LastDelivery, record_paste,
 *   take_last, peek_last, last_paste, record_pasted_text
 * WHAT:  The one record of the most recent paste Murmur made: which dictation,
 *        into which app, how many characters, and when.
 * WHY:   "Delete that" needs to know what it would be deleting, and only the
 *        code that pasted knows. Shared behind one Arc by AppState and
 *        SessionContext (like ConversationFeed), so a paste made by the
 *        delivery worker and one made by the insert_text command land in the
 *        same record — whichever was last is the one a command acts on.
 *        Taken, not read, when a command acts, so a second "delete that"
 *        cannot erase further back than the paste it was shown.
 * WHERE: Written by session/delivery.rs and session/review.rs after a
 *        successful paste; taken by
 *        session/voice_commands.rs.
 */

use std::time::Instant;

use parking_lot::Mutex;

use crate::ports::injector::FrontmostApp;
use crate::session::voice_commands::grapheme_count;
use crate::types::{LastDelivery, SessionId};

#[derive(Default)]
pub struct DeliveryLedger {
    last: Mutex<Option<LastDelivery>>,
}

impl DeliveryLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// A paste landed; it replaces whatever was recorded before.
    pub fn record_paste(&self, delivery: LastDelivery) {
        *self.last.lock() = Some(delivery);
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: record_pasted_text
     * WHAT:  Records `text` as pasted into `app` just now, for `session_id`.
     * WHY:   The one place a paste becomes a LastDelivery, so the worker and
     *        the insert_text command count characters the same way.
     */
    pub fn record_pasted_text(&self, session_id: &SessionId, app: &FrontmostApp, text: &str) {
        self.record_paste(LastDelivery {
            session_id: session_id.clone(),
            target_bundle_id: app.bundle_id.clone(),
            target_name: app.name.clone(),
            grapheme_count: grapheme_count(text),
            delivered_at: Instant::now(),
        });
    }

    /// What a command would act on, without consuming it.
    pub fn peek_last(&self) -> Option<LastDelivery> {
        self.last.lock().clone()
    }

    /// Consumes the record: it can be taken back once.
    pub fn take_last(&self) -> Option<LastDelivery> {
        self.last.lock().take()
    }
}
