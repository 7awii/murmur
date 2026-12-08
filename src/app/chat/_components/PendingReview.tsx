/**
 * SOURCE OF TRUTH KEYWORDS: PendingReview, PendingReviewProps, review-before-paste,
 *   insertText, discardPending, Insert, Discard
 * WHAT:  The actions under a dictation held for review: Insert (paste it into
 *        the app it was spoken for), Copy, and Discard.
 * WHY:   Nothing here decides what the dictation becomes — insert_text and
 *        discard_pending settle it in Rust (session/review.rs), and the
 *        MessageUpserted that follows redraws the bubbles without this row.
 *        Copy does not settle it: the user may copy and still insert. When the
 *        paste could only reach the clipboard, the reason is shown, because
 *        the row is about to disappear and "nothing happened" would be wrong.
 * WHERE: The "review" FeedRow in src/app/chat/Chat.tsx.
 */

import { useState } from "react";
import { Check, ClipboardCopy, CornerDownLeft, Trash2 } from "lucide-react";
import { commands, type AppError, type SessionId } from "@/lib/bindings";
import { unwrapCommand } from "@/lib";
import { ErrorSurface } from "@/components/global";
import { CHAT_ACTION_CLASS } from "./action-class";

export interface PendingReviewProps {
  sessionId: SessionId;
  /** Bundle id of the app the dictation was spoken for. */
  target: string | null;
  /** The whole dictation, as it would be pasted. */
  text: string;
  copied: boolean;
  onCopy: () => void;
}

export function PendingReview({ sessionId, target, text, copied, onCopy }: PendingReviewProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const insert = async () => {
    setBusy(true);
    setError(null);
    const result = await unwrapCommand(() => commands.insertText({ text, target, session_id: sessionId }));
    setBusy(false);
    if (result.status === "error") setError(result.error);
    else setNotice(result.data.reason);
  };

  const discard = async () => {
    setBusy(true);
    setError(null);
    const result = await unwrapCommand(() => commands.discardPending({ session_id: sessionId }));
    setBusy(false);
    if (result.status === "error") setError(result.error);
  };

  return (
    <div className="flex max-w-[var(--chat-bubble-max-width)] flex-col gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          disabled={busy}
          onClick={() => void insert()}
          className={CHAT_ACTION_CLASS}
        >
          <CornerDownLeft className="size-4" />
          Insert
        </button>
        <button type="button" disabled={busy} onClick={onCopy} className={CHAT_ACTION_CLASS}>
          {copied ? <Check className="size-4 text-success" /> : <ClipboardCopy className="size-4" />}
          {copied ? "Copied" : "Copy"}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => void discard()}
          className={CHAT_ACTION_CLASS}
        >
          <Trash2 className="size-4" />
          Discard
        </button>
      </div>
      {notice ? <p className="text-caption text-text-tertiary">{notice}</p> : null}
      {error ? <ErrorSurface size="compact" error={error} /> : null}
    </div>
  );
}
