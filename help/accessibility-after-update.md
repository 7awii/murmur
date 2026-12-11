---
id: accessibility-after-update
title: Re-allow Accessibility after an update
section: privacy
order: 3
summary: After each update, Murmur can't paste until you allow it again. Here's how.
---

macOS ties the Accessibility permission to the exact copy of an app. After
Murmur updates, macOS treats it as a new app — the switch may still look **on**,
but pasting stops working.

> **Important:** Do this after **every** Murmur update.

1. Open **System Settings › Privacy & Security › Accessibility**.
2. Select **Murmur** in the list and click the **–** (minus) button to remove
   it.
3. Click **+** (plus), choose **Murmur** in **Applications**, and click
   **Open**.
4. Make sure the switch next to **Murmur** is **on**.
5. Quit Murmur from the menu bar and open it again.

Until you do this, your words are still copied — paste them with **⌘V**.
