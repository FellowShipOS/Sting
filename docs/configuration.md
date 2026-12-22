# Configuration

Sting keeps one watched TOML configuration file. It is written
with comments on first launch, kept in sync with Settings, and re-read when
edited by hand. Syntax highlighting and language selection do not change the
file's contents or encoding.

## File locations

| Platform | Configuration | Custom standalone themes | Recovery database | Cache (print view) |
|---|---|---|---|---|
| Linux | `$XDG_CONFIG_HOME/sting/config.toml` (default `~/.config/sting/config.toml`) | `~/.config/sting/themes/` | `$XDG_DATA_HOME/sting/session.db` (default `~/.local/share/sting/session.db`) | `$XDG_CACHE_HOME/sting/` |
| macOS | `~/.config/sting/config.toml` | `~/.config/sting/themes/` | `~/.local/share/sting/session.db` | `~/.cache/sting/` |
| Windows | `%APPDATA%\sting\config.toml` | `%APPDATA%\sting\themes\` | `%LOCALAPPDATA%\sting\session.db` | `%LOCALAPPDATA%\sting\cache\` |

macOS deliberately uses the same dotfile layout as Linux. Absolute `XDG_*`
overrides are honored. `STING_DATA_DIR=<dir>` overrides only the
recovery database directory, which is useful for an isolated test session:

```sh
STING_DATA_DIR=/tmp/notepad-review sting README.md
```

Sting does not share, rename, or overwrite RusTXT's configuration or session
database. Session snapshots and history belong to Sting's own private storage;
they are not a mechanism for saving changes into the user's original files.

## Keys

All keys are optional. Missing sections and keys take these defaults; unknown
keys are ignored for forward compatibility. A parse error is reported rather
than silently replaced with a new file.

| Key | Type | Standalone default | Allowed values / behavior |
|---|---|---|---|
| `appearance.theme` | string | `"system"` | `"system"`, `"light"`, `"dark"`, a custom filename stem, and `"fellowship"` in an integrated build. RusTXT's `"auto"` and `"omarchy"` are read as `"system"` |
| `appearance.zoom` | integer | `100` | `10`–`500` percent, clamped |
| `editor.word_wrap` | boolean | `true` | Wrap long lines at the editor width |
| `editor.font` | string | `""` | One family and optional size, such as `"JetBrains Mono 12"`; empty follows system monospace |
| `programming.syntax_highlighting` | boolean | `true` | Native syntax colors; also available under View |
| `window.status_bar` | boolean | `true` | Position, characters, zoom, line ending, language and encoding |
| `window.title_bar` | string | `"auto"` | `"auto"`, `"show"`, `"hide"`; auto hides native decorations on recognized tiling compositors |
| `speech.voice_provider` | string | `"espeak"` | Who reads aloud: `"espeak"` (the system voice), `"piper"`, `"elevenlabs"` or `"speechify"` |
| `speech.voice` | string | `""` | The voice as that service names it: an espeak voice such as `"en-us"`, a Piper voice in `~/.local/share/sting/voices`, or a cloud voice ID. Empty uses the service's default |
| `speech.speed` | integer | `100` | Reading speed, `50`–`200` percent, clamped |
| `speech.piper` | boolean | `true` | Offer Piper in the Voice menu when `piper-tts` is installed |
| `dictation.engine` | string | `"whisper"` | `"whisper"` (whisper.cpp on this computer), `"sherpa"` (Live, word by word on this computer; needs `sherpa-onnx-stream` and the model from Settings) or `"elevenlabs"` |
| `dictation.model` | string | `"base.en"` | The Whisper model: `"base.en"`, `"small.en"`, `"tiny.en"` or `"base"`, kept in `~/.local/share/sting/whisper` |
| `dictation.language` | string | `""` | An ISO 639-1 code such as `"en"`; empty lets the engine tell. The Live model hears English only |

ElevenLabs and Speechify API keys are never written to this file: they are kept
in the system keyring (`secret-tool`) and passed to `curl` on its standard
input. Downloaded speech files live under `~/.local/share/sting`: Piper voices
in `voices/`, Whisper models in `whisper/` and the Live model in `sherpa/`.

A new Fellowship-feature configuration defaults to `appearance.theme =
"fellowship"`. Existing configurations are not rewritten to change that
choice. A standalone build asked for `fellowship` reports the unavailable
integration and uses the system theme instead.

Default standalone configuration:

```toml
[appearance]
theme = "auto"
zoom = 100

[editor]
word_wrap = true
font = ""

[programming]
syntax_highlighting = true

[window]
status_bar = true
title_bar = "auto"
```

### Font

`editor.font` is one family name followed optionally by a point size. The last
space separates a numeric size; family names may themselves contain spaces.
Only one family is selected (a comma-separated list is not supported). Glyphs
it lacks are supplied by native system font fallback. The default is the system
monospace face at about 11 pt. Fellowship builds use the shared desktop font
for interface text and retain the editor's monospace setting.

## Themes and runtime changes

`system`, `light` and `dark` are built in; `system` follows the desktop's
light/dark preference. RusTXT's Omarchy theme support is not carried over.

In a Fellowship build, `fellowship` calls the tag-pinned shared
`fellowship-theme` crate. Applying a theme, light/dark mode, font or icon choice
in Settings or Theme Studio is polled by the existing application timer;
colors and mode are reloaded without restarting. This does not modify the
shared theme format or send compositor commands.

A custom standalone theme is a TOML file in the themes directory. Set `theme`
to its filename without `.toml`:

```toml
# ~/.config/sting/themes/solarized.toml
mode = "dark"            # required: "dark" or "light"
background = "#002b36"   # required
foreground = "#839496"   # required
accent = "#b58900"       # optional, as are the rest
muted = "#586e75"
selection = "#073642"
border = "#073642"
chrome = "#00212b"       # tabs and window chrome
menu = "#073642"         # menus and popups
```

Invalid custom themes are reported and fall back to the system mode. Changes
to custom theme files and the configuration apply while the app runs.

## Languages and Markdown

Language is detected from the filename and can be overridden per tab under
**View → Language**. Explicit T-SQL and PL/SQL choices share the native SQL
lexer; generic `.sql` files remain SQL rather than being assigned a vendor
dialect. The registry is `crates/rustxt-iced/src/language.rs`.

Markdown files offer **Source**, **Split**, and **Preview** under **View →
Markdown view**. `Ctrl+Shift+M` cycles modes. Preview uses native parsed Iced
widgets and supports headings, emphasis, lists, tables, quotes and code blocks.
It does not fetch remote images. Clicking links is restricted to HTTP, HTTPS
and mailto; local paths and script/file schemes are rejected.
