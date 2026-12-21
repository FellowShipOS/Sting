//! Dictation: the menu entry and shortcut, the bar shown while listening,
//! and its part of Settings.

use super::{App, Message, CAPTION, UI};
use crate::dictation::{self, Dictation, Download, Engine, LiveModel, Model, Phase, Setup};
use crate::speech::{keys, Provider};
use iced::{
    widget::{button, column, container, pick_list, row, space, text, text_input},
    Element, Fill, Task, Theme,
};
use std::time::Instant;

impl App {
    pub(super) fn update_dictation(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Dictate => {
                self.menu = None;
                match self.dictation.as_mut().map(|(d, _)| d.phase()) {
                    Some(Phase::Listening) => {
                        if let Some((dictation, _)) = &mut self.dictation {
                            dictation.finish();
                        }
                    }
                    Some(_) => {}
                    None => {
                        if self.doc().preview_only() {
                            self.report(Err(
                                "Show the Markdown source to dictate into it (View → Markdown view)."
                                    .into(),
                            ));
                        } else {
                            // The microphone would hear the reading.
                            self.reader = None;
                            let id = self.doc().state.id.clone();
                            self.dictation = Some((Dictation::start(self.dictation_setup()), id));
                        }
                    }
                }
            }
            Message::CancelDictation => self.dictation = None,
            Message::DictationEngine(engine) => {
                self.config.dictation.engine = engine.id().into();
                self.refresh_dictation_key();
                return self.save_settings();
            }
            Message::DictationModel(model) => {
                self.config.dictation.model = model.name.into();
                return self.save_settings();
            }
            Message::DictationLanguage(language) => {
                self.config.dictation.language = language;
                self.settings_dirty = Some(Instant::now());
            }
            Message::DictationKey(key) => self.dictation_key = key,
            Message::DictationKeySave => {
                let result = keys::set(Provider::ElevenLabs, &self.dictation_key);
                if result.is_ok() {
                    self.dictation_key.clear();
                    self.dictation_key_saved = true;
                    if self.config.speech.voice_provider == Provider::ElevenLabs.id() {
                        self.speech_key_saved = true;
                    }
                }
                self.report(
                    result.map_err(|e| format!("The key could not be saved in the keyring: {e}")),
                );
            }
            Message::DownloadModel => {
                if self.download.is_none() {
                    let model = self.model();
                    let started = if self.engine() == Engine::Sherpa {
                        dictation::download_live(&self.live_dir())
                    } else {
                        dictation::download(model, &self.models_dir())
                    };
                    match started {
                        Ok(download) => self.download = Some(download),
                        Err(error) => self.report(Err(error)),
                    }
                }
            }
            Message::CancelDownload => self.download = None,
            _ => unreachable!("not a dictation message"),
        }
        Task::none()
    }

    fn engine(&self) -> Engine {
        Engine::from_id(&self.config.dictation.engine)
    }

    fn model(&self) -> Model {
        Model::from_name(&self.config.dictation.model)
    }

    fn models_dir(&self) -> std::path::PathBuf {
        self.paths.data_dir.join("whisper")
    }

    fn live_dir(&self) -> std::path::PathBuf {
        self.paths.data_dir.join("sherpa")
    }

    fn dictation_setup(&self) -> Setup {
        let engine = self.engine();
        Setup {
            engine,
            model: self.model(),
            language: self.config.dictation.language.clone(),
            key: dictation::key(engine),
            models_dir: self.models_dir(),
            live_dir: self.live_dir(),
            cache_dir: self.paths.cache_dir.clone(),
        }
    }

    /// Whether the chosen service has its key: asked when Settings opens or
    /// the service changes, not on every frame.
    pub(super) fn refresh_dictation_key(&mut self) {
        self.dictation_key_saved = dictation::key(self.engine()).is_some();
    }

    pub(super) fn dictating(&self) -> bool {
        self.dictation.is_some()
    }

    /// On each tick: stop a recorder that ended or ran too long, type each
    /// phrase as it is made out, and follow a model download.
    pub(super) fn poll_dictation(&mut self) {
        if let Some((dictation, id)) = &mut self.dictation {
            dictation.check();
            let id = id.clone();
            let ready = dictation.take_ready();
            let phase = dictation.phase();
            for said in ready {
                self.type_dictation(&id, &said);
            }
            if let Phase::Done(result) = phase {
                self.dictation = None;
                if let Err(error) = result {
                    self.report(Err(error));
                }
            }
        }
        if let Some(result) = self.download.as_mut().and_then(Download::poll) {
            self.download = None;
            self.report(result);
        }
    }

    /// Put what was said where the cursor is, in the tab dictation began in.
    fn type_dictation(&mut self, id: &str, said: &str) {
        let index = self
            .docs
            .iter()
            .position(|d| d.state.id == id)
            .unwrap_or(self.active);
        let Some(doc) = self.docs.get_mut(index) else {
            return;
        };
        let range = doc.selected_range();
        let before = doc.state.content[..range.start].chars().next_back();
        doc.replace(range, &dictation::joined(before, said));
        self.refresh_search();
    }

    /// The words being spoken, shown greyed after the cursor in the tab
    /// dictation began in, until they are typed at the next pause. Only at
    /// the end of a line: elsewhere they would cover the text after the
    /// cursor, so the dictation bar shows them instead.
    pub(super) fn dictation_ghost(&self) -> String {
        let Some((dictation, id)) = &self.dictation else {
            return String::new();
        };
        let doc = self.doc();
        if &doc.state.id != id {
            return String::new();
        }
        let guess = dictation.guess();
        if guess.is_empty() {
            return guess;
        }
        let range = doc.selected_range();
        if !range.is_empty()
            || !doc.state.content[range.end..].starts_with(['\n', '\r'])
                && range.end < doc.state.content.len()
        {
            return String::new();
        }
        let at = range.start;
        dictation::joined(doc.state.content[..at].chars().next_back(), &guess)
    }

    /// The bar above the status bar while dictating.
    pub(super) fn dictation_bar(&self) -> Option<Element<'_, Message>> {
        let (dictation, _) = self.dictation.as_ref()?;
        let colors = self.colors();
        let flat = move |theme: &Theme, status| colors.get(theme).flat(status, false);
        let mut bar = row![].spacing(8).align_y(iced::Center);
        match dictation.phase() {
            Phase::Listening => {
                let seconds = dictation.elapsed().as_secs();
                bar = bar
                    .push(
                        text(format!(
                            "● Listening · {}:{:02}",
                            seconds / 60,
                            seconds % 60
                        ))
                        .size(CAPTION),
                    )
                    .push({
                        // Shown here only when it can't be at the cursor.
                        let guess = if self.dictation_ghost().is_empty() {
                            dictation.guess()
                        } else {
                            String::new()
                        };
                        container(text(last_words(&guess, 90)).size(CAPTION).style(
                            move |theme: &Theme| text::Style {
                                color: Some(colors.get(theme).foreground.scale_alpha(0.6)),
                            },
                        ))
                        .width(Fill)
                        .clip(true)
                    })
                    .push(
                        button(text("Done").size(CAPTION))
                            .padding([2, 10])
                            .style(flat)
                            .on_press(Message::Dictate),
                    );
            }
            _ => {
                bar = bar
                    .push(text("Writing down the last words…").size(CAPTION))
                    .push(space::horizontal());
            }
        }
        bar = bar.push(
            button(text("Cancel").size(CAPTION))
                .padding([2, 10])
                .style(flat)
                .on_press(Message::CancelDictation),
        );
        Some(
            container(bar)
                .padding([2, 12])
                .width(Fill)
                .style(move |theme| colors.get(theme).bar())
                .into(),
        )
    }

    /// Settings → Dictation.
    pub(super) fn dictation_settings(&self) -> Element<'_, Message> {
        let colors = self.colors();
        let engine = self.engine();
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
        let mut rows = column![super::settings::setting(
            colors,
            "Speech to text",
            "Whisper and Live work on this computer, and nothing you say leaves it. Whisper is the most accurate and types at each pause; Live shows every word as it is said. ElevenLabs needs an API key and the internet.".into(),
            pick_list(Engine::ALL, Some(engine), Message::DictationEngine)
                .text_size(UI)
                .style(pick_style)
                .into()
        )];
        match engine {
            Engine::Whisper => {
                let model = self.model();
                let have = model.path(&self.models_dir()).is_file();
                let (subtitle, control): (String, Element<'_, Message>) = match &self.download {
                    Some(download) => (
                        format!("Downloading {} · {} MB", download.label, download.progress()),
                        button(text("Stop").size(UI))
                            .style(flat)
                            .on_press(Message::CancelDownload)
                            .into(),
                    ),
                    None if have => ("Downloaded".into(), space::horizontal().width(0).into()),
                    None => (
                        "Not downloaded yet. Models come from the whisper.cpp project on Hugging Face.".into(),
                        button(text("Download").size(UI))
                            .style(flat)
                            .on_press(Message::DownloadModel)
                            .into(),
                    ),
                };
                rows = rows
                    .push(separator())
                    .push(super::settings::setting(
                        colors,
                        "Model",
                        "Larger models hear more accurately but take longer.".into(),
                        pick_list(Model::ALL, Some(model), Message::DictationModel)
                            .text_size(UI)
                            .style(pick_style)
                            .into(),
                    ))
                    .push(separator())
                    .push(super::settings::setting(
                        colors,
                        "Model file",
                        subtitle,
                        control,
                    ));
            }
            Engine::Sherpa => {
                let have = LiveModel::installed(&self.live_dir());
                let installed = crate::speech::on_path(dictation::LIVE);
                let (subtitle, control): (String, Element<'_, Message>) = match &self.download {
                    Some(download) => (
                        format!(
                            "Downloading and unpacking · {} of {} MB",
                            download.progress(),
                            LiveModel::SIZE_MB
                        ),
                        button(text("Stop").size(UI))
                            .style(flat)
                            .on_press(Message::CancelDownload)
                            .into(),
                    ),
                    None if have => ("Downloaded".into(), space::horizontal().width(0).into()),
                    None => (
                        format!(
                            "Not downloaded yet ({} MB, {} MB on disk). It comes from the sherpa-onnx project; NVIDIA's open model license.",
                            LiveModel::DOWNLOAD_MB,
                            LiveModel::SIZE_MB
                        ),
                        button(text("Download").size(UI))
                            .style(flat)
                            .on_press(Message::DownloadModel)
                            .into(),
                    ),
                };
                rows = rows.push(separator()).push(super::settings::setting(
                    colors,
                    LiveModel::LABEL,
                    subtitle,
                    control,
                ));
                if !installed {
                    rows = rows.push(separator()).push(super::settings::setting(
                        colors,
                        "sherpa-onnx-stream",
                        if cfg!(feature = "fellowship") {
                            "Not installed. Install it with Software, or: sudo apt install sherpa-onnx-stream".into()
                        } else {
                            "Not installed: live dictation needs FellowshipOS's sherpa-onnx-stream package.".into()
                        },
                        space::horizontal().width(0).into(),
                    ));
                }
            }
            Engine::ElevenLabs => {
                let control: Element<'_, Message> = if self.dictation_key_saved {
                    text("Saved").size(UI).into()
                } else {
                    row![
                        text_input("Paste the key", &self.dictation_key)
                            .secure(true)
                            .on_input(Message::DictationKey)
                            .on_submit(Message::DictationKeySave)
                            .width(160)
                            .size(UI)
                            .style(input_style),
                        button(text("Save").size(UI)).style(flat).on_press_maybe(
                            (!self.dictation_key.trim().is_empty())
                                .then_some(Message::DictationKeySave)
                        ),
                    ]
                    .spacing(8)
                    .align_y(iced::Center)
                    .into()
                };
                rows = rows.push(separator()).push(super::settings::setting(
                    colors,
                    "API key",
                    "The same ElevenLabs key as Read aloud, saved in the system keyring".into(),
                    control,
                ));
            }
        }
        let english_only = engine == Engine::Sherpa
            || (engine == Engine::Whisper && self.model().name.ends_with(".en"));
        rows = rows.push(separator()).push(super::settings::setting(
            colors,
            "Language",
            if engine == Engine::Sherpa {
                "The live model hears English only".into()
            } else if english_only {
                "English models hear English only; pick “any language” to change this".into()
            } else {
                "A code such as en, es or de (empty: worked out from what you say)".into()
            },
            text_input(
                if english_only { "en" } else { "Automatic" },
                &self.config.dictation.language,
            )
            .on_input_maybe((!english_only).then_some(Message::DictationLanguage))
            .width(220)
            .size(UI)
            .style(input_style)
            .into(),
        ));
        rows = rows.push(separator()).push(super::settings::setting(
            colors,
            "How to dictate",
            "The Dictate button in the status bar, Ctrl+Shift+D, or Edit → Dictate starts listening. Each phrase is typed where the cursor is when you pause, and the words being spoken show in the dictation bar as you go (not with ElevenLabs). Done (or Ctrl+Shift+D again) types the last words and stops; Cancel stops without them.".into(),
            space::horizontal().width(0).into(),
        ));
        super::settings::settings_group(colors, rows.into()).into()
    }
}

/// The end of `text`, at most `chars` characters, starting at a word.
fn last_words(text: &str, chars: usize) -> String {
    let count = text.chars().count();
    if count <= chars {
        return text.to_string();
    }
    let tail: String = text.chars().skip(count - chars).collect();
    match tail.split_once(' ') {
        Some((_, rest)) => format!("…{rest}"),
        None => format!("…{tail}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_guesses_show_their_end() {
        assert_eq!(super::last_words("hello there", 20), "hello there");
        assert_eq!(super::last_words("one two three four", 9), "…four");
    }
}
