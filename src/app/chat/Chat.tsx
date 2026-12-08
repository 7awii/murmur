/**
 * SOURCE OF TRUTH KEYWORDS: Chat, ChatWindow, ConversationThreadView, thread-header,
 *   follow-newest, data-tauri-drag-region, ask-ai-coming-soon
 * WHAT:  The floating chat window: a header with the thread's title and a
 *        switcher over recent conversations, and the selected thread beneath it
 *        — live words as they are spoken, finals with Copy, cancels as markers.
 * WHY:   Rust owns every word; this page only chooses WHICH conversation to
 *        show (lib/thread-choice): the newest by default, the user's pick until
 *        a new dictation starts, then the new one — so a live recording appears
 *        here without the user touching anything. The header is the drag
 *        region (the overlay owner remembers where it is dropped); the thread
 *        body is not, so text can be selected. The composer is the disabled
 *        "Ask AI — coming soon" state until the AI thread ships.
 * WHERE: Mounted by src/entries/chat.tsx in the `chat` overlay window
 *        (registry/overlays.rs). Reads useConversations / useConversation.
 */

import { useMemo, useState } from "react";
import type { ConversationMessage } from "@/lib/bindings";
import { chooseThread, resolveThreadId, useConversation, useConversations, useCopyText, type ThreadChoice } from "@/lib";
import { ChatComposer, ChatThread, EmptyState, ErrorSurface, Mark, Skeleton } from "@/components/global";
import { MessageBubble, ThreadSwitcher } from "./_components";

/** How many recent conversations the switcher offers. */
const RECENT_THREADS = 20;

export function Chat() {
  const conversations = useConversations(RECENT_THREADS);
  const [choice, setChoice] = useState<ThreadChoice | null>(null);
  const list = useMemo(() => conversations.data ?? [], [conversations.data]);
  const selectedId = resolveThreadId(list, choice);
  const selected = list.find((conversation) => conversation.id === selectedId) ?? null;

  return (
    <div className="flex h-screen w-screen flex-col">
      <header
        data-tauri-drag-region
        className="hairline-b flex h-[var(--titlebar-height)] shrink-0 items-center px-2"
      >
        {selected ? (
          <ThreadSwitcher
            title={selected.title}
            conversations={list}
            selectedId={selectedId}
            onSelect={(id) => setChoice(chooseThread(list, id))}
          />
        ) : null}
      </header>
      <main className="min-h-0 flex-1">
        {conversations.error && list.length === 0 ? (
          <ErrorSurface size="compact" error={conversations.error} onRetry={conversations.reload} />
        ) : selectedId ? (
          <ConversationThreadView key={selectedId} id={selectedId} />
        ) : conversations.loading ? (
          <Skeleton rows={3} className="m-4" />
        ) : (
          <NoConversationsYet />
        )}
      </main>
    </div>
  );
}

function NoConversationsYet() {
  return (
    <div className="flex h-full items-center justify-center">
      <EmptyState
        icon={<Mark size="md" />}
        headline="Your words will appear here"
        description="The live transcript of each dictation, as you speak."
      />
    </div>
  );
}

/** One thread, keyed by id so switching never shows the previous thread's pushes. */
function ConversationThreadView({ id }: { id: string }) {
  const thread = useConversation(id);
  const { copiedKey, copy } = useCopyText();

  if (thread.error && !thread.data) {
    return <ErrorSurface size="compact" error={thread.error} onRetry={thread.reload} />;
  }

  return (
    <ChatThread<ConversationMessage>
      label="Conversation"
      threadKey={id}
      messages={thread.data?.messages ?? []}
      getKey={(message) => message.id}
      renderMessage={(message) => (
        <MessageBubble
          message={message}
          copied={copiedKey === message.id}
          onCopy={(target) => copy(target.id, target.text)}
        />
      )}
      empty={thread.loading ? <Skeleton rows={2} /> : <EmptyState size="compact" headline="Nothing here yet" />}
      composer={<ChatComposer placeholder="Ask AI — coming soon" />}
    />
  );
}
