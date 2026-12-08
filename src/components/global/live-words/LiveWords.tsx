/**
 * SOURCE OF TRUTH KEYWORDS: LiveWords, LiveWordsProps, live-words, words-fade-start,
 *   truncate-from-start, rtl-safe, dir-auto, pill-words
 * WHAT:  One line of words, showing its END: overflow is clipped and dissolved
 *        at the start edge, so the newest words are always visible.
 * WHY:   Pure CSS, no measuring — the pill has a 60fps budget while whisper is
 *        decoding, and a measured truncation would cost a layout read per
 *        decode. The line is packed to the end of a flex row, which makes
 *        overflow spill off the START side; dir="auto" picks the direction from
 *        the words, so Arabic keeps its newest words on the left and loses its
 *        oldest off the right, mirrored correctly. plaintext bidi keeps mixed
 *        Arabic/English runs in their own order rather than the row's.
 * WHERE: The pill's recording state (app/pill/Pill.tsx). Global because any
 *        overlay showing dictation as it happens wants the same ticker.
 */

import { cn } from "@/lib/utils";

export interface LiveWordsProps {
  text: string;
  className?: string;
}

export function LiveWords({ text, className }: LiveWordsProps) {
  return (
    <span
      dir="auto"
      className={cn("words-fade-start flex min-w-0 justify-end overflow-hidden", className)}
    >
      <span className="shrink-0 whitespace-nowrap [unicode-bidi:plaintext]">{text}</span>
    </span>
  );
}
