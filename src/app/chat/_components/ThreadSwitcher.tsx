/**
 * SOURCE OF TRUTH KEYWORDS: ThreadSwitcher, ThreadSwitcherProps, recent-threads,
 *   thread-menu, conversation-picker
 * WHAT:  The chat header's title as a button that opens a short menu of recent
 *        conversations; picking one calls onSelect with its id.
 * WHY:   A menu of buttons, not a native <select>: the chat window is a
 *        non-activating panel that never takes focus, and a native popup menu
 *        expects a key window. Picking from a list the app itself supplies is
 *        a choice, not free input, so there is no schema to validate. Closes on
 *        a pick, on Escape and on a press outside it.
 * WHERE: The header of src/app/chat/Chat.tsx, fed by useConversations.
 */

import { useEffect, useId, useRef, useState } from "react";
import { ChevronDown } from "lucide-react";
import type { Conversation } from "@/lib/bindings";
import { cn, formatRelativeTime } from "@/lib";

export interface ThreadSwitcherProps {
  title: string;
  conversations: readonly Conversation[];
  selectedId: string | null;
  onSelect: (id: string) => void;
}

export function ThreadSwitcher({ title, conversations, selectedId, onSelect }: ThreadSwitcherProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const menuId = useId();

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (event.target instanceof Node && !rootRef.current?.contains(event.target)) setOpen(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  return (
    <div ref={rootRef} className="relative min-w-0">
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={menuId}
        disabled={conversations.length < 2}
        onClick={() => setOpen((value) => !value)}
        className="flex min-w-0 items-center gap-1 rounded-input px-2 py-1 text-label text-text-primary transition-colors hover:bg-sunken disabled:hover:bg-transparent"
      >
        <span className="truncate">{title}</span>
        {conversations.length > 1 ? <ChevronDown className="size-4 shrink-0 text-text-secondary" /> : null}
      </button>
      {open ? (
        <div
          id={menuId}
          role="menu"
          aria-label="Recent conversations"
          className="material-elevated absolute top-full left-0 z-10 mt-1 max-h-64 w-64 overflow-y-auto rounded-input p-1"
        >
          {conversations.map((conversation) => (
            <button
              key={conversation.id}
              type="button"
              role="menuitemradio"
              aria-checked={conversation.id === selectedId}
              onClick={() => {
                onSelect(conversation.id);
                setOpen(false);
              }}
              className={cn(
                "flex w-full items-center justify-between gap-3 rounded-input px-2 py-1 text-left transition-colors hover:bg-sunken",
                conversation.id === selectedId && "bg-sunken-strong",
              )}
            >
              <span className="truncate text-body text-text-primary">{conversation.title}</span>
              <span className="shrink-0 text-caption text-text-tertiary">
                {formatRelativeTime(conversation.created_at)}
              </span>
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
