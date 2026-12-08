/**
 * SOURCE OF TRUTH KEYWORDS: ThreadChoice, resolveThreadId, newestConversation,
 *   chooseThread, follow-newest, thread-switcher
 * WHAT:  Which conversation the chat window shows: the newest by default, the
 *        one the user picked while no newer one has started, and the newest
 *        again the moment a new dictation begins.
 * WHY:   "Newest" is by created_at, not by the list's updated_at order — a
 *        final transcript landing in an older thread bumps its updated_at, and
 *        following that would yank the reader off the dictation they are
 *        watching. A choice remembers the newest id at the moment it was made,
 *        so it holds exactly until a newer conversation exists and then
 *        expires on its own; no effect has to notice and reset it. Pure so the
 *        rule is one readable function rather than state spread across a page.
 * WHERE: src/app/chat/Chat.tsx, over useConversations from lib/use-conversations.
 */

import type { Conversation } from "./bindings";

export interface ThreadChoice {
  id: string;
  /** The newest conversation when the choice was made. */
  newestAtChoice: string;
}

export function newestConversation(conversations: readonly Conversation[]): Conversation | null {
  let newest: Conversation | null = null;
  for (const conversation of conversations) {
    if (!newest || conversation.created_at > newest.created_at) newest = conversation;
  }
  return newest;
}

export function chooseThread(conversations: readonly Conversation[], id: string): ThreadChoice | null {
  const newest = newestConversation(conversations);
  return newest ? { id, newestAtChoice: newest.id } : null;
}

export function resolveThreadId(conversations: readonly Conversation[], choice: ThreadChoice | null): string | null {
  const newest = newestConversation(conversations);
  if (!newest) return null;
  const stillChosen =
    choice !== null &&
    choice.newestAtChoice === newest.id &&
    conversations.some((conversation) => conversation.id === choice.id);
  return stillChosen ? choice.id : newest.id;
}
