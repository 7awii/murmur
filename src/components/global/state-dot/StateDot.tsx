/**
 * SOURCE OF TRUTH KEYWORDS: StateDot, StateDotProps, StateTone, TONE_CLASS,
 *   warming, isWarming
 * WHAT:  A session status dot, in the tone of the current state, breathing
 *        while recording.
 * WHY:   THERE ARE ONLY TWO TONES NOW, and that is the point. The app has no
 *        accent hue any more (docs/04 §2), so a dot cannot carry state by
 *        colour — and it never really did. What tells the states apart is
 *        FORM: a moving waveform, a draining line, a sentence. The dot's job
 *        shrank to "something is happening" plus the one distinction worth a
 *        colour, which is that something went wrong.
 *
 *        The breathe is a CSS keyframe animation, not a spring or a JS loop: it
 *        runs for the entire length of a recording, and anything driven from JS
 *        here would be competing with the audio thread for frames every frame
 *        for minutes. Under prefers-reduced-motion the global rule collapses it
 *        rather than this component branching.
 * WHERE: The left slot of the pill, every state, and the floating bubble —
 *        global because both show the same session state.
 */

import type { SessionState } from "@/lib/bindings";
import { isTransientFailure } from "@/lib/errors";
import { cn } from "@/lib/utils";

export type StateTone = "ink" | "warming" | "danger";

export interface StateDotProps {
  tone: StateTone;
  /** The 2s opacity pulse of docs/04 §7 — recording only. */
  pulsing?: boolean;
}

const TONE_CLASS: Readonly<Record<StateTone, string>> = {
  ink: "bg-text-primary",
  // Recording, engine still loading: the same dot, quieter. docs/04 §7.
  warming: "bg-text-tertiary",
  danger: "bg-danger",
};

export function StateDot({ tone, pulsing = false }: StateDotProps) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        "size-[var(--pill-dot-size)] shrink-0 rounded-pill",
        TONE_CLASS[tone],
        pulsing && "animate-breathe",
      )}
    />
  );
}

/**
 * WHAT:  The tone a session state shows in.
 * WHY:   One rule for every surface that shows session state. "Not yet" is not
 *        a fault: a red dot on a first-ever keypress says the app is broken
 *        when it is seven seconds old (docs/04 §2).
 * WHERE: The pill and the floating bubble.
 */
export function toneForState(state: SessionState): StateTone {
  if (isWarming(state)) return "warming";
  if (state.kind !== "FAILED") return "ink";
  return isTransientFailure(state.code) ? "ink" : "danger";
}

/**
 * WHAT:  Recording while the engine is still loading.
 * WHY:   The audio is being kept and will be transcribed once the engine is
 *        warm, so this is "keep talking", never "try again". One predicate so
 *        the pill and the bubble cannot disagree about it.
 * WHERE: toneForState, the pill's waveform, the bubble's waveform.
 */
export function isWarming(state: SessionState): boolean {
  return state.kind === "RECORDING" && state.warming;
}
