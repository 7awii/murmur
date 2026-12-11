/**
 * SOURCE OF TRUTH KEYWORDS: chat-thread-barrel, ChatThread, ChatBubble,
 *   ChatComposer, ListeningIndicator, useStickToBottom, isNearBottom, pickText, TextPick
 * WHAT:  Barrel for the chat thread, its bubble, its composer and its scroll hook.
 * WHY:   Folder boundaries export through a barrel (CLAUDE.md §8).
 * WHERE: Re-exported by src/components/global/index.ts.
 */

export { ChatThread, type ChatThreadProps } from "./ChatThread";
export { ChatBubble, ListeningIndicator, type ChatBubbleProps, type ChatBubbleTone } from "./ChatBubble";
export { ChatComposer, type ChatComposerProps } from "./ChatComposer";
export { useStickToBottom, isNearBottom, type ScrollMetrics } from "./use-stick-to-bottom";
export { pickText, type TextPick } from "./pick-text";
