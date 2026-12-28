//! The tour's six drawings, five of them moving. They follow the approved
//! demo (mockups/ground-control/ground-control-demo.html), which was drawn as
//! SVG on an 800 x 360 stage; the same coordinates are used here. They are
//! pictures of a night sky, so their colours are their own and stay the same
//! in a light theme.

use crate::svgpath::{self, path};
use cosmic::iced::alignment::Vertical;
use cosmic::iced::widget::canvas::{self, gradient, Fill, Frame, Geometry, LineCap, LineJoin, Path, Stroke, Style, Text};
use cosmic::iced::widget::image::Handle;
use cosmic::iced::widget::text::Alignment;
use cosmic::iced::{mouse, window, Color, Event, Point, Rectangle, Size, Vector};
use cosmic::{Renderer, Theme};
use discovery_core::flair;
use std::f32::consts::TAU;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

static ICON: LazyLock<Handle> = LazyLock::new(|| Handle::from_bytes(include_bytes!("../../../assets/icons/ground-control-128.png").as_slice()));
static NIGHT_BACK: LazyLock<Handle> = LazyLock::new(|| Handle::from_bytes(include_bytes!("../../../assets/tour/night-back.jpg").as_slice()));
static NIGHT_FRONT: LazyLock<Handle> = LazyLock::new(|| Handle::from_bytes(include_bytes!("../../../assets/tour/night-front.png").as_slice()));

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}
/// The accents of DiscoveryOS's own palette, Duskfall.
const fn a2() -> Color {
    rgb(0xB4, 0xC0, 0xFF)
}
const fn soft() -> Color {
    rgb(0xD6, 0xF6, 0xF2)
}
const TEAL: Color = rgb(0x9F, 0xFF, 0xE6);
const AMBER: Color = rgb(0xC3, 0xD4, 0xFF);
const NAVY: Color = rgb(0x13, 0x1A, 0x2E);
const STORE: Color = rgb(0x12, 0x1b, 0x2f);
const STAR: Color = rgb(0xE6, 0xEC, 0xF8);
const INK: Color = rgb(0x0c, 0x13, 0x24);
const ROSE: Color = rgb(0xEF, 0xA8, 0xC8);

fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

// ------------------------------------------------------------------ helpers

fn stroke(color: Color, width: f32) -> Stroke<'static> {
    Stroke { style: Style::Solid(color), width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }
}
fn ln() -> Stroke<'static> {
    stroke(a2(), 2.0)
}
fn ln_o(o: f32) -> Stroke<'static> {
    stroke(alpha(a2(), o), 2.0)
}
fn ln2() -> Stroke<'static> {
    stroke(alpha(a2(), 0.35), 1.6)
}
fn ln2_o(o: f32) -> Stroke<'static> {
    stroke(alpha(a2(), 0.35 * o), 1.6)
}
fn hi() -> Stroke<'static> {
    stroke(TEAL, 2.4)
}
fn hi_o(o: f32) -> Stroke<'static> {
    stroke(alpha(TEAL, o), 2.4)
}

fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    Path::rounded_rectangle(Point::new(x, y), Size::new(w.max(0.0), h.max(0.0)), r.min(w / 2.0).min(h / 2.0).max(0.0).into())
}

fn label(f: &mut Frame, s: &str, x: f32, y: f32, size: f32, color: Color) {
    f.fill_text(Text {
        content: s.to_string(),
        position: Point::new(x, y),
        color,
        size: size.into(),
        font: cosmic::font::default(),
        align_x: Alignment::Center,
        align_y: Vertical::Bottom,
        ..Text::default()
    });
}

/// Smooth start and end, like CSS "ease".
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Key frames: (time 0..1, value); eased between neighbours.
fn keys(p: f32, k: &[(f32, f32)]) -> f32 {
    if p <= k[0].0 {
        return k[0].1;
    }
    for w in k.windows(2) {
        let ((t0, v0), (t1, v1)) = (w[0], w[1]);
        if p <= t1 {
            let f = if t1 > t0 { (p - t0) / (t1 - t0) } else { 1.0 };
            return v0 + (v1 - v0) * ease(f);
        }
    }
    k[k.len() - 1].1
}

/// Same, but straight lines between key frames (SVG's default).
fn keys_linear(p: f32, k: &[(f32, f32)]) -> f32 {
    if p <= k[0].0 {
        return k[0].1;
    }
    for w in k.windows(2) {
        let ((t0, v0), (t1, v1)) = (w[0], w[1]);
        if p <= t1 {
            let f = if t1 > t0 { (p - t0) / (t1 - t0) } else { 1.0 };
            return v0 + (v1 - v0) * f;
        }
    }
    k[k.len() - 1].1
}

/// CSS cubic-bezier(x1, y1, x2, y2) at x.
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let bx = |t: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * x1 + 3.0 * (1.0 - t) * t * t * x2 + t * t * t;
    let by = |t: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * y1 + 3.0 * (1.0 - t) * t * t * y2 + t * t * t;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if bx(mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    by((lo + hi) / 2.0)
}

fn phase(t: f32, period: f32) -> f32 {
    (t / period).fract()
}

/// The same pseudo-random stars as the demo (its seeded generator).
fn stars(n: usize, seed: u32) -> Vec<(f32, f32, f32, f32, f32)> {
    let mut s = seed as f64;
    let mut r = || {
        s = (s * 9301.0 + 49297.0) % 233280.0;
        (s / 233280.0) as f32
    };
    (0..n)
        .map(|_| {
            let (x, y, rad, delay, dur) = (r() * 800.0, r() * 300.0, r() * 1.4 + 0.4, r() * 3.0, 2.0 + r() * 3.0);
            (x, y, rad, delay, dur)
        })
        .collect()
}

fn draw_stars(f: &mut Frame, t: f32, list: &[(f32, f32, f32, f32, f32)], skip: &[(f32, f32, f32)]) {
    for &(x, y, r, delay, dur) in list {
        if skip.iter().any(|&(cx, cy, cr)| (x - cx).hypot(y - cy) < cr) {
            continue;
        }
        let p = phase((t + 10.0 - delay).max(0.0), dur);
        let o = 1.0 - 0.75 * (0.5 - 0.5 * (p * TAU).cos());
        f.fill(&Path::circle(Point::new(x, y), r), alpha(STAR, o));
    }
}

/// A dashed circle whose dashes travel round (the orbit on tour screen 6).
fn dashed_circle(f: &mut Frame, c: Point, r: f32, dash: f32, gap: f32, turn: f32, s: Stroke<'static>) {
    let n = ((TAU * r) / (dash + gap)).round().max(1.0) as usize;
    let step = TAU / n as f32;
    let len = step * dash / (dash + gap);
    for i in 0..n {
        let a0 = turn + i as f32 * step;
        f.stroke(
            &Path::new(|b| b.arc(canvas::path::Arc { center: c, radius: r, start_angle: a0.into(), end_angle: (a0 + len).into() })),
            s.clone(),
        );
    }
}

/// Fit the 800 x 360 stage into the canvas: the night scene fills it
/// ("slice"); the outline drawings fit whole inside it ("meet"), a little
/// inset, so a big window never cuts them.
fn stage(f: &mut Frame, bounds: Size, fill: bool) -> f32 {
    let s = if fill { (bounds.width / 800.0).max(bounds.height / 360.0) } else { (bounds.width / 800.0).min(bounds.height / 360.0) * 0.94 };
    f.translate(Vector::new((bounds.width - 800.0 * s) / 2.0, (bounds.height - 360.0 * s) / 2.0));
    f.scale(s);
    s
}

/// The four round pictures of the last screen, on a 24 x 24 grid.
#[derive(Debug, Clone, Copy)]
enum Icon {
    Heart,
    Updates,
    Settings,
    Guide,
}

impl Icon {
    fn lines(self) -> &'static [&'static str] {
        match self {
            Icon::Heart => &["M3 12h4l2-5 4 10 2-5h6"],
            Icon::Updates => &["M20 12a8 8 0 1 1-2.3-5.6", "M20 4v5h-5", "M12 8v5l3 2"],
            Icon::Settings => &["M4 7h10M18 7h2M4 17h4M12 17h8", "M18.2 7a2.2 2.2 0 1 1-4.4 0a2.2 2.2 0 1 1 4.4 0", "M12.2 17a2.2 2.2 0 1 1-4.4 0a2.2 2.2 0 1 1 4.4 0"],
            Icon::Guide => &["M4 5.5A2.5 2.5 0 0 1 6.5 3H20v15H6.5A2.5 2.5 0 0 0 4 20.5z", "M4 20.5A2.5 2.5 0 0 0 6.5 23H20v-5"],
        }
    }

    fn draw(self, f: &mut Frame, at: Point, size: f32, color: Color) {
        f.with_save(|f| {
            f.translate(Vector::new(at.x, at.y));
            f.scale(size / 24.0);
            let p = Path::new(|b| self.lines().iter().for_each(|d| svgpath::add(b, d)));
            f.stroke(&p, stroke(color, 2.1));
        });
    }
}

/// One tour picture; `t` is seconds since the screen opened.
///
/// Within one canvas the renderer puts pictures above lines, so screen 1,
/// which has lines between its two pictures, is drawn as four stacked
/// layers: `layer` 1 the sky picture, 2 the stars and rocket, 3 the hills
/// picture, 4 the telescope. 0 draws a whole screen (the other five).
pub struct TourArt {
    pub screen: usize,
    /// When the screen opened: the picture works out its own time as it is
    /// drawn, so the tour moves without the page being rebuilt.
    pub since: Instant,
    pub layer: u8,
}

/// The layers a screen is drawn in (see TourArt).
pub fn tour_layers(screen: usize) -> &'static [u8] {
    if screen == 0 {
        &[1, 2, 3, 4]
    } else {
        &[0]
    }
}

/// True when the computer asks for less motion: a drawing then rests on a
/// moment that shows all of it.
fn still() -> bool {
    static STILL: LazyLock<bool> = LazyLock::new(|| {
        if let Ok(v) = std::env::var("DISCOVERY_ANIMATIONS") {
            return flair::setting_is_off(Some(&v));
        }
        if flair::setting_is_off(std::fs::read_to_string(flair::SETTING_FILE).ok().as_deref()) {
            return true;
        }
        // GNOME's "animations" setting, which GTK apps follow too.
        std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .stderr(std::process::Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "false")
            .unwrap_or(false)
    });
    *STILL
}

impl<M> canvas::Program<M, Theme, Renderer> for TourArt {
    type State = ();

    /// Drawn 30 times a second, without the page being built again.
    fn update(&self, _: &mut (), event: &Event, _: Rectangle, _: mouse::Cursor) -> Option<canvas::Action<M>> {
        match event {
            Event::Window(window::Event::RedrawRequested(now)) if !still() => Some(canvas::Action::request_redraw_at(*now + Duration::from_millis(33))),
            _ => None,
        }
    }

    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let t = if still() { 4.0 } else { self.since.elapsed().as_secs_f32() };
        let mut f = Frame::new(renderer, bounds.size());
        // The night scene is a picture that fills the canvas; the others have
        // their own background, the same as the demo's.
        if self.layer <= 1 && self.screen != 0 {
            let bg = gradient::Linear::new(Point::ORIGIN, Point::new(0.0, bounds.height)).add_stop(0.0, rgb(0x0e, 0x14, 0x27)).add_stop(1.0, NAVY);
            f.fill_rectangle(Point::ORIGIN, bounds.size(), bg);
        }
        f.with_save(|f| {
            stage(f, bounds.size(), self.screen == 0);
            match self.screen {
                0 => night(f, t, self.layer),
                1 => panel(f, t),
                2 => tiling(f, t),
                3 => store(f, t),
                4 => update(f, t),
                _ => helpers(f, t),
            }
        });
        vec![f.into_geometry()]
    }
}

fn screen_outline(f: &mut Frame) {
    f.stroke(&rrect(190.0, 34.0, 420.0, 262.0, 14.0), ln());
    f.stroke(&path("M360 296v22M320 320h160"), ln());
}

/// Screen 1: the night scene, like the aurora wallpaper. A rocket rises from
/// behind the hills on a soft trail, watched by a telescope.
fn night(f: &mut Frame, t: f32, layer: u8) {
    use cosmic::iced::advanced::image::Image;
    match layer {
        1 => return f.draw_image(Rectangle::new(Point::ORIGIN, Size::new(800.0, 360.0)), Image::new(NIGHT_BACK.clone())),
        3 => return f.draw_image(Rectangle::new(Point::ORIGIN, Size::new(800.0, 360.0)), Image::new(NIGHT_FRONT.clone())),
        4 => return telescope(f, t),
        _ => {}
    }
    static STARS: LazyLock<Vec<(f32, f32, f32, f32, f32)>> = LazyLock::new(|| stars(110, 7));
    draw_stars(f, t, &STARS, &[(656.0, 100.0, 38.0), (150.0, 78.0, 17.0)]);

    let p = phase(t, 9.0);
    // A shooting star now and then.
    let so = keys_linear(p, &[(0.0, 0.0), (0.62, 0.0), (0.66, 1.0), (0.74, 0.0), (1.0, 0.0)]);
    if so > 0.0 {
        let x = keys_linear(p, &[(0.0, 250.0), (0.62, 250.0), (0.7, 190.0), (0.74, 160.0), (1.0, 160.0)]);
        let y = keys_linear(p, &[(0.0, 40.0), (0.62, 40.0), (0.7, 68.0), (0.74, 82.0), (1.0, 82.0)]);
        let (dx, dy) = (155f32.to_radians().cos(), 155f32.to_radians().sin());
        let tail = Point::new(x, y);
        let head = Point::new(x + 70.0 * dx, y + 70.0 * dy);
        let g = gradient::Linear::new(tail, head).add_stop(0.0, Color::TRANSPARENT).add_stop(1.0, alpha(Color::WHITE, so));
        f.stroke(&Path::line(tail, head), Stroke { style: Style::Gradient(g.into()), width: 2.0, line_cap: LineCap::Round, ..Stroke::default() });
    }

    // The flight: one curve from behind the hills up to the top of the sky.
    let (p0, p1, p2, p3) = (Point::new(548.0, 345.0), Point::new(540.0, 240.0), Point::new(505.0, 140.0), Point::new(430.0, 30.0));
    let at = |u: f32| {
        let v = 1.0 - u;
        Point::new(
            v * v * v * p0.x + 3.0 * v * v * u * p1.x + 3.0 * v * u * u * p2.x + u * u * u * p3.x,
            v * v * v * p0.y + 3.0 * v * v * u * p1.y + 3.0 * v * u * u * p2.y + u * u * u * p3.y,
        )
    };
    let flown = if p < 0.62 { cubic_bezier(0.5, 0.0, 0.85, 0.7, p / 0.62) } else { 1.0 };
    let trail_o = keys_linear(p, &[(0.0, 1.0), (0.66, 1.0), (0.9, 0.0), (1.0, 0.0)]);
    if flown > 0.0 && trail_o > 0.0 {
        let n = 60;
        let pts: Vec<Point> = (0..=n).map(|i| at(flown * i as f32 / n as f32)).collect();
        for w in pts.windows(2) {
            // Fades in from the ground: clear at the bottom, warm near the rocket.
            let y = (w[0].y + w[1].y) / 2.0;
            let k = ((330.0 - y) / 290.0).clamp(0.0, 1.0);
            let (c, o) = if k < 0.55 { (a2(), 0.35 * k / 0.55) } else { (AMBER, 0.35 + 0.55 * (k - 0.55) / 0.45) };
            f.stroke(&Path::line(w[0], w[1]), Stroke { line_cap: LineCap::Butt, ..stroke(alpha(c, o * trail_o), 5.0) });
        }
    }
    let rocket_o = keys_linear(p, &[(0.0, 1.0), (0.6, 1.0), (0.63, 0.0), (1.0, 0.0)]);
    if rocket_o > 0.0 {
        let here = at(flown);
        let ahead = at((flown + 0.01).min(1.0));
        let before = at((flown - 0.01).max(0.0));
        let angle = (ahead.y - before.y).atan2(ahead.x - before.x);
        f.with_save(|f| {
            f.translate(Vector::new(here.x, here.y));
            f.rotate(angle);
            for (rx, a) in [(30.0, 0.06), (22.0, 0.1), (14.0, 0.14)] {
                f.fill(&Path::new(|b| b.ellipse(canvas::path::arc::Elliptical { center: Point::new(-20.0, 0.0), radii: Vector::new(rx, rx * 0.42), rotation: 0.0.into(), start_angle: 0.0.into(), end_angle: TAU.into() })), alpha(AMBER, a * rocket_o));
            }
            let flick = 1.0 + 0.4 * (0.5 + 0.5 * (t * TAU / 0.28).sin());
            let fl = Path::new(|b| {
                b.move_to(Point::new(-12.0, -4.5));
                b.quadratic_curve_to(Point::new(-12.0 - 22.0 * flick, 0.0), Point::new(-12.0, 4.5));
                b.close();
            });
            let fg = gradient::Linear::new(Point::new(-12.0, 0.0), Point::new(-12.0 - 22.0 * flick, 0.0))
                .add_stop(0.0, alpha(AMBER, rocket_o))
                .add_stop(0.6, alpha(ROSE, 0.7 * rocket_o))
                .add_stop(1.0, Color::TRANSPARENT);
            f.fill(&fl, Fill { style: Style::Gradient(fg.into()), ..Fill::default() });
            f.fill(&path("M-6 -6L-15 -14L-11 -5ZM-6 6L-15 14L-11 5Z"), alpha(TEAL, rocket_o));
            f.fill(&path("M24 0C17 -8 2 -9 -12 -6.5V6.5C2 9 17 8 24 0Z"), alpha(STAR, rocket_o));
            f.stroke(&path("M-12 -6.5V6.5"), stroke(alpha(a2(), rocket_o), 2.0));
            let win = Path::circle(Point::new(7.0, 0.0), 3.6);
            f.fill(&win, alpha(NAVY, rocket_o));
            f.stroke(&win, stroke(alpha(TEAL, rocket_o), 2.0));
        });
    }
    // The glow of lift-off behind the ridge.
    let glow = keys_linear(p, &[(0.0, 0.0), (0.08, 0.55), (0.3, 0.0), (1.0, 0.0)]);
    if glow > 0.0 {
        for (rx, a) in [(56.0, 0.15), (40.0, 0.25), (26.0, 0.35)] {
            f.fill(&Path::new(|b| b.ellipse(canvas::path::arc::Elliptical { center: Point::new(548.0, 296.0), radii: Vector::new(rx, rx * 0.35), rotation: 0.0.into(), start_angle: 0.0.into(), end_angle: TAU.into() })), alpha(AMBER, a * glow));
        }
    }
}

/// The telescope on the hill, following the rocket (above the hills picture).
fn telescope(f: &mut Frame, t: f32) {
    let sweep = keys(phase(t, 9.0), &[(0.0, 4.0), (0.5, -5.0), (1.0, 4.0)]);
    f.with_save(|f| {
        f.translate(Vector::new(212.0, 318.0));
        f.rotate(sweep.to_radians() - 38f32.to_radians());
        let tube = |f: &mut Frame, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color, sw: f32| {
            let p = rrect(x, y, w, h, r);
            f.fill(&p, INK);
            f.stroke(&p, stroke(c, sw));
        };
        tube(f, -16.0, -7.0, 62.0, 14.0, 4.0, alpha(a2(), 0.7), 1.6);
        tube(f, 44.0, -9.0, 10.0, 18.0, 3.0, TEAL, 1.8);
        tube(f, -22.0, -4.0, 7.0, 8.0, 2.0, alpha(a2(), 0.7), 1.4);
    });
    f.fill(&Path::circle(Point::new(212.0, 318.0), 3.2), a2());
}

/// Screen 2: the panel rises, its four apps pop in, Super opens the search.
fn panel(f: &mut Frame, t: f32) {
    screen_outline(f);
    let p = phase(t, 6.0);
    let up = keys(p, &[(0.0, 0.0), (0.12, 1.0), (1.0, 1.0)]);
    f.with_save(|f| {
        f.translate(Vector::new(0.0, 40.0 * (1.0 - up)));
        let o = up;
        f.stroke(&rrect(200.0, 256.0, 400.0, 28.0, 9.0), hi_o(o));
        // Keyboard, on the left.
        f.stroke(&rrect(212.0, 265.0, 16.0, 10.0, 2.0), ln2_o(o));
        f.stroke(&path("M215 268.5h10M216 272h8"), ln2_o(o));
        // The app launcher and four apps, in the middle.
        let pop = |d: f32| keys(phase(t - d, 6.0), &[(0.0, 0.0), (0.15, 0.0), (0.25, 1.0), (1.0, 1.0)]) * o;
        let lo = pop(0.0);
        for gx in [353.0, 358.0, 363.0] {
            for gy in [265.0, 270.0, 275.0] {
                f.fill(&Path::circle(Point::new(gx, gy), 1.3), alpha(a2(), lo));
            }
        }
        for i in 0..4 {
            f.stroke(&rrect(376.0 + i as f32 * 20.0, 264.0, 12.0, 12.0, 3.5), ln_o(pop(0.15 * (i + 1) as f32)));
        }
        // The tray: sound, Wi-Fi, battery, clock, and power last.
        f.stroke(&path("M494 267.5h3l4-3.5v12l-4-3.5h-3z"), ln2_o(o));
        f.stroke(&path("M512 268.5a8 8 0 0 1 11 0M514.8 272a4 4 0 0 1 5.4 0"), ln2_o(o));
        f.stroke(&rrect(532.0, 265.5, 14.0, 9.0, 2.0), ln2_o(o));
        f.stroke(&path("M553 270h14"), ln2_o(o));
        f.stroke(&path("M581 265.8a6 6 0 1 0 6 0M584 263.5v6"), ln_o(o));
    });
    // Super opens the search.
    let so = keys(p, &[(0.0, 0.0), (0.48, 0.0), (0.56, 1.0), (0.92, 1.0), (1.0, 0.0)]);
    if so > 0.0 {
        f.with_save(|f| {
            f.translate(Vector::new(0.0, -8.0 * (1.0 - so).min(1.0) * if p < 0.6 { 1.0 } else { 0.0 }));
            let card = rrect(300.0, 100.0, 200.0, 96.0, 12.0);
            f.fill(&card, alpha(NAVY, so));
            f.stroke(&card, ln_o(so));
            f.stroke(&rrect(314.0, 114.0, 172.0, 20.0, 6.0), hi_o(so));
            let typed = keys_linear(p, &[(0.0, 0.0), (0.58, 0.0), (0.8, 1.0), (1.0, 1.0)]);
            if typed > 0.0 {
                f.stroke(&Path::line(Point::new(324.0, 124.0), Point::new(324.0 + 60.0 * typed, 124.0)), hi_o(so));
            }
            f.stroke(&path("M314 152h120M314 170h90"), ln2_o(so));
        });
    }
    let press = keys(p, &[(0.0, 0.0), (0.45, 0.0), (0.5, 1.0), (0.55, 0.0), (1.0, 0.0)]);
    f.with_save(|f| {
        f.translate(Vector::new(0.0, 3.0 * press));
        let key = rrect(626.0, 250.0, 70.0, 44.0, 9.0);
        if press > 0.05 {
            f.stroke(&key, stroke(alpha(TEAL, 0.35 * press), 8.0));
        }
        f.stroke(&key, if press > 0.3 { hi() } else { ln() });
        label(f, "Super", 661.0, 281.0, 13.0, a2());
    });
}

/// Screen 3: a window makes room for a second; a third tiles under it; a
/// dashed outline shows a window being moved with Super and an arrow key.
fn tiling(f: &mut Frame, t: f32) {
    screen_outline(f);
    f.stroke(&rrect(206.0, 270.0, 388.0, 14.0, 5.0), ln2());
    let p = phase(t, 9.0);
    let k1 = |a: f32, b: f32| keys_linear(p, &[(0.0, a), (0.12, a), (0.25, b), (1.0, b)]);
    f.stroke(&rrect(206.0, 50.0, k1(388.0, 188.0), 210.0, 8.0), hi());
    let bo = k1(0.0, 1.0);
    if bo > 0.0 {
        let h = keys_linear(p, &[(0.0, 210.0), (0.48, 210.0), (0.55, 100.0), (1.0, 100.0)]);
        f.stroke(&rrect(k1(600.0, 406.0), 50.0, 188.0, h, 8.0), ln_o(bo));
    }
    let co = keys_linear(p, &[(0.0, 0.0), (0.48, 0.0), (0.56, 1.0), (1.0, 1.0)]);
    if co > 0.0 {
        f.stroke(&rrect(406.0, 160.0, 188.0, 100.0, 8.0), ln_o(co));
    }
    let mo = keys_linear(p, &[(0.0, 0.0), (0.62, 0.0), (0.66, 1.0), (0.95, 1.0), (1.0, 0.0)]);
    if mo > 0.0 {
        let k = [0.0, 0.7, 0.76, 0.88, 1.0];
        let kv = |v: [f32; 5]| keys_linear(p, &[(k[0], v[0]), (k[1], v[1]), (k[2], v[2]), (k[3], v[3]), (k[4], v[4])]);
        let (x, y, h) = (kv([200.0, 200.0, 400.0, 400.0, 200.0]), kv([44.0, 44.0, 44.0, 154.0, 44.0]), kv([222.0, 222.0, 112.0, 112.0, 222.0]));
        let dash = Stroke { line_dash: canvas::LineDash { segments: &[6.0, 6.0], offset: 0 }, ..stroke(alpha(soft(), mo), 2.0) };
        f.stroke(&rrect(x, y, 200.0, h, 10.0), dash);
        f.stroke(&rrect(640.0, 140.0, 64.0, 34.0, 8.0), ln_o(mo));
        label(f, "Super", 672.0, 165.0, 12.0, alpha(a2(), mo));
        f.stroke(&rrect(640.0, 184.0, 64.0, 34.0, 8.0), ln_o(mo));
        f.stroke(&path("M660 201h24M676 194l8 7-8 7"), ln_o(mo));
    }
}

/// Screen 4: an app store scrolling by, with an Install button.
fn store(f: &mut Frame, t: f32) {
    let outer = rrect(236.0, 24.0, 344.0, 306.0, 16.0);
    f.fill(&outer, STORE);
    let shift = -336.0 * phase(t, 10.0);
    for r in 0..8 {
        for c in 0..3 {
            let (x, y) = (258.0 + c as f32 * 100.0, r as f32 * 84.0 + shift);
            if y + 70.0 < 64.0 || y > 316.0 {
                continue;
            }
            let k = (r * 3 + c) % 9;
            f.stroke(&rrect(x, y, 96.0, 70.0, 10.0), if k == 4 { hi() } else { ln() });
            let icon = rrect(x + 12.0, y + 12.0, 22.0, 22.0, 6.0);
            f.fill(&icon, alpha(a2(), 0.08));
            f.stroke(&icon, ln2());
            f.stroke(&path(&format!("M{} {}h56M{} {}h36", x + 12.0, y + 46.0, x + 12.0, y + 56.0)), ln2());
        }
    }
    // Only the cards inside the window show; the edges fade out.
    let bg = gradient::Linear::new(Point::new(0.0, -20.0), Point::new(0.0, 380.0)).add_stop(0.0, rgb(0x0e, 0x14, 0x27)).add_stop(1.0, NAVY);
    f.fill_rectangle(Point::new(250.0, -400.0), Size::new(316.0, 424.0), bg);
    f.fill_rectangle(Point::new(250.0, 26.0), Size::new(316.0, 38.0), STORE);
    f.fill_rectangle(Point::new(250.0, 316.0), Size::new(316.0, 12.0), STORE);
    f.fill_rectangle(Point::new(250.0, 330.0), Size::new(316.0, 400.0), bg);
    let fade_top = gradient::Linear::new(Point::new(0.0, 64.0), Point::new(0.0, 102.0)).add_stop(0.0, STORE).add_stop(1.0, alpha(STORE, 0.0));
    f.fill_rectangle(Point::new(250.0, 64.0), Size::new(316.0, 38.0), fade_top);
    let fade_bottom = gradient::Linear::new(Point::new(0.0, 278.0), Point::new(0.0, 316.0)).add_stop(0.0, alpha(STORE, 0.0)).add_stop(1.0, STORE);
    f.fill_rectangle(Point::new(250.0, 278.0), Size::new(316.0, 38.0), fade_bottom);
    f.stroke(&outer, ln());
    f.stroke(&rrect(252.0, 36.0, 200.0, 18.0, 9.0), ln2());
    f.stroke(&Path::circle(Point::new(560.0, 45.0), 7.0), ln2());
    let ip = phase(t, 5.0);
    let io = keys(ip, &[(0.0, 0.35), (0.6, 0.35), (0.7, 1.0), (0.9, 0.35), (1.0, 0.35)]);
    let lift = keys(ip, &[(0.0, 0.0), (0.6, 0.0), (0.7, -3.0), (0.9, 0.0), (1.0, 0.0)]);
    f.with_save(|f| {
        f.translate(Vector::new(0.0, lift));
        f.stroke(&rrect(600.0, 150.0, 108.0, 40.0, 20.0), hi_o(io));
        f.stroke(&path("M622 170h14M629 163v14"), hi_o(io));
        label(f, "Install", 676.0, 178.0, 14.0, alpha(TEAL, io));
    });
}

/// Screen 5: the next version fills in beside this one and takes over; it
/// keeps looping.
fn update(f: &mut Frame, t: f32) {
    let p = phase(t, 9.0);
    let old_o = keys(p, &[(0.0, 1.0), (0.68, 1.0), (0.76, 0.4), (0.94, 0.4), (1.0, 1.0)]);
    f.stroke(&rrect(150.0, 80.0, 200.0, 150.0, 14.0), ln_o(old_o));
    label(f, "This version", 250.0, 72.0, 14.0, alpha(a2(), old_o));
    f.stroke(&path("M172 110h120M172 130h90M172 150h130"), ln2_o(old_o));
    f.stroke(&path("M226 186l14 14 28-28"), hi_o(old_o));

    let lift = keys(p, &[(0.0, 0.0), (0.68, 0.0), (0.76, 1.0), (0.94, 1.0), (1.0, 0.0)]);
    f.with_save(|f| {
        f.translate(Vector::new(0.0, -8.0 * lift));
        let card = rrect(450.0, 80.0, 200.0, 150.0, 14.0);
        if lift > 0.05 {
            f.stroke(&card, stroke(alpha(TEAL, 0.25 * lift), 10.0));
        }
        f.stroke(&card, Stroke { line_dash: canvas::LineDash { segments: &[8.0, 7.0], offset: 0 }, ..ln() });
        label(f, "The update", 550.0, 72.0, 14.0, a2());
        let fill = keys(p, &[(0.0, 0.0), (0.4, 1.0), (1.0, 1.0)]) * 130.0;
        for (y, len) in [(110.0, 120.0), (130.0, 90.0), (150.0, 130.0)] {
            let l = fill.min(len);
            if l > 0.5 {
                f.stroke(&Path::line(Point::new(472.0, y), Point::new(472.0 + l, y)), ln2());
            }
        }
        f.stroke(&rrect(472.0, 196.0, 156.0, 8.0, 4.0), ln2());
        let bar = keys(p, &[(0.0, 0.0), (0.45, 1.0), (1.0, 1.0)]);
        if bar > 0.02 {
            f.fill(&rrect(472.0, 196.0, 156.0 * bar, 8.0, 4.0), TEAL);
        }
    });
    f.stroke(&path("M360 155h80M428 145l12 10-12 10"), ln2());
}

/// Screen 6: Ground Control in the middle, its helpers lighting up in turn.
fn helpers(f: &mut Frame, t: f32) {
    use cosmic::iced::advanced::image::Image;
    static STARS: LazyLock<Vec<(f32, f32, f32, f32, f32)>> = LazyLock::new(|| stars(30, 3));
    draw_stars(f, t, &STARS, &[]);
    dashed_circle(f, Point::new(400.0, 180.0), 120.0, 4.0, 10.0, phase(t, 40.0) * TAU, stroke(alpha(a2(), 0.3), 1.6));
    f.draw_image(Rectangle::new(Point::new(340.0, 120.0), Size::new(120.0, 120.0)), Image::new(ICON.clone()));
    let sats = [(Icon::Heart, 400.0, 60.0), (Icon::Updates, 560.0, 180.0), (Icon::Settings, 400.0, 300.0), (Icon::Guide, 240.0, 180.0)];
    for (i, (icon, x, y)) in sats.into_iter().enumerate() {
        let lp = phase((t - i as f32 * 1.5).max(0.0) + if t < i as f32 * 1.5 { 3.0 } else { 0.0 }, 6.0);
        let o = keys(lp, &[(0.0, 0.45), (0.1, 1.0), (0.2, 1.0), (0.3, 0.45), (1.0, 0.45)]);
        let c = Point::new(x, y);
        if o > 0.5 {
            f.fill(&Path::circle(c, 34.0), alpha(TEAL, 0.12 * (o - 0.45) / 0.55));
        }
        f.fill(&Path::circle(c, 26.0), NAVY);
        f.stroke(&Path::circle(c, 26.0), ln_o(o));
        icon.draw(f, Point::new(x - 12.0, y - 12.0), 24.0, alpha(a2(), o));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_frames_hold_and_ease() {
        let k = [(0.0, 0.0), (0.5, 10.0), (1.0, 10.0)];
        assert_eq!(keys(0.0, &k), 0.0);
        assert!((keys(0.25, &k) - 5.0).abs() < 1e-4);
        assert_eq!(keys(0.75, &k), 10.0);
        assert!((keys_linear(0.25, &k) - 5.0).abs() < 1e-4);
        assert!((cubic_bezier(0.5, 0.0, 0.85, 0.7, 1.0) - 1.0).abs() < 1e-3);
    }
}
