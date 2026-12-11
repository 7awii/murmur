/**
 * SOURCE OF TRUTH KEYWORDS: Bubble, bubble-gestures, bubbleClick, hideBubble,
 *   closeChat, openSettings, bubble-drag-threshold, bubble-menu, warming
 * WHAT:  The floating bubble: the Murmur mark at rest, the live waveform while
 *        recording, the state dot when something needs attention. Click to
 *        start or stop dictation, double-click to open or close the chat
 *        window, drag to move, right-click for its menu. Resting the pointer on
 *        it opens the chat too — decided in Rust (overlay/hover.rs), which
 *        reads the pointer from AppKit, so nothing here listens for hover.
 * WHY:   Every decision that matters is made in Rust, and this file only
 *        reports what the pointer did:
 *          - The click count goes to `bubble_click`, whose ClickGate decides
 *            single vs double (tested there; this app has no frontend test
 *            runner). A single click waits one double-click interval so the
 *            first click of a double never starts a recording.
 *          - A press becomes a drag only after --bubble-drag-threshold, and
 *            the drag is the native window drag (startDragging), so the
 *            overlay owner sees the move and remembers where it was left.
 *            Tauri's data-tauri-drag-region is NOT used: it starts dragging
 *            on press, which swallows the click, and maximises on a
 *            double-click.
 *          - "Hide bubble" turns the setting off in Rust; the window follows.
 *        The window is a non-activating panel (overlay.rs), so none of this
 *        moves keyboard focus away from the app being dictated into.
 *        State comes from Rust: one read on mount, then events — never a poll.
 * WHERE: Mounted by src/entries/bubble.tsx in the bubble overlay window.
 */

import { useEffect, useRef, useState, type MouseEvent, type PointerEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Menu } from "@tauri-apps/api/menu";
import { commands, events, type SessionState } from "@/lib/bindings";
import { unwrapCommand } from "@/lib/ipc";
import { useTauriEvent } from "@/lib/use-event";
import { readPxToken } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { isWarming, LiveWaveform, Mark, StateDot, toneForState } from "@/components/global";

/** The states in which the microphone is live and the waveform is drawn. */
const CAPTURING: ReadonlySet<SessionState["kind"]> = new Set(["ARMING", "RECORDING", "CANCEL_PENDING"]);

export function Bubble() {
  const [state, setState] = useState<SessionState>({ kind: "IDLE" });
  const [threshold] = useState(() => readPxToken("--bubble-drag-threshold"));
  const press = useRef<{ x: number; y: number } | null>(null);
  const dragged = useRef(false);

  useEffect(() => {
    void unwrapCommand(commands.getSessionState).then((result) => {
      if (result.status === "ok") setState(result.data);
    });
  }, []);

  useTauriEvent(events.sessionStateChanged, (payload) => setState(payload.state));

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    press.current = { x: event.screenX, y: event.screenY };
    dragged.current = false;
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const start = press.current;
    if (!start || dragged.current) return;
    if (Math.hypot(event.screenX - start.x, event.screenY - start.y) < threshold) return;
    dragged.current = true;
    press.current = null;
    void getCurrentWindow().startDragging();
  };

  const onClick = (event: MouseEvent<HTMLDivElement>) => {
    press.current = null;
    // The release that ends a drag is not a click.
    if (dragged.current) {
      dragged.current = false;
      return;
    }
    const count = Math.min(Math.max(event.detail, 1), 3);
    void unwrapCommand(() => commands.bubbleClick({ count }));
  };

  const onContextMenu = (event: MouseEvent<HTMLDivElement>) => {
    event.preventDefault();
    void Menu.new({
      items: [
        { id: "hide-bubble", text: "Hide bubble", action: () => void unwrapCommand(commands.hideBubble) },
        { id: "close-chat", text: "Close chat", action: () => void unwrapCommand(commands.closeChat) },
        { id: "open-settings", text: "Open Settings", action: () => void unwrapCommand(commands.openSettings) },
      ],
    }).then((menu) => menu.popup());
  };

  const capturing = CAPTURING.has(state.kind);
  const tone = toneForState(state);

  return (
    <div
      role="button"
      aria-label="Murmur. Click to dictate, double-click for the transcript."
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onClick={onClick}
      onContextMenu={onContextMenu}
      className={cn(
        "flex h-screen w-screen items-center justify-center rounded-[var(--radius-bubble)]",
        tone === "danger" ? "text-danger" : "text-text-primary",
      )}
    >
      {capturing ? (
        // Warming: the pill's rule — same waveform, quieter. docs/04 §7.
        <LiveWaveform className={cn("justify-center", isWarming(state) && "text-text-secondary")} />
      ) : state.kind === "FAILED" ? (
        <StateDot tone={tone} />
      ) : (
        <Mark size="md" label={null} className="text-text-secondary" />
      )}
    </div>
  );
}
