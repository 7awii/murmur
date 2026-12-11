---
id: paste-problems
title: My words don't paste
section: troubleshooting
order: 1
summary: Murmur finished, but nothing appeared where you were typing.
---

Your words are always copied first, so you never lose them: click where you
want the text and press **⌘V**.

Then find out why the paste did not happen:

1. **Accessibility is off, or was reset by an update.** Murmur pastes by
   pressing ⌘V for you, which macOS only allows with Accessibility access.
   Follow [Re-allow Accessibility after an update](help:accessibility-after-update).
2. **A password field is focused.** macOS blocks every app from typing into
   password fields — this is "secure input". Murmur says *Text copied* and
   leaves the text on the clipboard. Paste it yourself.
3. **Auto-paste is off.** Check **Settings › Output › Paste automatically**.
4. **Review before paste is on.** Murmur waits for you to press **Insert**. See
   [Review before paste](help:review-before-paste).
5. **The app ignores pasted text.** A few apps (some games and remote desktops)
   do not accept ⌘V. Copy from the [chat window](help:chat-window) instead.

> **Tip:** If Murmur says "delete that" did nothing, the last paste was too old
> or another app is in front. See [Voice commands](help:voice-commands).
