/**
 * SOURCE OF TRUTH KEYWORDS: chat-components-barrel, MessageBubble, DictationJumper,
 *   DictationDivider, feedRows, WordCorrection, PendingReview, useChatHover
 * WHAT:  Barrel for the chat window's own components.
 * WHY:   Folder boundaries export through a barrel (CLAUDE.md §8).
 * WHERE: Imported by src/app/chat/Chat.tsx.
 */

export { MessageBubble, type MessageBubbleProps } from "./MessageBubble";
export { DictationJumper, type DictationJumperProps, type DictationJump } from "./DictationJumper";
export { DictationDivider, dictationAnchorId, type DictationDividerProps } from "./DictationDivider";
export { feedRows, type FeedRow } from "./feed-rows";
export { WordCorrection, type WordCorrectionProps } from "./WordCorrection";
export { PendingReview, type PendingReviewProps } from "./PendingReview";
export { useChatHover, type ChatHover } from "./use-chat-hover";
