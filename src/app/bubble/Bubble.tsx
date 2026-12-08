/**
 * SOURCE OF TRUTH KEYWORDS: Bubble, bubble-placeholder, data-tauri-drag-region
 * WHAT:  Placeholder content for the floating bubble: the Murmur mark, and a
 *        surface the user can drag.
 * WHY:   The window itself — floating over full-screen apps, never taking
 *        focus, remembered where it was dropped — belongs to the overlay owner
 *        and is complete. This page exists so that owner can be exercised; the
 *        bubble's real behaviour (state animation, click to dictate,
 *        double-click for the chat) is ticket #13. The drag region is Tauri's
 *        own, so dragging needs no code here and the move is saved by Rust.
 * WHERE: Mounted by src/entries/bubble.tsx.
 */

import { Mark } from "@/components/global";

export function Bubble() {
  return (
    <div data-tauri-drag-region className="flex h-screen w-screen items-center justify-center">
      <Mark size="md" label="Murmur" />
    </div>
  );
}
