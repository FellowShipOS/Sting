# Sting changelog

## 0.7.1 — 2026-12-25

- Right-clicking inside the editor opens a context menu with Undo, Redo, Cut,
  Copy, Paste, Delete, Select all, Read aloud and Dictate. An existing
  selection is preserved; without a selection, the caret moves to where you
  right-clicked. The menu flips and clamps to stay inside the window, and
  right-clicking outside dismisses any open menu.
- Right-clicking a tab opens a tab context menu (New tab, Close tab, Discard
  changes and close, Reopen closed tab), even while the tab strip is scrolled.
- Cut and Copy return keyboard focus to the editor, and closing a tab from a
  menu closes the menu.

## 0.7.0 — 2026-12-21

- Dictation types as you talk: each phrase goes in where the cursor is as
  soon as you pause, and the words being spoken show greyed right after the
  cursor until then (in the dictation bar when the cursor is mid-line, where
  they would cover the text after it). They are not part of the document:
  undo, saving and recovery never see them. Done types the last words;
  Cancel stops without them. Each phrase is given the words before it, so a
  sentence carries across a pause. ElevenLabs gets finished phrases only.
- A Dictate button at the right of the status bar starts listening.
- Dictation has a third choice, Live, word by word (on this computer): NVIDIA's
  Nemotron Speech Streaming model through sherpa-onnx shows every word as it
  is said, and punctuates and capitalises across pauses. It needs
  FellowshipOS's `sherpa-onnx-stream` package and a one-time model download
  from Settings → Dictation (464 MB, 662 MB on disk, unpacked as it arrives;
  English only). Whisper stays the default.

## 0.6.0 — 2026-12-21

- Settings → Read aloud → Which voice is a menu for every voice service.
  The system voice lists the languages and accents espeak-ng has; Piper lists
  14 common English voices plus any already downloaded (about 63 MB each,
  from the Piper project on Hugging Face); ElevenLabs lists its 21 stock
  voices and Speechify its recommended ones. With a key saved, Sting also
  asks ElevenLabs or Speechify for your account's voices (ElevenLabs charges
  no credits for this), keeps the list for a day, and has a Refresh button. A voice ID typed in an earlier Sting stays
  chosen.
- ElevenLabs' default voice is Sarah: Rachel, the old default, is no longer
  one of its stock voices.
- Piper runs as `piper-tts` (FellowshipOS's `piper-tts` package, Piper 1.9),
  never as `piper`: Debian's `piper` is an unrelated app for gaming mice.
- Settings → Read aloud → Piper voices switches Piper on or off. Piper is in
  the Voice menu only when it is switched on and installed; when it isn't
  installed, the switch says where to turn it on.
- Choosing a Piper voice that isn't downloaded yet downloads it at once, in a
  window with a progress bar and Cancel. The Voice menu says "Piper" (it
  said "Piper (offline)", which read as switched off).
- Whisper models and Piper voices download through the same code; a download
  that fails or is stopped leaves no partial file.

## 0.5.2 — 2026-12-21

- When Speechify or ElevenLabs refuses a request (out of credits, a bad key),
  the message says what the service said instead of only curl's error code.

## 0.5.1 — 2026-12-21

- Settings → Read aloud and Settings → Dictation: the API key button says
  Save (it said Keep), and a saved key shows Saved.
- Read aloud with Speechify follows the speed setting; Sting sent a speed
  Speechify ignores, so it always read at its own pace.

## 0.5.0 — 2026-12-21

- Dictation: Edit → Dictate or Ctrl+Shift+D starts listening; press it again
  (or Done) and what was said is typed where the cursor is, in the tab
  dictation began in. A bar shows how long it has listened, with Done and
  Cancel. Settings → Dictation chooses Whisper on this computer (the default;
  whisper.cpp's `whisper-cli`, with a model Sting downloads into
  `~/.local/share/sting/whisper`) or ElevenLabs over the internet, which uses
  the same keyring key as read aloud. The microphone is recorded with
  PipeWire's `pw-record`; the sound stays in memory and its temporary file is
  removed as soon as it has been turned into text.

## 0.4.0 — 2026-12-21

- Tabs can be put in a different order: hold Ctrl (or Alt) and drag a tab.
  The strip scrolls when the tab reaches either end, and the new order is
  kept for the next start. A plain drag still scrolls the strip.
- Read aloud: Edit → Read aloud or Ctrl+Shift+U reads the selection, or
  the whole tab, a sentence at a time, with Pause and Stop in a bar above the
  status bar. Settings → Read aloud chooses the voice: the system voice
  (espeak-ng, the default), Piper (offline, with a voice model in
  `~/.local/share/sting/voices`), ElevenLabs or Speechify. The services' API
  keys are kept in the system keyring, never in `config.toml`, and reach
  `curl` on its standard input. Sound plays through PipeWire's `pw-play`.

## 0.3.0 — 2026-12-19

- Tabs that do not fit on screen are easier to reach: the mouse wheel now
  scrolls the tab strip sideways, and pressing on the strip and dragging pans
  it (a drag never selects or closes a tab). Switching, opening or closing a
  tab scrolls the active tab into view, and so does starting Sting.
- Update `serde` to 1.0.230, `owned_ttf_parser` to 0.25.3 and `ab_glyph` to
  0.2.33: crates.io yanked `serde` 1.0.229 and `owned_ttf_parser` 0.25.1, and
  `ab_glyph` 0.2.32 does not build against the new `owned_ttf_parser`.

## 0.2.1 — 2026-12-08

- Update `serde_json` to 1.0.157 for RUSTSEC-2026-0649 (a `RawValue` read from
  a `Map` could hold invalid JSON) and RUSTSEC-2026-0650 (a crafted input could
  overflow the stack past the nesting limit). Sting parses JSON only from files
  it writes in its own data folders (the launch inbox, undo history and
  per-tab view state), and never as `RawValue`.
- The repository moved to the FellowShipOS organization; the update checker,
  packaging and `cargo deny`'s allowed git source follow it.

## 0.2.0 — 2026-12-05

Fellowship Notepad is now **Sting**.

- Rename the application to Sting: package and command `sting`, app ID and
  desktop file `org.fellowship.Sting`, and `~/.config/sting` /
  `~/.local/share/sting`. Settings, themes and the recovery database in the
  old `fellowship-notepad` directories are moved over on first start, so
  open tabs and unsaved text carry across. `STING_DATA_DIR` replaces
  `FELLOWSHIP_NOTEPAD_DATA_DIR`. The source repository keeps its name.
- Remove RusTXT's Omarchy theme support. `system` is now the standalone
  default; existing `auto` and `omarchy` settings are read as `system`.
- Open the View → Zoom submenu beside the widened View menu instead of over it.
- Pick syntax-highlighting and Markdown-preview colors from the theme actually
  on screen, including the desktop's light/dark setting when following the
  system.
- Remember an explicit per-tab language choice across restarts and recovery.
- Keep the Markdown Source/Split/Preview mode per tab and remember it; editing
  shortcuts no longer change hidden text while a tab shows only the preview.

## 0.1.0 — 2026-12-05

Initial independent FellowshipOS application, derived from RusTXT v0.6.0
(`2b0ec4423934d4f82f7d873bf681e4cd32173b24`).

- Preserve the native Iced editor, tabs, undo/redo, find/replace, atomic saves,
  external-change protection, SQLite session recovery, unsaved notes and
  closed-tab restoration.
- Add standalone and optional FellowshipOS builds; the latter follow shared
  theme colors, light/dark mode and fonts, including applied runtime changes.
- Add per-tab language selection and native highlighting for Markdown, SQL,
  T-SQL, PL/SQL, C, C++, Python, Rust, JavaScript, TypeScript, HTML, CSS, JSON,
  YAML, TOML, Bash and PowerShell.
- Add native Markdown Source, Split and Preview modes with safe external links.
- Use independent `fellowship-notepad` configuration, cache and recovery paths;
  no existing RusTXT or user document is silently overwritten.
- Preserve upstream and vendored-component licensing and document the upstream
  synchronization process. Shared Fellowship libraries use their explicit MIT
  `v0.6.1` release; no unlicensed dependency exception is needed.
- Update rusqlite/libsqlite3-sys to the patched SQLite 3.54 line (Rust 1.89+),
  URL to 2.5.9+, and yanked transitive dependencies to supported releases before
  the first release.

Earlier history is upstream history in `docs/rustxt-changelog.md`, not a list of
previous Fellowship Notepad releases.
