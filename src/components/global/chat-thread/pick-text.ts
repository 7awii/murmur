/**
 * SOURCE OF TRUTH KEYWORDS: pickText, TextPick, word-at-point, selected-phrase,
 *   caretRangeFromPoint, Intl.Segmenter, utf16-offset
 * WHAT:  A pointer-up inside one text element -> the selected phrase, or the
 *        word under the pointer, with its UTF-16 offset in that element's text.
 * WHY:   Offsets are UTF-16 because that is what JS strings index by; the
 *        backend converts (conversation/correct.rs). Words come from
 *        Intl.Segmenter rather than a regex, so an accented or non-Latin word
 *        is one word. Surrounding spaces of a selection are trimmed off and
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

const words = new Intl.Segmenter(undefined, { granularity: "word" });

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
  for (const segment of words.segment(content)) {
    const end = segment.index + segment.segment.length;
    if (segment.isWordLike && at >= segment.index && at <= end) {
      return { text: segment.segment, start: segment.index };
    }
  }
  return null;
}
