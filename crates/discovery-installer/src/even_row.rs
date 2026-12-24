//! A row of cards that always come out the same height (5.39).
//!
//! iced's own row lays its children out once, so a card with more in it
//! comes out taller than the one beside it. This lays them out side by side,
//! finds the tallest, then lays every card out again at that height, so a
//! card's background always reaches the bottom of the pair.
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell, Widget};
use iced::event::{self, Event};
use iced::{Element, Length, Point, Rectangle, Size, Vector};

pub struct EvenRow<'a, Message, Theme, Renderer> {
    spacing: f32,
    children: Vec<Element<'a, Message, Theme, Renderer>>,
}

/// Lay `children` out in equal-width columns, all as tall as the tallest.
pub fn even_row<'a, Message, Theme, Renderer>(children: Vec<Element<'a, Message, Theme, Renderer>>, spacing: f32) -> EvenRow<'a, Message, Theme, Renderer> {
    EvenRow { spacing, children }
}

impl<Message, Theme, Renderer: iced::advanced::Renderer> Widget<Message, Theme, Renderer> for EvenRow<'_, Message, Theme, Renderer> {
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let n = self.children.len();
        if n == 0 {
            return layout::Node::new(Size::ZERO);
        }
        let total = limits.max().width;
        let w = ((total - self.spacing * (n - 1) as f32) / n as f32).max(0.0);
        // First pass: each card at its natural height.
        let tall = self
            .children
            .iter()
            .zip(tree.children.iter_mut())
            .map(|(c, t)| c.as_widget().layout(t, renderer, &layout::Limits::new(Size::new(w, 0.0), Size::new(w, f32::INFINITY))).size().height)
            .fold(0.0_f32, f32::max);
        // Second pass: every card at the tallest height.
        let nodes = self
            .children
            .iter()
            .zip(tree.children.iter_mut())
            .enumerate()
            .map(|(i, (c, t))| {
                c.as_widget()
                    .layout(t, renderer, &layout::Limits::new(Size::new(w, tall), Size::new(w, tall)))
                    .move_to(Point::new(i as f32 * (w + self.spacing), 0.0))
            })
            .collect();
        layout::Node::with_children(Size::new(total, tall), nodes)
    }

    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds(), &mut |operation| {
            for ((c, t), l) in self.children.iter().zip(&mut tree.children).zip(layout.children()) {
                c.as_widget().operate(t, l, renderer, operation);
            }
        });
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> event::Status {
        self.children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .map(|((c, t), l)| c.as_widget_mut().on_event(t, event.clone(), l, cursor, renderer, clipboard, shell, viewport))
            .fold(event::Status::Ignored, event::Status::merge)
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((c, t), l)| c.as_widget().mouse_interaction(t, l, cursor, viewport, renderer))
            .max()
            .unwrap_or_default()
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        for ((c, t), l) in self.children.iter().zip(&tree.children).zip(layout.children()) {
            c.as_widget().draw(t, renderer, theme, style, l, cursor, viewport);
        }
    }

    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, renderer: &Renderer, translation: Vector) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.children, tree, layout, renderer, translation)
    }
}

impl<'a, Message: 'a, Theme: 'a, Renderer: iced::advanced::Renderer + 'a> From<EvenRow<'a, Message, Theme, Renderer>> for Element<'a, Message, Theme, Renderer> {
    fn from(r: EvenRow<'a, Message, Theme, Renderer>) -> Self {
        Element::new(r)
    }
}
