//! Ground Control's drawings: the health ring on Home, the update ring, the
//! side-bar icons and the six animated tour pictures. They follow the
//! approved demo (mockups/ground-control/ground-control-demo.html), which was
//! drawn as SVG on an 800 x 360 stage; the same coordinates are used here.

use crate::style::{alpha, AMBER, soft, GREEN, a2, RED, TEAL, a3};
use crate::svgpath::{self, path};
use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, gradient, Fill, Frame, Geometry, LineCap, LineJoin, Path, Stroke, Style, Text};
use iced::widget::image::Handle;
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, Vector};
use std::f32::consts::{PI, TAU};
use crate::fx::{self, Kept};
use std::sync::LazyLock;
use std::time::Instant;

/// The dish in the side bar's corner: the same picture as in the app list
/// (5.69; it was still the old dish on a dark tile). Starlight's is built in;
/// with Nebula chosen, Nebula's own.
pub static ICON: LazyLock<Handle> = LazyLock::new(|| {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let theme = home.map(|h| discovery_core::icons::current(&h)).unwrap_or_default();
    let own = std::path::Path::new("/usr/share/icons").join(&theme).join("128x128/apps/org.discoveryos.Welcome.png");
    if theme == discovery_core::icons::NEBULA && own.is_file() {
        return Handle::from_path(own);
    }
    Handle::from_bytes(include_bytes!("../../../assets/icons/ground-control-128.png").as_slice())
});
static NIGHT_BACK: LazyLock<Handle> = LazyLock::new(|| Handle::from_bytes(include_bytes!("../../../assets/tour/night-back.jpg").as_slice()));
static NIGHT_FRONT: LazyLock<Handle> = LazyLock::new(|| Handle::from_bytes(include_bytes!("../../../assets/tour/night-front.png").as_slice()));

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}
const NAVY: Color = rgb(0x13, 0x1A, 0x2E);
const STORE: Color = rgb(0x12, 0x1b, 0x2f);
const STAR: Color = rgb(0xE6, 0xEC, 0xF8);
const INK: Color = rgb(0x0c, 0x13, 0x24);
const ROSE: Color = rgb(0xEF, 0xA8, 0xC8);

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
        font: crate::style::BODY,
        horizontal_alignment: Horizontal::Center,
        vertical_alignment: Vertical::Bottom,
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
/// ("slice", see `over`); the outline drawings fit whole inside it ("meet"), a little
/// inset, so a big window never cuts them.
fn stage(f: &mut Frame, bounds: Size, fill: bool) -> f32 {
    let s = if fill { (bounds.width / 800.0).max(bounds.height / 360.0) } else { (bounds.width / 800.0).min(bounds.height / 360.0) * 0.94 };
    f.translate(Vector::new((bounds.width - 800.0 * s) / 2.0, if fill { 0.0 } else { (bounds.height - 360.0 * s) / 2.0 }));
    f.scale(s);
    s
}

/// What a wide, low window can't show of the night scene's height. The sky
/// keeps its top and the hills their bottom, so the planet and the telescope
/// are both whole; what goes is empty sky between them (5.149).
fn over(bounds: Size) -> f32 {
    let s = (bounds.width / 800.0).max(bounds.height / 360.0);
    (360.0 - bounds.height / s).max(0.0)
}

// ------------------------------------------------------------------ icons

/// The side-bar and tile icons, drawn on a 24 x 24 grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Home,
    Updates,
    Settings,
    Tools,
    Box,
    Apps,
    Back,
    Help,
    Guide,
    Ai,
    Heart,
    Shield,
    Palette,
    Phone,
    Copy,
    More,
    Chats,
    // Local AI's window (5.83).
    Plus,
    Search,
    Mic,
    Send,
    Stop,
    Attach,
    Pin,
    Folder,
    File,
    Edit,
    Close,
    Globe,
    Trash,
    Download,
    #[allow(dead_code)] // kept for Local AI's speech (part 2)
    Speaker,
    Camera,
    ThumbUp,
    ThumbDown,
    Waves,
    Sun,
    Clock,
    Image,
    // The 5.91 polish round.
    Sidebar,
    Check,
    ChevronDown,
    ChevronRight,
    Sliders,
    External,
}

impl Icon {
    fn d(self) -> &'static [&'static str] {
        match self {
            Icon::Home => &["M4 11l8-7 8 7v9H4z", "M10 20v-5h4v5"],
            Icon::Updates => &["M20 12a8 8 0 1 1-2.3-5.6", "M20 4v5h-5", "M12 8v5l3 2"],
            Icon::Settings => &["M4 7h10M18 7h2M4 17h4M12 17h8", "M18.2 7a2.2 2.2 0 1 1-4.4 0a2.2 2.2 0 1 1 4.4 0", "M12.2 17a2.2 2.2 0 1 1-4.4 0a2.2 2.2 0 1 1 4.4 0"],
            Icon::Tools => &["M14.5 6.5a4 4 0 0 0 5 5L12 19a2.1 2.1 0 0 1-3-3z", "M5 5l4 4"],
            Icon::Box => &["M12 3l8 4.5v9L12 21l-8-4.5v-9z", "M4 7.5l8 4.5 8-4.5M12 12v9"],
            Icon::Apps => &["M5.6 4h3.3a1.6 1.6 0 0 1 1.6 1.6v3.3a1.6 1.6 0 0 1-1.6 1.6H5.6A1.6 1.6 0 0 1 4 8.9V5.6A1.6 1.6 0 0 1 5.6 4z", "M15.1 4h3.3a1.6 1.6 0 0 1 1.6 1.6v3.3a1.6 1.6 0 0 1-1.6 1.6h-3.3a1.6 1.6 0 0 1-1.6-1.6V5.6A1.6 1.6 0 0 1 15.1 4z", "M5.6 13.5h3.3a1.6 1.6 0 0 1 1.6 1.6v3.3a1.6 1.6 0 0 1-1.6 1.6H5.6A1.6 1.6 0 0 1 4 18.4v-3.3a1.6 1.6 0 0 1 1.6-1.6z", "M16.75 13.5v6.5M13.5 16.75H20"],
            Icon::Back => &["M5 12a7 7 0 1 0 2-5", "M5 4v4h4", "M12 9v3l2 1.5"],
            Icon::Help => &["M12 8a3 3 0 1 1-6 0a3 3 0 1 1 6 0", "M3.5 19a5.5 5.5 0 0 1 11 0", "M16 6.5a3 3 0 0 1 0 5M18.5 19a5.5 5.5 0 0 0-2.5-4.6"],
            Icon::Guide => &["M4 5.5A2.5 2.5 0 0 1 6.5 3H20v15H6.5A2.5 2.5 0 0 0 4 20.5z", "M4 20.5A2.5 2.5 0 0 0 6.5 23H20v-5"],
            Icon::Ai => &["M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z", "M18 16l.8 2.2L21 19l-2.2.8L18 22l-.8-2.2L15 19l2.2-.8z"],
            Icon::Heart => &["M3 12h4l2-5 4 10 2-5h6"],
            Icon::Shield => &["M12 3l7 3v6c0 4.5-3 7.5-7 9-4-1.5-7-4.5-7-9V6z", "M9 12l2 2 4-4"],
            // A painter's palette: Personalization.
            // A phone: the Android page.
            Icon::Phone => &["M8.5 3h7A1.5 1.5 0 0 1 17 4.5v15a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 7 19.5v-15A1.5 1.5 0 0 1 8.5 3z", "M11 18h2"],
            Icon::Copy => &["M10 9h8.5A1.5 1.5 0 0 1 20 10.5v8.5a1.5 1.5 0 0 1-1.5 1.5H10A1.5 1.5 0 0 1 8.5 19v-8.5A1.5 1.5 0 0 1 10 9z", "M5 15V5.5A1.5 1.5 0 0 1 6.5 4H15"],
            Icon::More => &["M7 12a1.2 1.2 0 1 1-2.4 0a1.2 1.2 0 1 1 2.4 0", "M13.2 12a1.2 1.2 0 1 1-2.4 0a1.2 1.2 0 1 1 2.4 0", "M19.4 12a1.2 1.2 0 1 1-2.4 0a1.2 1.2 0 1 1 2.4 0"],
            Icon::Chats => &["M5 5h14a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 16h-8l-4.5 3.5V16H5a1.5 1.5 0 0 1-1.5-1.5v-8A1.5 1.5 0 0 1 5 5z"],
            Icon::Plus => &["M12 5v14M5 12h14"],
            Icon::Search => &["M17 10.5a6.5 6.5 0 1 1-13 0a6.5 6.5 0 1 1 13 0", "M15.5 15.5L20 20"],
            Icon::Mic => &["M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3z", "M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21"],
            Icon::Send => &["M12 19V5", "M5.5 11.5L12 5l6.5 6.5"],
            Icon::Stop => &["M8 7h8a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1z"],
            Icon::Attach => &["M20 11.5l-7.8 7.8a5 5 0 0 1-7-7L13 4.5a3.3 3.3 0 0 1 4.7 4.7l-7.8 7.8a1.7 1.7 0 0 1-2.4-2.4l7.1-7.1"],
            Icon::Pin => &["M9 4h6l-1 6 3 3H7l3-3z", "M12 13v7"],
            Icon::Folder => &["M3.5 6.5A1.5 1.5 0 0 1 5 5h4.5l2 2.5H19a1.5 1.5 0 0 1 1.5 1.5v8.5A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z"],
            Icon::File => &["M13.5 3H7a1.5 1.5 0 0 0-1.5 1.5v15A1.5 1.5 0 0 0 7 21h10a1.5 1.5 0 0 0 1.5-1.5V8z", "M13.5 3v5h5"],
            Icon::Edit => &["M15 5l4 4L9 19H5v-4z", "M13 7l4 4"],
            Icon::Close => &["M6 6l12 12M18 6L6 18"],
            Icon::Sidebar => &["M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z", "M9.5 4v16"],
            Icon::Check => &["M5 12.5l4.5 4.5L19 7.5"],
            Icon::ChevronDown => &["M7 10l5 5 5-5"],
            Icon::ChevronRight => &["M10 7l5 5-5 5"],
            Icon::Sliders => &["M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1", "M17 6a2 2 0 1 1-4 0a2 2 0 1 1 4 0", "M11 12a2 2 0 1 1-4 0a2 2 0 1 1 4 0", "M19 18a2 2 0 1 1-4 0a2 2 0 1 1 4 0"],
            Icon::External => &["M14 4h6v6M20 4l-9 9", "M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"],
            Icon::Globe => &["M20.5 12a8.5 8.5 0 1 1-17 0a8.5 8.5 0 1 1 17 0", "M3.5 12h17", "M12 3.5c2.5 2.5 3.5 5.5 3.5 8.5s-1 6-3.5 8.5c-2.5-2.5-3.5-5.5-3.5-8.5s1-6 3.5-8.5z"],
            Icon::Trash => &["M5 7h14", "M9.5 7V5h5v2", "M7 7l1 13h8l1-13"],
            Icon::Download => &["M12 4v11", "M7.5 10.5L12 15l4.5-4.5", "M5 19.5h14"],
            Icon::Speaker => &["M11 5L6.5 9H3.5v6h3l4.5 4z", "M15.5 9a4.5 4.5 0 0 1 0 6", "M18.5 6a8.5 8.5 0 0 1 0 12"],
            Icon::Camera => &["M4 8.5h3l1.5-2.5h7L17 8.5h3v10.5H4z", "M15.2 13.5a3.2 3.2 0 1 1-6.4 0a3.2 3.2 0 1 1 6.4 0"],
            Icon::ThumbUp => &["M7.5 10.5v9h-3v-9z", "M7.5 10.5l3.5-6.5c1.2 0 2 .9 1.8 2.1L12.3 9h5.3a1.8 1.8 0 0 1 1.8 2.1l-1.2 6.6a2 2 0 0 1-2 1.8H7.5"],
            Icon::ThumbDown => &["M7.5 13.5v-9h-3v9z", "M7.5 13.5l3.5 6.5c1.2 0 2-.9 1.8-2.1L12.3 15h5.3a1.8 1.8 0 0 0 1.8-2.1l-1.2-6.6a2 2 0 0 0-2-1.8H7.5"],
            Icon::Waves => &["M4 10v4", "M8 7v10", "M12 4v16", "M16 7v10", "M20 10v4"],
            Icon::Sun => &["M15.5 12a3.5 3.5 0 1 1-7 0a3.5 3.5 0 1 1 7 0", "M12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6l1.4 1.4M17 17l1.4 1.4M5.6 18.4L7 17M17 7l1.4-1.4"],
            Icon::Clock => &["M20.5 12a8.5 8.5 0 1 1-17 0a8.5 8.5 0 1 1 17 0", "M12 7.5V12l3 2"],
            Icon::Image => &["M4 5h16v14H4z", "M4 16l4.5-4.5 3.5 3.5 2.5-2.5L20 18", "M16.5 9a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0"],
            Icon::Palette => &["M12 3.5a8.5 8.5 0 1 0 0 17c1.4 0 2-1 1.5-2.1-.6-1.3.2-2.4 1.6-2.4H17a3.5 3.5 0 0 0 3.5-3.5c0-5-3.8-9-8.5-9z", "M8.6 10.2a.9.9 0 1 1-1.8 0a.9.9 0 1 1 1.8 0", "M12.4 7.6a.9.9 0 1 1-1.8 0a.9.9 0 1 1 1.8 0", "M16.4 9.4a.9.9 0 1 1-1.8 0a.9.9 0 1 1 1.8 0"],
        }
    }

    /// Draw it at `at` (top left), `size` pixels wide.
    pub fn draw(self, f: &mut Frame, at: Point, size: f32, color: Color) {
        f.with_save(|f| {
            f.translate(Vector::new(at.x, at.y));
            f.scale(size / 24.0);
            let p = Path::new(|b| {
                for d in self.d() {
                    svgpath::add(b, d);
                }
            });
            // Bold line icons: 2.1, round ends, no fill (Duskfall 2.0).
            f.stroke(&p, stroke(color, 2.1));
        });
    }
}

/// One icon as a small canvas.
pub struct IconArt {
    pub icon: Icon,
    pub color: Color,
}

impl<M> canvas::Program<M> for IconArt {
    type State = Kept;
    fn draw(&self, kept: &Kept, renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let key = fx::key_of((self.icon, fx::color_key(self.color)));
        vec![kept.draw(renderer, bounds.size(), key, |f| {
            let s = bounds.width.min(bounds.height);
            self.icon.draw(f, Point::new((bounds.width - s) / 2.0, (bounds.height - s) / 2.0), s, self.color);
        })]
    }
}

// ------------------------------------------------------------------ health ring

/// The thick aurora along a line (teal into blue into violet), at strength `a`.
fn aurora(from: Point, to: Point, a: f32) -> gradient::Linear {
    gradient::Linear::new(from, to).add_stop(0.0, alpha(crate::style::a1(), a)).add_stop(0.55, alpha(a2(), a)).add_stop(1.0, alpha(a3(), a))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Good,
    Note,
    Problem,
    Unknown,
}

/// The Home page's ring: an open ring with a moon riding in its gap, slowly
/// orbiting, and a mark in the middle saying how things are. The moon runs
/// on the effects' clock as the window redraws (it used to move only when
/// the page was rebuilt, so it jumped).
pub struct HealthRing {
    pub mark: Mark,
}

impl<M> canvas::Program<M> for HealthRing {
    type State = ();
    /// Duskfall (5.120) with Ev's orbit kept: the ring is one clean arc in
    /// the accent gradient with an open gap, and a moon rides round in the
    /// gap, one turn every 14 s. It is the only thing in the apps that moves
    /// by itself (Ev's call over the standard's "no perpetual motion"): it
    /// stops without the focus, on two cores or fewer, and with reduced
    /// motion, where the moon rests at the top.
    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let t = if fx::calm() { 0.0 } else { fx::motion_clock() };
        if fx::moving() {
            fx::frame_in(0.05);
        }
        let mut f = Frame::new(renderer, bounds.size());
        let s = bounds.width.min(bounds.height) / 140.0;
        f.translate(Vector::new((bounds.width - 140.0 * s) / 2.0, (bounds.height - 140.0 * s) / 2.0));
        f.scale(s);
        let c = Point::new(70.0, 70.0);
        let r = 58.0;
        // The moon (13 wide) sits in the gap with clear space on both sides;
        // the round line ends reach 3.5 into the gap.
        let gap = (13.0 + 12.0 + 7.0) / r;
        let turn = -PI / 2.0 + phase(t, 14.0) * TAU;
        // It sits straight on the art: a soft dark edge keeps it clear of the
        // stars behind.
        for (w, a) in [(23.0, 0.07), (18.0, 0.08), (13.0, 0.10)] {
            f.stroke(&Path::circle(c, r), Stroke { style: Style::Solid(crate::style::shade(a)), width: w, ..Stroke::default() });
        }
        let ring = Path::new(|b| b.arc(canvas::path::Arc { center: c, radius: r, start_angle: (turn + gap / 2.0).into(), end_angle: (turn + TAU - gap / 2.0).into() }));
        f.stroke(&ring, Stroke { style: Style::Gradient(aurora(Point::new(14.0, 126.0), Point::new(126.0, 14.0), 1.0).into()), width: 7.0, line_cap: LineCap::Round, ..Stroke::default() });
        let moon = Point::new(c.x + r * turn.cos(), c.y + r * turn.sin());
        f.fill(&Path::circle(moon, 11.0), alpha(a2(), 0.28));
        f.fill(&Path::circle(moon, 6.5), crate::style::TEXT);
        match self.mark {
            Mark::Good => f.stroke(&path("M55 71l10 10 21-23"), stroke(crate::style::a1(), 6.0)),
            Mark::Note => {
                f.stroke(&path("M70 48v26"), stroke(AMBER, 8.0));
                f.fill(&Path::circle(Point::new(70.0, 90.0), 5.0), AMBER);
            }
            Mark::Problem => {
                f.stroke(&path("M70 48v26"), stroke(RED, 8.0));
                f.fill(&Path::circle(Point::new(70.0, 90.0), 5.0), RED);
            }
            Mark::Unknown => f.stroke(&path("M60 60a10 10 0 1 1 14 9c-3 1.5-4 3-4 7M70 88v1"), stroke(a2(), 7.0)),
        }
        vec![f.into_geometry()]
    }
}

// ------------------------------------------------------------------ update ring

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdState {
    UpToDate,
    Checking,
    Preparing,
    Ready,
    Failed,
}

pub struct UpdateRing {
    pub state: UpdState,
    /// 0 to 100 while preparing.
    pub pct: f32,
    /// When the window opened, for the turning arc while checking.
    pub since: Instant,
}

impl<M> canvas::Program<M> for UpdateRing {
    type State = Kept;
    fn draw(&self, kept: &Kept, renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        // Only the arc while checking moves (20 frames a second, while the
        // window has the focus); every other state is drawn once.
        let t = if self.state == UpdState::Checking { self.since.elapsed().as_secs_f32() } else { 0.0 };
        if self.state == UpdState::Checking && fx::focused() {
            fx::frame_in(0.05);
        }
        let key = fx::key_of((self.state as u8, self.pct.to_bits(), t.to_bits(), crate::style::pal().id));
        vec![kept.draw(renderer, bounds.size(), key, |f| self.paint(f, bounds, t))]
    }
}

impl UpdateRing {
    fn paint(&self, f: &mut Frame, bounds: Rectangle, t: f32) {
        let s = bounds.width.min(bounds.height) / 180.0;
        f.translate(Vector::new((bounds.width - 180.0 * s) / 2.0, (bounds.height - 180.0 * s) / 2.0));
        f.scale(s);
        let c = Point::new(90.0, 90.0);
        let r = 74.0;
        f.stroke(&Path::circle(c, r), Stroke { style: Style::Solid(crate::style::TRACK), width: 10.0, ..Stroke::default() });
        let full = |f: &mut Frame, color: Color| f.stroke(&Path::circle(c, r), Stroke { style: Style::Solid(color), width: 10.0, ..Stroke::default() });
        // Done: the whole ring in the thick aurora (5.101).
        let lit = |f: &mut Frame| {
            f.stroke(&Path::circle(c, r), Stroke { style: Style::Gradient(aurora(Point::new(16.0, 164.0), Point::new(164.0, 16.0), 1.0).into()), width: 10.0, ..Stroke::default() });
        };
        match self.state {
            UpdState::UpToDate => {
                lit(f);
                f.stroke(&path("M70 92l14 14 28-30"), stroke(GREEN, 9.0));
            }
            UpdState::Ready => {
                lit(f);
                f.stroke(&path("M66 90a24 24 0 1 0 8-18"), stroke(GREEN, 8.0));
                f.stroke(&path("M70 60v14h14"), stroke(GREEN, 8.0));
            }
            UpdState::Failed => {
                full(f, AMBER);
                f.stroke(&path("M90 66v30"), stroke(AMBER, 9.0));
                f.fill(&Path::circle(Point::new(90.0, 114.0), 5.5), AMBER);
            }
            UpdState::Checking => {
                let a = phase(t, 1.2) * TAU;
                f.stroke(
                    &Path::new(|b| b.arc(canvas::path::Arc { center: c, radius: 40.0, start_angle: (a - PI / 2.0).into(), end_angle: a.into() })),
                    stroke(soft(), 8.0),
                );
            }
            UpdState::Preparing => {
                let p = (self.pct / 100.0).clamp(0.0, 1.0);
                if p > 0.0 {
                    let arc = Path::new(|b| b.arc(canvas::path::Arc { center: c, radius: r, start_angle: (-PI / 2.0).into(), end_angle: (-PI / 2.0 + TAU * p).into() }));
                    f.stroke(&arc, Stroke { style: Style::Gradient(aurora(Point::new(16.0, 164.0), Point::new(164.0, 16.0), 1.0).into()), width: 10.0, line_cap: LineCap::Round, ..Stroke::default() });
                }
                f.fill_text(Text {
                    content: format!("{}%", self.pct.round() as u32),
                    position: Point::new(90.0, 92.0),
                    color: crate::style::TEXT,
                    size: 34.0.into(),
                    font: crate::style::DISPLAY,
                    horizontal_alignment: Horizontal::Center,
                    vertical_alignment: Vertical::Center,
                    ..Text::default()
                });
            }
        }
    }
}

// ------------------------------------------------------------------ tour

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

impl<M> canvas::Program<M> for TourArt {
    type State = ();
    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        // 30 frames a second, also while another window has the focus.
        fx::frame_in(1.0 / 30.0);
        let t = self.since.elapsed().as_secs_f32();
        let mut f = Frame::new(renderer, bounds.size());
        if self.layer <= 1 {
            // The picture's own background, the same as the demo's.
            let bg = gradient::Linear::new(Point::ORIGIN, Point::new(0.0, bounds.height)).add_stop(0.0, rgb(0x0e, 0x14, 0x27)).add_stop(1.0, NAVY);
            f.fill_rectangle(Point::ORIGIN, bounds.size(), bg);
        }
        f.with_save(|f| {
            stage(f, bounds.size(), self.screen == 0);
            match self.screen {
                0 => night(f, t, self.layer, over(bounds.size())),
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
fn night(f: &mut Frame, t: f32, layer: u8, over: f32) {
    use iced::widget::canvas::Image;
    match layer {
        1 => return f.draw_image(Rectangle::new(Point::ORIGIN, Size::new(800.0, 360.0)), Image::new(NIGHT_BACK.clone())),
        3 => return f.draw_image(Rectangle::new(Point::new(0.0, -over), Size::new(800.0, 360.0)), Image::new(NIGHT_FRONT.clone())),
        4 => {
            f.translate(Vector::new(0.0, -over));
            return telescope(f, t);
        }
        _ => {}
    }
    static STARS: LazyLock<Vec<(f32, f32, f32, f32, f32)>> = LazyLock::new(|| stars(110, 7));
    draw_stars(f, t, &STARS, &[(656.0, 100.0, 38.0), (150.0, 78.0, 17.0)]);
    f.translate(Vector::new(0.0, -over));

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
    use iced::widget::canvas::Image;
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
