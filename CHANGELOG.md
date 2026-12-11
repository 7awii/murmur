# Changelog

Everything that changed in Murmur, newest first. Murmur shows this same list
under **What's new**, and each GitHub release uses its version's section as its
notes.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and versions follow [Semantic Versioning](https://semver.org/).

## [0.3.1] - 2026-12-11

### Added

- **Live words in the pill.** While you speak, the recording pill shows your
  latest words next to the waveform. You can turn it off in Settings.
- **Fix a word.** Click a word in the chat window to correct it. Murmur can
  remember the fix in your Dictionary so it gets it right next time.
- **Translate to English.** Speak Arabic (or any language) and get English
  text. Choose it in Settings › Transcription, or only for certain apps.
- **Voice commands in English and Arabic.** Say "new line", "comma",
  "question mark" — or "سطر جديد"، "فاصلة"، "علامة استفهام" — and Murmur types
  the symbol instead of the words.
- **"Delete that" and "undo".** Say either (or "امسح ذلك" / "تراجع") right after
  a dictation and Murmur takes back what it just pasted.
- **Review before paste.** Turn it on and each dictation waits in the chat
  window with **Insert**, **Copy** and **Discard**, so nothing is pasted until
  you say so.
- **Chat attached to the bubble.** Hover over the floating bubble to open the
  chat right beside it; move away and it closes, or pin it to keep it open. It
  follows the bubble when you drag it.
- **What's new.** After an update, a short summary of the changes shows once.
  The full list is always under **What's new** in the sidebar.
- **Help.** A Help section with short guides for every feature, privacy,
  permissions and fixes for common problems — in the sidebar and in the menu
  bar menu. Error messages now link straight to the article that fixes them.

### Changed

- **No more "not ready" on your first press.** If you press the hotkey while
  Murmur is still warming up, it starts listening right away and transcribes
  as soon as it is ready. The pill shows a quieter "warming up" look meanwhile.

## [0.3.0] - 2026-12-08

### Added

- **See your words live.** The transcript now appears while you are still
  talking, not only after you stop.
- **Floating bubble.** An optional bubble that stays above every app — even
  full-screen ones. Click it to dictate, double-click for the chat window,
  drag it anywhere. Turn it on in Settings › General.
- **Chat window.** Every dictation as a message you can read, scroll back
  through and copy, with your recent history in one continuous feed.
- **Whisper Medium.** A third model choice between Small and Large, and Murmur
  now recommends the most accurate model your Mac can keep up with.

### Fixed

- English speech is no longer sometimes typed out as Arabic, and the phantom
  "شكرا لكم على المشاهدة" ("thanks for watching") line no longer appears on
  silence.
- The recording pill shows over full-screen apps again, and appears after an
  automatic update.

## [0.2.2] - 2026-12-07

### Added

- **See which version you have.** The menu bar menu and Settings › General
  › About show the version of Murmur that is running, along with whether an
  update is available.

## [0.2.1] - 2026-12-07

### Fixed

- A downloaded model no longer stays stuck on "Verifying" forever.
- The internal "Setup complete" switch is no longer shown in Settings, so
  setup can't be re-triggered by accident.
- On Apple Silicon, a slow first speed test right after launch no longer makes
  Murmur think your Mac is slower than it is.

## [0.2.0] - 2026-12-05

### Added

- **My languages.** Pick the languages you actually speak. With Language on
  Auto, Murmur only chooses between those — no more surprise languages.
- **Made for your Mac.** Intel Macs start on the Small model, which keeps up
  on their processors, and the model list marks the one recommended for your
  Mac.
- **Resume a model download.** A download that stopped half-way can be resumed
  instead of starting over.

### Changed

- Each recording now stays in one language from start to finish.
- Faster from stop to paste on older and Intel Macs.

### Fixed

- Empty transcripts on Intel Macs.
- A model download that went quiet no longer hangs forever — it stops and
  offers **Resume**.
- Repeated phrases ("Hello! Hello! Hello!…") are no longer pasted.

## [0.1.0] - 2026-08-21

### Added

- **Press, talk, press again.** A global hotkey (⌥Space by default) starts and
  stops dictation anywhere, toggle or hold-to-talk.
- **Pasted where you were typing.** Your words go straight into the app you
  were using, and your clipboard is put back afterwards.
- **Transcribes while you speak,** so finishing is just as quick after five
  minutes as after five seconds.
- **Escape to cancel,** with a short countdown — press Escape again to keep
  going with nothing lost.
- **99 languages,** detected automatically or pinned.
- **Dictionary** for names and jargon the model gets wrong.
- **History** you can search, so a failed paste is never a lost thought.
- **Stats,** including how fast Murmur really is on your Mac.
- **100% on your Mac.** No account, no subscription, no word limit, and your
  voice never leaves your computer.
