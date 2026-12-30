//! A line over days, with a scale, a goal and the value under the mouse.

use chrono::{Days, Local, NaiveDate};
use cosmic::app::Task;
use cosmic::iced::widget::canvas::{self, Canvas, Frame, Geometry, Path, Stroke, Text};
use cosmic::iced::{Color, Length, Pixels, Point, Rectangle, Subscription, alignment, mouse};
use cosmic::widget::{button, column, row, settings, text, text_input};
use cosmic::{Element, Renderer, Theme, theme};
use serde::{Deserialize, Serialize};

pub const ID: &str = "org.example.Steps";
pub const TITLE: &str = "Steps";

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Day {
    pub day: NaiveDate,
    pub steps: f32,
}

pub struct App {
    days: Vec<Day>,
    steps: String,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Steps(String),
    Add,
}

impl App {
    pub fn new() -> App {
        App { days: crate::saved("days.json"), steps: String::new() }
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Steps(words) => self.steps = words,
            Msg::Add => {
                if let Ok(n) = self.steps.trim().replace(',', "").parse::<u32>() {
                    let today = Local::now().date_naive(); // the person's day, not UTC's
                    match self.days.iter_mut().find(|d| d.day == today) {
                        Some(d) => d.steps += n as f32,
                        None => self.days.push(Day { day: today, steps: n as f32 }),
                    }
                    self.steps.clear();
                    crate::save("days.json", &self.days);
                }
            }
        }
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        Subscription::none()
    }

    // <part>
    pub fn view(&self) -> Element<'_, Msg> {
        let s = theme::spacing();
        let today = Local::now().date_naive();
        // The last 14 days, oldest first; a day without an entry is 0.
        let points: Vec<(String, f32)> = (0..14u64)
            .rev()
            .filter_map(|back| today.checked_sub_days(Days::new(back)))
            .map(|d| (d.format("%b %-d").to_string(), self.days.iter().find(|x| x.day == d).map_or(0.0, |x| x.steps)))
            .collect();
        let sum: f32 = points.iter().map(|p| p.1).sum();
        let form = row::with_capacity(2)
            .push(text_input("Steps walked", &self.steps).on_input(Msg::Steps).on_submit(|_| Msg::Add))
            .push(button::suggested("Add").on_press(Msg::Add))
            .spacing(s.space_s);
        let chart = Canvas::new(Chart { points, goal: 8000.0 }).width(Length::Fill).height(Length::Fixed(260.0));
        column::with_capacity(3)
            .push(form)
            .push(settings::section().title("Two weeks").add(chart))
            .push(text::body(format!("{sum:.0} steps in two weeks")))
            .spacing(s.space_m)
            .padding(s.space_m)
            .into()
    }
}

struct Chart {
    points: Vec<(String, f32)>,
    goal: f32,
}

/// A round number at or above `n`, for the top of the scale: 1, 2 or 5 and zeros.
fn round_up(n: f32) -> f32 {
    let ten = 10f32.powf(n.max(1.0).log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|k| *k >= n).unwrap_or(n)
}

impl canvas::Program<Msg, Theme, Renderer> for Chart {
    type State = ();

    /// Draw again when the mouse moves over it.
    fn update(&self, _: &mut (), event: &canvas::Event, area: Rectangle, mouse: mouse::Cursor) -> Option<canvas::Action<Msg>> {
        matches!(event, canvas::Event::Mouse(mouse::Event::CursorMoved { .. })).then_some(())?;
        mouse.position_in(area).map(|_| canvas::Action::request_redraw())
    }

    fn draw(&self, _: &(), renderer: &Renderer, theme: &Theme, area: Rectangle, mouse: mouse::Cursor) -> Vec<Geometry<Renderer>> {
        let mut f = Frame::new(renderer, area.size());
        let c = theme.cosmic();
        let (line, ink, good): (Color, Color, Color) = (c.accent_color().into(), c.on_bg_color().into(), c.success_color().into());
        let faint = Color { a: 0.15, ..ink };
        let (left, right, top, bottom) = (52.0, area.width - 16.0, 16.0, area.height - 28.0);
        let most = round_up(self.points.iter().map(|p| p.1).fold(self.goal, f32::max));
        let n = self.points.len();
        let at = |i: usize, v: f32| Point::new(left + (right - left) * i as f32 / (n.max(2) - 1) as f32, bottom - (bottom - top) * v / most);
        let mut words = |s: String, at: Point, x: alignment::Horizontal, y: alignment::Vertical| {
            f.fill_text(Text { content: s, position: at, color: ink, size: Pixels(12.0), align_x: x.into(), align_y: y, ..Text::default() });
        };
        use alignment::{Horizontal as H, Vertical as V};
        for k in 0..=2 {
            let v = most * k as f32 / 2.0;
            words(format!("{v:.0}"), Point::new(left - 8.0, at(0, v).y), H::Right, V::Center);
        }
        for (i, (day, _)) in self.points.iter().enumerate().rev().step_by(n.div_ceil(5).max(1)) {
            words(day.clone(), Point::new(at(i, 0.0).x, bottom + 8.0), if i + 1 == n { H::Right } else { H::Center }, V::Top);
        }
        // The point nearest to the mouse says what it is.
        if let Some(m) = mouse.position_in(area)
            && let Some((i, (day, v))) = self.points.iter().enumerate().min_by(|a, b| (at(a.0, 0.0).x - m.x).abs().total_cmp(&(at(b.0, 0.0).x - m.x).abs()))
        {
            words(format!("{day}: {v:.0}"), Point::new(at(i, 0.0).x.clamp(left + 40.0, right - 40.0), 0.0), H::Center, V::Top);
        }
        for k in 0..=2 {
            let y = at(0, most * k as f32 / 2.0).y;
            f.stroke(&Path::line(Point::new(left, y), Point::new(right, y)), Stroke::default().with_color(faint));
        }
        f.stroke(&Path::line(at(0, self.goal), Point::new(right, at(0, self.goal).y)), Stroke::default().with_color(good));
        let path = Path::new(|p| {
            for (i, (_, v)) in self.points.iter().enumerate() {
                if i == 0 { p.move_to(at(i, *v)) } else { p.line_to(at(i, *v)) }
            }
        });
        f.stroke(&path, Stroke::default().with_color(line).with_width(2.5));
        for (i, (_, v)) in self.points.iter().enumerate() {
            f.fill(&Path::circle(at(i, *v), 3.5), line);
        }
        vec![f.into_geometry()]
    }
}
// </part>

impl crate::Extras for App {}
