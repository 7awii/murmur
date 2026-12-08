/**
 * SOURCE OF TRUTH KEYWORDS: ChatThread, ChatThreadProps, renderMessage, composer-slot,
 *   stick-to-bottom, chat-log, scroll-fade, onReachStart, keep-position-on-prepend
 * WHAT:  A scrolling message thread: messages in order, each drawn by the
 *        caller's `renderMessage` slot, an empty slot, and a composer slot
 *        pinned beneath the scroller.
 * WHY:   The generic half of a chat is the scroll behaviour — follow new words
 *        down unless the reader scrolled up, fade the edges, announce politely
 *        to assistive tech — and that is all this owns. It knows nothing about
 *        message kinds or copy, so the chat window, a future meeting view or an
 *        AI thread compose it with their own bubbles. Not DataList: bubbles are
 *        as tall as what was said, and DataList's virtualisation depends on
 *        uniform rows (docs/04 §11, Chat thread). A long history is bounded by
 *        PAGES instead: `onReachStart` asks the caller for the page before the
 *        first message when the reader nears the top, and when that page lands
 *        above them their place is kept — the scroll offset moves by exactly
 *        the height that was added, so the line they were reading stays put.
 * WHERE: src/app/chat/Chat.tsx. Uses use-stick-to-bottom.ts and the scroll-area
 *        edge hook for the fades.
 */

import { useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import { readPxToken } from "@/lib/motion";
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
  /** The reader came within --chat-stick-threshold of the top: load older. */
  onReachStart?: () => void;
  /** Rendered above the first message — a loading line, "the beginning". */
  header?: ReactNode;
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
  onReachStart,
  header,
  className,
}: ChatThreadProps<M>) {
  const { scrollRef, contentRef } = useStickToBottom(threadKey);
  const edges = useScrollEdges(scrollRef);
  const firstKey = messages.length > 0 ? getKey(messages[0]) : null;
  const before = useRef<{ firstKey: string | null; height: number }>({ firstKey, height: 0 });

  // Older messages landed above the reader: keep the line they were reading.
  useLayoutEffect(() => {
    const container = scrollRef.current;
    if (!container) return;
    const previous = before.current;
    if (previous.firstKey !== null && firstKey !== previous.firstKey) {
      container.scrollTop += container.scrollHeight - previous.height;
    }
    before.current = { firstKey, height: container.scrollHeight };
  });

  useEffect(() => {
    const container = scrollRef.current;
    if (!container || !onReachStart) return;
    const threshold = readPxToken("--chat-stick-threshold");
    const onScroll = () => {
      if (container.scrollTop <= threshold) onReachStart();
    };
    container.addEventListener("scroll", onScroll, { passive: true });
    return () => container.removeEventListener("scroll", onScroll);
  }, [scrollRef, onReachStart]);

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
          {header}
          {messages.length === 0 ? empty : messages.map((message, index) => (
            <div key={getKey(message)}>{renderMessage(message, index)}</div>
          ))}
        </div>
      </div>
      {composer ? <div className="shrink-0 px-4 pb-4">{composer}</div> : null}
    </div>
  );
}
