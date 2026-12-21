//! Read aloud: the menu entry and shortcut, the bar shown while reading,
//! and its part of Settings.

use super::{App, Message, CAPTION, UI};
use crate::speech::{keys, Provider, Reader, Voice};
use iced::{
    widget::{button, column, container, pick_list, row, slider, space, text, text_input},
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
                return self.save_settings();
            }
            Message::SpeechVoice(voice) => {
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
                }
                self.report(
                    result.map_err(|e| format!("The key could not be saved in the keyring: {e}")),
                );
            }
            Message::SpeechKeyRemove => {
                let result = keys::remove(self.provider());
                if result.is_ok() {
                    self.speech_key_saved = false;
                }
                self.report(result);
            }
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
            voices_dir: self.paths.data_dir.join("voices"),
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
        let mut rows = column![
            super::settings::setting(
                colors,
                "Voice",
                "The system voice works offline. Piper sounds natural and works offline once a voice is added. ElevenLabs and Speechify need an API key and the internet.".into(),
                pick_list(Provider::ALL, Some(provider), Message::SpeechProvider)
                    .text_size(UI)
                    .style(pick_style)
                    .into()
            ),
            separator(),
            super::settings::setting(
                colors,
                "Which voice",
                provider.voice_hint().into(),
                text_input("Default", &self.config.speech.voice)
                    .on_input(Message::SpeechVoice)
                    .width(220)
                    .size(UI)
                    .style(input_style)
                    .into()
            ),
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
