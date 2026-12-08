/**
 * SOURCE OF TRUTH KEYWORDS: chat-components-barrel, MessageBubble, ThreadSwitcher
 * WHAT:  Barrel for the chat window's own components.
 * WHY:   Folder boundaries export through a barrel (CLAUDE.md §8).
 * WHERE: Imported by src/app/chat/Chat.tsx.
 */

export { MessageBubble, type MessageBubbleProps } from "./MessageBubble";
export { ThreadSwitcher, type ThreadSwitcherProps } from "./ThreadSwitcher";
