/**
 * SOURCE OF TRUTH KEYWORDS: ChatThread, ChatThreadProps, renderMessage, composer-slot,
 *   stick-to-bottom, chat-log, scroll-fade
 * WHAT:  A scrolling message thread: messages in order, each drawn by the
 *        caller's `renderMessage` slot, an empty slot, and a composer slot
 *        pinned beneath the scroller.
 * WHY:   The generic half of a chat is the scroll behaviour — follow new words
 *        down unless the reader scrolled up, fade the edges, announce politely
 *        to assistive tech — and that is all this owns. It knows nothing about
 *        message kinds or copy, so the chat window, a future meeting view or an
 *        AI thread compose it with their own bubbles. Not DataList: bubbles are
 *        as tall as what was said, and DataList's virtualisation depends on
 *        uniform rows (docs/04 §11, Chat thread).
 * WHERE: src/app/chat/Chat.tsx. Uses use-stick-to-bottom.ts and the scroll-area
 *        edge hook for the fades.
 */

import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { useScrollEdges } from "../scroll-area/use-scroll-edges";
import { useStickToBottom } from "./use-stick-to-bottom";

export interface ChatThreadProps<M> {
  messages: readonly M[];
  getKey: (message: M) => string;
  renderMessage: (message: M, index: number) => ReactNode;
  /** Shown when there are no messages. */
  empty: ReactNode;
  /** Pinned below the thread — an input, a disabled "coming soon", nothing. */
  composer?: ReactNode;
  /** Changing it re-pins the thread to its bottom — pass the thread's id. */
  threadKey: string | null;
  /** Accessible name for the log — the caller's words, not ours. */
  label: string;
  className?: string;
}

export function ChatThread<M>({
  messages,
  getKey,
  renderMessage,
  empty,
  composer,
  threadKey,
  label,
  className,
}: ChatThreadProps<M>) {
  const { scrollRef, contentRef } = useStickToBottom(threadKey);
  const edges = useScrollEdges(scrollRef);

  return (
    <div className={cn("flex h-full min-h-0 flex-col", className)}>
      <div
        ref={scrollRef}
        role="log"
        aria-label={label}
        aria-live="polite"
        data-scroll-area=""
        data-fade-top={edges.hasAbove}
        data-fade-bottom={edges.hasBelow}
        className="scroll-fade min-h-0 flex-1 overflow-y-auto"
      >
        <div ref={contentRef} className="flex min-h-full flex-col justify-end gap-2 p-4">
          {messages.length === 0 ? empty : messages.map((message, index) => (
            <div key={getKey(message)}>{renderMessage(message, index)}</div>
          ))}
        </div>
      </div>
      {composer ? <div className="shrink-0 px-4 pb-4">{composer}</div> : null}
    </div>
  );
}
