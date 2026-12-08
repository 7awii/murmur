/*!
 * SOURCE OF TRUTH KEYWORDS: LiveStack, stacked_segments, segment_boundary,
 *   absorb_punctuation, withdrawn_segment, common_prefix, settle_spans
 * WHAT:  A session's live words as a stack of messages, one per decode that
 *        added words, built from the whole-text snapshots the live stream sends.
 * WHY:   The stream sends the WHOLE committed text after every decode, never a
 *        delta (types::LiveTranscript says why). A segment is therefore found
 *        by comparing snapshots: what the new one adds past the old one is the
 *        new segment. Boundaries are byte offsets into the text, so on stop
 *        each segment becomes a span of the delivered text and the words stay
 *        in History alone.
 *
 *        Two rules keep that honest:
 *        - Punctuation the next decode adds at the end of the previous one
 *          ("Hello there" -> "Hello there. How") belongs to the previous
 *          sentence, so the boundary moves past it.
 *        - Enhancement looks across seams and can rewrite words already shown.
 *          Segments that start after the rewrite are folded into the one the
 *          rewrite landed in and WITHDRAWN: sent once more with empty text so a
 *          view drops them, never persisted.
 * WHERE: Held per session by conversation/feed.rs (LiveThread).
 */

use crate::types::{ConversationMessage, MessageKind};

/**
 * SOURCE OF TRUTH KEYWORDS: LiveStack
 * WHAT:  The text the segments were cut from, each segment's start offset in
 *        it, and the messages a view is showing for them.
 * WHY:   `starts[i]` belongs to `messages[i]`; the two are only ever changed
 *        together. A message's text is its slice of `committed` exactly, with
 *        its leading space, so the slices join back into the whole text.
 */
#[derive(Default)]
pub(super) struct LiveStack {
    committed: String,
    starts: Vec<usize>,
    pub(super) messages: Vec<ConversationMessage>,
}

/// Byte length of the longest common prefix, on a char boundary.
fn common_prefix(a: &str, b: &str) -> usize {
    a.char_indices()
        .zip(b.chars())
        .find(|((_, x), y)| x != y)
        .map(|((at, _), _)| at)
        .unwrap_or_else(|| a.len().min(b.len()))
}

/// Bytes of punctuation at the start of `tail` that close the text before it.
fn closing_punctuation(tail: &str) -> usize {
    tail.char_indices()
        .find(|(_, c)| c.is_whitespace() || c.is_alphanumeric())
        .map(|(at, _)| at)
        .unwrap_or(tail.len())
}

impl LiveStack {
    pub(super) fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: apply_snapshot
     * WHAT:  Folds a new snapshot in. `new_message` makes the message for a
     *        new segment. Returns every message whose text changed — new ones,
     *        grown ones and withdrawn ones (empty text) — for the caller to emit.
     */
    pub(super) fn apply(
        &mut self,
        snapshot: &str,
        new_message: impl FnOnce() -> ConversationMessage,
    ) -> Vec<ConversationMessage> {
        if snapshot == self.committed {
            return Vec::new();
        }
        let agreed = common_prefix(&self.committed, snapshot);
        let mut withdrawn = self.fold_after(agreed);

        let mut cut = snapshot.len();
        if agreed == self.committed.len() || self.starts.is_empty() {
            let from = if self.starts.is_empty() { 0 } else { agreed };
            let tail = &snapshot[from..];
            let boundary = from + closing_punctuation(tail);
            if !snapshot[boundary..].trim().is_empty() {
                cut = boundary;
            }
        }

        let mut changed = Vec::new();
        if let (Some(&start), Some(last)) = (self.starts.last(), self.messages.last_mut()) {
            let text = &snapshot[start..cut];
            if last.text != text {
                last.text = text.to_string();
                changed.push(last.clone());
            }
        }
        if cut < snapshot.len() || self.starts.is_empty() {
            let start = if self.starts.is_empty() { 0 } else { cut };
            let mut message = new_message();
            message.text = snapshot[start..].to_string();
            self.starts.push(start);
            self.messages.push(message.clone());
            changed.push(message);
        }
        self.committed = snapshot.to_string();
        changed.append(&mut withdrawn);
        changed
    }

    /// Withdraws every segment that starts past `agreed`; the first stays.
    fn fold_after(&mut self, agreed: usize) -> Vec<ConversationMessage> {
        let keep = self
            .starts
            .iter()
            .skip(1)
            .take_while(|start| **start <= agreed)
            .count()
            + 1;
        if keep >= self.starts.len() {
            return Vec::new();
        }
        self.starts.truncate(keep);
        self.messages
            .split_off(keep)
            .into_iter()
            .map(|mut message| {
                message.text.clear();
                message
            })
            .collect()
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: settle_spans
     * WHAT:  On stop: each surviving segment's byte span of `final_text`, and
     *        the segments withdrawn because the final text disagrees with them.
     * WHY:   Delivery runs the same rules as the live text, so the final text
     *        is normally the last snapshot and every boundary survives. When it
     *        differs, segments past the disagreement fold into the one before,
     *        and the last surviving one runs to the end — every word of the
     *        final text is in exactly one span.
     */
    pub(super) fn settle(
        mut self,
        final_text: &str,
    ) -> (
        Vec<(ConversationMessage, usize, usize)>,
        Vec<ConversationMessage>,
    ) {
        let agreed = common_prefix(&self.committed, final_text);
        let withdrawn = self.fold_after(agreed);
        let mut ends: Vec<usize> = self.starts.iter().skip(1).copied().collect();
        ends.push(final_text.len());
        let spans = self
            .messages
            .into_iter()
            .zip(self.starts.into_iter().zip(ends))
            .map(|(mut message, (start, end))| {
                message.text = final_text[start..end].to_string();
                (message, start, end)
            })
            .collect();
        (spans, withdrawn)
    }

    /// Every message, emptied and re-kinded: the session ended with no words.
    pub(super) fn withdraw_all(self, kind: MessageKind) -> Vec<ConversationMessage> {
        self.messages
            .into_iter()
            .map(|mut message| {
                message.text.clear();
                message.kind = kind;
                message.language = None;
                message
            })
            .collect()
    }
}
