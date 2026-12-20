//! The night-sky header: stars and the horizon line that carries the steps,
//! with a four-pointed star marking the current one.

use crate::style::{self, soft, MUTED, a2, ROSE, TEAL, TEXT, TEXT2, a3, VOID};
use iced::Radians;
use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, gradient, Frame, Geometry, Path, Stroke, Style};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

pub const STOPS: [&str; 8] = ["Welcome", "Keyboard", "Region", "Drive", "Account", "Use cases", "Apps", "Install"];

pub struct Sky {
    /// Index of the current stop.
    pub stop: usize,
    /// All stops reached (the finished screen).
    pub complete: bool,
    /// 0..1, how strongly the horizon glows.
    pub glow: f32,
}

/// Small deterministic generator so the sky is the same on every redraw.
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f32) / 4_294_967_296.0
    }
}

fn four_point_star(c: Point, r: f32) -> Path {
    // Four long points with pinched sides.
    let k = r * 0.16;
    Path::new(|b| {
        b.move_to(Point::new(c.x, c.y - r));
        b.quadratic_curve_to(Point::new(c.x + k, c.y - k), Point::new(c.x + r, c.y));
        b.quadratic_curve_to(Point::new(c.x + k, c.y + k), Point::new(c.x, c.y + r));
        b.quadratic_curve_to(Point::new(c.x - k, c.y + k), Point::new(c.x - r, c.y));
        b.quadratic_curve_to(Point::new(c.x - k, c.y - k), Point::new(c.x, c.y - r));
        b.close();
    })
}

impl<Message> canvas::Program<Message> for Sky {
    type State = crate::fx::Kept;

    fn draw(&self, kept: &crate::fx::Kept, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let key = crate::fx::key_of((self.stop, self.complete, self.glow.to_bits(), style::pal().id));
        vec![kept.draw(renderer, bounds.size(), key, |f| self.paint(f, bounds))]
    }
}

impl Sky {
    fn paint(&self, f: &mut Frame, bounds: Rectangle) {
        let (w, h) = (bounds.width, bounds.height);

        // Sky gradient, darkest at the top.
        let sky = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h))
            .add_stop(0.0, Color::from_rgb8(0x0B, 0x12, 0x20))
            .add_stop(0.55, VOID)
            .add_stop(1.0, Color::from_rgb8(0x1A, 0x24, 0x40));
        f.fill_rectangle(Point::ORIGIN, Size::new(w, h), sky);

        // A few stars, kept clear of the logo and of the step line.
        let floor = (h - 62.0).max(20.0);
        let mut r = Rng(20_261_202);
        for _ in 0..((w / 16.0) as usize) {
            let x = r.next() * w;
            let y = 6.0 + r.next().powf(1.4) * (floor - 6.0);
            let rad = r.next() * 0.8 + 0.3;
            let a = 0.25 + r.next() * 0.5;
            if x < 250.0 && y < 52.0 {
                continue;
            }
            f.fill(&Path::circle(Point::new(x, y), rad), style::alpha(TEXT, a));
        }

        // The path of steps.
        let left = 22.0;
        let right = w - 22.0;
        let line_y = h - 34.0;
        let span = right - left;
        let n = STOPS.len() as f32;
        let at = |i: usize| left + span * (i as f32 + 0.5) / n;
        let here = at(self.stop);

        // Glow above the horizon, growing as the install progresses.
        if self.glow > 0.01 {
            for (k, alpha) in [(1.0f32, 0.05f32), (0.66, 0.07), (0.38, 0.09)] {
                let rx = span * 0.32 * k;
                let ry = 34.0 * k;
                let glow = Path::new(|b| {
                    b.move_to(Point::new(w / 2.0 - rx, line_y));
                    b.bezier_curve_to(
                        Point::new(w / 2.0 - rx * 0.6, line_y - ry * 2.0),
                        Point::new(w / 2.0 + rx * 0.6, line_y - ry * 2.0),
                        Point::new(w / 2.0 + rx, line_y),
                    );
                    b.close();
                });
                f.fill(&glow, style::alpha(soft(), alpha * self.glow));
            }
        }

        f.stroke(
            &Path::line(Point::new(left, line_y), Point::new(right, line_y)),
            Stroke { style: Style::Solid(style::alpha(TEXT2, 0.18)), width: 2.0, ..Stroke::default() },
        );
        let travelled = if self.complete { right } else { here };
        let aurora = gradient::Linear::new(Point::new(left, 0.0), Point::new(right, 0.0))
            .add_stop(0.0, TEAL)
            .add_stop(0.25, soft())
            .add_stop(0.5, a2())
            .add_stop(0.75, a3())
            .add_stop(1.0, ROSE);
        f.stroke(
            &Path::line(Point::new(left, line_y), Point::new(travelled, line_y)),
            Stroke { style: Style::Gradient(aurora.into()), width: 2.0, ..Stroke::default() },
        );

        let narrow = w < 560.0;
        for (i, name) in STOPS.iter().enumerate() {
            let x = at(i);
            let done = self.complete || i < self.stop;
            let current = !self.complete && i == self.stop;
            if !current {
                let dot = Path::circle(Point::new(x, line_y), 5.0);
                if done {
                    f.fill(&dot, soft());
                } else {
                    f.fill(&dot, VOID);
                    f.stroke(&dot, Stroke { style: Style::Solid(style::alpha(TEXT2, 0.4)), width: 2.0, ..Stroke::default() });
                }
            }
            if narrow && !current {
                continue;
            }
            f.fill_text(canvas::Text {
                content: (*name).to_string(),
                position: Point::new(x, line_y + 12.0),
                color: if current { TEXT } else if done { TEXT2 } else { MUTED },
                size: 13.0.into(),
                font: if current { style::BOLD } else { style::BODY },
                horizontal_alignment: Horizontal::Center,
                vertical_alignment: Vertical::Top,
                ..canvas::Text::default()
            });
        }
        if !self.complete {
            // A four-pointed star rides the line, with a soft glow around it.
            let c = Point::new(here, line_y);
            for (rad, a) in [(16.0, 0.07), (12.0, 0.11), (8.0, 0.16)] {
                f.fill(&Path::circle(c, rad), style::alpha(soft(), a));
            }
            f.fill(&four_point_star(c, 12.5), TEXT);
        }

        draw_brand(f, 22.0, 14.0);
    }
}

/// The Orbit logo (an open ring, a satellite in its gap, a solid core) and
/// the wordmark, with the logo's top left at (bx, by). Geometry and colours
/// follow Brand/Logo.md, using the heavier strokes it gives for small sizes.
fn draw_brand(f: &mut Frame, bx: f32, by: f32) {
    let size = 30.0;
    let u = size / 200.0;
    let at_logo = |x: f32, y: f32| Point::new(bx + x * u, by + y * u);
    let logo = gradient::Linear::new(at_logo(40.0, 40.0), at_logo(160.0, 160.0)).add_stop(0.0, TEAL).add_stop(0.5, a2()).add_stop(1.0, a3());
    let orbit = Path::new(|b| {
        b.arc(canvas::path::Arc { center: at_logo(100.0, 100.0), radius: 70.0 * u, start_angle: Radians(-23.0_f32.to_radians()), end_angle: Radians(293.0_f32.to_radians()) });
    });
    f.stroke(&orbit, Stroke { style: Style::Gradient(logo.into()), width: 18.0 * u, line_cap: canvas::LineCap::Round, ..Stroke::default() });
    f.fill(&Path::circle(at_logo(149.5, 50.5), 13.0 * u), logo);
    f.fill(&Path::circle(at_logo(100.0, 100.0), 30.0 * u), logo);

    let word_x = bx + size + 11.0;
    let word_y = by + size / 2.0;
    let word = |content: &str, x: f32, color: Color, font: iced::Font| canvas::Text {
        content: content.to_string(),
        position: Point::new(x, word_y),
        color,
        size: 18.0.into(),
        font,
        horizontal_alignment: Horizontal::Left,
        vertical_alignment: Vertical::Center,
        ..canvas::Text::default()
    };
    f.fill_text(word("Discovery", word_x, style::WORDMARK, style::WORD));
    let advance = crate::textimg::text_width(crate::textimg::SPACE_GROTESK_MEDIUM, "Discovery", 18.0);
    f.fill_text(word("OS", word_x + advance, a2(), style::WORD_LIGHT));
}

/// The logo and wordmark alone, for the top of the side steps (5.114).
pub struct Brand;

impl<Message> canvas::Program<Message> for Brand {
    type State = crate::fx::Kept;

    fn draw(&self, kept: &crate::fx::Kept, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let key = crate::fx::key_of(style::pal().id);
        vec![kept.draw(renderer, bounds.size(), key, |f| self.paint(f, bounds))]
    }
}

impl Brand {
    fn paint(&self, f: &mut Frame, bounds: Rectangle) {
        draw_brand(f, 4.0, (bounds.height - 30.0) / 2.0);
    }
}

/// How far the installation is: the aurora round a faint track, the
/// percentage in the middle (Skyglass, 5.114).
pub struct ProgressRing {
    /// 0 to 100.
    pub pct: f32,
}

impl<Message> canvas::Program<Message> for ProgressRing {
    type State = crate::fx::Kept;

    fn draw(&self, kept: &crate::fx::Kept, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let key = crate::fx::key_of((self.pct.to_bits(), style::pal().id));
        vec![kept.draw(renderer, bounds.size(), key, |f| self.paint(f, bounds))]
    }
}

impl ProgressRing {
    fn paint(&self, f: &mut Frame, bounds: Rectangle) {
        let d = bounds.width.min(bounds.height);
        let c = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let w = (d / 12.0).max(8.0);
        let r = d / 2.0 - w / 2.0 - 3.0;
        f.stroke(&Path::circle(c, r), Stroke { style: Style::Solid(style::TRACK), width: w, ..Stroke::default() });
        let k = (self.pct / 100.0).clamp(0.0, 1.0);
        if k > 0.0 {
            let start = -std::f32::consts::FRAC_PI_2;
            let arc = Path::new(|b| b.arc(canvas::path::Arc { center: c, radius: r, start_angle: Radians(start), end_angle: Radians(start + k * std::f32::consts::TAU) }));
            let g = gradient::Linear::new(Point::new(c.x - r, c.y + r), Point::new(c.x + r, c.y - r)).add_stop(0.0, style::a1()).add_stop(0.5, a2()).add_stop(1.0, a3());
            f.stroke(&arc, Stroke { style: Style::Gradient(g.into()), width: w, line_cap: canvas::LineCap::Round, ..Stroke::default() });
        }
        f.fill_text(canvas::Text {
            content: format!("{:.0}%", self.pct.floor()),
            position: c,
            color: TEXT,
            size: (d * 0.19).into(),
            font: style::LIGHT,
            horizontal_alignment: Horizontal::Center,
            vertical_alignment: Vertical::Center,
            ..canvas::Text::default()
        });
    }
}

/// A green check mark in a ring, for the finished screen.
pub struct Check;

impl<Message> canvas::Program<Message> for Check {
    type State = crate::fx::Kept;

    fn draw(&self, kept: &crate::fx::Kept, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let key = 0;
        vec![kept.draw(renderer, bounds.size(), key, |f| self.paint(f, bounds))]
    }
}

impl Check {
    fn paint(&self, f: &mut Frame, bounds: Rectangle) {
        let c = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let r = bounds.width.min(bounds.height) / 2.0 - 2.0;
        let stroke = |w: f32| Stroke {
            style: Style::Solid(style::GREEN),
            width: w,
            line_cap: canvas::LineCap::Round,
            line_join: canvas::LineJoin::Round,
            ..Stroke::default()
        };
        f.stroke(&Path::circle(c, r), stroke(2.5));
        let mark = Path::new(|b| {
            b.move_to(Point::new(c.x - r * 0.44, c.y + r * 0.04));
            b.line_to(Point::new(c.x - r * 0.12, c.y + r * 0.36));
            b.line_to(Point::new(c.x + r * 0.48, c.y - r * 0.32));
        });
        f.stroke(&mark, stroke(3.2));
    }
}
