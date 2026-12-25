//! Messages the UI emits and the menu identifiers they carry.

use crate::markdown;
use iced::{keyboard, widget::text_editor, window};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    View,
    Settings,
    Zoom,
    Recent,
    Language,
    Markdown,
    EditorContext,
    TabContext(usize),
}
#[derive(Debug, Clone)]
pub enum Message {
    Action(text_editor::Action),
    Modifiers(keyboard::Modifiers),
    Tick,
    New,
    Open,
    Opened(Option<Vec<PathBuf>>),
    Save(bool),
    SaveAll,
    SaveNext,
    SavePicked(String, Option<PathBuf>),
    Select(usize),
    /// Ctrl+drag or Alt+drag took a tab from one place to another.
    MoveTab(usize, usize),
    /// Read the selection, or the whole tab, aloud; again stops.
    ReadAloud,
    PauseReading(bool),
    StopReading,
    SpeechTest,
    SpeechProvider(crate::speech::Provider),
    SpeechVoice(String),
    SpeechSpeed(u32),
    SpeechKey(String),
    SpeechKeySave,
    SpeechKeyRemove,
    /// Ask ElevenLabs or Speechify for the account's voices again.
    RefreshVoices,
    /// Offer Piper as a voice, or not.
    SpeechPiper(bool),
    /// Download the chosen Piper voice.
    DownloadVoice,
    CancelVoiceDownload,
    /// Start dictating; while listening, stop and type what was said.
    Dictate,
    CancelDictation,
    DictationEngine(crate::dictation::Engine),
    DictationModel(crate::dictation::Model),
    DictationLanguage(String),
    DictationKey(String),
    DictationKeySave,
    DownloadModel,
    CancelDownload,
    Close(usize),
    CloseActive,
    NextTab(bool),
    ZoomBy(i32),
    Quit,
    Menu(Menu),
    EditorContextMenu(iced::Point, iced::Point),
    TabContextMenu(usize, iced::Point),
    CloseMenu,
    Submenu(Option<Menu>),
    ToggleReplace,
    Dismiss,
    Find(bool),
    Query(String),
    Replacement(String),
    MatchCase(bool),
    WholeWord(bool),
    Regex(bool),
    FindNext(bool),
    Replace,
    ReplaceAll,
    Undo(bool),
    Copy(bool),
    Paste,
    Pasted(Option<String>),
    SelectAll,
    Delete,
    Reopen(String),
    ReopenLast,
    Discard,
    DiscardTab(usize),
    ConfirmDiscard(String),
    Settings,
    About,
    Wrap(bool),
    Status(bool),
    Syntax(bool),
    Language(String),
    MarkdownMode(markdown::Mode),
    CycleMarkdown,
    /// The desktop's light/dark preference, used when no palette is set.
    SystemTheme(iced::theme::Mode),
    Theme(String),
    Font(String),
    ApplyFont,
    ResetFont,
    ChooseFont,
    FontFilter(String),
    FontChosen(String),
    Zoom(u32),
    Titlebar(String),
    GoTo,
    GoLine(String),
    Go,
    Date,
    Print,
    OpenLink(String),
    OpenMarkdownLink(String),
    Window(window::Event),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Choice {
    pub(super) value: String,
    pub(super) label: String,
}
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}
