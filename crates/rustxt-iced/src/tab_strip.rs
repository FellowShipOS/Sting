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
//! - With Ctrl or Alt held, dragging a tab moves it instead: the strip asks
//!   for each step with [`TabStrip::on_reorder`], and scrolls when the tab is
//!   dragged to either end.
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
use iced::{keyboard, Element, Event, Length, Point, Rectangle, Size, Task, Vector};

/// Pixels the pointer must travel before a press becomes a drag.
const DRAG_THRESHOLD: f32 = 6.0;
/// Presses this close to the bottom edge belong to the scrollable's scrollbar.
const SCROLLBAR_ZONE: f32 = 4.0;
/// A tab dragged this close to either end of the strip scrolls it.
const EDGE: f32 = 32.0;
/// How far one pointer movement near an end scrolls the strip.
const EDGE_STEP: f32 = 14.0;

pub struct TabStrip<'a, Message, Theme, Renderer> {
    id: Id,
    content: Element<'a, Message, Theme, Renderer>,
    reorder: Option<Reorder<'a, Message>>,
    context_menu: Option<ContextMenu<'a, Message>>,
}

struct Reorder<'a, Message> {
    /// One tab's width plus the gap after it.
    slot: f32,
    count: usize,
    on_move: Box<dyn Fn(usize, usize) -> Message + 'a>,
}

struct ContextMenu<'a, Message> {
    slot: f32,
    count: usize,
    on_open: Box<dyn Fn(usize, Point) -> Message + 'a>,
}

impl<'a, Message, Theme, Renderer> TabStrip<'a, Message, Theme, Renderer> {
    /// Let Ctrl+drag or Alt+drag move a tab. The `count` tabs are `slot`
    /// pixels apart, from the start of the strip; `on_move(from, to)` is
    /// sent each time the dragged tab passes another.
    pub fn on_reorder(
        mut self,
        slot: f32,
        count: usize,
        on_move: impl Fn(usize, usize) -> Message + 'a,
    ) -> Self {
        self.reorder = Some(Reorder {
            slot,
            count,
            on_move: Box::new(on_move),
        });
        self
    }

    /// Open a context menu when the user right-clicks on a tab, reporting the
    /// tab's index and window-space cursor position even while scrolled.
    pub fn on_context_menu(
        mut self,
        slot: f32,
        count: usize,
        on_open: impl Fn(usize, Point) -> Message + 'a,
    ) -> Self {
        self.context_menu = Some(ContextMenu {
            slot,
            count,
            on_open: Box::new(on_open),
        });
        self
    }
}

/// Wraps `content`, which must contain the horizontal scrollable `id`.
pub fn tab_strip<'a, Message, Theme, Renderer>(
    id: impl Into<Id>,
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> TabStrip<'a, Message, Theme, Renderer> {
    TabStrip {
        id: id.into(),
        content: content.into(),
        reorder: None,
        context_menu: None,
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
    /// The tab being moved, where it is now; `None` when panning.
    moving: Option<usize>,
}

/// Which tab is at `x` pixels from the start of the strip, clamped to the
/// tabs there are.
fn tab_at(x: f32, slot: f32, count: usize) -> usize {
    if count == 0 || slot <= 0.0 {
        return 0;
    }
    ((x.max(0.0) / slot) as usize).min(count - 1)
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
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let (Some(context), Some(p)) = (&self.context_menu, cursor.position_over(bounds))
                {
                    let x = p.x - bounds.x
                        + scroll_offset(
                            &self.id,
                            &mut self.content,
                            &mut tree.children[0],
                            layout,
                            renderer,
                        );
                    let index = (x / context.slot) as usize;
                    if index < context.count {
                        shell.publish((context.on_open)(index, p));
                        shell.capture_event();
                        return;
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let moving = state.modifiers.control() || state.modifiers.alt();
                let press = cursor
                    .position_over(bounds)
                    .filter(|p| p.y < bounds.y + bounds.height - SCROLLBAR_ZONE);
                let tab = match (&self.reorder, press) {
                    (Some(reorder), Some(p)) if moving => {
                        let x = p.x - bounds.x
                            + scroll_offset(
                                &self.id,
                                &mut self.content,
                                &mut tree.children[0],
                                layout,
                                renderer,
                            );
                        let index = (x / reorder.slot) as usize;
                        (index < reorder.count).then_some(index)
                    }
                    _ => None,
                };
                state.drag = press.map(|p| Drag {
                    origin: p.x,
                    last: p.x,
                    active: false,
                    moving: tab,
                });
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(drag) = state.drag.as_mut() {
                    if !drag.active && (position.x - drag.origin).abs() >= DRAG_THRESHOLD {
                        drag.active = true;
                    }
                    if let (true, Some(index), Some(reorder)) =
                        (drag.active, drag.moving, &self.reorder)
                    {
                        drag.last = position.x;
                        // Near either end, the strip scrolls under the tab.
                        let step = if position.x < bounds.x + EDGE {
                            -EDGE_STEP
                        } else if position.x > bounds.x + bounds.width - EDGE {
                            EDGE_STEP
                        } else {
                            0.0
                        };
                        if step != 0.0 {
                            let mut scroll = operation::scrollable::scroll_by::<()>(
                                self.id.clone(),
                                AbsoluteOffset { x: step, y: 0.0 },
                            );
                            self.content.as_widget_mut().operate(
                                &mut tree.children[0],
                                layout,
                                renderer,
                                &mut scroll,
                            );
                        }
                        let x = position.x.clamp(bounds.x, bounds.x + bounds.width) - bounds.x
                            + scroll_offset(
                                &self.id,
                                &mut self.content,
                                &mut tree.children[0],
                                layout,
                                renderer,
                            );
                        let to = tab_at(x, reorder.slot, reorder.count);
                        if to != index {
                            shell.publish((reorder.on_move)(index, to));
                        }
                        drag.moving = Some(to);
                        shell.request_redraw();
                        forward_cursor = Cursor::Unavailable;
                    } else if drag.active {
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

/// How far the strip `id` inside `content` is scrolled, in pixels.
fn scroll_offset<Message, Theme, Renderer: renderer::Renderer>(
    id: &Id,
    content: &mut Element<'_, Message, Theme, Renderer>,
    child: &mut Tree,
    layout: Layout<'_>,
    renderer: &Renderer,
) -> f32 {
    struct Offset<'a> {
        id: &'a Id,
        x: f32,
    }
    impl Operation<()> for Offset<'_> {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
            operate(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            _bounds: Rectangle,
            _content_bounds: Rectangle,
            translation: Vector,
            _state: &mut dyn Scrollable,
        ) {
            if id == Some(self.id) {
                self.x = translation.x;
            }
        }
    }
    let mut offset = Offset { id, x: 0.0 };
    content
        .as_widget_mut()
        .operate(child, layout, renderer, &mut offset);
    offset.x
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
    fn the_tab_under_the_pointer() {
        assert_eq!(tab_at(0.0, 220.0, 5), 0);
        assert_eq!(tab_at(219.0, 220.0, 5), 0);
        assert_eq!(tab_at(220.0, 220.0, 5), 1);
        // Past the last tab, or before the first: the end tabs.
        assert_eq!(tab_at(5000.0, 220.0, 5), 4);
        assert_eq!(tab_at(-40.0, 220.0, 5), 0);
        assert_eq!(tab_at(10.0, 220.0, 0), 0);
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
