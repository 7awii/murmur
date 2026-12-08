/**
 * SOURCE OF TRUTH KEYWORDS: useCopyText, CopyText, copiedKey, copyText,
 *   copy_text, feedback-hold, clipboard-frontend
 * WHAT:  Copies text through the copy_text command and remembers which item
 *        was just copied for --feedback-hold, so a view can swap its Copy glyph
 *        for a check — { copiedKey, copy(key, text) }.
 * WHY:   The frontend has one clipboard path and it is Rust's: the web
 *        clipboard API needs transient user activation and a permissive CSP,
 *        and the floating chat window never takes focus at all, so
 *        navigator.clipboard is refused exactly where copying matters. History
 *        and the chat window both need "copy, then confirm for a moment"; it
 *        lives here once rather than as a timer in each view. Empty text is not
 *        copied — there is nothing to confirm.
 * WHERE: HistoryView (dashboard) and the chat window's message bubbles. Calls
 *        commands.copyText from lib/bindings.ts through lib/ipc.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { commands } from "./bindings";
import { unwrapCommand } from "./ipc";
import { readDurationMs } from "./motion";

export interface CopyText {
  /** The key passed to the last successful copy, until the hold elapses. */
  copiedKey: string | null;
  copy: (key: string, text: string) => void;
}

export function useCopyText(): CopyText {
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const timer = useRef(0);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  const copy = useCallback((key: string, text: string) => {
    if (text.length === 0) return;
    void unwrapCommand(() => commands.copyText({ text })).then((result) => {
      if (result.status !== "ok") return;
      setCopiedKey(key);
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => setCopiedKey(null), readDurationMs("--feedback-hold"));
    });
  }, []);

  return { copiedKey, copy };
}
