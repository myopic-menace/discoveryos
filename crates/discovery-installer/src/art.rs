//! Duskfall 2.0's art and the glass over it (5.121): the fan of petals at
//! the top of the opening screen (Ground Control's Home, the one screen that
//! has it), the frosted cards that start over it, and the glass outline.
//!
//! The art is a still picture made once from the standard's own drawing
//! (`assets/duskfall/fan.png`). It scrolls with the page. iced cannot blur
//! what is behind a surface, but the art never moves under a card, so each
//! frosted card's glass is worked out here once, from a small blurred copy of
//! the art (`fan-blur.png`), and kept until the card changes size or place.

use crate::fx;
use crate::style;
use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{image as pic, mouse, overlay, renderer, Clipboard, Renderer as _, Shell, Widget};
use iced::event::{self, Event};
use iced::widget::canvas::{self, Frame, Path, Stroke};
use iced::widget::image::Handle;
use iced::{Color, Element, Length, Point, Rectangle, Size, Vector};
use std::cell::{Cell, RefCell};
use std::sync::LazyLock;

/// The art's size at its largest, in the window's own units.
const W: f32 = 1232.0;
const H: f32 = 741.0;
/// It is whole down to here, then fades out, gone at `GONE`.
const WHOLE: f32 = 330.0;
const GONE: f32 = 520.0;
/// The outer edges fade too, for windows wider than the art.
const SIDE: f32 = 90.0;
/// The blurred copy has one point for each 8 by 8 of the art.
const STEP: f32 = 8.0;

// ---------------------------------------------------------------- colour

fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// About what lies under the art and the cards over it, to work the colours
/// out against (`style::UNDER_MID`).
fn under() -> [f32; 3] {
    let c = style::UNDER_MID;
    [c.r, c.g, c.b]
}

/// The colour to paint at strength `a` so that it ends up looking like `want`
/// over the backdrop. The standard blends as CSS does; the GPU blends in
/// linear light, where the same colour at the same strength comes out
/// lighter.
fn painted(want: [f32; 3], a: f32) -> [f32; 3] {
    if a <= 0.004 {
        return want;
    }
    let u = under();
    [0, 1, 2].map(|i| to_srgb(((to_linear(want[i]) - (1.0 - a) * to_linear(u[i])) / a).clamp(0.0, 1.0)))
}

/// A fixed pattern that hides the steps between dark colours (ordered dither).
fn dither(x: usize, y: usize) -> f32 {
    const BAYER: [[f32; 4]; 4] = [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];
    BAYER[y % 4][x % 4] / 16.0 - 0.47
}

fn byte(v: f32, d: f32) -> u8 {
    (v * 255.0 + d).round().clamp(0.0, 255.0) as u8
}

// ---------------------------------------------------------------- the pictures

/// Width, height and pixels.
struct Pixels(usize, usize, Vec<u8>);

fn read(data: &[u8]) -> Option<Pixels> {
    let mut r = png::Decoder::new(data).read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    Some(Pixels(info.width as usize, info.height as usize, buf))
}

/// How much of the art shows at a place on it.
fn mask(x: f32, y: f32) -> f32 {
    ((GONE - y) / (GONE - WHOLE)).clamp(0.0, 1.0) * (x / SIDE).clamp(0.0, 1.0) * ((W - x) / SIDE).clamp(0.0, 1.0)
}

/// The art, faded at its lower and outer edges.
static FAN: LazyLock<Option<Handle>> = LazyLock::new(|| {
    let Pixels(w, h, rgb) = read(include_bytes!("../../../assets/duskfall/fan.png"))?;
    let u = under();
    // Nothing shows below the fade, so those rows are left out.
    let rows = h.min((GONE / H * h as f32).ceil() as usize);
    let mut out = Vec::with_capacity(w * rows * 4);
    for y in 0..rows {
        for x in 0..w {
            let i = (y * w + x) * 3;
            let a = mask((x as f32 + 0.5) / w as f32 * W, (y as f32 + 0.5) / h as f32 * H);
            let d = dither(x, y);
            if a >= 1.0 {
                out.extend([0, 1, 2].map(|c| byte(rgb[i + c] as f32 / 255.0, d)));
                out.push(255);
            } else {
                let want = [0, 1, 2].map(|c| rgb[i + c] as f32 / 255.0 * a + u[c] * (1.0 - a));
                out.extend(painted(want, a).map(|v| byte(v, d)));
                out.push(byte(a, d));
            }
        }
    }
    Some(Handle::from_rgba(w as u32, rows as u32, out))
});

/// The blurred copy: colours already weighed by how much of the art shows.
static BLUR: LazyLock<Option<Pixels>> = LazyLock::new(|| read(include_bytes!("../../../assets/duskfall/fan-blur.png")));

/// Gets the pictures ready away from the window, so opening it does not wait.
pub fn prepare() {
    std::thread::spawn(|| {
        LazyLock::force(&FAN);
        LazyLock::force(&BLUR);
    });
}

/// The blurred art at a place on it: its colour, weighed, and how much shows.
fn blurred(b: &Pixels, x: f32, y: f32) -> [f32; 4] {
    let (w, h) = (b.0, b.1);
    let fx = (x / STEP - 0.5).clamp(0.0, w as f32 - 1.0);
    let fy = (y / STEP - 0.5).clamp(0.0, h as f32 - 1.0);
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (kx, ky) = (fx - x0 as f32, fy - y0 as f32);
    let at = |x: usize, y: usize, c: usize| b.2[(y * w + x) * 4 + c] as f32;
    [0, 1, 2, 3].map(|c| {
        let top = at(x0, y0, c) * (1.0 - kx) + at(x1, y0, c) * kx;
        let low = at(x0, y1, c) * (1.0 - kx) + at(x1, y1, c) * kx;
        (top * (1.0 - ky) + low * ky) / 255.0
    })
}

/// How much of a point lies inside a box with round corners (0 to 1, soft
/// over one unit at the edge).
fn inside(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let qx = (x - w / 2.0).abs() - (w / 2.0 - r);
    let qy = (y - h / 2.0).abs() - (h / 2.0 - r);
    let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
    (0.5 - d).clamp(0.0, 1.0)
}

/// Frosted Glass (`--sk-frost`) for a card of `w` by `h` whose top left
/// corner is at `at` on the art, which is drawn at `scale`: the art behind it
/// blurred by 20 and a little more colourful, `#090D1B` over that at `tint`,
/// and a sheen at 145 degrees.
fn glass(blur: &Pixels, w: usize, h: usize, at: Point, scale: f32, radius: f32, tint: f32) -> Vec<u8> {
    let u = under();
    let base = [style::GLASS.r, style::GLASS.g, style::GLASS.b];
    let (sheen_a, sheen_b) = ([0.839, 0.886, 1.0], [0.627, 0.667, 0.902]);
    let (dir_x, dir_y) = (145f32.to_radians().sin(), -145f32.to_radians().cos());
    let (wf, hf) = (w as f32, h as f32);
    let long = wf * dir_x.abs() + hf * dir_y.abs();
    let tone = |px: f32, py: f32| -> [f32; 4] {
        let b = blurred(blur, (at.x + px) / scale, (at.y + py) / scale);
        let behind = [0, 1, 2].map(|c| b[c] + u[c] * (1.0 - b[3]));
        // saturate(1.35)
        let grey = 0.213 * behind[0] + 0.715 * behind[1] + 0.072 * behind[2];
        let k = (((px - wf / 2.0) * dir_x + (py - hf / 2.0) * dir_y) / long + 0.5).clamp(0.0, 1.0);
        let sheen = 0.14 + (0.04 - 0.14) * k;
        let want = [0, 1, 2].map(|c| {
            let v = (grey + (behind[c] - grey) * 1.35).clamp(0.0, 1.0);
            let v = v * (1.0 - tint) + base[c] * tint;
            v * (1.0 - sheen) + (sheen_a[c] + (sheen_b[c] - sheen_a[c]) * k) * sheen
        });
        // Where the art has faded the backdrop shows through the glass.
        let a = 1.0 - (1.0 - tint) * (1.0 - b[3]) * (1.0 - sheen);
        let [r, g, b] = painted(want, a);
        [r, g, b, a]
    };
    // It is smooth all over, so it is worked out at every fourth place and
    // filled in between: quick enough to keep up with a window being resized.
    let mix = |a: [f32; 4], b: [f32; 4], k: f32| [0, 1, 2, 3].map(|c| a[c] + (b[c] - a[c]) * k);
    let across = w / 4 + 2;
    let line = |j: usize| -> Vec<[f32; 4]> { (0..across).map(|i| tone(i as f32 * 4.0, j as f32 * 4.0)).collect() };
    let (mut above, mut below) = (line(0), line(1));
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        if y > 0 && y % 4 == 0 {
            above = std::mem::replace(&mut below, line(y / 4 + 1));
        }
        let ky = ((y % 4) as f32 + 0.5) / 4.0;
        for x in 0..w {
            let (i, kx) = (x / 4, ((x % 4) as f32 + 0.5) / 4.0);
            let [r, g, b, a] = mix(mix(above[i], above[i + 1], kx), mix(below[i], below[i + 1], kx), ky);
            let d = dither(x, y);
            out.extend([byte(r, d), byte(g, d), byte(b, d)]);
            out.push(byte(a * inside(x as f32 + 0.5, y as f32 + 0.5, wf, hf, radius), 0.0));
        }
    }
    out
}

/// The clean outline over the glass (`--sk-outline`): 1.3 wide inside the
/// edge, white from the top left through `#E3EAFF` to `#F3EBFF`, at 62%.
pub fn outline(f: &mut Frame, size: Size, radius: f32) {
    let (w, h) = (size.width, size.height);
    let i = 0.65;
    let (dx, dy) = (140f32.to_radians().sin(), -140f32.to_radians().cos());
    let half = (w * dx.abs() + h * dy.abs()) / 2.0;
    let c = Point::new(w / 2.0, h / 2.0);
    let at = |s: f32| Point::new(c.x + dx * half * s, c.y + dy * half * s);
    let tone = |c: Color, a: f32| style::alpha(c, style::ice(a * 0.62).a);
    let g = canvas::gradient::Linear::new(at(-1.0), at(1.0))
        .add_stop(0.0, tone(style::OUTLINE[0], 1.0))
        .add_stop(0.45, tone(style::OUTLINE[1], 0.42))
        .add_stop(1.0, tone(style::OUTLINE[2], 0.75));
    let line = Path::rounded_rectangle(Point::new(i, i), Size::new(w - 2.0 * i, h - 2.0 * i), (radius - i).into());
    f.stroke(&line, Stroke { style: canvas::Style::Gradient(g.into()), width: 1.3, ..Stroke::default() });
}

// ---------------------------------------------------------------- where the art is

/// Where the art lies, in the page's own places, and how large it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placed {
    at: Point,
    scale: f32,
}

thread_local! {
    /// The art under what is being drawn now, if any.
    static ART: Cell<Option<Placed>> = const { Cell::new(None) };
}

/// The art's size for a window: the standard's `width / 412`, from .85 to
/// 1.3, against the picture's own 1.3.
fn scale_for(window: f32) -> f32 {
    (window / 412.0).clamp(0.85, 1.3) / 1.3
}

/// A page with the art at its top. The art is part of the page, so it
/// scrolls away with it. `center` is the middle of the page's column.
pub struct OnArt<'a, M> {
    content: Element<'a, M>,
    center: f32,
    window: f32,
}

pub fn on_art<'a, M: 'a>(content: impl Into<Element<'a, M>>, center: f32, window: f32) -> Element<'a, M> {
    Element::new(OnArt { content: content.into(), center, window })
}

/// The parts of a wrapper that only pass on to what it holds.
macro_rules! pass_on {
    () => {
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
        fn layout(&self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
            let node = self.content.as_widget().layout(&mut tree.children[0], r, limits);
            layout::Node::with_children(node.size(), vec![node])
        }
        fn operate(&self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, op: &mut dyn Operation) {
            self.content.as_widget().operate(&mut tree.children[0], layout.children().next().unwrap(), r, op);
        }
        fn on_event(&mut self, tree: &mut Tree, event: Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &iced::Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, M>, vp: &Rectangle) -> event::Status {
            self.content.as_widget_mut().on_event(&mut tree.children[0], event, layout.children().next().unwrap(), cursor, r, cb, shell, vp)
        }
        fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
            self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, vp, r)
        }
        fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, r: &iced::Renderer, t: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
            self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, t)
        }
    };
}

fn picture(handle: Handle) -> pic::Image<Handle> {
    pic::Image { handle, filter_method: pic::FilterMethod::Linear, rotation: iced::Radians(0.0), opacity: 1.0, snap: true }
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for OnArt<'_, M> {
    pass_on!();

    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        use pic::Renderer as _;
        let b = layout.bounds();
        let scale = scale_for(self.window);
        let placed = Placed { at: Point::new((b.x + self.center - W * scale / 2.0).round(), b.y), scale };
        if let Some(fan) = FAN.as_ref() {
            let Size { width, height } = r.measure_image(fan);
            let area = Rectangle { x: placed.at.x, y: placed.at.y, width: W * scale, height: W * scale * height as f32 / width as f32 };
            if area.intersects(vp) {
                r.draw_image(picture(fan.clone()), area);
            }
        }
        let before = ART.replace(Some(placed));
        // Pictures are drawn over the boxes beside them, so the page goes in
        // a layer of its own.
        r.with_layer(*vp, |r| self.content.as_widget().draw(&tree.children[0], r, theme, style, layout.children().next().unwrap(), cursor, vp));
        ART.set(before);
    }
}

// ---------------------------------------------------------------- a card on a page with art

/// A card's surface: frosted glass if the card starts over the art, the
/// raised surface anywhere else (the standard's rule: glass only over art).
/// The content brings no fill or shadow of its own.
pub struct Surface<'a, M> {
    content: Element<'a, M>,
    radius: f32,
    tint: f32,
}

pub fn surface<'a, M: 'a>(content: impl Into<Element<'a, M>>, radius: f32) -> Element<'a, M> {
    Element::new(Surface { content: content.into(), radius, tint: 0.46 })
}

/// The same for a button that sits straight on the art, where its brightest
/// petals may run behind the label: a deeper tint keeps the words clear.
pub fn deep<'a, M: 'a>(content: impl Into<Element<'a, M>>, radius: f32) -> Element<'a, M> {
    Element::new(Surface { content: content.into(), radius, tint: 0.72 })
}

/// What a frosted surface was worked out for: its size, place and scale.
type GlassKey = (u32, u32, i32, i32, u32);

#[derive(Default)]
struct SurfaceState {
    glass: RefCell<Option<(GlassKey, Handle)>>,
    line: canvas::Cache,
    raised: fx::Edges,
}

/// A box moved to whole places, so its thin outline is never cut at an edge.
fn snapped(b: Rectangle) -> Rectangle {
    let (x, y) = (b.x.round(), b.y.round());
    Rectangle { x, y, width: (b.x + b.width).round() - x, height: (b.y + b.height).round() - y }
}

/// Whether a card at `b` starts over the art.
fn over(art: Option<Placed>, b: Rectangle) -> Option<Placed> {
    art.filter(|a| b.y - a.at.y < GONE * a.scale)
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Surface<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SurfaceState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(SurfaceState::default())
    }

    pass_on!();

    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        use pic::Renderer as _;
        let b = layout.bounds();
        let st = tree.state.downcast_ref::<SurfaceState>();
        let inner = layout.children().next().unwrap();
        let (art, blur) = match (over(ART.get(), b), BLUR.as_ref()) {
            (Some(a), Some(blur)) if b.width >= 8.0 && b.height >= 8.0 => (a, blur),
            _ => {
                fx::raised_under(r, b, self.radius);
                self.content.as_widget().draw(&tree.children[0], r, theme, style, inner, cursor, vp);
                fx::raised_over(r, b, self.radius, &st.raised);
                return;
            }
        };
        if !b.intersects(vp) {
            return;
        }
        let b = snapped(b);
        let at = Point::new(b.x - art.at.x, b.y - art.at.y);
        let key = (b.width.round() as u32, b.height.round() as u32, at.x.round() as i32, at.y.round() as i32, art.scale.to_bits());
        let mut kept = st.glass.borrow_mut();
        if kept.as_ref().map(|k| k.0) != Some(key) {
            let px = glass(blur, key.0 as usize, key.1 as usize, at, art.scale, self.radius, self.tint);
            *kept = Some((key, Handle::from_rgba(key.0, key.1, px)));
            st.line.clear();
        }
        if let Some((_, h)) = kept.as_ref() {
            r.draw_image(picture(h.clone()), b);
        }
        r.with_layer(*vp, |r| {
            self.content.as_widget().draw(&tree.children[0], r, theme, style, inner, cursor, vp);
            let g = st.line.draw(r, b.size(), |f| outline(f, b.size(), self.radius));
            r.with_translation(Vector::new(b.x, b.y), |r| r.draw_geometry(g));
        });
    }
}

// ---------------------------------------------------------------- the side bar's glass

/// Outline Glass (`--sk-frost-nav`) round a container styled
/// `style::nav_glass`: the outline over it.
pub struct Outlined<'a, M> {
    content: Element<'a, M>,
    radius: f32,
}

pub fn outlined<'a, M: 'a>(content: impl Into<Element<'a, M>>, radius: f32) -> Element<'a, M> {
    Element::new(Outlined { content: content.into(), radius })
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Outlined<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<fx::Kept>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(fx::Kept::default())
    }

    pass_on!();

    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        let b = layout.bounds();
        self.content.as_widget().draw(&tree.children[0], r, theme, style, layout.children().next().unwrap(), cursor, vp);
        let kept = tree.state.downcast_ref::<fx::Kept>();
        let g = kept.draw(r, b.size(), 0, |f| outline(f, b.size(), self.radius));
        r.with_layer(b, |r| r.with_translation(Vector::new(b.x, b.y), |r| r.draw_geometry(g)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pictures_open_and_match_in_shape() {
        let Pixels(w, h, px) = read(include_bytes!("../../../assets/duskfall/fan.png")).unwrap();
        assert_eq!(px.len(), w * h * 3);
        assert!((w as f32 / h as f32 - W / H).abs() < 0.005, "{w}x{h}");
        let b = BLUR.as_ref().unwrap();
        assert_eq!(b.2.len(), b.0 * b.1 * 4);
        assert_eq!(b.0, (W / STEP) as usize);
        assert!(FAN.is_some());
    }

    #[test]
    fn the_art_is_whole_at_the_top_and_gone_at_520() {
        assert_eq!(mask(W / 2.0, 0.0), 1.0);
        assert_eq!(mask(W / 2.0, WHOLE), 1.0);
        assert!((mask(W / 2.0, 425.0) - 0.5).abs() < 1e-3);
        assert_eq!(mask(W / 2.0, GONE), 0.0);
        assert_eq!(mask(0.0, 100.0), 0.0);
        let b = BLUR.as_ref().unwrap();
        assert!(blurred(b, W / 2.0, 620.0)[3] < 0.01, "nothing is left below the fade");
    }

    #[test]
    fn only_cards_that_start_over_the_art_are_glass() {
        let art = Some(Placed { at: Point::new(0.0, 0.0), scale: 1.0 });
        let card = |y: f32| Rectangle { x: 300.0, y, width: 300.0, height: 130.0 };
        assert!(over(art, card(400.0)).is_some());
        assert!(over(art, card(519.0)).is_some());
        assert!(over(art, card(521.0)).is_none());
        assert!(over(None, card(10.0)).is_none(), "other pages have no art");
    }

    #[test]
    fn words_on_the_glass_can_be_read_wherever_it_sits() {
        // Secondary text on frost, `#CBD3E8`, against the brightest pixel of
        // the glass, for a card anywhere over the art: 4.5 to 1 or better.
        let lum = |c: [f32; 3]| 0.2126 * to_linear(c[0]) + 0.7152 * to_linear(c[1]) + 0.0722 * to_linear(c[2]);
        let ink = lum([style::ON_FROST.r, style::ON_FROST.g, style::ON_FROST.b]);
        let (b, u) = (BLUR.as_ref().unwrap(), under());
        for (y, tint) in [(330.0, 0.46), (200.0, 0.72)] {
            let (w, h) = (900usize, 150usize);
            let px = glass(b, w, h, Point::new(166.0, y), 1.0, 22.0, tint);
            let worst = px
                .chunks(4)
                .filter(|p| p[3] > 100)
                .map(|p| {
                    let a = p[3] as f32 / 255.0;
                    lum([0, 1, 2].map(|c| to_srgb(to_linear(p[c] as f32 / 255.0) * a + to_linear(u[c]) * (1.0 - a))))
                })
                .fold(0.0, f32::max);
            let ratio = (ink + 0.05) / (worst + 0.05);
            assert!(ratio >= 4.5, "at {y}: {ratio}");
        }
    }

    #[test]
    fn the_glass_has_round_corners() {
        let b = BLUR.as_ref().unwrap();
        let px = glass(b, 200, 100, Point::new(400.0, 300.0), 1.0, 22.0, 0.46);
        assert_eq!(px[3], 0, "the corner is clear");
        assert!(px[(50 * 200 + 100) * 4 + 3] > 100, "the middle is not");
    }
}
