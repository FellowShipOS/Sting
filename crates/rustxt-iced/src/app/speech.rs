//! Read aloud: the menu entry and shortcut, the bar shown while reading,
//! and its part of Settings.

use super::{App, Message, CAPTION, UI};
use crate::speech::{keys, Provider, Reader, Voice};
use crate::voices::{self, VoiceChoice};
use iced::{
    widget::{
        button, column, container, pick_list, progress_bar, row, slider, space, text, text_input,
        toggler,
    },
    Element, Fill, Task, Theme,
};
use std::time::Instant;

/// What "Test voice" reads.
const SAMPLE: &str = "This is how Sting sounds when it reads to you.";

impl App {
    pub(super) fn update_speech(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ReadAloud => {
                self.menu = None;
                if self.reader.take().is_none() {
                    let doc = self.doc();
                    let text = doc
                        .content
                        .selection()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| doc.content.text());
                    self.start_reading(&text);
                }
            }
            Message::SpeechTest => self.start_reading(SAMPLE),
            Message::PauseReading(paused) => {
                if let Some(reader) = &self.reader {
                    reader.pause(paused);
                }
            }
            Message::StopReading => self.reader = None,
            Message::SpeechProvider(provider) => {
                self.reader = None;
                self.config.speech.voice_provider = provider.id().into();
                self.config.speech.voice.clear();
                self.speech_key = String::new();
                self.speech_key_saved = provider.needs_key() && keys::get(provider).is_some();
                self.voice_download = None;
                self.refresh_voices(false);
                return self.save_settings();
            }
            Message::SpeechVoice(voice) => {
                // A Piper voice that isn't here yet starts downloading at once.
                if self.provider() == Provider::Piper
                    && !voices::piper_installed(&voice, &self.voices_dir())
                {
                    self.start_voice_download(&voice);
                }
                self.config.speech.voice = voice;
                self.settings_dirty = Some(Instant::now());
            }
            Message::SpeechSpeed(speed) => {
                self.config.speech.speed = speed.clamp(50, 200);
                self.settings_dirty = Some(Instant::now());
            }
            Message::SpeechKey(key) => self.speech_key = key,
            Message::SpeechKeySave => {
                let provider = self.provider();
                let result = keys::set(provider, &self.speech_key);
                if result.is_ok() {
                    self.speech_key.clear();
                    self.speech_key_saved = true;
                    self.refresh_voices(true);
                }
                self.report(
                    result.map_err(|e| format!("The key could not be saved in the keyring: {e}")),
                );
            }
            Message::SpeechKeyRemove => {
                let result = keys::remove(self.provider());
                if result.is_ok() {
                    self.speech_key_saved = false;
                    self.refresh_voices(false);
                }
                self.report(result);
            }
            Message::RefreshVoices => self.refresh_voices(true),
            Message::DownloadVoice => {
                if let Some(name) = self.piper_choice() {
                    self.start_voice_download(&name);
                }
            }
            Message::SpeechPiper(on) => {
                self.config.speech.piper = on;
                if !on && self.provider() == Provider::Piper {
                    self.reader = None;
                    self.voice_download = None;
                    self.config.speech.voice_provider = Provider::Espeak.id().into();
                    self.config.speech.voice.clear();
                    self.refresh_voices(false);
                }
                return self.save_settings();
            }
            Message::CancelVoiceDownload => self.voice_download = None,
            _ => unreachable!("not a speech message"),
        }
        Task::none()
    }

    fn provider(&self) -> Provider {
        Provider::from_id(&self.config.speech.voice_provider)
    }

    fn start_reading(&mut self, text: &str) {
        let provider = self.provider();
        let voice = Voice {
            provider,
            voice: self.config.speech.voice.clone(),
            speed: self.config.speech.speed,
            key: provider.needs_key().then(|| keys::get(provider)).flatten(),
            voices_dir: self.voices_dir(),
        };
        self.reader = Some(Reader::start(voice, text, &self.paths.cache_dir));
    }

    /// On each tick while reading: show an error, and let go of a reader
    /// that has finished.
    pub(super) fn poll_reading(&mut self) {
        let Some(status) = self.reader.as_ref().map(Reader::status) else {
            return;
        };
        if status.done {
            self.reader = None;
            if let Some(error) = status.error {
                self.report(Err(error));
            }
        }
    }

    fn voices_dir(&self) -> std::path::PathBuf {
        self.paths.data_dir.join("voices")
    }

    fn start_voice_download(&mut self, name: &str) {
        if self.voice_download.is_some() {
            return;
        }
        let Some([model, config]) = voices::piper_urls(name) else {
            return;
        };
        let [model_file, config_file] = voices::piper_files(name, &self.voices_dir());
        let label = voices::piper_label(name).unwrap_or(name).to_string();
        match crate::download::Download::start(
            &label,
            "The Piper voice",
            vec![(model, model_file), (config, config_file)],
        ) {
            Ok(download) => self.voice_download = Some((download, voices::piper_size(name))),
            Err(e) => self.report(Err(e)),
        }
    }

    /// The services the Voice menu offers: Piper only when it is switched
    /// on and installed (or already chosen, so the menu can show it).
    fn offered_providers(&self) -> Vec<Provider> {
        Provider::ALL
            .into_iter()
            .filter(|p| {
                *p != Provider::Piper
                    || (self.config.speech.piper && self.piper_installed)
                    || self.provider() == Provider::Piper
            })
            .collect()
    }

    /// The window shown while a Piper voice downloads: a progress bar and
    /// Cancel.
    pub(super) fn voice_download_dialog(&self) -> Option<Element<'_, Message>> {
        let (download, size) = self.voice_download.as_ref()?;
        let done = download.bytes();
        let (bar, amount): (Element<'_, Message>, String) = match size {
            Some(size) if *size > 0 => (
                progress_bar(0.0..=*size as f32, done.min(*size) as f32)
                    .girth(10)
                    .into(),
                format!("{} of {} MB", done / 1_000_000, size / 1_000_000),
            ),
            _ => (
                space::horizontal().height(10).into(),
                format!("{} MB so far", done / 1_000_000),
            ),
        };
        Some(
            column![
                text("Downloading voice").size(20),
                text(format!(
                    "Now downloading {}, please wait. Piper voices come from the Piper project on Hugging Face.",
                    download.label
                )),
                bar,
                text(amount).size(CAPTION),
                row![
                    space::horizontal(),
                    button(text("Cancel")).on_press(Message::CancelVoiceDownload)
                ],
            ]
            .spacing(14)
            .into(),
        )
    }

    /// Fill the voice menu for the chosen provider: the built-in list, or
    /// the account's list when there is a fresh copy. With `ask`, or with
    /// no fresh copy, ask the service again (when a key is saved).
    pub(super) fn refresh_voices(&mut self, ask: bool) {
        let provider = self.provider();
        let mut list = voices::built_in(provider, &self.voices_dir());
        if provider.needs_key() && self.speech_key_saved {
            match voices::cached(provider, &self.paths.cache_dir) {
                Some(account) if !ask && !account.is_empty() => list = account,
                _ => self.fetch_voices(provider),
            }
        } else {
            self.voice_fetch = None;
            self.voice_fetch_error = None;
        }
        self.set_voice_choices(list);
    }

    fn fetch_voices(&mut self, provider: Provider) {
        if self
            .voice_fetch
            .as_ref()
            .is_some_and(|(asked, _)| *asked == provider)
        {
            return;
        }
        let cache_dir = self.paths.cache_dir.clone();
        let (send, receive) = std::sync::mpsc::channel();
        // The keyring is asked here too, off the interface thread: a locked
        // keyring can keep `secret-tool` waiting.
        std::thread::spawn(move || {
            let result = match keys::get(provider) {
                Some(key) => voices::fetch(provider, &key, &cache_dir),
                None => Ok(Vec::new()),
            };
            let _ = send.send(result);
        });
        self.voice_fetch = Some((provider, receive));
        self.voice_fetch_error = None;
    }

    /// The menu's entries, with the chosen voice kept even when it is not
    /// one of them (a voice ID typed in an earlier Sting, say).
    fn set_voice_choices(&mut self, mut list: Vec<VoiceChoice>) {
        let chosen = self.config.speech.voice.trim();
        if !chosen.is_empty() && !list.iter().any(|c| c.id == chosen) {
            list.insert(
                0,
                VoiceChoice {
                    id: chosen.to_string(),
                    label: chosen.to_string(),
                },
            );
        }
        self.voice_choices = list;
    }

    /// On each tick: the account's voices arriving, a Piper voice finishing.
    pub(super) fn poll_voices(&mut self) {
        if let Some((provider, receive)) = &self.voice_fetch {
            let provider = *provider;
            match receive.try_recv() {
                Ok(result) => {
                    self.voice_fetch = None;
                    if provider == self.provider() {
                        match result {
                            Ok(list) if !list.is_empty() => self.set_voice_choices(list),
                            Ok(_) => {}
                            Err(e) => self.voice_fetch_error = Some(e),
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.voice_fetch = None,
            }
        }
        if let Some(result) = self.voice_download.as_mut().and_then(|(d, _)| d.poll()) {
            self.voice_download = None;
            match result {
                Ok(()) => self.refresh_voices(false),
                Err(e) => self.report(Err(e)),
            }
        }
    }

    /// The Piper voice in use: the chosen one, or the first downloaded, or
    /// (with none downloaded) the first on the list, to offer its download.
    fn piper_choice(&self) -> Option<String> {
        let chosen = self.config.speech.voice.trim();
        if !chosen.is_empty() {
            return Some(chosen.to_string());
        }
        let dir = self.voices_dir();
        self.voice_choices
            .iter()
            .find(|c| voices::piper_installed(&c.id, &dir))
            .or_else(|| self.voice_choices.first())
            .map(|c| c.id.clone())
    }

    /// The entry shown as chosen in the voice menu.
    fn chosen_voice(&self) -> Option<VoiceChoice> {
        let id = match self.provider() {
            _ if !self.config.speech.voice.trim().is_empty() => {
                self.config.speech.voice.trim().to_string()
            }
            Provider::Espeak => "en-us".into(),
            Provider::Piper => self.piper_choice()?,
            Provider::ElevenLabs => voices::ELEVENLABS_DEFAULT.into(),
            Provider::Speechify => voices::SPEECHIFY_DEFAULT.into(),
        };
        self.voice_choices.iter().find(|c| c.id == id).cloned()
    }

    pub(super) fn reading(&self) -> bool {
        self.reader.is_some()
    }

    /// The bar above the status bar while reading: progress, Pause and Stop.
    pub(super) fn reading_bar(&self) -> Option<Element<'_, Message>> {
        let status = self.reader.as_ref()?.status();
        let colors = self.colors();
        let flat = move |theme: &Theme, status| colors.get(theme).flat(status, false);
        let progress = if status.total == 0 {
            "Getting ready…".to_string()
        } else if status.paused {
            format!("Paused · {} of {}", status.current + 1, status.total)
        } else {
            format!("Reading aloud · {} of {}", status.current + 1, status.total)
        };
        Some(
            container(
                row![
                    text(progress).size(CAPTION),
                    space::horizontal(),
                    button(text(if status.paused { "Resume" } else { "Pause" }).size(CAPTION))
                        .padding([2, 10])
                        .style(flat)
                        .on_press(Message::PauseReading(!status.paused)),
                    button(text("Stop").size(CAPTION))
                        .padding([2, 10])
                        .style(flat)
                        .on_press(Message::StopReading),
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .padding([2, 12])
            .width(Fill)
            .style(move |theme| colors.get(theme).bar())
            .into(),
        )
    }

    /// Settings → Read aloud → Voice file, for a Piper voice: download it,
    /// or how far the download has got. Nothing once it is here.
    fn piper_file_row(&self) -> Option<Element<'_, Message>> {
        let colors = self.colors();
        let flat = move |theme: &Theme, status| colors.get(theme).flat(status, false);
        if self.voice_download.is_some() {
            return None;
        }
        let name = self.piper_choice()?;
        if voices::piper_installed(&name, &self.voices_dir()) {
            return None;
        }
        voices::piper_urls(&name)?;
        let subtitle: String =
            "Not downloaded yet. Piper voices come from the Piper project on Hugging Face (about 63 MB)."
                .into();
        let control: Element<'_, Message> = button(text("Download").size(UI))
            .style(flat)
            .on_press(Message::DownloadVoice)
            .into();
        Some(super::settings::setting(colors, "Voice file", subtitle, control).into())
    }

    /// Settings → Read aloud.
    pub(super) fn speech_settings(&self) -> Element<'_, Message> {
        let colors = self.colors();
        let provider = self.provider();
        let input_style = move |theme: &Theme, status| colors.get(theme).input(theme, status);
        let flat = move |theme: &Theme, status| colors.get(theme).flat(status, false);
        let pick_style = move |theme: &Theme, status| {
            let colors = colors.get(theme);
            let mut style = pick_list::default(theme, status);
            style.background = iced::Color::TRANSPARENT.into();
            style.border = iced::Border::default();
            style.text_color = colors.foreground;
            style.handle_color = colors.foreground;
            style
        };
        let separator = || {
            container(space::horizontal().height(1))
                .width(Fill)
                .style(move |theme| container::Style {
                    background: Some(colors.get(theme).chrome.scale_alpha(0.45).into()),
                    ..Default::default()
                })
        };
        let voice_hint: String = if self.voice_fetch.is_some() {
            "Getting the voices on your account…".into()
        } else if let Some(error) = &self.voice_fetch_error {
            format!("Showing the stock voices: yours could not be had. {error}")
        } else {
            provider.voice_hint().into()
        };
        let picker = pick_list(
            self.voice_choices.clone(),
            self.chosen_voice(),
            |c: VoiceChoice| Message::SpeechVoice(c.id),
        )
        .placeholder("Choose a voice")
        .width(260)
        .text_size(UI)
        .style(pick_style);
        let voice_control: Element<'_, Message> = if provider.needs_key() && self.speech_key_saved {
            row![
                picker,
                button(text("Refresh").size(UI))
                    .style(flat)
                    .on_press_maybe(self.voice_fetch.is_none().then_some(Message::RefreshVoices)),
            ]
            .spacing(8)
            .align_y(iced::Center)
            .into()
        } else {
            picker.into()
        };
        let mut rows = column![
            super::settings::setting(
                colors,
                "Voice",
                "The system voice and Piper work offline. ElevenLabs and Speechify need an API key and the internet.".into(),
                pick_list(self.offered_providers(), Some(provider), Message::SpeechProvider)
                    .text_size(UI)
                    .style(pick_style)
                    .into()
            ),
            separator(),
            super::settings::setting(colors, "Which voice", voice_hint, voice_control),
            separator(),
            super::settings::setting(
                colors,
                "Speed",
                format!("{}% of normal", self.config.speech.speed),
                slider(50..=200, self.config.speech.speed, Message::SpeechSpeed)
                    .step(5u32)
                    .width(220)
                    .into()
            ),
        ];
        if provider == Provider::Piper {
            if let Some(row) = self.piper_file_row() {
                rows = rows.push(separator()).push(row);
            }
        }
        if provider.needs_key() {
            let control: Element<'_, Message> = if self.speech_key_saved {
                button(text("Remove key").size(UI))
                    .style(flat)
                    .on_press(Message::SpeechKeyRemove)
                    .into()
            } else {
                row![
                    text_input("Paste the key", &self.speech_key)
                        .secure(true)
                        .on_input(Message::SpeechKey)
                        .on_submit(Message::SpeechKeySave)
                        .width(160)
                        .size(UI)
                        .style(input_style),
                    button(text("Save").size(UI)).style(flat).on_press_maybe(
                        (!self.speech_key.trim().is_empty()).then_some(Message::SpeechKeySave)
                    ),
                ]
                .spacing(8)
                .align_y(iced::Center)
                .into()
            };
            rows = rows.push(separator()).push(super::settings::setting(
                colors,
                "API key",
                if self.speech_key_saved {
                    "Saved in the system keyring".into()
                } else {
                    "Saved in the system keyring, never in Sting's settings file".into()
                },
                control,
            ));
        }
        let piper_hint = if !self.piper_installed {
            if cfg!(feature = "fellowship") {
                "Natural voices that work offline. Piper isn't installed: turn it on in Settings → Accessibility → Read aloud."
            } else {
                "Natural voices that work offline. Piper isn't installed: install the piper-tts command."
            }
        } else if self.config.speech.piper {
            "Natural voices that work offline. Off hides Piper from the Voice menu."
        } else {
            "Natural voices that work offline. On adds Piper to the Voice menu."
        };
        rows = rows.push(separator()).push(super::settings::setting(
            colors,
            "Piper voices",
            piper_hint.into(),
            toggler(self.config.speech.piper)
                .on_toggle(Message::SpeechPiper)
                .into(),
        ));
        rows = rows.push(separator()).push(super::settings::setting(
            colors,
            "Try it",
            "Read aloud: Ctrl+Shift+U, or Edit → Read aloud. With text selected, only the selection is read.".into(),
            button(text("Test voice").size(UI))
                .style(flat)
                .on_press(Message::SpeechTest)
                .into(),
        ));
        super::settings::settings_group(colors, rows.into()).into()
    }
}
