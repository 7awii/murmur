/**
 * SOURCE OF TRUTH KEYWORDS: useConversations, useConversation, conversationUpdated,
 *   messageUpserted, ConversationThread, upsert_by_id
 * WHAT:  The conversation list (newest-updated first) and one thread, as Rust
 *        last returned and pushed them — { data, error, loading, reload }.
 * WHY:   Rust owns conversations (conversation/feed.rs): the hooks fetch once
 *        through useCommand and then follow ConversationUpdated and
 *        MessageUpserted, never polling and never deriving text. An event can
 *        land before the fetch resolves, so pushed values are kept beside the
 *        fetched ones and merged by id rather than written into them. Pushed
 *        wins — it is the newer state — except that a live message never
 *        replaces a fetched final or cancelled one, because a message only
 *        ever moves from live to ended. A live upsert's `text` is the whole
 *        snapshot, so replacing by id is all a view needs.
 * WHERE: For the conversation window (a later ticket). Wraps commands and
 *        events from lib/bindings.ts through lib/ipc and lib/use-event.
 */

import { useMemo, useState } from "react";
import { commands, events, type Conversation, type ConversationMessage, type ConversationThread } from "./bindings";
import { useCommand, type CommandState } from "./ipc";
import { useTauriEvent } from "./use-event";

/** The list size asked for when the caller does not choose one. */
const DEFAULT_LIMIT = 100;

function byNewestUpdate(a: Conversation, b: Conversation): number {
  return b.updated_at - a.updated_at;
}

function byCreation(a: ConversationMessage, b: ConversationMessage): number {
  return a.created_at - b.created_at;
}

/** Fetched values with pushed ones laid over them by id. */
function mergeById<T extends { id: string }>(fetched: T[], pushed: Map<string, T>, keep: (old: T, next: T) => T): T[] {
  const merged = new Map(fetched.map((item) => [item.id, item]));
  for (const [id, next] of pushed) {
    const old = merged.get(id);
    merged.set(id, old ? keep(old, next) : next);
  }
  return [...merged.values()];
}

const newerConversation = (old: Conversation, next: Conversation) => (next.updated_at >= old.updated_at ? next : old);

const laterMessage = (old: ConversationMessage, next: ConversationMessage) =>
  next.kind === "TRANSCRIPT_LIVE" && old.kind !== "TRANSCRIPT_LIVE" ? old : next;

export function useConversations(limit: number = DEFAULT_LIMIT): CommandState<Conversation[]> {
  const fetched = useCommand(() => commands.listConversations({ limit }), [limit]);
  const [pushed, setPushed] = useState(() => new Map<string, Conversation>());

  useTauriEvent(events.conversationUpdated, ({ conversation }) => {
    setPushed((previous) => new Map(previous).set(conversation.id, conversation));
  });

  const data = useMemo(() => {
    if (fetched.data === null && pushed.size === 0) return null;
    return mergeById(fetched.data ?? [], pushed, newerConversation)
      .sort(byNewestUpdate)
      .slice(0, limit);
  }, [fetched.data, pushed, limit]);

  return { ...fetched, data };
}

interface ThreadPushes {
  id: string;
  conversation: Conversation | null;
  messages: Map<string, ConversationMessage>;
}

function noPushes(id: string): ThreadPushes {
  return { id, conversation: null, messages: new Map() };
}

export function useConversation(id: string): CommandState<ConversationThread> {
  const fetched = useCommand(() => commands.getConversation({ id }), [id]);
  // Keyed by id so switching threads drops the previous thread's pushes.
  const [pushed, setPushed] = useState(() => noPushes(id));
  const current = useMemo(() => (pushed.id === id ? pushed : noPushes(id)), [pushed, id]);

  useTauriEvent(events.conversationUpdated, ({ conversation }) => {
    if (conversation.id !== id) return;
    setPushed((previous) => ({ ...(previous.id === id ? previous : noPushes(id)), conversation }));
  });

  useTauriEvent(events.messageUpserted, ({ message }) => {
    if (message.conversation_id !== id) return;
    setPushed((previous) => {
      const base = previous.id === id ? previous : noPushes(id);
      return { ...base, messages: new Map(base.messages).set(message.id, message) };
    });
  });

  const data = useMemo(() => {
    if (fetched.data === null) return null;
    const conversation = current.conversation
      ? newerConversation(fetched.data.conversation, current.conversation)
      : fetched.data.conversation;
    const messages = mergeById(fetched.data.messages, current.messages, laterMessage).sort(byCreation);
    return { conversation, messages };
  }, [fetched.data, current]);

  return { ...fetched, data };
}
