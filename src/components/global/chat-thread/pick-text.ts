/**
 * SOURCE OF TRUTH KEYWORDS: pickText, TextPick, word-at-point, selected-phrase,
 *   caretRangeFromPoint, WORD_PATTERN, utf16-offset
 * WHAT:  A pointer-up inside one text element -> the selected phrase, or the
 *        word under the pointer, with its UTF-16 offset in that element's text.
 * WHY:   Offsets are UTF-16 because that is what JS strings index by; the
 *        backend converts (conversation/correct.rs). Words are runs of
 *        Unicode letters, marks and digits (plus inner apostrophes and
 *        hyphens), so an accented or non-Latin word is one word; the project's
 *        TS lib predates Intl.Segmenter. Surrounding spaces of a selection are trimmed off and
 *        the offset moved with them. A selection that leaves the element is
 *        not a pick: its offset would mean nothing in this text.
 * WHERE: ChatBubble's onPickText; consumed by the chat's MessageBubble.
 */

export interface TextPick {
  /** The words exactly as shown. */
  text: string;
  /** Where they start in the element's text, in UTF-16 units. */
  start: number;
}

const WORD_PATTERN = /[\p{L}\p{M}\p{N}]+(?:['’-][\p{L}\p{M}\p{N}]+)*/gu;

/** Offset of a DOM position (node, offset) within `root`'s text content. */
function offsetIn(root: Node, node: Node, offset: number): number | null {
  if (!root.contains(node)) return null;
  const range = document.createRange();
  range.selectNodeContents(root);
  range.setEnd(node, offset);
  return range.toString().length;
}

function trimmedPick(text: string, start: number): TextPick | null {
  const lead = text.length - text.trimStart().length;
  const trimmed = text.trim();
  return trimmed.length > 0 ? { text: trimmed, start: start + lead } : null;
}

export function pickText(root: HTMLElement, event: { clientX: number; clientY: number }): TextPick | null {
  const content = root.textContent ?? "";
  const selection = window.getSelection();
  if (selection && !selection.isCollapsed && selection.rangeCount > 0) {
    const range = selection.getRangeAt(0);
    const start = offsetIn(root, range.startContainer, range.startOffset);
    const end = offsetIn(root, range.endContainer, range.endOffset);
    if (start === null || end === null || end <= start) return null;
    return trimmedPick(content.slice(start, end), start);
  }

  const caret = document.caretRangeFromPoint(event.clientX, event.clientY);
  if (!caret) return null;
  const at = offsetIn(root, caret.startContainer, caret.startOffset);
  if (at === null) return null;
  for (const match of content.matchAll(WORD_PATTERN)) {
    const start = match.index;
    if (at >= start && at <= start + match[0].length) return { text: match[0], start };
  }
  return null;
}
