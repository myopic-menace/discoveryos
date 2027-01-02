//! Getting around without a mouse, where COSMIC leaves gaps: a page scrolls
//! along to what Tab goes to, and the arrows walk through an open menu.

use super::Msg;
use cosmic::iced::advanced::widget::operation::{Focusable, Outcome, Scrollable};
use cosmic::iced::advanced::widget::{operate, Operation};
use cosmic::iced::widget::scrollable::AbsoluteOffset;
use cosmic::iced::{Rectangle, Task, Vector};
use cosmic::widget::Id;

/// The part the arrows walk through: an open menu, or what a search found.
pub const MENU: &str = "menu";

/// Scrolls so that what has the keyboard can be seen.
#[derive(Default)]
pub struct Show {
    at: Option<Rectangle>,
    /// What was found outside of the scrolling part it is in at the moment.
    outside: Vec<Option<Rectangle>>,
}

impl<T: 'static> Operation<T> for Show {
    fn traverse(&mut self, go: &mut dyn FnMut(&mut dyn Operation<T>)) {
        go(self);
    }
    fn pre_operation(&mut self, _: Option<&Id>) {
        self.outside.push(self.at.take());
    }
    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.at = Some(bounds);
        }
    }
    /// Said by a scrolling part after everything in it.
    fn scrollable(&mut self, _: Option<&Id>, bounds: Rectangle, content: Rectangle, moved: Vector, state: &mut dyn Scrollable) {
        const ROOM: f32 = 24.0;
        let before = self.outside.pop().flatten();
        let at = self.at.take();
        self.at = before;
        if let Some(at) = at {
            let (top, low) = (at.y - moved.y - ROOM, at.y + at.height - moved.y + ROOM);
            let by = if top < bounds.y || at.height + 2.0 * ROOM > bounds.height { top - bounds.y } else { (low - bounds.y - bounds.height).max(0.0) };
            if by != 0.0 {
                state.scroll_by(AbsoluteOffset { x: 0.0, y: by }, bounds, content);
            }
            // The part around this one may have to scroll as well.
            let by = by.clamp(-moved.y, (content.height - bounds.height - moved.y).max(0.0));
            self.at = Some(at - moved - Vector::new(0.0, by));
        }
    }
}

pub fn show() -> Task<Msg> {
    operate(Show::default())
}

/// The next or the one before in the part called MENU, round and round.
pub struct Walk {
    down: bool,
    /// The one to go to, once they have been counted.
    to: Option<usize>,
    count: usize,
    on: Option<usize>,
    here: bool,
    inside: bool,
}

pub fn walking(down: bool) -> Walk {
    Walk { down, to: None, count: 0, on: None, here: false, inside: false }
}
pub fn walk(down: bool) -> Task<Msg> {
    operate(walking(down))
}

impl<T: 'static + Send> Operation<T> for Walk {
    fn traverse(&mut self, go: &mut dyn FnMut(&mut dyn Operation<T>)) {
        let before = self.inside;
        self.inside |= std::mem::take(&mut self.here);
        go(self);
        self.inside = before;
    }
    fn container(&mut self, id: Option<&Id>, _: Rectangle) {
        self.here = id == Some(&Id::new(MENU));
    }
    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        self.here = false;
        match (self.inside, self.to) {
            (true, None) => {
                if state.is_focused() {
                    self.on = Some(self.count);
                }
                self.count += 1;
            }
            (true, Some(to)) => {
                if self.count == to { state.focus() } else { state.unfocus() }
                self.count += 1;
            }
            (false, Some(_)) => state.unfocus(),
            (false, None) => {}
        }
    }
    fn finish(&self) -> Outcome<T> {
        match self.to {
            None if self.count == 0 => Outcome::None,
            None => {
                let to = match (self.on, self.down) {
                    (None, true) => 0,
                    (None, false) => self.count - 1,
                    (Some(n), true) => (n + 1) % self.count,
                    (Some(n), false) => (n + self.count - 1) % self.count,
                };
                Outcome::Chain(Box::new(Walk { to: Some(to), ..walking(self.down) }))
            }
            Some(_) => Outcome::Chain(Box::new(Show::default())),
        }
    }
}
