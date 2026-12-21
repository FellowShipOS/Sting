# Sting

Formerly Fellowship Notepad (renamed in 0.2.0).

A native Rust text editor for FellowshipOS and other Linux distributions,
inspired by Windows 11 Notepad with lightweight programming features. Built
from [RusTXT v0.6.0](UPSTREAM.md) and its native Iced editing/recovery engine.

## Features

- Fast tabs, undo/redo, find and regex replace, go-to-line, word wrap, zoom,
  UTF-8 and LF/CRLF handling, native open/save dialogs and file drag-and-drop.
- Tabs that don't fit stay reachable: the mouse wheel or a drag scrolls the
  tab strip, and Ctrl+drag (or Alt+drag) puts tabs in a different order.
- Read aloud (`Ctrl+Shift+U`) reads the selection or the whole tab, with
  Pause and Stop. Voices: the system voice (espeak-ng, the default), Piper on
  this computer, or ElevenLabs and Speechify over the internet, each with a
  menu of voices. Piper voices download when chosen.
- Dictation (`Ctrl+Shift+D` or the Dictate button in the status bar) types
  as you talk. The words being spoken show greyed at the cursor and become
  text when you pause. Choose Whisper on this computer (the default), Live
  word-by-word on this computer (NVIDIA's Nemotron streaming model through
  sherpa-onnx, English only), or ElevenLabs over the internet.
- API keys for ElevenLabs and Speechify are kept in the system keyring, never
  in the config file. Recordings stay in memory and are discarded once they
  have been turned into text.
- Session order, active tab, cursor, viewport and undo history restored across
  restarts. Untitled and unsaved text is snapshotted while editing; closing a
  tab keeps it reopenable, and permanent discard requires confirmation.
- Atomic file saves and external-change protection. Recovery never saves over
  the original documents.
- Optional native syntax highlighting with per-tab language selection:
  Markdown, SQL, T-SQL, PL/SQL, C, C++, Python, Rust, JavaScript, TypeScript,
  HTML, CSS, JSON, YAML, TOML, Bash and PowerShell.
- Markdown Source, Split and Preview modes (`Ctrl+Shift+M`), rendered by native
  Iced widgets. Preview does not load remote images; external links are limited
  to HTTP, HTTPS and mailto and open only after a click.
- System, light, dark and custom themes on other desktops. The
  Fellowship build follows the shared FellowshipOS theme and updates after an
  applied theme/mode change without restarting.

This is deliberately a notepad, not an IDE: no language server, debugger,
project system, embedded terminal, Electron, Chromium or compositor coupling.

## Build and run

Rust 1.89 or newer is required.

```sh
cargo run --release -p sting
cargo run --release -p sting -- notes.txt README.md
```

FellowshipOS integration is optional:

```sh
cargo run --release -p sting --features fellowship
```

On Debian/Ubuntu, install the native build prerequisites:

```sh
sudo apt install build-essential pkg-config libxkbcommon-dev \
  libxkbcommon-x11-0 libwayland-dev libfontconfig1-dev libx11-dev \
  libx11-xcb1 libxcursor1 libxrandr-dev libxi-dev
```

Speech uses tools found at run time, and each feature simply stays off when
its tool is missing: `pw-play` and `pw-record` (PipeWire), `espeak-ng`,
`piper-tts`, `whisper-cli` (whisper.cpp), `sherpa-onnx-stream` (a small
FellowshipOS package) and `curl` for the online services. Whisper models,
Piper voices and the Live model are downloaded from Settings into
`~/.local/share/sting`.

Linux file dialogs use the XDG desktop portal. No browser runtime is required
by the editor or Markdown preview. Printing opens a private local print view
in the default browser.

## Configuration and recovery

Linux configuration is `~/.config/sting/config.toml`; recovery is
`~/.local/share/sting/session.db`. Custom standalone themes are
TOML files under `~/.config/sting/themes/`.

Set `STING_DATA_DIR` to isolate the recovery database for testing.
The app does not share or migrate RusTXT's writable database. See
[docs/configuration.md](docs/configuration.md) and [SECURITY.md](SECURITY.md).

Useful programming controls are under **View** and **Settings**. Syntax
highlighting can be disabled without changing any other editor behavior.

## Test

```sh
make check                 # fmt, clippy, tests; standalone and Fellowship
make build                 # release binary at target/release/sting
make e2e                   # real X11 windows under Xvfb; see CONTRIBUTING.md
```

## License and upstream

MIT. RusTXT copyright (c) 2026 Talal A. Alsubaie; Sting changes
are by FellowshipOS contributors. Vendored Iced components retain their MIT
licenses. See [LICENSE](LICENSE), [UPSTREAM.md](UPSTREAM.md), and the
[reuse audit](docs/upstream-audit.md).
