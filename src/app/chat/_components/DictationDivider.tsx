/**
 * SOURCE OF TRUTH KEYWORDS: DictationDivider, DictationDividerProps, dictationAnchorId,
 *   copy-all, feed-divider, jump-target
 * WHAT:  The thin line above each dictation in the continuous chat: when it was
 *        spoken, and a "Copy all" button once it has settled.
 * WHY:   A dictation is now several stacked bubbles, so copying one bubble no
 *        longer copies what was said; Copy all copies the whole dictation. The
 *        divider is also the jump target for the header menu, addressed by
 *        dictationAnchorId so the two cannot disagree on the id.
 * WHERE: Rendered for each "divider" row (feed-rows.ts) in src/app/chat/Chat.tsx.
 */

import { Check, Copy } from "lucide-react";

/** The DOM id of a dictation's divider — what the jump menu scrolls to. */
export function dictationAnchorId(conversationId: string): string {
  return `dictation-${conversationId}`;
}

export interface DictationDividerProps {
  conversationId: string;
  label: string;
  /** Offered when not null. */
  onCopyAll: (() => void) | null;
  copied: boolean;
}

export function DictationDivider({ conversationId, label, onCopyAll, copied }: DictationDividerProps) {
  return (
    <div id={dictationAnchorId(conversationId)} className="flex items-center gap-2 pt-2">
      <span className="hairline-b flex-1" aria-hidden />
      <span className="shrink-0 text-caption text-text-tertiary">{label}</span>
      {onCopyAll ? (
        <button
          type="button"
          aria-label={copied ? "Copied" : "Copy all of this dictation"}
          onClick={onCopyAll}
          className="flex shrink-0 items-center gap-1 rounded-input px-1 text-caption text-text-secondary transition-colors hover:bg-sunken hover:text-text-primary"
        >
          {copied ? <Check className="size-3 text-success" /> : <Copy className="size-3" />}
          {copied ? "Copied" : "Copy all"}
        </button>
      ) : null}
      <span className="hairline-b flex-1" aria-hidden />
    </div>
  );
}
