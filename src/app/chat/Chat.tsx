/**
 * SOURCE OF TRUTH KEYWORDS: Chat, ChatWindow, continuous-chat, dictation-feed,
 *   close-chat, jump-to-dictation, data-tauri-drag-region, ask-ai-coming-soon,
 *   review-before-paste, chat-pin, open-on-hover
 * WHAT:  The floating chat window: every dictation as one continuous chat,
 *        oldest at the top, each under a date/time divider, live words
 *        stacking segment by segment as they are spoken. The header jumps to a
 *        dictation and closes the window.
 * WHY:   Rust owns every word (conversation/); this page only decides how the
 *        feed is drawn (feed-rows.ts) and where the reader is. Older dictations
 *        load page by page as the reader scrolls up, so a long history costs
 *        nothing until it is read. The window is attached to the bubble and
 *        moves with it (overlay/anchor.rs), so it has no drag region of its
 *        own. With `chat.open_on_hover` on, resting on the bubble opens it and
 *        leaving both closes it (overlay/hover.rs); the header's pin keeps it
 *        open and the jumper's menu holds it while open. Closing goes through close_chat — the overlay owner's hide,
 *        the one hide path — from the ×, from Escape and from the bubble's
 *        menu; the chat starts closed at every launch. The composer is the
 *        disabled "Ask AI — coming soon" state until the AI thread ships.
 * WHERE: Mounted by src/entries/chat.tsx in the `chat` overlay window
 *        (registry/overlays.rs). Reads useConversationFeed.
 */

import { useEffect, useMemo } from "react";
import { Pin, PinOff, X } from "lucide-react";
import { commands } from "@/lib/bindings";
import { cn, formatDividerTime, unwrapCommand, useConversationFeed, useCopyText } from "@/lib";
import { ChatBubble, ChatComposer, ChatThread, EmptyState, ErrorSurface, ListeningIndicator, Mark, Skeleton } from "@/components/global";
import {
  DictationDivider,
  DictationJumper,
  MessageBubble,
  PendingReview,
  dictationAnchorId,
  feedRows,
  useChatHover,
  type DictationJump,
  type FeedRow,
} from "./_components";

/** Dictations per page of the feed. */
const PAGE_SIZE = 30;

const closeChat = () => void unwrapCommand(commands.closeChat);

export function Chat() {
  const feed = useConversationFeed(PAGE_SIZE);
  const { copiedKey, copy } = useCopyText();
  const rows = useMemo(() => feedRows(feed.threads), [feed.threads]);
  const { hover, setPinned, holdForMenu } = useChatHover();

  const jumps = useMemo<DictationJump[]>(
    () =>
      [...feed.threads].reverse().map((thread) => {
        const words = thread.messages.map((message) => message.text.trim()).filter(Boolean).join(" ");
        const cancelled = thread.messages.some((message) => message.kind === "TRANSCRIPT_CANCELLED");
        return {
          id: thread.conversation.id,
          label: formatDividerTime(thread.conversation.created_at),
          preview: cancelled ? "Cancelled" : words || "Listening…",
        };
      }),
    [feed.threads],
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) closeChat();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const jumpTo = (id: string) =>
    document.getElementById(dictationAnchorId(id))?.scrollIntoView({ block: "start", behavior: "smooth" });

  const renderRow = (row: FeedRow) => {
    switch (row.kind) {
      case "divider": {
        const { copyAll } = row;
        return (
          <DictationDivider
            conversationId={row.thread.conversation.id}
            label={formatDividerTime(row.thread.conversation.created_at)}
            copied={copiedKey === row.key}
            onCopyAll={copyAll === null ? null : () => copy(row.key, copyAll)}
          />
        );
      }
      case "listening":
        return (
          <ChatBubble tone="live" indicator={<ListeningIndicator label="Listening" />}>
            Listening…
          </ChatBubble>
        );
      case "message":
        return (
          <MessageBubble
            message={row.message}
            copied={copiedKey === row.message.id}
            onCopy={(target) => copy(target.id, target.text)}
          />
        );
      case "review":
        return (
          <PendingReview
            sessionId={row.sessionId}
            target={row.target}
            text={row.text}
            copied={copiedKey === row.key}
            onCopy={() => copy(row.key, row.text)}
          />
        );
    }
  };

  return (
    <div className="flex h-screen w-screen flex-col">
      <header className="hairline-b flex h-[var(--titlebar-height)] shrink-0 items-center justify-between px-2">
        {jumps.length > 0 ? (
          <DictationJumper title="Dictations" dictations={jumps} onJump={jumpTo} onOpenChange={holdForMenu} />
        ) : (
          <span />
        )}
        <div className="flex items-center gap-1">
          {hover?.enabled ? (
            <button
              type="button"
              aria-pressed={hover.pinned}
              aria-label={hover.pinned ? "Unpin chat" : "Pin chat open"}
              title={hover.pinned ? "Unpin: close when the pointer leaves" : "Pin: keep open when the pointer leaves"}
              onClick={() => setPinned(!hover.pinned)}
              className={cn(
                "rounded-input p-1 transition-colors hover:bg-sunken hover:text-text-primary",
                hover.pinned ? "text-text-primary" : "text-text-secondary",
              )}
            >
              {hover.pinned ? <PinOff className="size-4" /> : <Pin className="size-4" />}
            </button>
          ) : null}
          <button
            type="button"
            aria-label="Close chat"
            onClick={closeChat}
            className="rounded-input p-1 text-text-secondary transition-colors hover:bg-sunken hover:text-text-primary"
          >
            <X className="size-4" />
          </button>
        </div>
      </header>
      <main className="min-h-0 flex-1">
        {feed.error && feed.threads.length === 0 ? (
          <ErrorSurface size="compact" error={feed.error} onRetry={feed.reload} />
        ) : feed.loading && feed.threads.length === 0 ? (
          <Skeleton rows={3} className="m-4" />
        ) : (
          <ChatThread<FeedRow>
            label="Dictations"
            threadKey="feed"
            messages={rows}
            getKey={(row) => row.key}
            renderMessage={renderRow}
            onReachStart={feed.hasOlder ? feed.loadOlder : undefined}
            header={
              feed.loadingOlder ? (
                <Skeleton rows={1} />
              ) : feed.hasOlder ? null : rows.length > 0 ? (
                <p className="text-center text-caption text-text-tertiary">The beginning of your dictations</p>
              ) : null
            }
            empty={<NoDictationsYet />}
            composer={<ChatComposer placeholder="Ask AI — coming soon" />}
          />
        )}
      </main>
    </div>
  );
}

function NoDictationsYet() {
  return (
    <div className="flex h-full items-center justify-center">
      <EmptyState
        icon={<Mark size="md" />}
        headline="Your words will appear here"
        description="Every dictation, live as you speak."
      />
    </div>
  );
}
