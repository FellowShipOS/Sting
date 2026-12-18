//! Scrolling for the horizontal tab strip.
//!
//! [`TabStrip`] wraps the tab bar's horizontal `scrollable` and adds two ways to
//! move through tabs that do not fit on screen:
//!
//! - A plain vertical mouse wheel scrolls the strip sideways. Horizontal wheel
//!   and touchpad deltas, and Shift+wheel, keep the scrollable's own handling.
//! - Pressing anywhere on the strip and dragging past a small threshold pans
//!   the tabs. A drag never selects or closes the tab it started on; a press
//!   that stays within the threshold is an ordinary click.
//!
//! [`reveal`] scrolls the strip just enough to show a given tab.

use iced::advanced::{
    layout,
    mouse::{self, Cursor},
    overlay, renderer,
    widget::{
        operation::{
            self,
            scrollable::{AbsoluteOffset, Scrollable},
        },
        tree, Id, Operation, Tree,
    },
    Clipboard, Layout, Shell, Widget,
};
use iced::{keyboard, Element, Event, Length, Rectangle, Size, Task, Vector};

/// Pixels the pointer must travel before a press becomes a drag.
const DRAG_THRESHOLD: f32 = 6.0;
/// Presses this close to the bottom edge belong to the scrollable's scrollbar.
const SCROLLBAR_ZONE: f32 = 4.0;

pub struct TabStrip<'a, Message, Theme, Renderer> {
    id: Id,
    content: Element<'a, Message, Theme, Renderer>,
}

/// Wraps `content`, which must contain the horizontal scrollable `id`.
pub fn tab_strip<'a, Message, Theme, Renderer>(
    id: impl Into<Id>,
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> TabStrip<'a, Message, Theme, Renderer> {
    TabStrip {
        id: id.into(),
        content: content.into(),
    }
}

#[derive(Debug, Default)]
struct State {
    modifiers: keyboard::Modifiers,
    drag: Option<Drag>,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    origin: f32,
    last: f32,
    active: bool,
}

/// Turns a purely vertical, unshifted wheel delta into a horizontal one.
fn sideways(delta: mouse::ScrollDelta, shift: bool) -> Option<mouse::ScrollDelta> {
    if shift {
        return None;
    }
    match delta {
        mouse::ScrollDelta::Lines { x, y } if x == 0.0 && y != 0.0 => {
            Some(mouse::ScrollDelta::Lines { x: y, y: 0.0 })
        }
        mouse::ScrollDelta::Pixels { x, y } if x == 0.0 && y != 0.0 => {
            Some(mouse::ScrollDelta::Pixels { x: y, y: 0.0 })
        }
        _ => None,
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for TabStrip<'_, Message, Theme, Renderer>
where
    Renderer: renderer::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let mut forward_event = None;
        let mut forward_cursor = cursor;
        let mut dragged = false;

        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                if let Some(delta) = sideways(*delta, state.modifiers.shift()) {
                    forward_event = Some(Event::Mouse(mouse::Event::WheelScrolled { delta }));
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.drag = cursor
                    .position_over(bounds)
                    .filter(|p| p.y < bounds.y + bounds.height - SCROLLBAR_ZONE)
                    .map(|p| Drag {
                        origin: p.x,
                        last: p.x,
                        active: false,
                    });
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(drag) = state.drag.as_mut() {
                    if !drag.active && (position.x - drag.origin).abs() >= DRAG_THRESHOLD {
                        drag.active = true;
                    }
                    if drag.active {
                        let dx = drag.last - position.x;
                        drag.last = position.x;
                        let mut scroll = operation::scrollable::scroll_by::<()>(
                            self.id.clone(),
                            AbsoluteOffset { x: dx, y: 0.0 },
                        );
                        self.content.as_widget_mut().operate(
                            &mut tree.children[0],
                            layout,
                            renderer,
                            &mut scroll,
                        );
                        shell.request_redraw();
                        // Tabs under a panning pointer must not light up.
                        forward_cursor = Cursor::Unavailable;
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                // After a drag the children see the release without a pointer,
                // so the pressed tab resets without treating it as a click.
                dragged = state.drag.take().is_some_and(|drag| drag.active);
                if dragged {
                    forward_cursor = Cursor::Unavailable;
                }
            }
            _ => {}
        }

        self.content.as_widget_mut().update(
            &mut tree.children[0],
            forward_event.as_ref().unwrap_or(event),
            layout,
            forward_cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if dragged {
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree
            .state
            .downcast_ref::<State>()
            .drag
            .is_some_and(|drag| drag.active)
        {
            return mouse::Interaction::Grabbing;
        }
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
    ) {
        let dragging = tree
            .state
            .downcast_ref::<State>()
            .drag
            .is_some_and(|drag| drag.active);
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            if dragging {
                Cursor::Unavailable
            } else {
                cursor
            },
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<TabStrip<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: 'a + renderer::Renderer,
{
    fn from(strip: TabStrip<'a, Message, Theme, Renderer>) -> Self {
        Element::new(strip)
    }
}

/// The smallest scroll offset that shows `start..end` in a viewport of
/// `width` currently scrolled to `offset`, or `None` if it is already visible.
fn reveal_offset(start: f32, end: f32, offset: f32, width: f32) -> Option<f32> {
    if start < offset {
        Some(start)
    } else if end > offset + width {
        Some(end - width)
    } else {
        None
    }
}

/// Scrolls the strip `id` so that content between `start` and `end` (in
/// pixels from the first tab) is visible.
pub fn reveal<Message: Send + 'static>(id: impl Into<Id>, start: f32, end: f32) -> Task<Message> {
    struct Reveal {
        id: Id,
        start: f32,
        end: f32,
    }
    impl Operation<()> for Reveal {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
            operate(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            _content_bounds: Rectangle,
            translation: Vector,
            state: &mut dyn Scrollable,
        ) {
            if id != Some(&self.id) {
                return;
            }
            if let Some(x) = reveal_offset(self.start, self.end, translation.x, bounds.width) {
                state.scroll_to(AbsoluteOffset {
                    x: Some(x.max(0.0)),
                    y: None,
                });
            }
        }
    }
    iced::advanced::widget::operate(Reveal {
        id: id.into(),
        start,
        end,
    })
    .discard()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_wheel_scrolls_sideways() {
        assert_eq!(
            sideways(mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 }, false),
            Some(mouse::ScrollDelta::Lines { x: -1.0, y: 0.0 })
        );
        assert_eq!(
            sideways(mouse::ScrollDelta::Pixels { x: 0.0, y: 12.0 }, false),
            Some(mouse::ScrollDelta::Pixels { x: 12.0, y: 0.0 })
        );
    }

    #[test]
    fn horizontal_and_shifted_wheel_are_left_alone() {
        assert_eq!(
            sideways(mouse::ScrollDelta::Pixels { x: 5.0, y: 1.0 }, false),
            None
        );
        assert_eq!(
            sideways(mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 }, true),
            None
        );
    }

    #[test]
    fn reveal_scrolls_only_as_far_as_needed() {
        // Visible already.
        assert_eq!(reveal_offset(220.0, 436.0, 100.0, 500.0), None);
        // Off the left edge: align its start.
        assert_eq!(reveal_offset(0.0, 216.0, 100.0, 500.0), Some(0.0));
        // Off the right edge: align its end.
        assert_eq!(reveal_offset(880.0, 1096.0, 0.0, 500.0), Some(596.0));
    }
}
