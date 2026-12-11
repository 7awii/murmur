/**
 * SOURCE OF TRUTH KEYWORDS: useDismiss, dismiss-on-outside-press, dismiss-on-escape,
 *   popover-close, menu-close
 * WHAT:  While `open`, calls `onDismiss` on a press outside `ref` or on Escape.
 * WHY:   The chat is a non-activating panel, so its menus and popovers are
 *        plain elements, not native popups, and each needs the same two ways
 *        to close. Escape is marked handled (preventDefault) so the chat's own
 *        Escape — which closes the whole window — leaves it alone.
 * WHERE: DictationJumper and WordCorrection in src/app/chat/_components.
 */

import { useEffect, useRef, type RefObject } from "react";

export function useDismiss(open: boolean, ref: RefObject<HTMLElement | null>, onDismiss: () => void): void {
  const latest = useRef(onDismiss);
  useEffect(() => {
    latest.current = onDismiss;
  });

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (event.target instanceof Node && !ref.current?.contains(event.target)) latest.current();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      latest.current();
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open, ref]);
}
