//! User configuration and theme resolution. Tauri-free.
//!
//! Everything the user can tune lives in `$XDG_CONFIG_HOME/sting/config.toml`
//! (normally `~/.config/sting/config.toml`), following the same convention as
//! every other desktop application. Custom themes are TOML files in
//! `~/.config/sting/themes/`. Integrated FellowshipOS builds also
//! follow the shared desktop theme.

use crate::desktop::TitlebarMode;
use crate::files;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const CONFIG_HEADER: &str = "\
# Sting configuration.
#
# appearance.theme: \"system\" (the system light/dark setting), \"light\",
#   \"dark\", or the name of a file in the themes/ directory next to this file
#   (without .toml). Integrated FellowshipOS builds also accept \"fellowship\".
# appearance.zoom: editor zoom percentage, 10-500.
# programming.syntax_highlighting: true enables native syntax colors.
# editor.font: one font family, optionally followed by a size in points, such
#   as \"JetBrainsMono Nerd Font 12\" or \"Fira Code\". Empty follows the system
#   monospace font. Text the family lacks, such as Arabic, falls back to the
#   system's fonts automatically.
# window.title_bar: \"auto\" hides the native title bar on tiling compositors such
#   as Hyprland and keeps it elsewhere; \"show\" and \"hide\" force it.
#
# Changes made here apply immediately while Sting is running.

";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Config {
    pub appearance: Appearance,
    pub editor: EditorConfig,
    pub programming: ProgrammingConfig,
    pub window: WindowConfig,
    pub speech: SpeechConfig,
    pub dictation: DictationConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Appearance {
    pub theme: String,
    pub zoom: u32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            zoom: 100,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct EditorConfig {
    pub word_wrap: bool,
    /// A font family optionally followed by a size in points, such as
    /// "JetBrainsMono Nerd Font 12": the last word is the size when it is a
    /// number, the rest is the family. Empty follows the system monospace
    /// font. Only one family is used; glyphs it lacks come from system
    /// fallback fonts.
    pub font: String,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            word_wrap: true,
            font: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProgrammingConfig {
    pub syntax_highlighting: bool,
}

impl Default for ProgrammingConfig {
    fn default() -> Self {
        Self {
            syntax_highlighting: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WindowConfig {
    pub status_bar: bool,
    pub title_bar: TitlebarMode,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            status_bar: true,
            title_bar: TitlebarMode::Auto,
        }
    }
}

/// Reading aloud and dictation. API keys are never kept here: they live in
/// the system keyring.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SpeechConfig {
    /// Who reads aloud: `espeak` (the system voice), `piper` (offline,
    /// natural voices), `elevenlabs` or `speechify`.
    pub voice_provider: String,
    /// The voice, as that provider names it: an espeak voice such as `en-us`,
    /// a Piper model file in `~/.local/share/sting/voices`, or a cloud voice ID.
    /// Empty means the provider's default.
    pub voice: String,
    /// Reading speed as a percentage of normal (50–200).
    pub speed: u32,
    /// Whether Piper is offered as a voice (when `piper-tts` is installed).
    pub piper: bool,
}

impl Default for SpeechConfig {
    fn default() -> Self {
        Self {
            voice_provider: "espeak".into(),
            voice: String::new(),
            speed: 100,
            piper: true,
        }
    }
}

/// Dictation: what turns speech into text. API keys are never stored here;
/// ElevenLabs uses the key kept in the system keyring for read aloud.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DictationConfig {
    /// `whisper` (whisper.cpp on this computer, the default), `sherpa` (Live,
    /// word by word on this computer through `sherpa-onnx-stream`) or
    /// `elevenlabs`.
    pub engine: String,
    /// The Whisper model: `base.en`, `small.en`, `tiny.en` or `base`.
    pub model: String,
    /// ISO 639-1 language code such as `en`; empty lets the engine tell.
    pub language: String,
}

impl Default for DictationConfig {
    fn default() -> Self {
        Self {
            engine: "whisper".into(),
            model: "base.en".into(),
            language: String::new(),
        }
    }
}

impl Config {
    pub fn normalized(mut self) -> Self {
        self.appearance.zoom = self.appearance.zoom.clamp(10, 500);
        self.speech.speed = self.speech.speed.clamp(50, 200);
        // "auto" and "omarchy" came from RusTXT; both now mean the system setting.
        if matches!(self.appearance.theme.trim(), "" | "auto" | "omarchy") {
            self.appearance.theme = "system".into();
        }
        self
    }
}

/// Where Sting's own files live.
#[derive(Debug, Clone)]
pub struct Paths {
    /// `~/.config/sting`
    pub config_dir: PathBuf,
    /// `~/.local/share/sting`
    pub data_dir: PathBuf,
    /// `~/.cache/sting`
    pub cache_dir: PathBuf,
}

impl Paths {
    /// Standard XDG locations under `sting`.
    /// The same layout is used on macOS so the config is where users expect a
    /// dotfile-style editor to keep it.
    pub fn discover() -> Self {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let xdg = |var: &str, fallback: &str| {
            std::env::var_os(var)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
        };
        let mut paths = Self {
            config_dir: xdg("XDG_CONFIG_HOME", ".config").join("sting"),
            data_dir: xdg("XDG_DATA_HOME", ".local/share").join("sting"),
            cache_dir: xdg("XDG_CACHE_HOME", ".cache").join("sting"),
        };
        #[cfg(target_os = "windows")]
        {
            let roaming = std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join("AppData/Roaming"));
            let local = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join("AppData/Local"));
            paths.config_dir = roaming.join("sting");
            paths.data_dir = local.join("sting");
            paths.cache_dir = local.join("sting/cache");
        }
        if let Some(data) = std::env::var_os("STING_DATA_DIR") {
            paths.data_dir = PathBuf::from(data);
        }
        paths.adopt_previous_name();
        paths
    }

    /// Sting was called Fellowship Notepad up to 0.1.0. Carry its settings,
    /// themes and recovery database over the first time the new directories
    /// are missing, so open tabs and unsaved text survive the rename.
    fn adopt_previous_name(&self) {
        for dir in [&self.config_dir, &self.data_dir] {
            let old = dir.with_file_name("fellowship-notepad");
            if !dir.exists() && old.is_dir() {
                if let Err(error) = std::fs::rename(&old, dir) {
                    eprintln!(
                        "Sting: could not move {} to {}: {error}",
                        old.display(),
                        dir.display()
                    );
                }
            }
        }
    }

    /// Recovery database location.
    pub fn session_db(&self) -> PathBuf {
        self.data_dir.join("session.db")
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub fn themes_dir(&self) -> PathBuf {
        self.config_dir.join("themes")
    }

    /// Directories worth watching for live reloads. Follows the config file's
    /// symlink so edits to a dotfiles-managed target are noticed too. The
    /// config and themes directories are listed whether or not they exist
    /// yet: [`crate::watch::watch`] picks a missing directory up once it is
    /// created, so a themes/ folder made after startup is watched too.
    pub fn watch_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.config_dir.clone(), self.themes_dir()];
        if let Ok(real) = fs::canonicalize(self.config_file()) {
            if let Some(parent) = real.parent() {
                dirs.push(parent.to_path_buf());
            }
        }
        dirs.sort();
        dirs.dedup();
        dirs.into_iter()
            .filter(|dir| dir.is_dir() || *dir == self.config_dir || *dir == self.themes_dir())
            .collect()
    }
}

/// Result of reading the config file: the config plus a parse error, if any,
/// so the UI can tell the user instead of silently falling back.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub config: Config,
    pub error: Option<String>,
}

pub fn load(paths: &Paths) -> Loaded {
    let path = paths.config_file();
    match fs::read_to_string(&path) {
        Ok(text) => match toml::from_str::<Config>(&text) {
            Ok(config) => Loaded {
                config: config.normalized(),
                error: None,
            },
            Err(error) => Loaded {
                config: Config::default(),
                error: Some(format!(
                    "{} could not be parsed: {}",
                    path.display(),
                    error.message()
                )),
            },
        },
        Err(_) => Loaded {
            config: Config::default(),
            error: None,
        },
    }
}

pub fn save(paths: &Paths, config: &Config) -> Result<(), String> {
    fs::create_dir_all(&paths.config_dir).map_err(|e| e.to_string())?;
    let body = toml::to_string_pretty(config).map_err(|e| e.to_string())?;
    files::atomic_save(
        &paths.config_file(),
        format!("{CONFIG_HEADER}{body}").as_bytes(),
    )
}

/// Create a commented default config.toml if none exists yet, so the file is
/// easy to discover. Errors are returned for logging; startup continues.
pub fn ensure_config_file(paths: &Paths) -> Result<bool, String> {
    if paths.config_file().exists() {
        return Ok(false);
    }
    save(paths, &Config::default())?;
    Ok(true)
}

// ---------------------------------------------------------------------------
// Themes

/// Colors a theme may define. Only `mode`, `background` and `foreground` are
/// required; the interface derives sensible values for anything omitted.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Palette {
    /// "dark" or "light"; controls native widget colors and derived shades.
    pub mode: String,
    /// Editor background.
    pub background: String,
    /// Tab strip background; defaults to a darker shade of `background`.
    pub chrome: Option<String>,
    pub foreground: String,
    pub muted: Option<String>,
    pub accent: Option<String>,
    pub selection: Option<String>,
    pub border: Option<String>,
    /// Menu and popup background.
    pub menu: Option<String>,
}

impl Palette {
    fn valid(&self) -> bool {
        (self.mode == "dark" || self.mode == "light")
            && !self.background.is_empty()
            && !self.foreground.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedTheme {
    /// What the config asked for.
    pub requested: String,
    /// "system", "light", "dark", "custom" or "fallback".
    pub source: String,
    /// "light", "dark" or "system" (let the OS preference decide).
    pub mode: String,
    pub palette: Option<Palette>,
    /// Why a fallback happened, for the settings page.
    pub note: Option<String>,
}

impl ResolvedTheme {
    fn builtin(requested: &str, mode: &str) -> Self {
        Self {
            requested: requested.into(),
            source: mode.into(),
            mode: mode.into(),
            palette: None,
            note: None,
        }
    }

    fn fallback(requested: &str, note: String) -> Self {
        Self {
            requested: requested.into(),
            source: "fallback".into(),
            mode: "system".into(),
            palette: None,
            note: Some(note),
        }
    }
}

pub fn resolve_theme(requested: &str, paths: &Paths) -> ResolvedTheme {
    match requested {
        "system" | "light" | "dark" => ResolvedTheme::builtin(requested, requested),
        name => {
            // The name becomes a file name under themes/, never a path: a
            // separator or `..` would reach outside that directory.
            if !is_theme_name(name) {
                return ResolvedTheme::fallback(
                    name,
                    format!("Theme \"{name}\" could not be loaded: not a valid theme name"),
                );
            }
            let path = paths.themes_dir().join(format!("{name}.toml"));
            match read_palette(&path) {
                Ok(palette) => ResolvedTheme {
                    requested: name.into(),
                    source: "custom".into(),
                    mode: palette.mode.clone(),
                    palette: Some(palette),
                    note: None,
                },
                Err(error) => ResolvedTheme::fallback(
                    name,
                    format!("Theme \"{name}\" could not be loaded: {error}"),
                ),
            }
        }
    }
}

/// A custom theme is named by its file stem: no path separators, no `..`,
/// nothing a file system would read as more than a plain name.
fn is_theme_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && !name.contains(['/', '\\'])
        && !name.contains("..")
        && !name.contains('\0')
}

fn read_palette(path: &Path) -> Result<Palette, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let palette: Palette = toml::from_str(&text).map_err(|e| e.message().to_string())?;
    if palette.valid() {
        Ok(palette)
    } else {
        Err("a theme needs mode (\"dark\" or \"light\"), background and foreground".into())
    }
}

/// Names of the custom themes in the themes directory, sorted, without the
/// `.toml` extension. The Settings panel lists them next to the built-in themes.
pub fn list_custom_themes(paths: &Paths) -> Vec<String> {
    let Ok(entries) = fs::read_dir(paths.themes_dir()) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            (path.extension()? == "toml").then(|| path.file_stem()?.to_str().map(str::to_string))?
        })
        .collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(root: &Path) -> Paths {
        Paths {
            config_dir: root.join("config/sting"),
            data_dir: root.join("data/sting"),
            cache_dir: root.join("cache/sting"),
        }
    }

    #[test]
    fn missing_config_yields_defaults_without_error() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = load(&paths(dir.path()));
        assert_eq!(
            loaded,
            Loaded {
                config: Config::default(),
                error: None
            }
        );
        assert_eq!(loaded.config.appearance.theme, "system");
    }

    #[test]
    fn config_round_trips_and_partial_files_fill_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let mut config = Config::default();
        config.appearance.theme = "dark".into();
        config.appearance.zoom = 130;
        config.editor.word_wrap = false;
        config.window.title_bar = TitlebarMode::Hide;
        save(&paths, &config).unwrap();
        assert!(fs::read_to_string(paths.config_file())
            .unwrap()
            .starts_with("# Sting configuration."));
        assert_eq!(load(&paths).config, config);

        fs::write(paths.config_file(), "[appearance]\nzoom = 900\n").unwrap();
        let loaded = load(&paths);
        assert_eq!(loaded.error, None);
        assert_eq!(loaded.config.appearance.zoom, 500, "zoom is clamped");
        assert!(
            loaded.config.editor.word_wrap,
            "unspecified sections keep defaults"
        );
    }

    #[test]
    fn broken_config_reports_error_and_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        fs::create_dir_all(&paths.config_dir).unwrap();
        fs::write(paths.config_file(), "appearance = [").unwrap();
        let loaded = load(&paths);
        assert_eq!(loaded.config, Config::default());
        assert!(loaded.error.unwrap().contains("could not be parsed"));
    }

    #[test]
    fn rustxt_auto_and_omarchy_choices_become_system() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        fs::create_dir_all(&paths.config_dir).unwrap();
        for old in ["auto", "omarchy"] {
            fs::write(
                paths.config_file(),
                format!(
                    "[appearance]
theme = \"{old}\"
"
                ),
            )
            .unwrap();
            assert_eq!(load(&paths).config.appearance.theme, "system", "{old}");
        }
    }

    #[test]
    fn custom_themes_are_loaded_and_missing_ones_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        fs::create_dir_all(paths.themes_dir()).unwrap();
        fs::write(
            paths.themes_dir().join("solar.toml"),
            "mode = \"dark\"\nbackground = \"#002b36\"\nforeground = \"#839496\"\naccent = \"#b58900\"\n",
        )
        .unwrap();

        let resolved = resolve_theme("solar", &paths);
        assert_eq!(resolved.source, "custom");
        assert_eq!(resolved.palette.unwrap().accent.as_deref(), Some("#b58900"));

        let missing = resolve_theme("nope", &paths);
        assert_eq!(missing.source, "fallback");
        assert_eq!(missing.mode, "system");
        assert!(missing.note.unwrap().contains("nope"));
    }

    #[test]
    fn theme_names_cannot_escape_the_themes_directory() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        // A valid theme file outside themes/ that a path-like name could reach.
        fs::create_dir_all(&paths.config_dir).unwrap();
        fs::write(
            paths.config_dir.join("outside.toml"),
            "mode = \"dark\"\nbackground = \"#000000\"\nforeground = \"#ffffff\"\n",
        )
        .unwrap();
        for name in [
            "../outside",
            "..\\outside",
            "sub/outside",
            "..",
            ".",
            "a..b",
            "",
        ] {
            let resolved = resolve_theme(name, &paths);
            assert_eq!(resolved.source, "fallback", "{name:?} was accepted");
            assert!(resolved.palette.is_none(), "{name:?} loaded a palette");
            assert!(
                resolved.note.unwrap().contains("could not be loaded"),
                "{name:?}"
            );
        }
        assert!(is_theme_name("solar-dark.v2"));
    }

    #[test]
    fn watch_dirs_include_the_themes_directory_before_it_exists() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        assert!(!paths.themes_dir().exists());
        let dirs = paths.watch_dirs();
        assert!(dirs.contains(&paths.config_dir), "{dirs:?}");
        assert!(dirs.contains(&paths.themes_dir()), "{dirs:?}");
    }

    #[test]
    fn config_header_describes_a_single_family_and_size() {
        assert!(CONFIG_HEADER.contains("one font family"));
        assert!(CONFIG_HEADER.contains("JetBrainsMono Nerd Font 12"));
        assert!(!CONFIG_HEADER.contains("Amiri"), "no second family is read");
        assert!(!CONFIG_HEADER.contains("Pango"));
    }

    #[test]
    fn builtin_names_resolve_directly() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        for name in ["system", "light", "dark"] {
            let resolved = resolve_theme(name, &paths);
            assert_eq!(resolved.mode, name);
            assert!(resolved.palette.is_none());
        }
    }
}
