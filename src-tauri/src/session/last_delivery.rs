/*!
 * SOURCE OF TRUTH KEYWORDS: DeliveryLedger, LastDelivery, record_paste,
 *   take_last, peek_last, last_paste
 * WHAT:  The one record of the most recent paste Murmur made: which dictation,
 *        into which app, how many characters, and when.
 * WHY:   "Delete that" needs to know what it would be deleting, and only the
 *        code that pasted knows. Shared behind one Arc by AppState and
 *        SessionContext (like ConversationFeed), so a paste made by the
 *        delivery worker and one made by the insert_text command land in the
 *        same record — whichever was last is the one a command acts on.
 *        Taken, not read, when a command acts, so a second "delete that"
 *        cannot erase further back than the paste it was shown.
 * WHERE: Written by session/delivery.rs after a successful paste; taken by
 *        session/voice_commands.rs.
 */

use parking_lot::Mutex;

use crate::types::LastDelivery;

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

    /// What a command would act on, without consuming it.
    pub fn peek_last(&self) -> Option<LastDelivery> {
        self.last.lock().clone()
    }

    /// Consumes the record: it can be taken back once.
    pub fn take_last(&self) -> Option<LastDelivery> {
        self.last.lock().take()
    }
}
