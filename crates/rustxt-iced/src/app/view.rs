//! The top-level view: tab bar, menu bar, editor, status bar and dialogs.

use super::{
    menus::shortcut, App, Menu, Message, CAPTION, EDITOR, EDITOR_PADDING, TABS, TAB_SPACING,
    TAB_WIDTH, UI,
};
use crate::{
    context_area::context_area,
    document,
    icons::{icon, Icon},
    tab_strip::tab_strip,
};
use iced::{
    widget::{
        self, button, column, container, operation, row, scrollable, space, text, text_editor,
        text_input,
    },
    Element, Fill, Task, Theme,
};
use rustxt_core::storage::LineEnding;
use std::time::Duration;

const VERSION: &str = env!("CARGO_PKG_VERSION");

impl App {
    pub(super) fn update_dialogs(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Dismiss => {
                if self.font_picker {
                    self.font_picker = false;
                    self.font_draft = self.config.editor.font.clone();
                    return Task::none();
                }
                self.menu = None;
                self.submenu = None;
                if self.settings_open && self.font_draft != self.config.editor.font {
                    self.config.editor.font = self.font_draft.clone();
                    let _ = self.save_settings();
                }
                self.settings_open = false;
                self.about_open = false;
                self.go_open = false;
                self.discard_id = None;
                self.error = None;
                self.quit_pending = false;
                self.find_open = false;
                return operation::focus(EDITOR);
            }
            Message::About => {
                self.menu = None;
                self.submenu = None;
                self.about_open = true;
            }
            Message::GoTo => {
                self.menu = None;
                self.submenu = None;
                self.go_open = true;
                self.go_line.clear();
                return operation::focus("go-line");
            }
            Message::GoLine(value) => self.go_line = value,
            Message::Go => {
                if let Ok(line) = self.go_line.parse::<usize>() {
                    let line = line
                        .saturating_sub(1)
                        .min(self.doc().content.line_count().saturating_sub(1));
                    let offset = document::byte_offset(
                        &self.doc().state.content,
                        text_editor::Position { line, column: 0 },
                    );
                    self.doc_mut().select(offset..offset);
                    self.go_open = false;
                    return operation::focus(EDITOR);
                }
            }
            Message::OpenLink(url) => {
                let result = webbrowser::open(&url).map_err(|e| e.to_string());
                self.report(result);
            }
            Message::OpenMarkdownLink(url) => {
                let result = crate::markdown::open_link(&url);
                self.report(result);
            }
            _ => unreachable!("not a dialog message"),
        }
        Task::none()
    }
    pub(super) fn view(&self) -> Element<'_, Message> {
        if self.docs.is_empty() {
            return container(text("Closing…")).into();
        }
        let colors = self.colors();
        let flat = move |theme: &Theme, status| colors.get(theme).flat(status, false);
        let menus = [
            ("File", Menu::File),
            ("Edit", Menu::Edit),
            ("View", Menu::View),
            ("Settings", Menu::Settings),
        ]
        .into_iter()
        .fold(row![].spacing(0), |menus, (label, menu)| {
            let selected = self.menu == Some(menu);
            menus.push(
                button(text(label).size(UI))
                    .padding([5, 10])
                    .on_press(Message::Menu(menu))
                    .style(move |theme, status| colors.get(theme).flat(status, selected)),
            )
        });
        let menus = container(menus)
            .padding([0, 4])
            .width(Fill)
            .height(31)
            .style(move |theme| colors.get(theme).bar());
        let strip = row![].spacing(TAB_SPACING);
        let tabs = self
            .docs
            .iter()
            .enumerate()
            .fold(strip, |tabs, (index, doc)| {
                let selected = index == self.active;
                let dot = container(space::horizontal().width(14).height(14)).style(move |theme| {
                    container::Style {
                        background: doc.state.dirty.then(|| colors.get(theme).foreground.into()),
                        border: iced::Border {
                            radius: 7.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                });
                let title: String = doc.state.title.chars().take(23).collect();
                let title = if title.len() < doc.state.title.len() {
                    format!("{title}…")
                } else {
                    title
                };
                let base = button(
                    row![
                        dot,
                        text(title)
                            .size(UI)
                            .width(Fill)
                            .align_x(iced::Center)
                            .wrapping(text::Wrapping::None),
                        space::horizontal().width(22)
                    ]
                    .height(Fill)
                    .align_y(iced::Center)
                    .spacing(8),
                )
                .padding([0, 10])
                .width(TAB_WIDTH)
                .height(34)
                .on_press(Message::Select(index))
                .style(move |theme, status| colors.get(theme).flat(status, selected));
                let close = container(
                    button(container(icon(Icon::Close)).center(Fill))
                        .width(24)
                        .height(24)
                        .padding(0)
                        .style(flat)
                        .on_press(Message::Close(index)),
                )
                .align_right(Fill)
                .center_y(Fill)
                .padding([0, 6]);
                let tab: Element<'_, Message> = if selected {
                    widget::stack![base, close].into()
                } else {
                    widget::hover(base, close)
                };
                tabs.push(hint(
                    widget::mouse_area(tab).on_middle_press(Message::Close(index)),
                    &doc.state.title,
                    colors,
                ))
            });
        let tabs = container(
            row![
                tab_strip(
                    TABS,
                    scrollable(tabs)
                        .id(TABS)
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new().width(2).scroller_width(2)
                        ))
                        .width(Fill)
                        .height(34)
                )
                .on_reorder(TAB_WIDTH + TAB_SPACING, self.docs.len(), Message::MoveTab)
                .on_context_menu(
                    TAB_WIDTH + TAB_SPACING,
                    self.docs.len(),
                    Message::TabContextMenu
                ),
                button(container(icon(Icon::Plus)).center(Fill))
                    .width(36)
                    .height(34)
                    .padding(0)
                    .style(flat)
                    .on_press(Message::New)
            ]
            .align_y(iced::Center)
            .spacing(8),
        )
        .padding(iced::Padding {
            top: 7.0,
            bottom: 6.0,
            left: 6.0,
            right: 6.0,
        })
        .height(47)
        .width(Fill)
        .style(move |theme| colors.get(theme).bar());
        let doc = self.doc();
        let ghost = self.dictation_ghost();
        let ghost_color = colors.get(&self.shown_theme()).foreground.scale_alpha(0.5);
        let editor = text_editor(&doc.content)
            .id(EDITOR)
            .ghost(ghost, ghost_color)
            .height(Fill)
            .padding(EDITOR_PADDING)
            .font(self.editor_font)
            .size(self.editor_size * self.config.appearance.zoom as f32 / 100.0)
            .wrapping(if self.config.editor.word_wrap {
                text::Wrapping::WordOrGlyph
            } else {
                text::Wrapping::None
            })
            .style(move |theme, status| {
                let colors = colors.get(theme);
                let mut style = text_editor::default(theme, status);
                style.border = iced::Border::default();
                style.background = colors.background.into();
                style.value = colors.foreground;
                style.selection = colors.selection;
                style
            })
            .key_binding(|press| {
                shortcut(press.key.as_ref(), press.modifiers)
                    .map(text_editor::Binding::Custom)
                    .or_else(|| super::menus::editor_binding(press.key.as_ref(), press.modifiers))
                    .or_else(|| text_editor::Binding::from_key_press(press))
            });
        // Match what is on screen, including the system setting when no
        // palette is configured; Iced's own mode test uses luminance.
        let shown_theme = self.shown_theme();
        let highlight_theme = if iced::theme::Base::mode(&shown_theme) == iced::theme::Mode::Dark {
            iced::highlighter::Theme::Base16Ocean
        } else {
            iced::highlighter::Theme::InspiredGitHub
        };
        let editor: Element<'_, Message> = if self.config.programming.syntax_highlighting
            && doc.language() != crate::language::Language::PlainText
        {
            editor
                .highlight(doc.language().token(), highlight_theme)
                .on_action(Message::Action)
                .into()
        } else {
            editor.on_action(Message::Action).into()
        };
        let editor: Element<'_, Message> = context_area(editor, Message::EditorContextMenu).into();
        let source: Element<'_, Message> = if self.find_open {
            widget::stack![
                editor,
                container(widget::opaque(self.find_bar()))
                    .align_right(Fill)
                    .padding([8, 18])
            ]
            .into()
        } else {
            editor
        };
        let content: Element<'_, Message> = if doc.language().is_markdown() {
            let preview_theme = shown_theme;
            let mut markdown_style = widget::markdown::Style::from_palette(preview_theme.palette());
            markdown_style.link_color = preview_theme.palette().primary;
            markdown_style.inline_code_color = colors.get(&preview_theme).foreground;
            markdown_style.inline_code_highlight.background =
                colors.get(&preview_theme).control.into();
            markdown_style.inline_code_font = self.editor_font;
            markdown_style.code_block_font = self.editor_font;
            let text_size = self.editor_size * self.config.appearance.zoom as f32 / 100.0;
            let mut settings =
                widget::markdown::Settings::with_text_size(text_size, markdown_style);
            settings.code_size = iced::Pixels(text_size);
            let preview = widget::markdown::view(&self.markdown_items, settings)
                .map(Message::OpenMarkdownLink);
            let preview: Element<'_, Message> =
                container(scrollable(container(preview).padding(24).width(Fill)).height(Fill))
                    .width(Fill)
                    .height(Fill)
                    .style(move |theme| container::Style {
                        background: Some(colors.get(theme).background.into()),
                        ..Default::default()
                    })
                    .into();
            match doc.markdown_mode() {
                crate::markdown::Mode::Source => source,
                crate::markdown::Mode::Preview => preview,
                crate::markdown::Mode::Split => row![
                    container(source).width(Fill).height(Fill),
                    container(space::vertical().width(1).height(Fill)).style(move |theme| {
                        container::Style {
                            background: Some(colors.get(theme).border.into()),
                            ..Default::default()
                        }
                    }),
                    container(preview).width(Fill).height(Fill)
                ]
                .into(),
            }
        } else {
            source
        };
        let separator = || {
            container(space::horizontal().height(1))
                .width(Fill)
                .style(move |theme| container::Style {
                    background: Some(colors.get(theme).border.scale_alpha(0.5).into()),
                    ..Default::default()
                })
        };
        let mut body = column![tabs, separator(), menus, content];
        if let Some(bar) = self.reading_bar() {
            body = body.push(separator()).push(bar);
        }
        if let Some(bar) = self.dictation_bar() {
            body = body.push(separator()).push(bar);
        }
        if self.config.window.status_bar {
            let cursor = doc.content.cursor().position;
            let column = doc
                .content
                .line(cursor.line)
                .map(|l| l.text[..cursor.column.min(l.text.len())].chars().count())
                .unwrap_or(0);
            let divider = || {
                container(space::horizontal().width(1).height(10)).style(move |theme| {
                    container::Style {
                        background: Some(colors.get(theme).border.into()),
                        ..Default::default()
                    }
                })
            };
            let ending = match doc.state.line_ending {
                LineEnding::Lf => "Unix (LF)",
                LineEnding::Crlf => "Windows (CRLF)",
            };
            body = body.push(separator()).push(
                container(
                    row![
                        text(format!("Ln {}, Col {}", cursor.line + 1, column + 1)).size(CAPTION),
                        space::horizontal(),
                        divider(),
                        text(format!("{} characters", doc.char_count())).size(CAPTION),
                        divider(),
                        text(format!("{}%", self.config.appearance.zoom)).size(CAPTION),
                        divider(),
                        text(ending).size(CAPTION),
                        divider(),
                        text(if doc.language().is_markdown() {
                            format!("Markdown · {}", doc.markdown_mode().name())
                        } else {
                            doc.language().name().into()
                        })
                        .size(CAPTION),
                        divider(),
                        text("UTF-8").size(CAPTION),
                        divider(),
                        button(text("● Dictate").size(CAPTION))
                            .padding([0, 8])
                            .style(move |theme, status| colors.get(theme).flat(status, false))
                            .on_press_maybe((!self.dictating()).then_some(Message::Dictate))
                    ]
                    .spacing(10)
                    .align_y(iced::Center),
                )
                .padding([3, 12])
                .width(Fill)
                .style(move |theme| {
                    let colors = colors.get(theme);
                    container::Style {
                        text_color: Some(colors.foreground.scale_alpha(0.75)),
                        ..colors.bar()
                    }
                }),
            );
        }
        let base: Element<'_, Message> = container(body).height(Fill).width(Fill).into();
        if let Some(error) = &self.error {
            let mut actions = row![button("Close").on_press(Message::Dismiss)].spacing(12);
            if self.quit_pending {
                actions = actions.push(
                    button("Exit anyway")
                        .on_press(Message::Quit)
                        .style(button::danger),
                );
            }
            return modal(
                base,
                colors,
                column![
                    text("Could not complete the action").size(20),
                    text(error),
                    actions
                ]
                .spacing(16),
            );
        }
        if let Some(id) = &self.discard_id {
            return modal(
                base,
                colors,
                column![
                    text("Discard this tab permanently?").size(20),
                    text("Its recovery copy will be deleted. This cannot be undone."),
                    row![
                        button("Cancel").on_press(Message::Dismiss),
                        button("Discard")
                            .on_press(Message::ConfirmDiscard(id.clone()))
                            .style(button::danger)
                    ]
                    .spacing(12)
                ]
                .spacing(16),
            );
        }
        if self.go_open {
            return modal(
                base,
                colors,
                column![
                    text("Go to line").size(20),
                    text_input("Line number", &self.go_line)
                        .id("go-line")
                        .on_input(Message::GoLine)
                        .on_submit(Message::Go),
                    row![
                        button("Cancel").on_press(Message::Dismiss),
                        button("Go").on_press(Message::Go)
                    ]
                    .spacing(12)
                ]
                .spacing(16),
            );
        }
        if self.settings_open {
            let settings: Element<'_, Message> = widget::stack![
                base,
                widget::opaque(
                    container(self.settings_panel())
                        .padding(24)
                        .center(Fill)
                        .style(|_| {
                            container::Style {
                                background: Some(iced::Color::BLACK.scale_alpha(0.4).into()),
                                ..Default::default()
                            }
                        })
                )
            ]
            .into();
            return match self.voice_download_dialog() {
                Some(dialog) => modal(settings, colors, dialog),
                None => settings,
            };
        }
        if let Some(dialog) = self.voice_download_dialog() {
            return modal(base, colors, dialog);
        }

        if self.about_open {
            return modal(
                base,
                colors,
                column![
                    text("Sting").size(30),
                    text(format!("Version {VERSION}")),
                    text("A recoverable notepad with syntax highlighting and Markdown preview."),
                    text("Built with Rust and Iced. MIT license."),
                    text("Derived from RusTXT v0.6.0 by Talal A. Alsubaie."),
                    button("RusTXT upstream and attribution").on_press(Message::OpenLink(
                        "https://github.com/tsubaie/RusTXT".into(),
                    )),
                    button("View latest release").on_press(Message::OpenLink(format!(
                        "{}/releases/latest",
                        rustxt_core::update::REPOSITORY
                    ))),
                    button("Close").on_press(Message::Dismiss)
                ]
                .spacing(16),
            );
        }
        if let Some(menu) = self.menu {
            let (left, top) = match menu {
                Menu::EditorContext => {
                    let pos = super::menus::place_context_menu(
                        self.context_menu_at,
                        iced::Size::new(226.0, 341.0),
                        self.window_size,
                    );
                    (pos.x, pos.y)
                }
                Menu::TabContext(_) => {
                    let pos = super::menus::place_context_menu(
                        self.context_menu_at,
                        iced::Size::new(264.0, 155.0),
                        self.window_size,
                    );
                    (pos.x, pos.y)
                }
                Menu::File => (4.0, 79.0),
                Menu::Edit => (50.0, 79.0),
                Menu::View => (97.0, 79.0),
                _ => (151.0, 79.0),
            };
            let mut layers = widget::stack![
                base,
                widget::opaque(
                    widget::mouse_area(container(space::vertical()).width(Fill).height(Fill))
                        .on_press(Message::CloseMenu)
                        .on_right_press(Message::CloseMenu)
                ),
                container(widget::opaque(self.menu_panel(menu))).padding(iced::Padding {
                    top,
                    left,
                    right: 0.0,
                    bottom: 0.0
                })
            ];
            if let Some(submenu) = self.submenu {
                let (x, y) = match submenu {
                    Menu::Recent => (left + 262.0, 149.0),
                    Menu::Language => (left + 220.0, 111.0),
                    Menu::Markdown => (left + 220.0, 143.0),
                    // Beside the 226 px View menu, like Language and Markdown view.
                    _ => (left + 220.0, 79.0),
                };
                layers = layers.push(container(widget::opaque(self.menu_panel(submenu))).padding(
                    iced::Padding {
                        top: y,
                        left: x,
                        right: 0.0,
                        bottom: 0.0,
                    },
                ));
            }
            return layers.into();
        }

        base
    }
}

pub(super) fn hint<'a>(
    control: impl Into<Element<'a, Message>>,
    description: &'a str,
    colors: crate::style::Resolver<'a>,
) -> Element<'a, Message> {
    widget::tooltip(
        control,
        text(description).size(UI),
        widget::tooltip::Position::Bottom,
    )
    .delay(Duration::from_millis(450))
    .gap(6)
    .padding(8)
    .style(move |theme| colors.get(theme).tooltip())
    .into()
}

fn modal<'a>(
    base: Element<'a, Message>,
    colors: crate::style::Resolver<'a>,
    contents: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    widget::stack![
        base,
        widget::opaque(
            container(
                container(contents)
                    .padding(24)
                    .width(520)
                    .style(move |theme| colors.get(theme).panel())
            )
            .center(Fill)
            .style(|_| container::Style {
                background: Some(iced::Color::BLACK.scale_alpha(0.4).into()),
                ..Default::default()
            })
        )
    ]
    .into()
}
