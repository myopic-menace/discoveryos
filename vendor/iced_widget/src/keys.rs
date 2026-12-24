//! Discovery OS: buttons, switches, lists and sliders by keyboard (5.149).
//!
//! iced 0.13 only lets text boxes have the keyboard, so nothing else could be
//! reached with Tab. Each of these is wrapped in [`Keyed`] on its way into an
//! `Element`: it counts as focusable, shows a ring while it has the keyboard,
//! and Enter, Space or an arrow does what the mouse would.
use crate::core::event::{self, Event};
use crate::core::keyboard::{self, key::Named, Key, Modifiers};
use crate::core::layout::{self, Layout};
use crate::core::mouse;
use crate::core::overlay;
use crate::core::renderer;
use crate::core::touch;
use crate::core::widget::operation::{Focusable, Operation};
use crate::core::widget::tree::{self, Tree};
use crate::core::{
    border, Background, Border, Clipboard, Color, Element, Length, Rectangle,
    Shadow, Shell, Size, Vector, Widget,
};

/// What the keyboard does with a widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Enter or Space presses it.
    Press,
    /// The arrows pick the option before or after, Enter or Space the next.
    Pick,
    /// The arrows move it.
    Slide,
}

/// A widget that can have the keyboard.
#[allow(missing_debug_implementations)]
pub struct Keyed<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    kind: Kind,
    enabled: bool,
    ring: border::Radius,
}

impl<'a, Message, Theme, Renderer> Keyed<'a, Message, Theme, Renderer> {
    /// Lets `content` have the keyboard, unless it does nothing now.
    pub fn new(
        content: Element<'a, Message, Theme, Renderer>,
        kind: Kind,
        enabled: bool,
        ring: impl Into<border::Radius>,
    ) -> Self {
        Self {
            content,
            kind,
            enabled,
            ring: ring.into(),
        }
    }
}

#[derive(Debug, Default)]
struct State {
    focused: bool,
    // Held down it repeats: one press is one press.
    held: bool,
    modifiers: Modifiers,
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }
    fn focus(&mut self) {
        self.focused = true;
        // The Enter that led here is still down.
        self.held = false;
    }
    fn unfocus(&mut self) {
        self.focused = false;
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Keyed<'_, Message, Theme, Renderer>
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

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds(), &mut |operation| {
            if self.enabled {
                operation
                    .focusable(tree.state.downcast_mut::<State>(), None);
            }

            self.content.as_widget().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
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
        let state = tree.state.downcast_mut::<State>();

        let mut unheard = Vec::new();

        match &event {
            Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                state.focused = false;
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                state.modifiers = *m;
            }
            Event::Keyboard(keyboard::Event::KeyReleased { .. }) => {
                state.held = false;
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(key),
                modifiers,
                ..
            }) if state.focused
                && self.enabled
                && !modifiers.command()
                && !modifiers.alt() =>
            {
                let enter = matches!(key, Named::Enter | Named::Space);
                let on = matches!(key, Named::ArrowDown | Named::ArrowRight);
                let back = matches!(key, Named::ArrowUp | Named::ArrowLeft);

                match self.kind {
                    Kind::Press if enter => {
                        if !std::mem::replace(&mut state.held, true) {
                            let button = mouse::Button::Left;

                            unheard.push(Event::Mouse(
                                mouse::Event::ButtonPressed(button),
                            ));
                            unheard.push(Event::Mouse(
                                mouse::Event::ButtonReleased(button),
                            ));
                        }
                    }
                    Kind::Pick if enter || on || back => {
                        // Lists turn with Ctrl and the wheel.
                        unheard.push(Event::Keyboard(
                            keyboard::Event::ModifiersChanged(
                                Modifiers::COMMAND,
                            ),
                        ));
                        unheard.push(Event::Mouse(
                            mouse::Event::WheelScrolled {
                                delta: mouse::ScrollDelta::Lines {
                                    x: 0.0,
                                    y: if back { 1.0 } else { -1.0 },
                                },
                            },
                        ));
                        unheard.push(Event::Keyboard(
                            keyboard::Event::ModifiersChanged(state.modifiers),
                        ));
                    }
                    Kind::Slide if on || back => {
                        // Right and up are more, left and down less.
                        let more = matches!(
                            key,
                            Named::ArrowRight | Named::ArrowUp
                        );

                        unheard.push(Event::Keyboard(
                            keyboard::Event::ModifiersChanged(
                                Modifiers::CTRL,
                            ),
                        ));
                        unheard.push(Event::Mouse(
                            mouse::Event::WheelScrolled {
                                delta: mouse::ScrollDelta::Lines {
                                    x: 0.0,
                                    y: if more { 1.0 } else { -1.0 },
                                },
                            },
                        ));
                        unheard.push(Event::Keyboard(
                            keyboard::Event::ModifiersChanged(state.modifiers),
                        ));
                    }
                    _ => {}
                }

                if unheard.is_empty() && !(enter && self.kind == Kind::Press)
                {
                    return event::Status::Ignored;
                }
            }
            _ => {}
        }

        if state.focused && matches!(&event, Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(Named::Enter | Named::Space | Named::ArrowUp | Named::ArrowDown | Named::ArrowLeft | Named::ArrowRight), .. }))
        {
            let over = mouse::Cursor::Available(layout.bounds().center());

            for event in unheard {
                let _ = self.content.as_widget_mut().on_event(
                    &mut tree.children[0],
                    event,
                    layout,
                    over,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
            }

            return event::Status::Captured;
        }

        self.content.as_widget_mut().on_event(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        )
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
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
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );

        if self.enabled && tree.state.downcast_ref::<State>().focused {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    border: Border {
                        color: Color::from_rgb(0.66, 0.89, 0.95),
                        width: 2.0,
                        radius: self.ring,
                    },
                    shadow: Shadow::default(),
                },
                Background::Color(Color::TRANSPARENT),
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<Keyed<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(keyed: Keyed<'a, Message, Theme, Renderer>) -> Self {
        Element::new(keyed)
    }
}
