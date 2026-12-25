//! Menu bar panels, their entry tables and keyboard shortcuts.

use super::{App, Menu, Message, EDITOR, EDITOR_PADDING, UI};
use crate::icons::{icon, Icon};
use iced::{
    keyboard::{self, key::Named, Key},
    widget::{self, button, column, container, operation, row, scrollable, space, text},
    Element, Fill, Task,
};

impl App {
    pub(super) fn update_menus(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::CloseMenu => {
                self.menu = None;
                self.submenu = None;
                return operation::focus(EDITOR);
            }
            Message::Submenu(menu) => self.submenu = menu,
            Message::Menu(menu) => {
                self.submenu = None;
                self.menu = if self.menu == Some(menu) {
                    None
                } else {
                    Some(menu)
                };
            }
            Message::EditorContextMenu(at, local) => {
                self.submenu = None;
                self.context_menu_at = at;
                self.menu = Some(Menu::EditorContext);
                if self.selection.is_empty() {
                    let text_pos = iced::Point::new(
                        (local.x - EDITOR_PADDING.left).max(0.0),
                        (local.y - EDITOR_PADDING.top).max(0.0),
                    );
                    self.doc_mut()
                        .action(widget::text_editor::Action::Click(text_pos));
                }
                return operation::focus(EDITOR);
            }
            Message::TabContextMenu(index, at) => {
                if index < self.docs.len() {
                    self.submenu = None;
                    self.context_menu_at = at;
                    self.menu = Some(Menu::TabContext(index));
                }
            }
            _ => unreachable!("not a menu message"),
        }
        Task::none()
    }
    pub(super) fn menu_panel(&self, menu: Menu) -> Element<'_, Message> {
        let colors = self.colors();
        let doc = self.doc();
        let entries = match menu {
            Menu::File => vec![
                ("New tab", "Ctrl+N", Message::New),
                ("Open…", "Ctrl+O", Message::Open),
                ("Recently closed", "", Message::Submenu(Some(Menu::Recent))),
                ("", "", Message::CloseMenu),
                ("Save", "Ctrl+S", Message::Save(false)),
                ("Save as…", "Shift+Ctrl+S", Message::Save(true)),
                ("Save all", "Ctrl+Alt+S", Message::SaveAll),
                ("", "", Message::CloseMenu),
                ("Print…", "Ctrl+P", Message::Print),
                ("", "", Message::CloseMenu),
                ("Close tab", "Ctrl+W", Message::Close(self.active)),
                ("Discard changes and close", "", Message::Discard),
                ("Reopen closed tab", "Shift+Ctrl+T", Message::ReopenLast),
                ("", "", Message::CloseMenu),
                ("Exit", "Shift+Ctrl+W", Message::Quit),
            ],
            Menu::Edit => vec![
                ("Undo", "Ctrl+Z", Message::Undo(false)),
                ("Redo", "Ctrl+Y", Message::Undo(true)),
                ("", "", Message::CloseMenu),
                ("Cut", "Ctrl+X", Message::Copy(true)),
                ("Copy", "Ctrl+C", Message::Copy(false)),
                ("Paste", "Ctrl+V", Message::Paste),
                ("Delete", "Delete", Message::Delete),
                ("", "", Message::CloseMenu),
                ("Find…", "Ctrl+F", Message::Find(false)),
                ("Find next", "F3", Message::FindNext(false)),
                ("Find previous", "Shift+F3", Message::FindNext(true)),
                ("Replace…", "Ctrl+H", Message::Find(true)),
                ("Go to…", "Ctrl+G", Message::GoTo),
                ("", "", Message::CloseMenu),
                ("Select all", "Ctrl+A", Message::SelectAll),
                ("Time/Date", "F5", Message::Date),
                ("", "", Message::CloseMenu),
                (
                    if self.reading() {
                        "Stop reading"
                    } else {
                        "Read aloud"
                    },
                    "Shift+Ctrl+U",
                    Message::ReadAloud,
                ),
                (
                    if self.dictating() {
                        "Stop dictating"
                    } else {
                        "Dictate"
                    },
                    "Shift+Ctrl+D",
                    Message::Dictate,
                ),
            ],
            Menu::View => vec![
                ("Zoom", "", Message::Submenu(Some(Menu::Zoom))),
                ("Language", "", Message::Submenu(Some(Menu::Language))),
                (
                    "Markdown view",
                    "Shift+Ctrl+M",
                    Message::Submenu(Some(Menu::Markdown)),
                ),
                (
                    "Syntax highlighting",
                    "",
                    Message::Syntax(!self.config.programming.syntax_highlighting),
                ),
                ("", "", Message::CloseMenu),
                (
                    "Status bar",
                    "",
                    Message::Status(!self.config.window.status_bar),
                ),
                (
                    "Word wrap",
                    "",
                    Message::Wrap(!self.config.editor.word_wrap),
                ),
            ],
            Menu::Settings => vec![
                ("Settings…", "Ctrl+,", Message::Settings),
                ("", "", Message::CloseMenu),
                ("About Sting", "", Message::About),
            ],
            Menu::Zoom => vec![
                ("Zoom in", "Ctrl++", Message::ZoomBy(10)),
                ("Zoom out", "Ctrl+-", Message::ZoomBy(-10)),
                ("Restore default zoom", "Ctrl+0", Message::Zoom(100)),
            ],
            Menu::Language => crate::language::Language::ALL
                .iter()
                .map(|language| (language.name(), "", Message::Language(language.id().into())))
                .collect(),
            Menu::Markdown => crate::markdown::Mode::ALL
                .iter()
                .map(|mode| (mode.name(), "", Message::MarkdownMode(*mode)))
                .collect(),
            Menu::Recent => self
                .closed
                .iter()
                .map(|closed| {
                    (
                        closed.title.as_str(),
                        "",
                        Message::Reopen(closed.id.clone()),
                    )
                })
                .collect(),
            Menu::EditorContext => vec![
                ("Undo", "Ctrl+Z", Message::Undo(false)),
                ("Redo", "Ctrl+Y", Message::Undo(true)),
                ("", "", Message::CloseMenu),
                ("Cut", "Ctrl+X", Message::Copy(true)),
                ("Copy", "Ctrl+C", Message::Copy(false)),
                ("Paste", "Ctrl+V", Message::Paste),
                ("Delete", "Delete", Message::Delete),
                ("", "", Message::CloseMenu),
                ("Select all", "Ctrl+A", Message::SelectAll),
                ("", "", Message::CloseMenu),
                (
                    if self.reading() {
                        "Stop reading"
                    } else {
                        "Read aloud"
                    },
                    "Shift+Ctrl+U",
                    Message::ReadAloud,
                ),
                (
                    if self.dictating() {
                        "Stop dictating"
                    } else {
                        "Dictate"
                    },
                    "Shift+Ctrl+D",
                    Message::Dictate,
                ),
            ],
            Menu::TabContext(index) => vec![
                ("New tab", "Ctrl+N", Message::New),
                ("", "", Message::CloseMenu),
                ("Close tab", "Ctrl+W", Message::Close(index)),
                ("Discard changes and close", "", Message::DiscardTab(index)),
                ("Reopen closed tab", "Shift+Ctrl+T", Message::ReopenLast),
            ],
        };
        let mut items = column![];
        for (name, shortcut, message) in entries {
            if name.is_empty() {
                items = items.push(
                    container(container(space::horizontal().height(1)).width(Fill).style(
                        move |theme| container::Style {
                            background: Some(colors.get(theme).foreground.scale_alpha(0.15).into()),
                            ..Default::default()
                        },
                    ))
                    .padding([6, 0]),
                );
                continue;
            }
            let enabled = match &message {
                Message::Undo(false) => doc.can_undo(),
                Message::Undo(true) => doc.can_redo(),
                Message::Copy(_) | Message::Delete => !self.selection.is_empty(),
                Message::ReopenLast | Message::Submenu(Some(Menu::Recent)) => {
                    !self.closed.is_empty()
                }
                Message::Submenu(Some(Menu::Markdown)) | Message::MarkdownMode(_) => {
                    self.doc().language().is_markdown()
                }
                _ => true,
            };
            let mut contents = row![].spacing(8).align_y(iced::Center);
            if matches!(menu, Menu::View | Menu::Language | Menu::Markdown) {
                let checked = match &message {
                    Message::Status(_) => self.config.window.status_bar,
                    Message::Wrap(_) => self.config.editor.word_wrap,
                    Message::Syntax(_) => self.config.programming.syntax_highlighting,
                    Message::Language(id) => self.doc().language().id() == id,
                    Message::MarkdownMode(mode) => self.doc().markdown_mode() == *mode,
                    _ => false,
                };
                let check: Element<'_, Message> = if checked {
                    icon(Icon::Check).into()
                } else {
                    space::horizontal().width(16).into()
                };
                contents = contents.push(check);
            }
            contents = contents
                .push(text(name).size(UI).line_height(iced::Pixels(18.0)))
                .push(space::horizontal());
            if matches!(message, Message::Submenu(_)) {
                contents = contents.push(icon(Icon::Right));
            } else if !shortcut.is_empty() {
                contents = contents.push(
                    text(if cfg!(target_os = "macos") {
                        shortcut.replace("Ctrl", "Cmd")
                    } else {
                        shortcut.into()
                    })
                    .size(UI)
                    .line_height(iced::Pixels(18.0))
                    .style(move |theme| text::Style {
                        color: Some(colors.get(theme).foreground.scale_alpha(0.55)),
                    }),
                );
            }
            let submenu = if let Message::Submenu(value) = message {
                value
            } else {
                None
            };
            let item = button(contents)
                .width(Fill)
                .height(32)
                .padding([7, 12])
                .on_press_maybe(enabled.then_some(message))
                .style(move |theme, status| {
                    let mut style = colors.get(theme).flat(status, false);
                    if status == button::Status::Disabled {
                        style.text_color = colors.get(theme).foreground.scale_alpha(0.5);
                    }
                    style.border.radius = 4.0.into();
                    style
                });
            let item: Element<'_, Message> = if matches!(
                menu,
                Menu::Zoom
                    | Menu::Recent
                    | Menu::Language
                    | Menu::Markdown
                    | Menu::EditorContext
                    | Menu::TabContext(_)
            ) {
                item.into()
            } else {
                widget::mouse_area(item)
                    .on_enter(Message::Submenu(if enabled { submenu } else { None }))
                    .into()
            };
            items = items.push(item);
        }
        if menu == Menu::Recent && self.closed.is_empty() {
            items = items.push(text("No recently closed tabs").size(UI));
        }
        let items: Element<'_, Message> = if menu == Menu::Language {
            scrollable(items).height(320).into()
        } else {
            items.into()
        };
        container(items)
            .padding(6)
            .width(match menu {
                Menu::File | Menu::TabContext(_) => 264,
                Menu::Edit => 204,
                Menu::View | Menu::EditorContext => 226,
                Menu::Settings => 212,
                _ => 300,
            })
            .style(move |theme| {
                let colors = colors.get(theme);
                container::Style {
                    border: iced::Border {
                        color: colors.foreground.scale_alpha(0.2),
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..colors.panel()
                }
            })
            .into()
    }
}

/// Place a floating context menu at `at`, flipping left or up and clamping to
/// `window` so it never clips off the edge of the window.
pub(super) fn place_context_menu(
    at: iced::Point,
    menu: iced::Size,
    window: iced::Size,
) -> iced::Point {
    const MARGIN: f32 = 4.0;
    let max_x = (window.width - menu.width - MARGIN).max(MARGIN);
    let max_y = (window.height - menu.height - MARGIN).max(MARGIN);
    let x = if at.x + menu.width + MARGIN <= window.width {
        at.x.max(MARGIN)
    } else {
        (at.x - menu.width).clamp(MARGIN, max_x)
    };
    let y = if at.y + menu.height + MARGIN <= window.height {
        at.y.max(MARGIN)
    } else {
        (at.y - menu.height).clamp(MARGIN, max_y)
    };
    iced::Point::new(x, y)
}

/// Editor-level bindings that Iced does not provide by default: Tab inserts a
/// tab character instead of moving keyboard focus, as in any plain text editor.
pub(super) fn editor_binding(
    key: Key<&str>,
    modifiers: keyboard::Modifiers,
) -> Option<iced::widget::text_editor::Binding<Message>> {
    match key {
        Key::Named(Named::Tab) if !modifiers.command() && !modifiers.alt() => {
            Some(iced::widget::text_editor::Binding::Insert('\t'))
        }
        _ => None,
    }
}

pub(super) fn shortcut(key: Key<&str>, modifiers: keyboard::Modifiers) -> Option<Message> {
    if modifiers.command() {
        if let Key::Character(character) = key {
            return match character.to_lowercase().as_str() {
                "n" => Some(Message::New),
                "t" => Some(if modifiers.shift() {
                    Message::ReopenLast
                } else {
                    Message::New
                }),
                "o" => Some(Message::Open),
                "s" => Some(if modifiers.alt() {
                    Message::SaveAll
                } else {
                    Message::Save(modifiers.shift())
                }),
                "w" => Some(if modifiers.shift() {
                    Message::Quit
                } else {
                    Message::CloseActive
                }),
                "q" => Some(Message::Quit),
                "f" => Some(Message::Find(false)),
                "h" => Some(Message::Find(true)),
                "g" => Some(Message::GoTo),
                "z" => Some(Message::Undo(modifiers.shift())),
                "y" => Some(Message::Undo(true)),
                "p" => Some(Message::Print),
                "m" if modifiers.shift() => Some(Message::CycleMarkdown),
                "u" if modifiers.shift() => Some(Message::ReadAloud),
                "d" if modifiers.shift() => Some(Message::Dictate),
                "," => Some(Message::Settings),
                "+" | "=" => Some(Message::ZoomBy(10)),
                "-" => Some(Message::ZoomBy(-10)),
                "0" => Some(Message::Zoom(100)),
                _ => None,
            };
        }
    }
    match key {
        Key::Named(Named::F3) => Some(Message::FindNext(modifiers.shift())),
        Key::Named(Named::F5) => Some(Message::Date),
        Key::Named(Named::F10) => Some(Message::Menu(Menu::File)),
        Key::Named(Named::Tab) if modifiers.control() => Some(Message::NextTab(modifiers.shift())),
        Key::Character("f") if modifiers.alt() => Some(Message::Menu(Menu::File)),
        Key::Character("e") if modifiers.alt() => Some(Message::Menu(Menu::Edit)),
        Key::Character("v") if modifiers.alt() => Some(Message::Menu(Menu::View)),
        Key::Character("s") if modifiers.alt() => Some(Message::Menu(Menu::Settings)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_inserts_a_tab_character() {
        use iced::widget::text_editor::Binding;
        assert!(matches!(
            editor_binding(Key::Named(Named::Tab), keyboard::Modifiers::empty()),
            Some(Binding::Insert('\t'))
        ));
        assert!(matches!(
            editor_binding(Key::Named(Named::Tab), keyboard::Modifiers::SHIFT),
            Some(Binding::Insert('\t'))
        ));
        assert!(editor_binding(Key::Named(Named::Tab), keyboard::Modifiers::COMMAND).is_none());
    }

    #[test]
    fn shortcuts_map_quit_and_find_next() {
        assert!(matches!(
            shortcut(Key::Character("q"), keyboard::Modifiers::COMMAND),
            Some(Message::Quit)
        ));
        assert!(matches!(
            shortcut(Key::Named(Named::F3), keyboard::Modifiers::SHIFT),
            Some(Message::FindNext(true))
        ));
        assert!(shortcut(Key::Character("q"), keyboard::Modifiers::empty()).is_none());
    }

    #[test]
    fn context_menu_stays_inside_window() {
        let menu = iced::Size::new(226.0, 341.0);
        let window = iced::Size::new(1000.0, 700.0);
        assert_eq!(
            place_context_menu(iced::Point::new(300.0, 200.0), menu, window),
            iced::Point::new(300.0, 200.0)
        );
        // Near the right edge: flip to the left of the cursor.
        assert_eq!(
            place_context_menu(iced::Point::new(900.0, 200.0), menu, window),
            iced::Point::new(674.0, 200.0)
        );
        // Near the bottom edge: flip above the cursor.
        assert_eq!(
            place_context_menu(iced::Point::new(300.0, 650.0), menu, window),
            iced::Point::new(300.0, 309.0)
        );
        // At the minimum window size (540x360), clamp cleanly inside.
        let small = iced::Size::new(540.0, 360.0);
        let placed = place_context_menu(iced::Point::new(530.0, 180.0), menu, small);
        assert!(placed.x >= 4.0 && placed.x + menu.width <= small.width - 4.0);
        assert!(placed.y >= 4.0 && placed.y + menu.height <= small.height - 4.0);
    }
}
