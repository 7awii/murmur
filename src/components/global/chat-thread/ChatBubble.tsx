/**
 * SOURCE OF TRUTH KEYWORDS: ChatBubble, ChatBubbleProps, ChatBubbleTone,
 *   chat-bubble-radius, chat-bubble-max-width, listening-indicator, bubble-actions
 * WHAT:  One message's bubble in a tone — live, final, cancelled, user, ai —
 *        with slots for the words, a trailing indicator and hover actions.
 * WHY:   Tones, not message kinds: the bubble is reused by any thread, and the
 *        caller maps its own domain onto these five looks. Live is sunken with
 *        the pill's breathing dot so "still listening" reads without a word;
 *        final is the settled surface and the only selectable text, because
 *        it is the text that was kept; cancelled carries no words at all
 *        (Escape means gone) and renders as a centred caption, not a bubble.
 *        User sits on the right and ai on the left, ready for the AI thread.
 * WHERE: Rendered by the chat window's message slot (app/chat/_components).
 */

import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export type ChatBubbleTone = "live" | "final" | "cancelled" | "user" | "ai";

export interface ChatBubbleProps {
  tone: ChatBubbleTone;
  children?: ReactNode;
  /** Beside the words — a listening dot, a timestamp. */
  indicator?: ReactNode;
  /** Revealed on hover or focus — copy, retry. */
  actions?: ReactNode;
  className?: string;
}

const SURFACE: Readonly<Record<Exclude<ChatBubbleTone, "cancelled">, string>> = {
  live: "bg-sunken text-text-secondary",
  final: "bg-sunken-strong text-text-primary",
  user: "bg-text-primary text-opaque-elevated",
  ai: "hairline bg-elevated text-text-primary",
};

const ALIGN: Readonly<Record<ChatBubbleTone, string>> = {
  live: "justify-start",
  final: "justify-start",
  cancelled: "justify-center",
  user: "justify-end",
  ai: "justify-start",
};

/** The breathing dot a live bubble shows while words are still arriving. */
export function ListeningIndicator({ label }: { label: string }) {
  return (
    <span role="status" aria-label={label} className="flex shrink-0 items-center">
      <span className="size-2 rounded-pill bg-text-secondary animate-breathe motion-reduce:animate-none" />
    </span>
  );
}

export function ChatBubble({ tone, children, indicator, actions, className }: ChatBubbleProps) {
  if (tone === "cancelled") {
    return (
      <div className={cn("flex", ALIGN.cancelled, className)}>
        <p className="text-caption text-text-tertiary">{children}</p>
      </div>
    );
  }

  return (
    <div className={cn("group flex items-end gap-1", ALIGN[tone], className)}>
      <div
        className={cn(
          "flex max-w-[var(--chat-bubble-max-width)] items-start gap-2 rounded-[var(--chat-bubble-radius)] px-3 py-2",
          SURFACE[tone],
        )}
      >
        <p data-selectable={tone === "final"} className="min-w-0 whitespace-pre-wrap break-words text-body">
          {children}
        </p>
        {indicator}
      </div>
      {actions ? (
        <div className="shrink-0 opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
          {actions}
        </div>
      ) : null}
    </div>
  );
}
