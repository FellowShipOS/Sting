use crate::{document::Document, instance::Instance, platform::system_font, search::Search};
use iced::{
    keyboard::{self, key::Named, Key},
    widget::operation,
    window, Event, Font, Subscription, Task, Theme,
};
use rustxt_core::{
    config::{self, Config, Paths},
    desktop, files,
    storage::{ClosedDocument, Storage},
    watch,
};
use std::{
    cell::RefCell,
    ops::Range,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

mod dictation;
mod documents;
mod find;
mod menus;
mod message;
mod settings;
mod speech;
mod view;

#[cfg(not(feature = "fellowship"))]
use crate::platform::system_ui_font;
use menus::shortcut;
pub use message::{Menu, Message};
use settings::DEFAULT_FONT_SIZE;

const UI: f32 = 44.0 / 3.0;
const CAPTION: f32 = UI * 0.85;
/// Tick cadence while snapshots, view state or deferred writes are pending.
const FAST_TICK: Duration = Duration::from_millis(250);
/// Tick cadence when idle: only the single-instance inbox needs polling.
const SLOW_TICK: Duration = Duration::from_secs(1);

const EDITOR: &str = "editor";
/// Inner padding of the text editor; shared with right-click caret placement.
const EDITOR_PADDING: iced::Padding = iced::Padding {
    top: 8.0,
    right: 12.0,
    bottom: 24.0,
    left: 12.0,
};
/// The horizontal tab strip's scrollable.
const TABS: &str = "tabs";
/// Width of one tab and the gap between tabs, in logical pixels.
const TAB_WIDTH: f32 = 216.0;
const TAB_SPACING: f32 = 4.0;

pub fn run() -> iced::Result {
    crate::fonts::configure(system_font("sans-serif"));
    let paths = Paths::discover();
    let arguments: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .map(|p| std::path::absolute(&p).unwrap_or(p))
        .collect();
    let instance = match Instance::acquire(&paths.data_dir, &arguments) {
        Ok(Some(instance)) => instance,
        Ok(None) => return Ok(()),
        Err(error) => {
            eprintln!("Sting: {error}");
            rfd::MessageDialog::new()
                .set_title("Sting could not start")
                .set_description(&error)
                .set_level(rfd::MessageLevel::Error)
                .show();
            std::process::exit(1);
        }
    };
    let app = match App::new(paths, arguments, instance) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("Sting: {error}");
            rfd::MessageDialog::new()
                .set_title("Sting could not start")
                .set_description(&error)
                .set_level(rfd::MessageLevel::Error)
                .show();
            std::process::exit(1);
        }
    };
    let initial_size = app.window_size;
    let decorations = app
        .config
        .window
        .title_bar
        .decorated(desktop::running_on_tiling_compositor());
    let state = RefCell::new(Some(app));
    iced::application(
        move || {
            let app = state
                .borrow_mut()
                .take()
                .expect("application initialized once");
            let startup = Task::batch([
                operation::focus(EDITOR),
                app.reveal_active_tab(),
                iced::system::theme().map(Message::SystemTheme),
            ]);
            (app, startup)
        },
        App::update,
        App::view,
    )
    .title(App::title)
    .theme(App::theme)
    .subscription(App::subscription)
    .window(window::Settings {
        size: initial_size,
        min_size: Some(iced::Size::new(540.0, 360.0)),
        decorations,
        exit_on_close_request: false,
        #[cfg(target_os = "linux")]
        platform_specific: window::settings::PlatformSpecific {
            application_id: "org.fellowship.Sting".into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .settings(iced::Settings {
        #[cfg(feature = "fellowship")]
        default_font: crate::fellowship::default_font(),
        #[cfg(not(feature = "fellowship"))]
        default_font: system_ui_font()
            .map(|family| Font::with_name(Box::leak(family.into_boxed_str())))
            .unwrap_or_default(),
        default_text_size: iced::Pixels(UI),
        ..Default::default()
    })
    .run()
}

pub struct App {
    docs: Vec<Document>,
    active: usize,
    storage: Storage,
    paths: Paths,
    config: Config,
    search: Search,
    find_open: bool,
    replace_open: bool,
    menu: Option<Menu>,
    submenu: Option<Menu>,
    /// Window-space anchor of the open right-click context menu.
    context_menu_at: iced::Point,
    settings_open: bool,
    font_picker: bool,
    font_filter: String,
    /// Family names paired with their lowercase form for filtering.
    font_families: Vec<(String, String)>,
    custom_themes: Vec<String>,
    about_open: bool,
    go_open: bool,
    go_line: String,
    discard_id: Option<String>,
    error: Option<String>,
    /// The flush error currently on screen (or dismissed); identical repeats
    /// are suppressed until a flush succeeds again.
    last_error: Option<String>,
    /// Persisting failed on Quit; the next Quit exits regardless.
    quit_pending: bool,
    /// Matches are only rebuilt while the find bar is open; this marks them
    /// stale for the next Find Next while it is closed.
    search_stale: bool,
    /// Active document selection, refreshed once per update for the view.
    selection: Range<usize>,
    settings_dirty: Option<Instant>,
    /// The configuration the app last wrote, so the watcher's echo of our own
    /// save is not mistaken for a user edit and does not revert pending changes.
    written_config: Option<config::Config>,
    layout_dirty: Option<Instant>,
    last_inbox_poll: Instant,
    color_cache: crate::style::ColorCache,
    closed: Vec<ClosedDocument>,
    instance: Instance,
    reload: Arc<AtomicBool>,
    _watcher: Option<watch::ConfigWatcher>,
    editor_font: Font,
    editor_size: f32,
    font_names: Vec<&'static str>,
    font_draft: String,
    system_monospace: String,
    theme: Option<Theme>,
    ui_palette: Option<config::Palette>,
    save_queue: std::collections::VecDeque<String>,
    window_size: iced::Size,
    modifiers: keyboard::Modifiers,
    /// Light/dark preference reported by the desktop for `theme: system`.
    system_mode: iced::theme::Mode,
    markdown_items: Vec<iced::widget::markdown::Item>,
    /// Active document ID and content fingerprint used to cache native items.
    markdown_key: Option<(String, String)>,
    /// Reading aloud, while it lasts.
    reader: Option<crate::speech::Reader>,
    /// An API key being typed in Settings, until it is kept in the keyring.
    speech_key: String,
    /// Whether the chosen read-aloud service has a key in the keyring.
    speech_key_saved: bool,
    /// Dictating, while it lasts, and the ID of the tab the words go into.
    dictation: Option<(crate::dictation::Dictation, String)>,
    /// A Whisper model being downloaded.
    download: Option<crate::dictation::Download>,
    /// An ElevenLabs key being typed in Settings → Dictation.
    dictation_key: String,
    /// Whether ElevenLabs has a key in the keyring.
    dictation_key_saved: bool,
    /// The voices offered for the chosen read-aloud provider.
    voice_choices: Vec<crate::voices::VoiceChoice>,
    /// Asking ElevenLabs or Speechify for the account's voices, while it lasts.
    voice_fetch: Option<VoiceFetch>,
    /// Why the account's voices could not be had, until the next try.
    voice_fetch_error: Option<String>,
    /// A Piper voice being downloaded, and its size in bytes when known.
    voice_download: Option<(crate::download::Download, Option<u64>)>,
    /// Whether `piper-tts` is installed (checked when Settings opens).
    piper_installed: bool,
}

/// The answer to asking a service for its voices, from a background thread.
type VoiceFetch = (
    crate::speech::Provider,
    std::sync::mpsc::Receiver<Result<Vec<crate::voices::VoiceChoice>, String>>,
);

impl App {
    /// Scrolls the tab strip just enough to show the active tab.
    fn reveal_active_tab(&self) -> Task<Message> {
        let start = self.active as f32 * (TAB_WIDTH + TAB_SPACING);
        crate::tab_strip::reveal(TABS, start, start + TAB_WIDTH)
    }

    fn new(paths: Paths, arguments: Vec<PathBuf>, instance: Instance) -> Result<Self, String> {
        #[cfg_attr(not(feature = "fellowship"), allow(unused_mut))]
        let mut loaded = config::load(&paths);
        if !paths.config_file().exists() {
            #[cfg(feature = "fellowship")]
            {
                loaded.config.appearance.theme = "fellowship".into();
            }
            config::save(&paths, &loaded.config)?;
        }
        let storage = Storage::open(&paths.session_db())?;
        let mut session = storage.restore_session()?;
        let window_size = storage
            .get_state("window")?
            .and_then(|value| {
                let mut parts = value
                    .split_whitespace()
                    .filter_map(|part| part.parse::<f32>().ok());
                Some(iced::Size::new(
                    parts.next()?.clamp(540.0, 4000.0),
                    parts.next()?.clamp(360.0, 3000.0),
                ))
            })
            .unwrap_or(iced::Size::new(1000.0, 700.0));
        let mut notices = files::refresh_from_disk(&mut session.documents);
        if let Some(moved) = storage.recovered_from() {
            notices.insert(
                0,
                format!(
                    "The recovery database could not be opened and was replaced. \
                     The old file was kept as {} in case anything can be salvaged from it.",
                    moved.display()
                ),
            );
        }
        let active = session
            .documents
            .iter()
            .position(|d| Some(&d.id) == session.active_id.as_ref())
            .unwrap_or(0);
        let reload = Arc::new(AtomicBool::new(false));
        let changed = reload.clone();
        let watcher = watch::watch(paths.watch_dirs(), move || {
            changed.store(true, Ordering::Relaxed);
        })
        .ok();
        let mut app = Self {
            docs: session.documents.into_iter().map(Document::new).collect(),
            active,
            storage,
            paths,
            font_draft: loaded.config.editor.font.clone(),
            config: loaded.config,
            error: loaded
                .error
                .into_iter()
                .chain(notices)
                .reduce(|a, b| format!("{a}\n\n{b}")),
            search: Search::default(),
            find_open: false,
            replace_open: false,
            menu: None,
            submenu: None,
            context_menu_at: iced::Point::ORIGIN,
            settings_open: false,
            font_picker: false,
            font_filter: String::new(),
            font_families: Vec::new(),
            custom_themes: Vec::new(),
            about_open: false,
            go_open: false,
            go_line: String::new(),
            discard_id: None,
            last_error: None,
            quit_pending: false,
            search_stale: true,
            selection: 0..0,
            settings_dirty: None,
            written_config: None,
            layout_dirty: None,
            last_inbox_poll: Instant::now(),
            color_cache: Default::default(),
            closed: Vec::new(),
            instance,
            reload,
            _watcher: watcher,
            system_monospace: system_font("monospace").unwrap_or_default(),
            editor_font: Font::MONOSPACE,
            editor_size: DEFAULT_FONT_SIZE as f32 * 4.0 / 3.0,
            font_names: Vec::new(),
            theme: None,
            ui_palette: None,
            save_queue: std::collections::VecDeque::new(),
            window_size,
            modifiers: keyboard::Modifiers::default(),
            system_mode: iced::theme::Mode::None,
            markdown_items: Vec::new(),
            markdown_key: None,
            reader: None,
            speech_key: String::new(),
            speech_key_saved: false,
            dictation: None,
            download: None,
            dictation_key: String::new(),
            dictation_key_saved: false,
            voice_choices: Vec::new(),
            voice_fetch: None,
            voice_fetch_error: None,
            voice_download: None,
            piper_installed: crate::speech::piper_available(),
        };
        for path in arguments {
            app.open_path(path);
        }
        if app.docs.is_empty() {
            app.new_document();
        }
        for doc in &mut app.docs {
            doc.restore_history(&app.storage)?;
        }
        app.persist()?;
        app.apply_appearance();
        app.selection = app.doc().selected_range();
        app.sync_markdown();
        Ok(app)
    }
    fn colors(&self) -> crate::style::Resolver<'_> {
        crate::style::Resolver::new(&self.color_cache, self.ui_palette.as_ref())
    }
    fn title(&self) -> String {
        self.docs
            .get(self.active)
            .map(|d| {
                format!(
                    "{}{} — Sting",
                    if d.state.dirty { "*" } else { "" },
                    d.state.title
                )
            })
            .unwrap_or_else(|| "Sting".into())
    }
    fn theme(&self) -> Option<Theme> {
        self.theme.clone()
    }
    /// The theme actually on screen: the configured one, or what Iced picks
    /// for the system preference when no palette or fixed mode is set.
    fn shown_theme(&self) -> Theme {
        self.theme
            .clone()
            .unwrap_or_else(|| <Theme as iced::theme::Base>::default(self.system_mode))
    }
    fn subscription(&self) -> Subscription<Message> {
        let period = tick_period(
            &self.docs,
            self.active,
            self.settings_dirty.is_some()
                || self.layout_dirty.is_some()
                || self.reading()
                || self.dictating()
                || self.download.is_some()
                || self.voice_fetch.is_some()
                || self.voice_download.is_some(),
            self.reload.load(Ordering::Relaxed),
        );
        Subscription::batch([
            iced::time::every(period).map(|_| Message::Tick),
            iced::system::theme_changes().map(Message::SystemTheme),
            window::events().map(|(_, event)| Message::Window(event)),
            iced::event::listen_with(|event, status, _| {
                if let Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) = event {
                    return Some(Message::Modifiers(modifiers));
                }
                if matches!(
                    &event,
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: Key::Named(Named::Escape),
                        ..
                    })
                ) {
                    return Some(Message::Dismiss);
                }
                if status == iced::event::Status::Ignored {
                    if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) =
                        event
                    {
                        return shortcut(key.as_ref(), modifiers);
                    }
                }
                None
            }),
        ])
    }
    /// Re-parse only when the active Markdown document's recovered text changes.
    fn sync_markdown(&mut self) {
        if self.docs.is_empty() {
            self.markdown_items.clear();
            self.markdown_key = None;
            return;
        }
        if self.doc().preview_only() {
            // The source and its find bar are hidden while previewing.
            self.find_open = false;
            self.replace_open = false;
        }
        let doc = self.doc();
        if !doc.language().is_markdown() {
            self.markdown_items.clear();
            self.markdown_key = None;
            return;
        }
        let key = (doc.state.id.clone(), doc.fingerprint().to_owned());
        if self.markdown_key.as_ref() != Some(&key) {
            self.markdown_items = iced::widget::markdown::parse(&doc.state.content).collect();
            self.markdown_key = Some(key);
        }
    }
    fn doc(&self) -> &Document {
        &self.docs[self.active]
    }
    fn doc_mut(&mut self) -> &mut Document {
        &mut self.docs[self.active]
    }
    /// Show an error. One already on screen is kept and the new one appended,
    /// so several failing files at startup do not hide each other.
    fn report(&mut self, result: Result<(), String>) {
        if let Err(error) = result {
            self.error = Some(match self.error.take() {
                Some(shown) if shown != error && shown.len() < 2000 => {
                    format!("{shown}\n\n{error}")
                }
                Some(shown) => shown,
                None => error,
            });
        }
    }
    fn update(&mut self, message: Message) -> Task<Message> {
        if self.docs.is_empty() {
            // Only reachable between `iced::exit()` and shutdown.
            return Task::none();
        }
        let before = (self.active, self.docs.len());
        let mut task = self.handle(message);
        if !self.docs.is_empty() && before != (self.active, self.docs.len()) {
            // Keep the active tab on screen after switching, opening or closing.
            task = task.chain(self.reveal_active_tab());
        }
        self.sync_markdown();
        if let Some(doc) = self.docs.get(self.active) {
            self.selection = doc.selected_range();
            if self.find_open {
                self.search.locate(&self.selection);
            }
        }
        task
    }
    fn handle(&mut self, message: Message) -> Task<Message> {
        let modal_open =
            self.settings_open || self.about_open || self.go_open || self.discard_id.is_some();
        if modal_open
            && matches!(
                message,
                Message::Action(_)
                    | Message::Undo(_)
                    | Message::Copy(_)
                    | Message::Paste
                    | Message::SelectAll
                    | Message::Delete
                    | Message::Find(_)
                    | Message::FindNext(_)
                    | Message::Date
                    | Message::Dictate
                    | Message::CloseActive
                    | Message::NextTab(_)
                    | Message::New
                    | Message::Open
                    | Message::EditorContextMenu(..)
                    | Message::TabContextMenu(..)
                    | Message::DiscardTab(_)
            )
        {
            return Task::none();
        }
        // Preview hides the editor; shortcuts must not change text unseen.
        if self
            .docs
            .get(self.active)
            .is_some_and(Document::preview_only)
            && matches!(
                message,
                Message::Action(_)
                    | Message::Undo(_)
                    | Message::Paste
                    | Message::Pasted(_)
                    | Message::Delete
                    | Message::Date
                    | Message::Dictate
                    | Message::EditorContextMenu(..)
            )
        {
            return Task::none();
        }
        match message {
            Message::CloseActive
            | Message::NextTab(_)
            | Message::Tick
            | Message::New
            | Message::Open
            | Message::Opened(_)
            | Message::Save(_)
            | Message::SaveAll
            | Message::SaveNext
            | Message::SavePicked(..)
            | Message::Select(_)
            | Message::MoveTab(..)
            | Message::Close(_)
            | Message::Quit
            | Message::ReopenLast
            | Message::Reopen(_)
            | Message::Discard
            | Message::DiscardTab(_)
            | Message::ConfirmDiscard(_)
            | Message::Print
            | Message::Window(_) => self.update_documents(message),
            Message::Modifiers(_)
            | Message::Action(_)
            | Message::Undo(_)
            | Message::Copy(_)
            | Message::Paste
            | Message::Pasted(_)
            | Message::SelectAll
            | Message::Delete
            | Message::Date => self.update_editing(message),
            Message::ZoomBy(_)
            | Message::Settings
            | Message::Wrap(_)
            | Message::Status(_)
            | Message::Syntax(_)
            | Message::Language(_)
            | Message::MarkdownMode(_)
            | Message::CycleMarkdown
            | Message::SystemTheme(_)
            | Message::Theme(_)
            | Message::Font(_)
            | Message::ChooseFont
            | Message::FontFilter(_)
            | Message::FontChosen(_)
            | Message::ResetFont
            | Message::ApplyFont
            | Message::Zoom(_)
            | Message::Titlebar(_) => self.update_settings(message),
            Message::ToggleReplace
            | Message::Find(_)
            | Message::Query(_)
            | Message::Replacement(_)
            | Message::MatchCase(_)
            | Message::WholeWord(_)
            | Message::Regex(_)
            | Message::FindNext(_)
            | Message::Replace
            | Message::ReplaceAll => self.update_find(message),
            Message::ReadAloud
            | Message::PauseReading(_)
            | Message::StopReading
            | Message::SpeechTest
            | Message::SpeechProvider(_)
            | Message::SpeechVoice(_)
            | Message::SpeechSpeed(_)
            | Message::SpeechKey(_)
            | Message::SpeechKeySave
            | Message::SpeechKeyRemove
            | Message::RefreshVoices
            | Message::SpeechPiper(_)
            | Message::DownloadVoice
            | Message::CancelVoiceDownload => self.update_speech(message),
            Message::Dictate
            | Message::CancelDictation
            | Message::DictationEngine(_)
            | Message::DictationModel(_)
            | Message::DictationLanguage(_)
            | Message::DictationKey(_)
            | Message::DictationKeySave
            | Message::DownloadModel
            | Message::CancelDownload => self.update_dictation(message),
            Message::CloseMenu
            | Message::Submenu(_)
            | Message::Menu(_)
            | Message::EditorContextMenu(..)
            | Message::TabContextMenu(..) => self.update_menus(message),
            Message::Dismiss
            | Message::About
            | Message::GoTo
            | Message::GoLine(_)
            | Message::Go
            | Message::OpenLink(_)
            | Message::OpenMarkdownLink(_) => self.update_dialogs(message),
        }
    }
}

/// Tick quickly while anything is waiting to be written or restored;
/// otherwise only often enough to notice a second launch's inbox message.
fn tick_period(docs: &[Document], active: usize, deferred: bool, reload: bool) -> Duration {
    let busy = deferred
        || reload
        || docs.iter().any(|d| d.content_dirty || d.view_dirty)
        || docs.get(active).is_some_and(Document::viewport_pending);
    if busy {
        FAST_TICK
    } else {
        SLOW_TICK
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::text_editor::{Action, Edit, Motion};
    use rustxt_core::storage::{DocumentState, LineEnding};

    fn doc(text: &str) -> Document {
        let mut state = DocumentState::untitled(std::iter::empty(), LineEnding::Lf);
        state.content = text.into();
        Document::new(state)
    }

    #[test]
    fn timer_only_runs_fast_while_work_is_pending() {
        let mut docs = vec![doc("a"), doc("b")];
        // A fresh document still has its viewport to restore on the first tick.
        assert_eq!(tick_period(&docs, 0, false, false), FAST_TICK);
        for d in &mut docs {
            d.restore_viewport();
        }
        assert_eq!(tick_period(&docs, 0, false, false), SLOW_TICK);
        docs[1].action(Action::Move(Motion::Right));
        assert_eq!(tick_period(&docs, 0, false, false), FAST_TICK);
        docs[1].view_dirty = false;
        assert_eq!(tick_period(&docs, 0, false, false), SLOW_TICK);
        docs[0].action(Action::Edit(Edit::Insert('x')));
        assert_eq!(tick_period(&docs, 0, false, false), FAST_TICK);
        docs[0].content_dirty = false;
        docs[0].view_dirty = false;
        assert_eq!(tick_period(&docs, 0, true, false), FAST_TICK);
        assert_eq!(tick_period(&docs, 0, false, true), FAST_TICK);
        assert_eq!(tick_period(&docs, 0, false, false), SLOW_TICK);
        assert_eq!(tick_period(&[], 0, false, false), SLOW_TICK);
    }
}
