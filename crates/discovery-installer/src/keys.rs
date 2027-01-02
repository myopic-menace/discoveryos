//! Everything with only the keyboard (5.187). iced 0.13 lets Tab reach boxes
//! to type in and nothing else, so a computer whose touchpad isn't known yet
//! couldn't be installed at all. What is made here can be reached with Tab,
//! shows a ring while the keyboard is on it, and is pressed with Enter or
//! Space; lists and sliders go on with the arrows. The page scrolls along.

use crate::style;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::{self, Focusable, Outcome, Scrollable};
use iced::advanced::widget::{operate, tree, Id, Operation, Tree};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Renderer as _, Shell, Widget};
use iced::event::{self, Event};
use iced::keyboard::{self, key::Named, Key};
use iced::widget::button as plain;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Background, Border, Color, Element, Length, Padding, Rectangle, Shadow, Size, Subscription, Task, Theme, Vector};
use std::rc::Rc;

type Look<'a> = Rc<dyn Fn(&Theme, plain::Status) -> plain::Style + 'a>;

/// iced's button, which the keyboard can press too.
pub struct Button<'a, M> {
    inner: plain::Button<'a, M>,
    look: Option<Look<'a>>,
    can: bool,
}

pub fn button<'a, M: Clone + 'a>(content: impl Into<Element<'a, M>>) -> Button<'a, M> {
    Button { inner: plain::Button::new(content), look: None, can: false }
}

impl<'a, M: Clone + 'a> Button<'a, M> {
    pub fn padding(self, p: impl Into<Padding>) -> Self {
        Self { inner: self.inner.padding(p), ..self }
    }
    pub fn width(self, w: impl Into<Length>) -> Self {
        Self { inner: self.inner.width(w), ..self }
    }
    pub fn height(self, h: impl Into<Length>) -> Self {
        Self { inner: self.inner.height(h), ..self }
    }
    pub fn style(self, look: impl Fn(&Theme, plain::Status) -> plain::Style + 'a) -> Self {
        let look: Look<'a> = Rc::new(look);
        let same = look.clone();
        Self { inner: self.inner.style(move |t, s| look(t, s)), look: Some(same), ..self }
    }
    pub fn on_press(self, m: M) -> Self {
        self.on_press_maybe(Some(m))
    }
    /// Tab goes past it: something between two boxes that are filled in one
    /// after the other.
    pub fn passed_by(self) -> Self {
        Self { can: false, ..self }
    }
    pub fn on_press_maybe(self, m: Option<M>) -> Self {
        Self { can: m.is_some(), inner: self.inner.on_press_maybe(m), ..self }
    }
}

impl<'a, M: Clone + 'a> From<Button<'a, M>> for Element<'a, M> {
    fn from(b: Button<'a, M>) -> Self {
        let round = b.look.map_or(0.0, |l| l(&style::theme(), plain::Status::Active).border.radius.top_left);
        Element::new(Keyed { inner: b.inner.into(), how: if b.can { How::Press } else { How::Off }, round })
    }
}

enum How<M> {
    /// Nothing to press at the moment.
    Off,
    /// Enter or Space presses it: a button, a switch, a tick box.
    Press,
    /// The arrows go to the one before and the next.
    Turn(Option<M>, Option<M>),
    /// A box to type in that is opened by pressing it. What it says then
    /// only has the window made anew, or its words come a key too late.
    Type(M),
}

/// A switch or a tick box.
pub fn press<'a, M: Clone + 'a>(what: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Element::new(Keyed { inner: what.into(), how: How::Press, round: style::R_BTN })
}
/// A list or a slider: what the arrows do.
pub fn turn<'a, M: Clone + 'a>(what: impl Into<Element<'a, M>>, before: Option<M>, next: Option<M>) -> Element<'a, M> {
    Element::new(Keyed { inner: what.into(), how: How::Turn(before, next), round: style::R_BTN })
}
/// The one before and the one after this one in a list.
pub fn beside<T: Clone + PartialEq>(all: &[T], now: &T) -> (Option<T>, Option<T>) {
    let at = all.iter().position(|x| x == now);
    (at.and_then(|n| n.checked_sub(1)).and_then(|n| all.get(n)).cloned(), at.map_or(all.first(), |n| all.get(n + 1)).cloned())
}
/// A list that is searched by typing.
pub fn typed<'a, M: Clone + 'a>(what: impl Into<Element<'a, M>>, moved: M) -> Element<'a, M> {
    Element::new(Keyed { inner: what.into(), how: How::Type(moved), round: style::R_BTN })
}

struct Keyed<'a, M> {
    inner: Element<'a, M>,
    how: How<M>,
    round: f32,
}

#[derive(Default)]
struct State {
    /// The keyboard is on it.
    on: bool,
    /// Enter or Space is down: it counts when it comes up, so that a held key presses once.
    down: bool,
    /// The box to type in has been opened.
    open: bool,
    /// Something was typed in it or looked for with the arrows since.
    used: bool,
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.on
    }
    fn focus(&mut self) {
        self.on = true;
    }
    fn unfocus(&mut self) {
        (self.on, self.down) = (false, false);
    }
}

impl<M: Clone> Keyed<'_, M> {
    /// Presses what is inside, as the mouse would.
    #[allow(clippy::too_many_arguments)]
    fn click(&mut self, tree: &mut Tree, layout: Layout<'_>, at: mouse::Cursor, r: &iced::Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, M>, viewport: &Rectangle) {
        for e in [mouse::Event::ButtonPressed(mouse::Button::Left), mouse::Event::ButtonReleased(mouse::Button::Left)] {
            let _ = self.inner.as_widget_mut().on_event(&mut tree.children[0], Event::Mouse(e), layout, at, r, clipboard, shell, viewport);
        }
        shell.invalidate_widgets();
        shell.request_redraw(iced::window::RedrawRequest::NextFrame);
    }
}

impl<M: Clone> Widget<M, Theme, iced::Renderer> for Keyed<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }
    fn diff(&self, tree: &mut Tree) {
        if matches!(self.how, How::Off) {
            tree.state.downcast_mut::<State>().unfocus();
        }
        tree.diff_children(std::slice::from_ref(&self.inner));
    }
    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.inner.as_widget().size_hint()
    }
    fn layout(&self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        self.inner.as_widget().layout(&mut tree.children[0], r, limits)
    }
    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, operation: &mut dyn Operation) {
        if !matches!(self.how, How::Off) {
            let state = tree.state.downcast_mut::<State>();
            operation.container(None, layout.bounds(), &mut |o| o.focusable(state, None));
        }
        self.inner.as_widget().operate(&mut tree.children[0], layout, r, operation);
    }
    fn on_event(&mut self, tree: &mut Tree, event: Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &iced::Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, M>, viewport: &Rectangle) -> event::Status {
        let middle = mouse::Cursor::Available(layout.bounds().center());
        let state = tree.state.downcast_mut::<State>();
        match &event {
            // The mouse takes over: no ring any more.
            Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Touch(iced::touch::Event::FingerPressed { .. }) => {
                let here = matches!(self.how, How::Type(_)) && (cursor.is_over(layout.bounds()) || state.open && state.on);
                (state.on, state.down, state.open) = (here, false, here);
            }
            _ if matches!(self.how, How::Type(_)) && state.on != state.open => {
                (state.open, state.used) = (state.on, false);
                let at = if state.on { middle } else { mouse::Cursor::Unavailable };
                self.click(tree, layout, at, r, clipboard, shell, viewport);
                if let How::Type(moved) = &self.how {
                    shell.publish(moved.clone());
                }
                if matches!(&event, Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(Named::Tab | Named::Enter), .. })) {
                    return event::Status::Ignored;
                }
            }
            Event::Keyboard(k) if state.on => {
                let (key, pressed) = match k {
                    keyboard::Event::KeyPressed { key, .. } => (key, true),
                    keyboard::Event::KeyReleased { key, .. } => (key, false),
                    _ => return event::Status::Ignored,
                };
                match (&self.how, key) {
                    (How::Press, Key::Named(Named::Enter | Named::Space)) => {
                        if pressed {
                            state.down = true;
                        } else if std::mem::take(&mut state.down) {
                            self.click(tree, layout, middle, r, clipboard, shell, viewport);
                        }
                        return event::Status::Captured;
                    }
                    (How::Turn(before, next), Key::Named(named)) => {
                        let m = match named {
                            Named::ArrowUp | Named::ArrowLeft => before,
                            Named::ArrowDown | Named::ArrowRight => next,
                            _ => return event::Status::Ignored,
                        };
                        if let Some(m) = m.clone().filter(|_| pressed) {
                            shell.publish(m);
                        }
                        return event::Status::Captured;
                    }
                    // iced's own goes through its list with Tab and never lets go,
                    // and Enter takes the first city there is.
                    (How::Type(_), Key::Named(Named::Tab)) => return event::Status::Ignored,
                    (How::Type(_), Key::Named(Named::Enter)) if !state.used => return event::Status::Ignored,
                    (How::Type(_), _) => state.used |= pressed,
                    _ => {}
                }
            }
            _ => {}
        }
        self.inner.as_widget_mut().on_event(&mut tree.children[0], event, layout, cursor, r, clipboard, shell, viewport)
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, r)
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &Theme, s: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        self.inner.as_widget().draw(&tree.children[0], r, theme, s, layout, cursor, viewport);
        // A box to type in has its own edge.
        if !tree.state.downcast_ref::<State>().on || matches!(self.how, How::Type(_)) {
            return;
        }
        // Around it, or inside its edge where a scrolling page would cut it off.
        let b = layout.bounds();
        let out = if b.x - RING < viewport.x || b.x + b.width + RING > viewport.x + viewport.width { 0.0 } else { RING };
        let bounds = Rectangle { x: b.x - out, y: b.y - out, width: b.width + 2.0 * out, height: b.height + 2.0 * out };
        r.fill_quad(renderer::Quad { bounds, border: Border { color: style::a2(), width: 2.0, radius: (self.round.max(4.0) + out).into() }, shadow: Shadow::default() }, Background::Color(Color::TRANSPARENT));
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, r: &iced::Renderer, translation: Vector) -> Option<overlay::Element<'b, M, Theme, iced::Renderer>> {
        self.inner.as_widget_mut().overlay(&mut tree.children[0], layout, r, translation)
    }
}

/// From a thing to the ring round it, the ring's own two pixels with it.
const RING: f32 = 4.0;

/// Tab went to the next, or back to the one before: bring it into sight.
pub fn go<M: Send + 'static>(back: bool) -> Task<M> {
    operate(walk(back))
}
fn walk<M: Send + 'static>(back: bool) -> Box<dyn Operation<M>> {
    Box::new(step(back, false))
}
fn step<M: Send + 'static>(back: bool, again: bool) -> Steps<M> {
    Steps(if back { Box::new(operation::focusable::focus_previous::<M>()) } else { Box::new(operation::focusable::focus_next::<M>()) }, back, again)
}

/// The keyboard is on nothing any more.
pub fn leave<M: Send + 'static>() -> Task<M> {
    operate(operation::focusable::focus(Id::new("nothing has this name")))
}

/// Tells of Tab, for a window's subscription.
pub fn tabs<M: Send + 'static>(say: fn(bool) -> M) -> Subscription<M> {
    Subscription::batch([keyboard::on_key_press(|key, mods| (key == Key::Named(Named::Tab)).then_some(mods.shift()))]).map(say)
}

/// A walk, and then the scrolling after it.
struct Steps<M>(Box<dyn Operation<M>>, bool, bool);
impl<M: Send + 'static> Operation<M> for Steps<M> {
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle, inside: &mut dyn FnMut(&mut dyn Operation<M>)) {
        self.0.container(id, bounds, inside);
    }
    fn focusable(&mut self, state: &mut dyn Focusable, id: Option<&Id>) {
        self.0.focusable(state, id);
    }
    fn finish(&self) -> Outcome<M> {
        match self.0.finish() {
            Outcome::Chain(next) => Outcome::Chain(Box::new(Steps(next, self.1, self.2))),
            // After the last one iced stops at nothing: on to the first.
            _ => Outcome::Chain(Box::new(Sight { round: (!self.2).then_some(self.1), ..Default::default() })),
        }
    }
}

/// A scrolling part: its number, its place, all that is in it, and how far it is scrolled.
type Part = (usize, Rectangle, Rectangle, Vector);

/// Finds what has the keyboard, then scrolls the part it is in.
#[derive(Default)]
struct Sight {
    parts: usize,
    /// Said just before its container is.
    next: Option<Part>,
    inside: Option<Part>,
    near: Rectangle,
    found: Option<(Rectangle, Part)>,
    /// Something has the keyboard.
    any: bool,
    /// If nothing has it, go on once more, this way.
    round: Option<bool>,
    /// The second time round: which part, and by how much.
    by: Option<(usize, f32)>,
}

impl<M: Send + 'static> Operation<M> for Sight {
    fn container(&mut self, _: Option<&Id>, bounds: Rectangle, inside: &mut dyn FnMut(&mut dyn Operation<M>)) {
        let (part, near) = (self.inside, self.near);
        self.inside = self.next.take().or(part);
        self.near = bounds;
        inside(self);
        (self.inside, self.near) = (part, near);
    }
    fn scrollable(&mut self, state: &mut dyn Scrollable, _: Option<&Id>, bounds: Rectangle, content: Rectangle, moved: Vector) {
        if let Some((_, by)) = self.by.filter(|b| b.0 == self.parts) {
            state.scroll_by(AbsoluteOffset { x: 0.0, y: by }, bounds, content);
        }
        self.next = Some((self.parts, bounds, content, moved));
        self.parts += 1;
    }
    fn focusable(&mut self, state: &mut dyn Focusable, _: Option<&Id>) {
        if state.is_focused() {
            self.any = true;
            self.found = self.inside.map(|p| (self.near, p));
        }
    }
    fn finish(&self) -> Outcome<M> {
        const ROOM: f32 = 24.0;
        if self.by.is_some() {
            return Outcome::None;
        }
        if let Some(back) = self.round.filter(|_| !self.any) {
            return Outcome::Chain(Box::new(step(back, true)));
        }
        let Some((at, (n, view, _, moved))) = self.found else { return Outcome::None };
        let (top, low) = (at.y - moved.y - ROOM, at.y + at.height - moved.y + ROOM);
        let by = if top < view.y || at.height + 2.0 * ROOM > view.height { top - view.y } else { (low - view.y - view.height).max(0.0) };
        if by == 0.0 { Outcome::None } else { Outcome::Chain(Box::new(Sight { by: Some((n, by)), ..Default::default() })) }
    }
}

/// Where the keyboard is after so many Tabs, and whether that shows, for the
/// checks of a window.
#[cfg(test)]
pub fn stops<M: Clone + Send + 'static>(name: &str, size: Size, view: Element<'_, M>) -> (usize, Vec<String>) {
    #[derive(Default)]
    struct Where(Sight, Option<(Rectangle, bool)>);
    impl Operation<()> for Where {
        fn container(&mut self, _: Option<&Id>, bounds: Rectangle, inside: &mut dyn FnMut(&mut dyn Operation<()>)) {
            let (part, near) = (self.0.inside, self.0.near);
            self.0.inside = self.0.next.take().or(part);
            self.0.near = bounds;
            inside(self);
            (self.0.inside, self.0.near) = (part, near);
        }
        fn scrollable(&mut self, _: &mut dyn Scrollable, _: Option<&Id>, bounds: Rectangle, content: Rectangle, moved: Vector) {
            self.0.next = Some((0, bounds, content, moved));
        }
        fn focusable(&mut self, state: &mut dyn Focusable, _: Option<&Id>) {
            if state.is_focused() {
                let b = self.0.near;
                let shown = self.0.inside.is_none_or(|(_, view, _, moved)| {
                    let top = b.y - moved.y;
                    top >= view.y - 1.0 && top + b.height.min(view.height - 30.0) <= view.y + view.height + 1.0
                });
                self.1 = Some((b, shown));
            }
        }
    }
    use iced_runtime::user_interface::{Cache, UserInterface};
    let mut r = crate::looks::renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut r);
    let (mut out, mut seen) = (Vec::new(), Vec::new());
    for _ in 0..400 {
        let mut o: Box<dyn Operation<()>> = walk(false);
        loop {
            ui.operate(&r, o.as_mut());
            match o.finish() {
                Outcome::Chain(next) => o = next,
                _ => break,
            }
        }
        let mut w = Where::default();
        ui.operate(&r, &mut w);
        let Some((b, shown)) = w.1 else { break };
        if seen.first() == Some(&b) {
            break;
        }
        if !shown {
            out.push(format!("{name} at {:.0} by {:.0}: Tab goes to something out of sight, {b:?}", size.width, size.height));
        }
        seen.push(b);
    }
    if let Some(dir) = std::env::var_os("RINGS") {
        // A picture with the ring where the third Tab goes.
        let _ = std::fs::create_dir_all(&dir);
        for _ in 0..3 {
            let mut o: Box<dyn Operation<()>> = walk(false);
            loop {
                ui.operate(&r, o.as_mut());
                match o.finish() {
                    Outcome::Chain(next) => o = next,
                    _ => break,
                }
            }
        }
        crate::looks::picture(&mut ui, &mut r, size, &std::path::Path::new(&dir).join(format!("{}-{:.0}.png", name.replace(['/', ' '], "_"), size.width)));
    }
    (seen.len(), out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_runtime::user_interface::{Cache, UserInterface};

    fn key(named: Named, down: bool) -> Event {
        let (key, location, modifiers) = (Key::Named(named), keyboard::Location::Standard, keyboard::Modifiers::default());
        let physical_key = keyboard::key::Physical::Code(keyboard::key::Code::Enter);
        Event::Keyboard(if down {
            keyboard::Event::KeyPressed { modified_key: key.clone(), key, physical_key, location, modifiers, text: None }
        } else {
            keyboard::Event::KeyReleased { key, location, modifiers }
        })
    }

    /// Tab, then Enter: once for each press, however long it is held, and
    /// nothing once the mouse has been used or for what can't be pressed.
    #[test]
    fn enter_presses_once() {
        let mut r = crate::looks::renderer();
        let size = Size::new(400.0, 300.0);
        let view: Element<u8> = iced::widget::column![button("off"), button("one").on_press(1), press(iced::widget::toggler(false).on_toggle(|_| 2)), turn("list", Some(3), Some(4))].into();
        let mut ui = UserInterface::build(view, size, Cache::default(), &mut r);
        let mut clip = iced::advanced::clipboard::Null;
        let mut tab = |ui: &mut UserInterface<u8, Theme, iced::Renderer>, r: &iced::Renderer| {
            let mut o: Box<dyn Operation<()>> = walk(false);
            loop {
                ui.operate(r, o.as_mut());
                let Outcome::Chain(next) = o.finish() else { break };
                o = next;
            }
        };
        let mut said = Vec::new();
        let mut send = |ui: &mut UserInterface<u8, Theme, iced::Renderer>, r: &mut iced::Renderer, e: &[Event]| {
            let _ = ui.update(e, mouse::Cursor::Unavailable, r, &mut clip, &mut said);
            std::mem::take(&mut said)
        };
        let enter = [key(Named::Enter, true), key(Named::Enter, true), key(Named::Enter, true), key(Named::Enter, false)];
        assert!(send(&mut ui, &mut r, &enter).is_empty(), "nothing has the keyboard yet");
        tab(&mut ui, &r);
        assert_eq!(send(&mut ui, &mut r, &enter), [1]);
        tab(&mut ui, &r);
        assert_eq!(send(&mut ui, &mut r, &[key(Named::Space, true), key(Named::Space, false)]), [2]);
        tab(&mut ui, &r);
        assert_eq!(send(&mut ui, &mut r, &[key(Named::ArrowDown, true), key(Named::ArrowUp, true)]), [4, 3]);
        tab(&mut ui, &r);
        assert_eq!(send(&mut ui, &mut r, &enter), [1], "after the last comes the first");
        tab(&mut ui, &r);
        tab(&mut ui, &r);
        assert!(send(&mut ui, &mut r, &[Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)), key(Named::ArrowDown, true)]).is_empty());
    }
}
