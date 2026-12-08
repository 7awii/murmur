/**
 * SOURCE OF TRUTH KEYWORDS: Chat, chat-placeholder, data-tauri-drag-region
 * WHAT:  Placeholder content for the floating chat window.
 * WHY:   The window is the overlay owner's and is complete; the conversation
 *        UI that fills it (live transcript, copy, past threads) is ticket #14.
 *        The whole surface is a drag region until then, so the owner's
 *        drag-and-remember path can be exercised.
 * WHERE: Mounted by src/entries/chat.tsx.
 */

import { EmptyState, Mark } from "@/components/global";

export function Chat() {
  return (
    <div data-tauri-drag-region className="flex h-screen w-screen items-center justify-center">
      <EmptyState
        icon={<Mark size="md" />}
        headline="Your words will appear here"
        description="The live transcript of each dictation, as you speak."
      />
    </div>
  );
}
