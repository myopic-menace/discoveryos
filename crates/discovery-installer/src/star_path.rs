//! Star Path, behind the installer (5.123): the planet of Ground Control's
//! Home (`art.rs`) at night. A bright star travels along its edge as the
//! install goes on and lights the edge behind it, and when it is done the sun
//! comes up: the picture Home opens with. Ev's pick, after the four-pointed
//! star of the very first installer.
//!
//! It is made of three still pictures of the same view
//! (`tools/make-sunrise.py`): the night, the edge lit (mixed in behind the
//! star only) and Sunrise. Nothing moves except while the star goes to its
//! next place.

use crate::art::{self, cover, picture, smooth, Pixels, H, SUN, W};
use crate::{fx, style};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Tree};
use iced::advanced::{image::Renderer as _, mouse, renderer, Renderer as _, Widget};
use iced::widget::image::Handle;
use iced::{Color, Element, Length, Point, Rectangle, Size};
use std::cell::RefCell;
use std::sync::LazyLock;
use std::time::Instant;

static NIGHT: LazyLock<Option<Pixels>> = LazyLock::new(|| art::read(include_bytes!("../../../assets/space/night.png")));
static PATH: LazyLock<Option<Pixels>> = LazyLock::new(|| art::read(include_bytes!("../../../assets/space/path.png")));

/// Gets the pictures ready away from the window, so opening it does not wait.
pub fn prepare() {
    std::thread::spawn(|| {
        LazyLock::force(&NIGHT);
        LazyLock::force(&PATH);
        LazyLock::force(&art::SUNRISE);
    });
}

/// The planet, in the art's own units.
const CENTER: Point = Point::new(900.0, 2000.0);
const RADIUS: f32 = 1500.0;
/// How long the star takes to its next place, in seconds.
const TRAVEL: f32 = 1.4;
/// Half the star picture's width.
const STAR: f32 = 60.0;

/// The height of the planet's edge at `x`.
fn edge(x: f32) -> f32 {
    CENTER.y - (RADIUS * RADIUS - (x - CENTER.x).powi(2)).max(0.0).sqrt()
}

/// How much of the lit edge shows at `x` with the star at `star`: brightest
/// just behind it, fainter further back, and gone a little ahead of it.
fn lit(x: f32, star: f32) -> f32 {
    (0.36 + 0.64 * (-(star - x).max(0.0) / 265.0).exp()) * (1.0 - smooth(star - 190.0, star + 57.0, x))
}

/// The view with the star at `star`: the night, with the edge lit as far as
/// `lit` says in each column.
fn view(night: &Pixels, path: &Pixels, star: f32) -> Handle {
    let (w, h) = (night.0, night.1);
    let share: Vec<u32> = (0..w).map(|x| (lit((x as f32 + 0.5) * W / w as f32, star) * 256.0) as u32).collect();
    let mut out = vec![255u8; w * h * 4];
    for ((to, a), b) in out.chunks_exact_mut(w * 4).zip(night.2.chunks_exact(w * 3)).zip(path.2.chunks_exact(w * 3)) {
        for (((to, a), b), k) in to.chunks_exact_mut(4).zip(a.chunks_exact(3)).zip(b.chunks_exact(3)).zip(&share) {
            for c in 0..3 {
                to[c] = ((a[c] as u32 * (256 - k) + b[c] as u32 * k + 128) >> 8) as u8;
            }
        }
    }
    Handle::from_rgba(w as u32, h as u32, out)
}

/// The star: four long points with pinched sides, in a soft glow.
static STAR_PICTURE: LazyLock<Handle> = LazyLock::new(|| {
    let n = (STAR * 4.0) as usize;
    let mut out = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = ((x as f32 + 0.5) / 2.0 - STAR, (y as f32 + 0.5) / 2.0 - STAR);
            let d = (dx * dx + dy * dy).sqrt();
            let shape = 1.0 - smooth(12.5, 14.5, (dx.abs().sqrt() + dy.abs().sqrt()).powi(2));
            let core = shape.max(1.0 - smooth(2.2, 3.6, d));
            let glow = (0.34 * (-d / 7.0).exp() + 0.16 * (-d / 20.0).exp()) * (1.0 - smooth(STAR * 0.6, STAR, d));
            let a = core + glow * (1.0 - core);
            let tint = style::mix(style::a2(), Color::WHITE, 0.35 + 0.65 * core);
            out.extend([tint.r, tint.g, tint.b, a].map(|v| (v * 255.0).round() as u8));
        }
    }
    Handle::from_rgba(n as u32, n as u32, out)
});

/// Where things are: the star along its path (0 to 1), the sunrise (0 to 1)
/// and how far the planet has sunk and the view is dimmed, to leave a page of
/// choices clear (0 to 1).
#[derive(Debug, Clone, Copy, PartialEq)]
struct At {
    star: f32,
    dawn: f32,
    dim: f32,
}

impl At {
    fn to(self, end: At, k: f32) -> At {
        let mix = |a: f32, b: f32| a + (b - a) * k;
        At { star: mix(self.star, end.star), dawn: mix(self.dawn, end.dawn), dim: mix(self.dim, end.dim) }
    }
}

/// Whether only the star moves, and only a little.
fn small_step(from: At, to: At) -> bool {
    from.dawn == to.dawn && from.dim == to.dim && (from.star - to.star).abs() < 0.04
}

#[derive(Default)]
struct State {
    /// Where it came from, where it is going and since when.
    trip: Option<(At, At, Instant)>,
    /// The view, and where the star was for it.
    view: Option<(i32, Handle)>,
    veil: Option<(Size, f32, Handle)>,
}

/// The scene behind the installer, over `fx::backdrop`, which paces it.
pub struct StarPath {
    at: At,
    left: f32,
}

/// `along` is how far the install has come, 0 to 1. `quiet` lowers the
/// planet and dims the view behind a page full of choices. `left` is the room the list of steps takes.
pub fn star_path<'a, M: 'a>(along: f32, done: bool, quiet: bool, left: f32) -> Element<'a, M> {
    Element::new(StarPath { at: At { star: along.clamp(0.0, 1.0), dawn: if done { 1.0 } else { 0.0 }, dim: if quiet { 1.0 } else { 0.0 } }, left })
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for StarPath {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RefCell<State>>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(RefCell::new(State::default()))
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&self, _: &mut Tree, _: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, _: &iced::Theme, _: &renderer::Style, layout: Layout<'_>, _: mouse::Cursor, _: &Rectangle) {
        let b = layout.bounds();
        let (Some(night), Some(path), Some(sunrise)) = (NIGHT.as_ref(), PATH.as_ref(), art::SUNRISE.as_ref()) else { return };
        if b.width < 2.0 || b.height < 2.0 {
            return;
        }
        #[cfg(test)]
        if crate::looks::no_sky() {
            return;
        }
        let mut st = tree.state.downcast_ref::<RefCell<State>>().borrow_mut();

        // Where it is now, on its way to where it should be.
        let now = Instant::now();
        let place = |(from, to, since): (At, At, Instant)| from.to(to, fx::float(now.saturating_duration_since(since).as_secs_f32() / TRAVEL));
        let trip = match st.trip {
            Some(t) if t.1 == self.at => t,
            // The install's own small steps are taken at once: no frames are
            // drawn for them while the computer is busy copying.
            Some(t) if !fx::calm() && !small_step(t.1, self.at) => (place(t), self.at, now),
            _ => (self.at, self.at, now),
        };
        st.trip = Some(trip);
        let at = place(trip);
        if at != self.at {
            fx::frame_in(0.0);
        }

        // A narrow window stacks its words higher, so the planet is lower.
        let high = if self.left > 0.0 { 0.56 } else { 0.80 };
        let (corner, scale) = cover(b.size(), b.height * (high + (0.90 - high) * at.dim));
        let whole = Rectangle { x: b.x + corner.x, y: b.y + corner.y, width: W * scale, height: H * scale };
        // The star starts just right of the list of steps and ends where the
        // sun comes up.
        let start = (self.left + 36.0 - corner.x) / scale;
        let star = start + (SUN - start) * at.star;

        if at.dawn < 1.0 {
            let key = star.round() as i32;
            if st.view.as_ref().map(|v| v.0) != Some(key) {
                st.view = Some((key, view(night, path, star)));
            }
            if let Some((_, view)) = &st.view {
                r.with_layer(b, |r| r.draw_image(picture(view.clone()), whole));
            }
        }
        if at.dawn > 0.0 {
            r.with_layer(b, |r| r.draw_image(iced::advanced::image::Image { opacity: at.dawn, ..picture(sunrise.clone()) }, whole));
        }

        // Black down the window as on Home, and a soft shade behind the words.
        let left = self.left;
        if st.veil.as_ref().map(|v| (v.0, v.1)) != Some((b.size(), left)) {
            let (w, h) = (b.width, b.height);
            let shade = art::veil(b.size(), |x, y| {
                let d = (((x - left - (w - left) / 2.0) / (w * 0.42)).powi(2) + ((y - 190.0) / 190.0).powi(2)).sqrt();
                (1.0 - 0.5 * (1.0 - d).clamp(0.0, 1.0)).powf(2.2) * (1.0 - 0.93 * smooth(h * 0.60, h * 1.02, y))
            });
            st.veil = Some((b.size(), left, shade));
        }
        r.with_layer(b, |r| {
            if let Some((_, _, shade)) = &st.veil {
                r.draw_image(picture(shade.clone()), b);
            }
            if at.dawn < 1.0 {
                let c = Point::new(whole.x + star * scale, whole.y + edge(star) * scale);
                let area = Rectangle { x: c.x - STAR, y: c.y - STAR, width: STAR * 2.0, height: STAR * 2.0 };
                r.draw_image(iced::advanced::image::Image { opacity: 1.0 - at.dawn, snap: false, ..picture(STAR_PICTURE.clone()) }, area);
            }
        });
        if at.dim > 0.0 {
            r.with_layer(b, |r| r.fill_quad(renderer::Quad { bounds: b, ..renderer::Quad::default() }, style::alpha(style::VOID, 0.45 * at.dim)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pictures_open() {
        assert!(NIGHT.as_ref().is_some_and(|p| p.2.len() == p.0 * p.1 * 3) && PATH.as_ref().map(|p| p.2.len()) == NIGHT.as_ref().map(|p| p.2.len()));
    }

    #[test]
    fn the_star_rides_the_planets_edge() {
        assert_eq!(edge(CENTER.x), 500.0);
        assert!((edge(SUN) - 517.7).abs() < 0.5, "{}", edge(SUN));
        assert!(edge(200.0) > edge(600.0));
    }

    #[test]
    fn the_edge_is_lit_behind_the_star_and_dark_ahead_of_it() {
        let s = 700.0;
        assert!(lit(s - 200.0, s) > 0.6);
        assert!(lit(0.0, s) > 0.36 && lit(0.0, s) < lit(s - 200.0, s));
        assert_eq!(lit(s + 60.0, s), 0.0);
    }

    #[test]
    fn the_view_is_the_night_ahead_of_the_star() {
        let (night, path) = (Pixels(8, 1, vec![10; 24]), Pixels(8, 1, vec![250; 24]));
        let Handle::Rgba { pixels, .. } = view(&night, &path, 700.0) else { panic!("not pixels") };
        assert_eq!(pixels[7 * 4], 10, "far ahead of the star");
        assert!(pixels[2 * 4] > 100, "behind it");
        assert!(pixels.chunks(4).all(|p| p[3] == 255));
    }

    #[test]
    fn a_trip_starts_and_ends_in_place() {
        let (a, b) = (At { star: 0.0, dawn: 0.0, dim: 0.0 }, At { star: 1.0, dawn: 1.0, dim: 1.0 });
        assert_eq!(a.to(b, 0.0), a);
        assert_eq!(a.to(b, 1.0), b);
        assert!(small_step(a, At { star: 0.01, ..a }) && !small_step(a, b), "a percent of the install is no trip");
    }
}
