//! Small line icons drawn on a canvas, on a 20 by 20 grid.

use iced::mouse;
use iced::widget::canvas::{self, path::Arc, Frame, Geometry, Path, Stroke, Style};
use iced::{Color, Point, Radians, Rectangle, Renderer, Size, Theme};
use std::f32::consts::PI;

pub struct Icon {
    /// A category id from the catalog, or "tick".
    pub kind: String,
    pub color: Color,
}

impl Icon {
    pub fn new(kind: &str, color: Color) -> Icon {
        Icon { kind: kind.to_string(), color }
    }
}

impl<Message> canvas::Program<Message> for Icon {
    type State = crate::fx::Kept;

    fn draw(&self, kept: &crate::fx::Kept, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let key = crate::fx::key_of((self.kind.as_str(), crate::fx::color_key(self.color)));
        vec![kept.draw(renderer, bounds.size(), key, |f| self.paint(f, bounds))]
    }
}

impl Icon {
    fn paint(&self, f: &mut Frame, bounds: Rectangle) {
        let u = bounds.width.min(bounds.height) / 20.0;
        let p = |x: f32, y: f32| Point::new(x * u, y * u);
        let pen = Stroke {
            style: Style::Solid(self.color),
            width: 1.75 * u,
            line_cap: canvas::LineCap::Round,
            line_join: canvas::LineJoin::Round,
            ..Stroke::default()
        };
        let poly = |pts: &[(f32, f32)], close: bool| {
            Path::new(|b| {
                b.move_to(p(pts[0].0, pts[0].1));
                for q in &pts[1..] {
                    b.line_to(p(q.0, q.1));
                }
                if close {
                    b.close();
                }
            })
        };
        let mut draw = |path: Path| f.stroke(&path, pen);
        match self.kind.as_str() {
            "tick" => draw(poly(&[(4.2, 10.7), (8.0, 14.5), (15.8, 5.8)], false)),
            "web" => {
                draw(Path::circle(p(10.0, 10.0), 7.5 * u));
                draw(poly(&[(2.5, 10.0), (17.5, 10.0)], false));
                draw(Path::new(|b| {
                    b.move_to(p(10.0, 2.5));
                    b.bezier_curve_to(p(14.3, 6.0), p(14.3, 14.0), p(10.0, 17.5));
                    b.bezier_curve_to(p(5.7, 14.0), p(5.7, 6.0), p(10.0, 2.5));
                }));
            }
            "work" => {
                draw(Path::rounded_rectangle(p(3.0, 2.5), Size::new(14.0 * u, 15.0 * u), (2.0 * u).into()));
                draw(poly(&[(6.5, 7.0), (13.5, 7.0)], false));
                draw(poly(&[(6.5, 10.0), (13.5, 10.0)], false));
                draw(poly(&[(6.5, 13.0), (10.5, 13.0)], false));
            }
            "chat" => draw(poly(&[(3.0, 4.5), (17.0, 4.5), (17.0, 13.5), (9.0, 13.5), (5.0, 16.5), (5.0, 13.5), (3.0, 13.5)], true)),
            "media" => {
                draw(poly(&[(7.5, 15.0), (7.5, 4.5), (16.5, 2.5), (16.5, 13.0)], false));
                draw(Path::circle(p(5.5, 15.0), 2.0 * u));
                draw(Path::circle(p(14.5, 13.0), 2.0 * u));
            }
            "create" => {
                draw(poly(&[(13.5, 2.5), (17.5, 6.5), (8.5, 15.5), (4.5, 15.5), (4.5, 11.5)], true));
                draw(poly(&[(11.5, 4.5), (15.5, 8.5)], false));
            }
            "notes" => {
                draw(Path::rounded_rectangle(p(4.0, 8.5), Size::new(12.0 * u, 9.0 * u), (2.0 * u).into()));
                draw(Path::new(|b| {
                    b.move_to(p(7.0, 8.5));
                    b.line_to(p(7.0, 6.0));
                    b.arc(Arc { center: p(10.0, 6.0), radius: 3.0 * u, start_angle: Radians(PI), end_angle: Radians(2.0 * PI) });
                    b.line_to(p(13.0, 8.5));
                }));
            }
            "learn" => {
                draw(Path::new(|b| {
                    b.move_to(p(2.5, 4.5));
                    b.quadratic_curve_to(p(6.6, 3.3), p(10.0, 5.5));
                    b.quadratic_curve_to(p(13.4, 3.3), p(17.5, 4.5));
                    b.line_to(p(17.5, 15.5));
                    b.quadratic_curve_to(p(13.4, 14.3), p(10.0, 16.5));
                    b.quadratic_curve_to(p(6.6, 14.3), p(2.5, 15.5));
                    b.close();
                }));
                draw(poly(&[(10.0, 5.5), (10.0, 16.5)], false));
            }
            // "utils" and anything new: a folder.
            _ => draw(poly(
                &[(2.5, 5.5), (4.0, 4.0), (7.5, 4.0), (9.5, 6.0), (16.0, 6.0), (17.5, 7.5), (17.5, 15.0), (16.0, 16.5), (4.0, 16.5), (2.5, 15.0)],
                true,
            )),
        }
    }
}
