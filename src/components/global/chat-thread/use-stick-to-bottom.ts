/**
 * SOURCE OF TRUTH KEYWORDS: useStickToBottom, isNearBottom, chat-stick-threshold,
 *   auto-scroll, follow-bottom, ResizeObserver
 * WHAT:  Keeps a scroll container pinned to its bottom while its content grows,
 *        unless the reader has scrolled up; returns the scroller and content refs.
 * WHY:   Content grows WITHOUT a scroll event — a live bubble gaining words, a
 *        new message arriving — so following is driven by a ResizeObserver on
 *        the content, not by the message list changing. Whether to follow is
 *        decided by where the reader WAS when they last scrolled: within
 *        --chat-stick-threshold of the bottom counts as reading the newest line,
 *        anything above it is rereading and must not be yanked down. `resetKey`
 *        re-pins on a thread switch, since a new thread is read from its end.
 * WHERE: Used by ChatThread.tsx; the threshold comes from tokens.css.
 */

import { useEffect, useRef } from "react";
import { readPxToken } from "@/lib/motion";

export interface ScrollMetrics {
  scrollTop: number;
  clientHeight: number;
  scrollHeight: number;
}

export function isNearBottom({ scrollTop, clientHeight, scrollHeight }: ScrollMetrics, threshold: number): boolean {
  return scrollHeight - (scrollTop + clientHeight) <= threshold;
}

export function useStickToBottom(resetKey: string | null) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const pinned = useRef(true);

  useEffect(() => {
    const container = scrollRef.current;
    const content = contentRef.current;
    if (!container || !content) return;

    const threshold = readPxToken("--chat-stick-threshold");
    const toBottom = () => {
      container.scrollTop = container.scrollHeight;
    };
    const onScroll = () => {
      pinned.current = isNearBottom(container, threshold);
    };

    const observer = new ResizeObserver(() => {
      if (pinned.current) toBottom();
    });
    observer.observe(container);
    observer.observe(content);
    container.addEventListener("scroll", onScroll, { passive: true });

    pinned.current = true;
    toBottom();

    return () => {
      container.removeEventListener("scroll", onScroll);
      observer.disconnect();
    };
  }, [resetKey]);

  return { scrollRef, contentRef };
}
