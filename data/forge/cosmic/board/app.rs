//! A game on a board: drawn on a canvas, played with the mouse or the keys.

use cosmic::app::Task;
use cosmic::iced::keyboard::{self, Key, key::Named};
use cosmic::iced::widget::canvas::{self, Canvas, Frame, Geometry, Path, Text};
use cosmic::iced::{Alignment, Color, Length, Pixels, Point, Rectangle, Size, Subscription, mouse};
use cosmic::widget::{button, column, container, row, space, text};
use cosmic::{Element, Renderer, Theme, theme};
use serde::{Deserialize, Serialize};

pub const ID: &str = "org.example.Fifteen";
pub const TITLE: &str = "Fifteen";

// <part>
/// The rules, without any drawing, so they can be tested. 0 is the gap.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Board {
    cells: [u8; 16],
    moves: u32,
}

impl Default for Board {
    fn default() -> Board {
        Board { cells: std::array::from_fn(|i| ((i + 1) % 16) as u8), moves: 0 }
    }
}

impl Board {
    fn gap(&self) -> usize {
        self.cells.iter().position(|c| *c == 0).unwrap_or(15)
    }
    fn won(&self) -> bool {
        self.cells == Board::default().cells
    }
    /// Push the tile at this place into the gap, if it is next to it.
    fn push(&mut self, i: usize) -> bool {
        let g = self.gap();
        let near = i < 16 && (i / 4 == g / 4 && i.abs_diff(g) == 1 || i.abs_diff(g) == 4);
        if near {
            self.cells.swap(i, g);
            self.moves += 1;
        }
        near
    }
    /// Mixed by real moves, so it can always be solved.
    fn mix(&mut self) {
        for _ in 0..400 {
            let near: Vec<usize> = (0..16).filter(|&i| self.clone().push(i)).collect();
            self.push(near[rand::random_range(0..near.len())]);
        }
        self.moves = 0;
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    New,
    Push(usize),
    Key(Named),
    Nothing,
}
// </part>

pub struct App {
    board: Board,
}

impl App {
    pub fn new() -> App {
        App { board: crate::saved("board.json") }
    }

    // <part>
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let g = self.board.gap();
        match msg {
            Msg::New => self.board.mix(),
            Msg::Push(i) => drop(self.board.push(i)),
            // An arrow moves a tile that way: the one on the other side of the gap.
            Msg::Key(Named::ArrowLeft) if g % 4 < 3 => drop(self.board.push(g + 1)),
            Msg::Key(Named::ArrowRight) if g % 4 > 0 => drop(self.board.push(g - 1)),
            Msg::Key(Named::ArrowUp) => drop(self.board.push(g + 4)),
            Msg::Key(Named::ArrowDown) if g > 3 => drop(self.board.push(g - 4)),
            _ => return Task::none(),
        }
        crate::save("board.json", &self.board);
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        keyboard::listen().map(|e| match e {
            keyboard::Event::KeyPressed { key: Key::Named(k), .. } => Msg::Key(k),
            _ => Msg::Nothing,
        })
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let s = theme::spacing();
        let words = if self.board.won() { "In order".to_string() } else { format!("{} moves", self.board.moves) };
        let top = row::with_capacity(3).push(text::title4(words)).push(space::horizontal()).push(button::suggested("New game").on_press(Msg::New)).align_y(Alignment::Center);
        let board = Canvas::new(Picture { board: &self.board }).width(Length::Fill).height(Length::Fill);
        container(column::with_capacity(2).push(top).push(board).spacing(s.space_s)).padding(s.space_m).into()
    }
}

struct Picture<'a> {
    board: &'a Board,
}

/// The side of one tile and the top left corner of the board: as big as fits, in the middle.
fn place(area: Size) -> (f32, Point) {
    let one = area.width.min(area.height) / 4.0;
    (one, Point::new((area.width - 4.0 * one) / 2.0, (area.height - 4.0 * one) / 2.0))
}

impl canvas::Program<Msg, Theme, Renderer> for Picture<'_> {
    type State = ();

    fn update(&self, _: &mut (), event: &canvas::Event, area: Rectangle, mouse: mouse::Cursor) -> Option<canvas::Action<Msg>> {
        let canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event else { return None };
        let (at, (one, corner)) = (mouse.position_in(area)?, place(area.size()));
        let (x, y) = (((at.x - corner.x) / one).floor(), ((at.y - corner.y) / one).floor());
        let inside = (0.0..4.0).contains(&x) && (0.0..4.0).contains(&y);
        inside.then(|| canvas::Action::publish(Msg::Push(y as usize * 4 + x as usize)).and_capture())
    }

    fn draw(&self, _: &(), renderer: &Renderer, theme: &Theme, area: Rectangle, _: mouse::Cursor) -> Vec<Geometry<Renderer>> {
        let mut f = Frame::new(renderer, area.size());
        let c = theme.cosmic();
        let (tile, ink): (Color, Color) = (c.accent_color().into(), c.on_accent_color().into());
        let (one, corner) = place(area.size());
        for (i, n) in self.board.cells.iter().enumerate().filter(|(_, n)| **n > 0) {
            let at = Point::new(corner.x + (i % 4) as f32 * one, corner.y + (i / 4) as f32 * one);
            f.fill(&Path::rounded_rectangle(Point::new(at.x + 3.0, at.y + 3.0), Size::new(one - 6.0, one - 6.0), (one / 10.0).into()), tile);
            f.fill_text(Text {
                content: n.to_string(),
                position: Point::new(at.x + one / 2.0, at.y + one / 2.0),
                color: ink,
                size: Pixels(one * 0.36),
                align_x: cosmic::iced::alignment::Horizontal::Center.into(),
                align_y: cosmic::iced::alignment::Vertical::Center,
                ..Text::default()
            });
        }
        vec![f.into_geometry()]
    }
}
// </part>

impl crate::Extras for App {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_neighbours_of_the_gap_move() {
        let mut b = Board::default();
        assert!(b.won() && !b.push(0) && !b.push(12));
        assert!(b.push(14) && b.cells[15] == 15 && b.moves == 1);
        // 11 and 12 are beside each other in the list, but on two lines.
        let mut edge = Board::default();
        assert!(edge.push(11) && !edge.push(12));
        b.mix();
        assert!(!b.won() && b.moves == 0);
    }
}
