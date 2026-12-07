/**
 * SOURCE OF TRUTH KEYWORDS: modelActionLabel, MODEL_ACTION_LABEL, ModelState,
 *   Resume, Verify, Try again
 * WHAT:  The label of the one button a model row offers, for its state.
 * WHY:   The settings model manager and onboarding's model step both offer
 *        that button, and each kept its own ternary — which is how one of them
 *        learned "Resume" and the other did not. Every one of these runs the
 *        same command (download_model → ensure): it resumes a partial file,
 *        hashes an unchecked one, and only downloads what is missing or bad.
 * WHERE: ModelManager.tsx and onboarding ModelStep.tsx.
 */

import type { ModelState } from "./bindings";

const MODEL_ACTION_LABEL: Partial<Record<ModelState["kind"], string>> = {
  FAILED: "Try again",
  INTERRUPTED: "Resume",
  UNVERIFIED: "Verify",
};

export function modelActionLabel(state: ModelState): string {
  return MODEL_ACTION_LABEL[state.kind] ?? "Download";
}
