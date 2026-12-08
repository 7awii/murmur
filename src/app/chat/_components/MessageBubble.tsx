/**
 * SOURCE OF TRUTH KEYWORDS: MessageBubble, MessageBubbleProps, TONE_FOR_KIND,
 *   MessageKind, copy-transcript, cancelled-marker, fix-a-word, deleted-message,
 *   voice-command-caption
 * WHAT:  Draws one ConversationMessage — one spoken segment — as a ChatBubble:
 *        the tone by its kind, a listening dot while live, a Copy button with a
 *        check while final, and a wordless marker when cancelled.
 * WHY:   The kind-to-look mapping is one Record so a new MessageKind fails
 *        the type check here instead of rendering as nothing. Cancelled shows
 *        no text even if some arrived — Escape means gone, and the feed already
 *        dropped it. Copy goes through useCopyText (the copy_text command):
 *        this window never takes focus, so the web clipboard would refuse it.
 *        A segment's text is its exact slice of the dictation, leading space
 *        included (so Copy all can join them); it is trimmed for display and
 *        for copying one bubble. Clicking a word or selecting a phrase of a
 *        final bubble opens WordCorrection beneath it; the pick's offset is
 *        moved past the trimmed leading space so it indexes message.text.
 *        `delivery` (read from History) adds a note beside the words:
 *        PENDING (held for review, actions in PendingReview), and DELETED /
 *        DISCARDED, which also strike the words through and stop picks —
 *        they are not in any app. COMMAND is a caption: the words were an
 *        instruction.
 * WHERE: The renderMessage slot of ChatThread in src/app/chat/Chat.tsx.
 */

import { useState } from "react";
import { Check, Copy } from "lucide-react";
import type { ConversationMessage, DeliveryKind, MessageKind } from "@/lib/bindings";
import { ChatBubble, ListeningIndicator, type ChatBubbleTone, type TextPick } from "@/components/global";
import { WordCorrection } from "./WordCorrection";

const TONE_FOR_KIND: Readonly<Record<MessageKind, ChatBubbleTone>> = {
  TRANSCRIPT_LIVE: "live",
  TRANSCRIPT_FINAL: "final",
  TRANSCRIPT_CANCELLED: "cancelled",
  USER: "user",
  AI: "ai",
};

/** What a final bubble says about where its words went; struck = not in the app. */
const DELIVERY_NOTE: Readonly<Record<DeliveryKind, { label: string; struck: boolean } | null>> = {
  PASTED: null,
  CLIPBOARD_ONLY: null,
  NONE: null,
  COMMAND: null,
  PENDING: { label: "Pending", struck: false },
  DELETED: { label: "Deleted", struck: true },
  DISCARDED: { label: "Discarded", struck: true },
};

export interface MessageBubbleProps {
  message: ConversationMessage;
  copied: boolean;
  onCopy: (message: ConversationMessage) => void;
}

export function MessageBubble({ message, copied, onCopy }: MessageBubbleProps) {
  const tone = TONE_FOR_KIND[message.kind];
  const [pick, setPick] = useState<TextPick | null>(null);

  if (tone === "cancelled") return <ChatBubble tone="cancelled">Cancelled — nothing was kept</ChatBubble>;

  if (tone === "live") {
    return (
      <ChatBubble tone="live" indicator={<ListeningIndicator label="Listening" />}>
        {message.text.trim()}
      </ChatBubble>
    );
  }

  const words = message.text.trim();
  // A voice command is an instruction, not words that went anywhere.
  if (message.delivery === "COMMAND") return <ChatBubble tone="cancelled">Voice command — “{words}”</ChatBubble>;

  const note = message.delivery === null ? null : DELIVERY_NOTE[message.delivery];
  const deleted = note?.struck ?? false;
  const canCopy = words.length > 0;
  const lead = message.text.length - message.text.trimStart().length;
  return (
    <ChatBubble
      tone={tone}
      onPickText={tone === "final" && !deleted ? setPick : undefined}
      indicator={note ? <span className="shrink-0 text-caption text-text-tertiary">{note.label}</span> : undefined}
      footer={
        pick ? (
          <WordCorrection
            key={`${pick.start}:${pick.text}`}
            message={message}
            heard={pick.text}
            at={lead + pick.start}
            onClose={() => setPick(null)}
          />
        ) : null
      }
      actions={
        canCopy ? (
          <button
            type="button"
            aria-label={copied ? "Copied" : "Copy transcript"}
            onClick={() => onCopy({ ...message, text: words })}
            className="rounded-input p-1 text-text-secondary transition-colors hover:bg-sunken hover:text-text-primary"
          >
            {copied ? <Check className="size-4 text-success" /> : <Copy className="size-4" />}
          </button>
        ) : null
      }
    >
      {deleted ? <span className="text-text-tertiary line-through">{words}</span> : words}
    </ChatBubble>
  );
}
