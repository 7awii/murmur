/**
 * SOURCE OF TRUTH KEYWORDS: DictationJumper, DictationJumperProps, DictationJump,
 *   jump-to-dictation, dictation-menu
 * WHAT:  The chat header's title as a button that opens a menu of the loaded
 *        dictations, newest first; picking one calls onJump with its id and
 *        the chat scrolls to that dictation's divider.
 * WHY:   A menu of buttons, not a native <select>: the chat window is a
 *        non-activating panel that never takes focus, and a native popup menu
 *        expects a key window. Picking from a list the app itself supplies is
 *        a choice, not free input, so there is no schema to validate. Closes on
 *        a pick, on Escape and on a press outside it (useDismiss).
 *        Was ThreadSwitcher, which switched between separate threads; the
 *        chat is now one continuous feed, so picking a dictation moves the
 *        reader through it instead.
 *        onOpenChange reports the menu's state, so a hover-opened chat is not
 *        closed while the list reaches past its window.
 * WHERE: The header of src/app/chat/Chat.tsx, fed by useConversationFeed.
 */

import { useEffect, useId, useRef, useState } from "react";
import { ChevronDown } from "lucide-react";
import { useDismiss } from "@/lib";

/** One entry of the menu: what to show and where it jumps. */
export interface DictationJump {
  id: string;
  /** When it was spoken. */
  label: string;
  /** Its first words, or a word for why there are none. */
  preview: string;
}

export interface DictationJumperProps {
  title: string;
  /** Newest first. */
  dictations: readonly DictationJump[];
  onJump: (id: string) => void;
  /** Told whenever the menu opens or closes (the chat holds itself open). */
  onOpenChange?: (open: boolean) => void;
}

export function DictationJumper({ title, dictations, onJump, onOpenChange }: DictationJumperProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const menuId = useId();

  useEffect(() => {
    onOpenChange?.(open);
  }, [open, onOpenChange]);

  useDismiss(open, rootRef, () => setOpen(false));

  return (
    <div ref={rootRef} className="relative min-w-0">
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={menuId}
        disabled={dictations.length < 2}
        onClick={() => setOpen((value) => !value)}
        className="flex min-w-0 items-center gap-1 rounded-input px-2 py-1 text-label text-text-primary transition-colors hover:bg-sunken disabled:hover:bg-transparent"
      >
        <span className="truncate">{title}</span>
        {dictations.length > 1 ? <ChevronDown className="size-4 shrink-0 text-text-secondary" /> : null}
      </button>
      {open ? (
        <div
          id={menuId}
          role="menu"
          aria-label="Dictations"
          className="material-elevated absolute top-full left-0 z-10 mt-1 max-h-64 w-64 overflow-y-auto rounded-input p-1"
        >
          {dictations.map((dictation) => (
            <button
              key={dictation.id}
              type="button"
              role="menuitem"
              onClick={() => {
                onJump(dictation.id);
                setOpen(false);
              }}
              className="flex w-full flex-col items-start rounded-input px-2 py-1 text-left transition-colors hover:bg-sunken"
            >
              <span className="text-caption text-text-tertiary">{dictation.label}</span>
              <span className="w-full truncate text-body text-text-primary">{dictation.preview}</span>
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
