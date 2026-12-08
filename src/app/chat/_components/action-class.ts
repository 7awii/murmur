/**
 * SOURCE OF TRUTH KEYWORDS: CHAT_ACTION_CLASS, chat-action-button
 * WHAT:  The look of a labelled action button under a chat message.
 * WHY:   WordCorrection and PendingReview both draw a row of these; one string
 *        keeps them identical.
 * WHERE: WordCorrection.tsx, PendingReview.tsx.
 */

export const CHAT_ACTION_CLASS =
  "hairline flex h-8 shrink-0 items-center gap-1 rounded-input bg-sunken px-3 text-body text-text-primary transition-colors hover:bg-sunken-strong disabled:text-text-tertiary disabled:hover:bg-sunken";
