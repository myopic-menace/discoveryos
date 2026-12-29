//! A message with its buttons under it, seen only while it is being pointed
//! at: with the mouse anywhere on the message, with the keyboard on one of its
//! buttons, or after a tap on a touch screen. The buttons keep their room all
//! the time, so nothing moves when they come and go.
use cosmic::iced::advanced::layout::{Limits, Node};
use cosmic::iced::advanced::widget::operation::Focusable;
use cosmic::iced::advanced::widget::{tree, Operation, Tree};
use cosmic::iced::advanced::{overlay, renderer, Clipboard, Layout, Shell, Widget};
use cosmic::iced::widget::Space;
use cosmic::iced::{mouse, touch, window, Event, Length, Point, Rectangle, Size, Vector};
use cosmic::widget::Id;
use cosmic::{Element, Renderer, Theme};

pub struct Near<'a, M> {
    /// The message, and its buttons.
    parts: [Element<'a, M>; 2],
    gap: f32,
    /// Seen wherever the pointer is.
    stay: bool,
}

#[derive(Default)]
struct State {
    shown: bool,
    tapped: bool,
}

/// `acts` under `message`; with `stay` they can always be seen.
pub fn near<'a, M: 'a>(message: impl Into<Element<'a, M>>, acts: Option<Element<'a, M>>, gap: f32, stay: bool) -> Element<'a, M> {
    let gap = if acts.is_some() { gap } else { 0.0 };
    Element::new(Near { parts: [message.into(), acts.unwrap_or_else(|| Space::new().into())], gap, stay })
}

/// Is the keyboard on something in here?
struct Focused(bool);
impl Operation for Focused {
    fn traverse(&mut self, go: &mut dyn FnMut(&mut dyn Operation)) {
        go(self);
    }
    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        self.0 |= state.is_focused();
    }
}

impl<M> Near<'_, M> {
    /// The parts that can be seen: always the message, now and then its buttons.
    fn seen(&self, tree: &Tree) -> usize {
        if self.stay || tree.state.downcast_ref::<State>().shown { 2 } else { 1 }
    }
}

impl<M> Widget<M, Theme, Renderer> for Near<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }
    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(&mut self.parts);
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let limits = limits.width(Length::Fill).loose();
        let [message, acts] = &mut self.parts;
        let top = message.as_widget_mut().layout(&mut tree.children[0], renderer, &limits);
        let low = acts.as_widget_mut().layout(&mut tree.children[1], renderer, &limits);
        let at = top.size().height + self.gap;
        let size = Size::new(limits.max().width, at + low.size().height);
        Node::with_children(size, vec![top, low.move_to(Point::new(0.0, at))])
    }

    /// All of it, seen or not: the keyboard has to be able to get to the buttons.
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for ((part, tree), at) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()) {
                part.as_widget_mut().operate(tree, at.with_virtual_offset(layout.virtual_offset()), renderer, operation);
            }
        });
    }

    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, M>, viewport: &Rectangle) {
        let over = cursor.is_over(layout.bounds());
        let tap = matches!(event, Event::Touch(touch::Event::FingerPressed { .. }));
        // The tap that brings the buttons doesn't press one as well.
        let seen = if tap { self.seen(tree) } else { 2 };
        for ((part, tree), at) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()).take(seen) {
            part.as_widget_mut().update(tree, event, at.with_virtual_offset(layout.virtual_offset()), cursor, renderer, clipboard, shell, viewport);
        }
        let state = tree.state.downcast_mut::<State>();
        match event {
            _ if tap => state.tapped = over,
            Event::Mouse(mouse::Event::CursorMoved { .. }) => state.tapped = false,
            Event::Mouse(_) | Event::Window(window::Event::RedrawRequested(_)) => {}
            _ => return,
        }
        let tapped = state.tapped;
        let mut keys = Focused(false);
        self.operate(tree, layout, renderer, &mut keys);
        let state = tree.state.downcast_mut::<State>();
        let shown = over || tapped || keys.0;
        if shown != std::mem::replace(&mut state.shown, shown) {
            shell.request_redraw();
        }
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        self.parts.iter().zip(&tree.children).zip(layout.children())
            .map(|((part, tree), at)| part.as_widget().mouse_interaction(tree, at.with_virtual_offset(layout.virtual_offset()), cursor, viewport, renderer))
            .max().unwrap_or_default()
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        for ((part, tree), at) in self.parts.iter().zip(&tree.children).zip(layout.children()).take(self.seen(tree)) {
            if at.bounds().intersects(viewport) {
                part.as_widget().draw(tree, renderer, theme, style, at.with_virtual_offset(layout.virtual_offset()), cursor, viewport);
            }
        }
    }

    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &Renderer, viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        overlay::from_children(&mut self.parts, tree, layout, renderer, viewport, translation)
    }

    /// Someone who has the screen read out hears the buttons all the time.
    fn a11y_nodes(&self, layout: Layout<'_>, tree: &Tree, cursor: mouse::Cursor) -> iced_accessibility::A11yTree {
        iced_accessibility::A11yTree::join(self.parts.iter().zip(layout.children()).zip(&tree.children)
            .map(|((part, at), tree)| part.as_widget().a11y_nodes(at.with_virtual_offset(layout.virtual_offset()), tree, cursor)))
    }
}
