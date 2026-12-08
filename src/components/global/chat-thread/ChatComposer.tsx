/**
 * SOURCE OF TRUTH KEYWORDS: ChatComposer, ChatComposerProps, composer-disabled,
 *   chat-composer-height, coming-soon
 * WHAT:  The composer row beneath a thread: a field-shaped surface showing a
 *        placeholder, and an optional trailing slot.
 * WHY:   Only the disabled state exists today ("Ask AI — coming soon"), so this
 *        renders no <input>: a real input arrives with the AI thread, and when
 *        it does it is a Zod + React Hook Form field (CLAUDE.md §5) dropped
 *        into this same row. Rendering a disabled input now would be a form
 *        control with no schema behind it.
 * WHERE: The chat window's composer slot of ChatThread.
 */

import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export interface ChatComposerProps {
  placeholder: string;
  /** Right of the field — a send button, a hint. */
  trailing?: ReactNode;
  className?: string;
}

export function ChatComposer({ placeholder, trailing, className }: ChatComposerProps) {
  return (
    <div
      aria-disabled="true"
      className={cn(
        "hairline flex h-[var(--chat-composer-height)] items-center gap-2 rounded-input bg-sunken px-3",
        className,
      )}
    >
      <span className="min-w-0 flex-1 truncate text-body text-text-tertiary">{placeholder}</span>
      {trailing}
    </div>
  );
}
