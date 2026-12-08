/**
 * SOURCE OF TRUTH KEYWORDS: useLiveTranscript, transcriptUpdated, LiveTranscript,
 *   live-text, is_final, newest_session
 * WHAT:  The live text of the newest recording, as Rust last pushed it, or null
 *        before any recording has produced words in this window.
 * WHY:   Rust owns the text and sends whole snapshots, so this hook never joins,
 *        enhances or appends — it only chooses WHICH session to show. That
 *        choice exists because deliveries overlap recordings: the previous
 *        recording's tail decode and final event can arrive while the next one
 *        is already being spoken, and showing them would overwrite the words
 *        on screen with a sentence the user finished seconds ago. Sessions are
 *        first heard from in the order they were recorded (one FIFO decode
 *        worker), so a session id seen before the current one is older and is
 *        ignored. Every session ends on exactly one is_final event — the pasted
 *        text, or empty for cancel, failure or silence — so there is nothing to
 *        clear by hand.
 * WHERE: For the overlay and any view that shows dictation as it happens.
 *        Subscribes through lib/use-event to the generated transcriptUpdated.
 */

import { useRef, useState } from "react";
import { events, type LiveTranscript } from "./bindings";
import { useTauriEvent } from "./use-event";

export function useLiveTranscript(): LiveTranscript | null {
  const [current, setCurrent] = useState<LiveTranscript | null>(null);
  const seen = useRef(new Set<string>());

  useTauriEvent(events.transcriptUpdated, ({ transcript }) => {
    setCurrent((previous) => {
      if (previous?.session_id === transcript.session_id) return transcript;
      if (seen.current.has(transcript.session_id)) return previous;
      seen.current.add(transcript.session_id);
      // A recording that ended without ever decoding must not blank one that
      // is still being spoken.
      if (transcript.is_final && previous && !previous.is_final) return previous;
      return transcript;
    });
  });

  return current;
}
