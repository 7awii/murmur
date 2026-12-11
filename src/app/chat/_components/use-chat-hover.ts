/**
 * SOURCE OF TRUTH KEYWORDS: useChatHover, ChatHoverView, chatHoverChanged,
 *   getChatHover, setChatPinned, setChatHold, chat-pin
 * WHAT:  What the chat header shows about hover-to-open (on or off, pinned or
 *        not), plus the two reports the page makes to Rust: pin/unpin, and a
 *        menu that must keep a hover-opened chat open.
 * WHY:   Rust owns hover (src-tauri/src/overlay/hover.rs): it is the only side
 *        that sees the pointer over both windows while another app is in
 *        front. This hook reads once on mount, then follows ChatHoverChanged —
 *        it never keeps its own copy of the pin, it draws Rust's.
 * WHERE: src/app/chat/Chat.tsx (header pin, DictationJumper's onOpenChange).
 */

import { useCallback, useEffect, useState } from "react";
import { commands, events, type ChatHoverView } from "@/lib/bindings";
import { unwrapCommand, useTauriEvent } from "@/lib";

export interface ChatHover {
  /** Null until the first read lands. */
  hover: ChatHoverView | null;
  setPinned: (pinned: boolean) => void;
  /** A menu in the chat opened (true) or closed. */
  holdForMenu: (open: boolean) => void;
}

export function useChatHover(): ChatHover {
  const [hover, setHover] = useState<ChatHoverView | null>(null);

  useEffect(() => {
    void unwrapCommand(commands.getChatHover).then((result) => {
      if (result.status === "ok") setHover(result.data);
    });
  }, []);

  useTauriEvent(events.chatHoverChanged, (payload) => setHover(payload.hover));

  const setPinned = useCallback(
    (pinned: boolean) => void unwrapCommand(() => commands.setChatPinned({ pinned })),
    [],
  );
  const holdForMenu = useCallback(
    (open: boolean) => void unwrapCommand(() => commands.setChatHold({ hold: "MENU", active: open })),
    [],
  );

  return { hover, setPinned, holdForMenu };
}
