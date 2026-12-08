/**
 * SOURCE OF TRUTH KEYWORDS: useConversationFeed, ConversationFeedState, loadOlder,
 *   continuous-feed, list_conversation_page, mergeThread, feed-pages
 * WHAT:  Every dictation as one continuous feed — whole conversations oldest
 *        first — loaded newest page first, older pages on request, and kept
 *        current by ConversationUpdated and MessageUpserted.
 * WHY:   Rust owns the words (conversation/feed.rs, page.rs); this hook only
 *        remembers which pages it has and lays pushes over them by id. An
 *        event can land before a fetch resolves, so both write into one map
 *        through the same merge. A live message never replaces a settled one,
 *        because a message only moves from live to ended. A conversation
 *        update for something older than the loaded window (a reply in an old
 *        thread, say) is ignored rather than inserted out of order; it appears
 *        when its page is loaded.
 * WHERE: src/app/chat/Chat.tsx. Wraps commands and events from lib/bindings.ts
 *        through lib/ipc and lib/use-event.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  commands,
  events,
  type AppError,
  type Conversation,
  type ConversationCursor,
  type ConversationMessage,
  type ConversationThread,
} from "./bindings";
import { unwrapCommand } from "./ipc";
import { useTauriEvent } from "./use-event";

export interface ConversationFeedState {
  /** Oldest first. */
  threads: ConversationThread[];
  loading: boolean;
  error: AppError | null;
  hasOlder: boolean;
  loadingOlder: boolean;
  loadOlder: () => void;
  reload: () => void;
}

type Threads = ReadonlyMap<string, ConversationThread>;

const byCreation = (a: { created_at: number }, b: { created_at: number }) => a.created_at - b.created_at;

const laterMessage = (old: ConversationMessage, next: ConversationMessage) =>
  next.kind === "TRANSCRIPT_LIVE" && old.kind !== "TRANSCRIPT_LIVE" ? old : next;

const newerConversation = (old: Conversation, next: Conversation) => (next.updated_at >= old.updated_at ? next : old);

/** `incoming` laid over `current`, message by message. */
function mergeThread(current: ConversationThread | undefined, incoming: ConversationThread): ConversationThread {
  if (!current) return { ...incoming, messages: [...incoming.messages].sort(byCreation) };
  const messages = new Map(current.messages.map((message) => [message.id, message]));
  for (const next of incoming.messages) {
    const old = messages.get(next.id);
    messages.set(next.id, old ? laterMessage(old, next) : next);
  }
  return {
    conversation: newerConversation(current.conversation, incoming.conversation),
    messages: [...messages.values()].sort(byCreation),
  };
}

function withThreads(current: Threads, incoming: readonly ConversationThread[]): Threads {
  const next = new Map(current);
  for (const thread of incoming) next.set(thread.conversation.id, mergeThread(next.get(thread.conversation.id), thread));
  return next;
}

/** A conversation the window may add: newer than the oldest one loaded. */
function belongsInWindow(threads: Threads, created_at: number, hasOlder: boolean): boolean {
  if (!hasOlder || threads.size === 0) return true;
  let oldest = Number.POSITIVE_INFINITY;
  for (const thread of threads.values()) oldest = Math.min(oldest, thread.conversation.created_at);
  return created_at >= oldest;
}

export function useConversationFeed(pageSize: number): ConversationFeedState {
  const [threads, setThreads] = useState<Threads>(() => new Map());
  const [older, setOlder] = useState<ConversationCursor | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const [generation, setGeneration] = useState(0);
  // The cursor being fetched, so a scroll burst asks for each page once.
  const inFlight = useRef<string | null>(null);

  useEffect(() => {
    let live = true;
    setLoading(true);
    void unwrapCommand(() => commands.listConversationPage({ before: null, limit: pageSize })).then((result) => {
      if (!live) return;
      setLoading(false);
      if (result.status === "error") {
        setError(result.error);
        return;
      }
      setError(null);
      setThreads((current) => withThreads(current, result.data.threads));
      setOlder(result.data.older);
    });
    return () => {
      live = false;
    };
  }, [pageSize, generation]);

  const loadOlder = useCallback(() => {
    if (!older || inFlight.current === older.id) return;
    inFlight.current = older.id;
    setLoadingOlder(true);
    void unwrapCommand(() => commands.listConversationPage({ before: older, limit: pageSize })).then((result) => {
      inFlight.current = null;
      setLoadingOlder(false);
      if (result.status === "error") {
        setError(result.error);
        return;
      }
      setThreads((current) => withThreads(current, result.data.threads));
      setOlder(result.data.older);
    });
  }, [older, pageSize]);

  useTauriEvent(events.conversationUpdated, ({ conversation }) => {
    setThreads((current) => {
      const known = current.get(conversation.id);
      if (!known && !belongsInWindow(current, conversation.created_at, older !== null)) return current;
      return withThreads(current, [{ conversation, messages: [] }]);
    });
  });

  useTauriEvent(events.messageUpserted, ({ message }) => {
    setThreads((current) => {
      const known = current.get(message.conversation_id);
      if (!known) return current;
      return withThreads(current, [{ conversation: known.conversation, messages: [message] }]);
    });
  });

  const ordered = useMemo(
    () => [...threads.values()].sort((a, b) => byCreation(a.conversation, b.conversation)),
    [threads],
  );
  const reload = useCallback(() => setGeneration((value) => value + 1), []);

  return { threads: ordered, loading, error, hasOlder: older !== null, loadingOlder, loadOlder, reload };
}
