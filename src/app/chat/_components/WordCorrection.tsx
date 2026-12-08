/**
 * SOURCE OF TRUTH KEYWORDS: WordCorrection, WordCorrectionProps, correctionSchema,
 *   fix-a-word, add-to-dictionary, correctMessage, setChatTextInput
 * WHAT:  The inline popover under a final message after a word is clicked or a
 *        phrase selected: a corrected-text field and two actions — "Add to
 *        Dictionary" (heard -> correct, so future dictations are biased and
 *        replaced) and "Also fix this message" (rewrites the History text the
 *        message reads from). Each shows a small confirmation when it lands;
 *        the Dictionary one says whether the term was added, updated or was
 *        already there (the dictionary owner decides — see
 *        ipc/commands/dictionary.rs — so a repeat is never an error).
 * WHY:   Both actions go through their owners: the dictionary through
 *        create_dictionary_entry (the same entry Settings makes), the message
 *        through correct_message (conversation/correct.rs), whose
 *        MessageUpserted settles the bubble in place — this component keeps no
 *        copy of the words. The chat panel never takes focus on its own, so the
 *        field asks for it on mount and hands it back on unmount
 *        (set_chat_text_input); that is the only time the panel is key, and
 *        Murmur is never activated. Once the message is fixed the pick's
 *        offset is stale, so that action is spent; the dictionary one is not.
 * WHERE: The footer slot of MessageBubble's ChatBubble.
 */

import { useEffect, useRef, useState } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { BookPlus, Check, PencilLine, X } from "lucide-react";
import { commands, type AppError, type ConversationMessage, type DictionaryWriteOutcome } from "@/lib/bindings";
import { unwrapCommand, useDismiss } from "@/lib";
import { ErrorSurface } from "@/components/global";

/** The backend's limit for a dictionary term and a correction. */
const MAX_TERM_LEN = 120;

/** What the Dictionary button says once the dictionary owner has answered. */
const ADDED_LABEL: Readonly<Record<DictionaryWriteOutcome, string>> = {
  ADDED: "Added to Dictionary",
  UPDATED: "Dictionary updated",
  UNCHANGED: "Already in Dictionary",
};

const FIELD_CLASS = "hairline h-8 min-w-0 flex-1 rounded-input bg-sunken px-2 text-body text-text-primary";
const ACTION_CLASS =
  "hairline flex h-8 shrink-0 items-center gap-1 rounded-input bg-sunken px-3 text-body text-text-primary transition-colors hover:bg-sunken-strong disabled:text-text-tertiary disabled:hover:bg-sunken";

function correctionSchema(heard: string) {
  return z.object({
    correct: z
      .string()
      .trim()
      .min(1, "Enter what it should say.")
      .max(MAX_TERM_LEN, `Keep it under ${MAX_TERM_LEN} characters.`)
      .refine((value) => !/[\r\n]/.test(value), "A correction is a single line.")
      .refine((value) => value !== heard, "That is what it already says."),
  });
}

type CorrectionValues = z.infer<ReturnType<typeof correctionSchema>>;

export interface WordCorrectionProps {
  message: ConversationMessage;
  /** The words as shown and where they start in message.text (UTF-16). */
  heard: string;
  at: number;
  onClose: () => void;
}

const setTextInput = (active: boolean) => void unwrapCommand(() => commands.setChatTextInput({ active }));

export function WordCorrection({ message, heard, at, onClose }: WordCorrectionProps) {
  const rootRef = useRef<HTMLFormElement>(null);
  const [added, setAdded] = useState<DictionaryWriteOutcome | null>(null);
  const [fixed, setFixed] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const form = useForm<CorrectionValues>({
    resolver: zodResolver(correctionSchema(heard)),
    defaultValues: { correct: heard },
  });

  useDismiss(true, rootRef, onClose);

  useEffect(() => {
    setTextInput(true);
    return () => setTextInput(false);
  }, []);

  const addToDictionary = form.handleSubmit(async ({ correct }) => {
    setError(null);
    const result = await unwrapCommand(() =>
      commands.createDictionaryEntry({ pattern: heard, replacement: correct, match_kind: "WORD" }),
    );
    if (result.status === "ok") setAdded(result.data.outcome);
    else setError(result.error);
  });

  const fixMessage = form.handleSubmit(async ({ correct }) => {
    setError(null);
    const result = await unwrapCommand(() =>
      commands.correctMessage({ message_id: message.id, at, heard, correct }),
    );
    if (result.status === "ok") setFixed(true);
    else setError(result.error);
  });

  const fieldError = form.formState.errors.correct?.message;
  const busy = form.formState.isSubmitting;

  return (
    <form
      ref={rootRef}
      aria-label={`Correct “${heard}”`}
      onSubmit={(event) => void addToDictionary(event)}
      className="material-elevated flex max-w-[var(--chat-bubble-max-width)] flex-col gap-2 rounded-input p-2"
    >
      <div className="flex items-center gap-2">
        <span className="min-w-0 truncate text-caption text-text-tertiary">“{heard}” should be</span>
        <button
          type="button"
          aria-label="Close"
          onClick={onClose}
          className="ml-auto rounded-input p-1 text-text-secondary transition-colors hover:bg-sunken hover:text-text-primary"
        >
          <X className="size-4" />
        </button>
      </div>
      <input
        {...form.register("correct")}
        autoFocus
        aria-invalid={fieldError !== undefined}
        aria-describedby={fieldError ? `${message.id}-correction-error` : undefined}
        className={FIELD_CLASS}
      />
      {fieldError ? (
        <p id={`${message.id}-correction-error`} role="alert" className="text-caption text-danger">
          {fieldError}
        </p>
      ) : null}
      <div className="flex flex-wrap items-center gap-2">
        <button type="submit" disabled={busy || added !== null} className={ACTION_CLASS}>
          {added ? <Check className="size-4 text-success" /> : <BookPlus className="size-4" />}
          {added ? ADDED_LABEL[added] : "Add to Dictionary"}
        </button>
        <button type="button" disabled={busy || fixed} onClick={() => void fixMessage()} className={ACTION_CLASS}>
          {fixed ? <Check className="size-4 text-success" /> : <PencilLine className="size-4" />}
          {fixed ? "Message fixed" : "Also fix this message"}
        </button>
      </div>
      {error ? <ErrorSurface size="compact" error={error} /> : null}
    </form>
  );
}
