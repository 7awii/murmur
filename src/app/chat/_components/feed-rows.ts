/**
 * SOURCE OF TRUTH KEYWORDS: feedRows, FeedRow, dictation-divider-row,
 *   cancelled-dictation, listening-row, copy-all-text, review-row
 * WHAT:  Turns the feed's conversations (oldest first) into the rows the chat
 *        draws: a divider per dictation, then its segments in order.
 * WHY:   The grouping rules live in one pure function rather than in JSX:
 *          - A cancelled dictation is ONE marker, however many segments it had
 *            while live — Rust withdraws the rest, and Escape means gone.
 *          - A segment with no words is not drawn: that is how Rust withdraws a
 *            bubble that was folded into another (conversation/stack.rs).
 *          - A live dictation with nothing heard yet shows one "Listening…".
 *          - Copy all is offered only once a dictation has settled, and copies
 *            the segments joined exactly — they are consecutive spans of the
 *            History text, so the join IS what was pasted.
 *          - A dictation held for review (delivery PENDING) gets one "review"
 *            row after its segments; Insert pastes that same join.
 * WHERE: src/app/chat/Chat.tsx feeds the result to ChatThread.
 */

import type { ConversationMessage, ConversationThread, SessionId } from "@/lib/bindings";

export type FeedRow =
  | { kind: "divider"; key: string; thread: ConversationThread; copyAll: string | null }
  | { kind: "message"; key: string; message: ConversationMessage }
  | { kind: "listening"; key: string }
  | { kind: "review"; key: string; sessionId: SessionId; target: string | null; text: string };

const hasWords = (message: ConversationMessage) => message.text.trim().length > 0;

export function feedRows(threads: readonly ConversationThread[]): FeedRow[] {
  const rows: FeedRow[] = [];
  for (const thread of threads) {
    const id = thread.conversation.id;
    const cancelled = thread.messages.find((message) => message.kind === "TRANSCRIPT_CANCELLED");
    const live = thread.messages.some((message) => message.kind === "TRANSCRIPT_LIVE");
    const shown = thread.messages.filter(hasWords);
    const finals = shown.filter((message) => message.kind === "TRANSCRIPT_FINAL");
    const copyAll = !cancelled && !live && finals.length > 0 ? finals.map((m) => m.text).join("") : null;

    rows.push({ kind: "divider", key: `divider-${id}`, thread, copyAll });
    if (cancelled) {
      rows.push({ kind: "message", key: cancelled.id, message: cancelled });
    } else if (shown.length === 0 && live) {
      rows.push({ kind: "listening", key: `listening-${id}` });
    } else {
      for (const message of shown) rows.push({ kind: "message", key: message.id, message });
      // Held for review: one set of actions for the whole dictation, after
      // its last segment, acting on the same join Copy all copies.
      const held = finals.find((message) => message.delivery === "PENDING");
      if (held?.session_id && copyAll !== null) {
        rows.push({ kind: "review", key: `review-${id}`, sessionId: held.session_id, target: held.target_app, text: copyAll });
      }
    }
  }
  return rows;
}
