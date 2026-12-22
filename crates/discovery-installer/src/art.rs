//! Sunrise and the glass over it (5.123): the sun coming up over the edge of
//! a planet, behind the opening screen (Ground Control's Home, the one screen
//! that has art). It is Ev's pick over the standard's fan of petals.
//!
//! The art is a still picture (`assets/space/sunrise.png`, drawn by
//! `tools/make-sunrise.py`). It is part of the page: it fills the window when
//! the page is at its top and scrolls with it. iced cannot blur what is behind
//! a surface, but the art never moves under a card, so each frosted card's
//! glass is worked out here once, from a small blurred copy of the art
//! (`sunrise-blur.png`), and kept until the card changes size or place.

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

/// The art's size, in its own units.
pub(crate) const W: f32 = 1440.0;
pub(crate) const H: f32 = 1200.0;
/// The top of the planet's edge, and where the sun is along it.
const EDGE: f32 = 500.0;
pub(crate) const SUN: f32 = 1130.0;
/// The blurred copy has one point for each 8 by 8 of the art.
const STEP: f32 = 8.0;

// ---------------------------------------------------------------- colour

fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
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
pub(crate) struct Pixels(pub usize, pub usize, pub Vec<u8>);

pub(crate) fn read(data: &[u8]) -> Option<Pixels> {
    let mut r = png::Decoder::new(data).read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    Some(Pixels(info.width as usize, info.height as usize, buf))
}

/// The art.
pub(crate) static SUNRISE: LazyLock<Option<Handle>> = LazyLock::new(|| {
    let Pixels(w, h, rgb) = read(include_bytes!("../../../assets/space/sunrise.png"))?;
    let rgba = rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect::<Vec<u8>>();
    Some(Handle::from_rgba(w as u32, h as u32, rgba))
});

/// The blurred copy.
static BLUR: LazyLock<Option<Pixels>> = LazyLock::new(|| read(include_bytes!("../../../assets/space/sunrise-blur.png")));

/// Gets the pictures ready away from the window, so opening it does not wait.
pub fn prepare() {
    std::thread::spawn(|| {
        LazyLock::force(&SUNRISE);
        LazyLock::force(&BLUR);
    });
}

/// The blurred art's colour at a place on it.
fn blurred(b: &Pixels, x: f32, y: f32) -> [f32; 3] {
    let (w, h) = (b.0, b.1);
    let fx = (x / STEP - 0.5).clamp(0.0, w as f32 - 1.0);
    let fy = (y / STEP - 0.5).clamp(0.0, h as f32 - 1.0);
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (kx, ky) = (fx - x0 as f32, fy - y0 as f32);
    let at = |x: usize, y: usize, c: usize| b.2[(y * w + x) * 3 + c] as f32;
    [0, 1, 2].map(|c| {
        let top = at(x0, y0, c) * (1.0 - kx) + at(x1, y0, c) * kx;
        let low = at(x0, y1, c) * (1.0 - kx) + at(x1, y1, c) * kx;
        (top * (1.0 - ky) + low * ky) / 255.0
    })
}

// ---------------------------------------------------------------- how it lies in the window

/// How the art lies behind a page: the window's size, and where the page's
/// words begin.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scene {
    window: Size,
    words: Point,
}

pub(crate) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Where the art's top left corner goes, and its scale, for it to cover the
/// whole window whatever its shape, with the top of the planet's edge at
/// `edge` and the sun well to the right.
pub(crate) fn cover(window: Size, edge: f32) -> (Point, f32) {
    let Size { width: w, height: h } = window;
    let scale = (w / 1400.0).max(edge / EDGE).max((h - edge) / (H - EDGE));
    let x = (w * 0.8 - SUN * scale).clamp((w - W * scale).min(0.0), 0.0);
    (Point::new(x, edge - EDGE * scale), scale)
}

/// A small picture of black to lay over the art, letting through as much
/// light as `light` says at each place in the window.
pub(crate) fn veil(window: Size, light: impl Fn(f32, f32) -> f32) -> Handle {
    let (w, h) = ((window.width / 4.0).ceil().max(1.0), (window.height / 4.0).ceil().max(1.0));
    let mut out = Vec::with_capacity((w * h * 4.0) as usize);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let l = light((x as f32 + 0.5) / w * window.width, (y as f32 + 0.5) / h * window.height);
            out.extend([0, 0, 0, byte(1.0 - l, dither(x, y))]);
        }
    }
    Handle::from_rgba(w as u32, h as u32, out)
}

impl Scene {
    /// Where the art's top left corner goes on the page, and its scale: the
    /// planet's edge is just under the ring.
    fn place(&self) -> (Point, f32) {
        // A narrow window has the row of pages above the ring.
        cover(self.window, (322.0 + (self.window.height - 720.0) * 0.345).max(self.words.y + 268.0))
    }

    /// How much of the art's light comes through at a place on the page (in
    /// linear light): it goes to black down the window, and there is a soft
    /// shade behind the words that sit straight on it.
    fn light(&self, x: f32, y: f32) -> f32 {
        let h = self.window.height;
        let shade = |cx: f32, cy: f32, rx: f32, ry: f32, a: f32| {
            let d = (((x - self.words.x - cx) / rx).powi(2) + ((y - self.words.y - cy) / ry).powi(2)).sqrt();
            1.0 - a * (1.0 - d).clamp(0.0, 1.0)
        };
        let words = shade(142.0, 32.0, 330.0, 90.0, 0.5) * shade(212.0, 178.0, 330.0, 170.0, 0.42);
        words.powf(2.2) * (1.0 - 0.93 * smooth(h * 0.60, h * 1.02, y))
    }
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
/// corner is at `at` on the page: the art behind it blurred by 20 and a little
/// more colourful (1.3), `#090D1B` over that at `tint`, and a sheen at 145 degrees.
fn glass(blur: &Pixels, w: usize, h: usize, at: Point, scene: &Scene, radius: f32, tint: f32) -> Vec<u8> {
    let (corner, scale) = scene.place();
    let base = [style::GLASS.r, style::GLASS.g, style::GLASS.b];
    let (sheen_a, sheen_b) = ([style::SHEEN[0].r, style::SHEEN[0].g, style::SHEEN[0].b], [style::SHEEN[1].r, style::SHEEN[1].g, style::SHEEN[1].b]);
    let (dir_x, dir_y) = (145f32.to_radians().sin(), -145f32.to_radians().cos());
    let (wf, hf) = (w as f32, h as f32);
    let long = wf * dir_x.abs() + hf * dir_y.abs();
    let tone = |px: f32, py: f32| -> [f32; 3] {
        let (x, y) = (at.x + px, at.y + py);
        let light = scene.light(x, y);
        let behind = blurred(blur, (x - corner.x) / scale, (y - corner.y) / scale).map(|c| to_srgb(to_linear(c) * light));
        // saturate(1.3)
        let grey = 0.213 * behind[0] + 0.715 * behind[1] + 0.072 * behind[2];
        let k = (((px - wf / 2.0) * dir_x + (py - hf / 2.0) * dir_y) / long + 0.5).clamp(0.0, 1.0);
        let sheen = 0.14 + (0.04 - 0.14) * k;
        [0, 1, 2].map(|c| {
            let v = (grey + (behind[c] - grey) * 1.3).clamp(0.0, 1.0);
            let v = v * (1.0 - tint) + base[c] * tint;
            v * (1.0 - sheen) + (sheen_a[c] + (sheen_b[c] - sheen_a[c]) * k) * sheen
        })
    };
    // It is smooth all over, so it is worked out at every fourth place and
    // filled in between: quick enough to keep up with a window being resized.
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * k);
    let across = w / 4 + 2;
    let line = |j: usize| -> Vec<[f32; 3]> { (0..across).map(|i| tone(i as f32 * 4.0, j as f32 * 4.0)).collect() };
    let (mut above, mut below) = (line(0), line(1));
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        if y > 0 && y % 4 == 0 {
            above = std::mem::replace(&mut below, line(y / 4 + 1));
        }
        let ky = ((y % 4) as f32 + 0.5) / 4.0;
        for x in 0..w {
            let (i, kx) = (x / 4, ((x % 4) as f32 + 0.5) / 4.0);
            let [r, g, b] = mix(mix(above[i], above[i + 1], kx), mix(below[i], below[i + 1], kx), ky);
            let d = dither(x, y);
            out.extend([byte(r, d), byte(g, d), byte(b, d)]);
            out.push(byte(inside(x as f32 + 0.5, y as f32 + 0.5, wf, hf, radius), 0.0));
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

/// A page with art: where its top left corner is now, and the art's scene.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placed {
    at: Point,
    scene: Scene,
}

thread_local! {
    /// The page being drawn now, if it has art.
    static ART: Cell<Option<Placed>> = const { Cell::new(None) };
}

/// A page with the art behind it, filling the window. The art is part of the
/// page, so it scrolls with it. `words` is where the page's words begin.
pub struct OnArt<'a, M> {
    content: Element<'a, M>,
    scene: Scene,
}

pub fn on_art<'a, M: 'a>(content: impl Into<Element<'a, M>>, window: Size, words: Point) -> Element<'a, M> {
    Element::new(OnArt { content: content.into(), scene: Scene { window, words } })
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

pub(crate) fn picture(handle: Handle) -> pic::Image<Handle> {
    pic::Image { handle, filter_method: pic::FilterMethod::Linear, rotation: iced::Radians(0.0), opacity: 1.0, snap: true }
}

/// The shade over the art, kept until the window's size changes.
#[derive(Default)]
struct Veil(RefCell<Option<(Scene, Handle)>>);

impl<M> Widget<M, iced::Theme, iced::Renderer> for OnArt<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Veil>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Veil::default())
    }

    pass_on!();

    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        use pic::Renderer as _;
        let b = layout.bounds();
        let scene = self.scene;
        // Under the art's end the page is black.
        r.fill_quad(renderer::Quad { bounds: b, ..renderer::Quad::default() }, style::VOID);
        let seen = Rectangle { height: scene.window.height, ..b };
        if let (Some(art), Some(clip)) = (SUNRISE.as_ref(), seen.intersection(vp)) {
            let mut shade = tree.state.downcast_ref::<Veil>().0.borrow_mut();
            if shade.as_ref().map(|v| v.0) != Some(scene) {
                *shade = Some((scene, veil(scene.window, |x, y| scene.light(x, y))));
            }
            let (corner, scale) = scene.place();
            r.with_layer(clip, |r| {
                r.draw_image(picture(art.clone()), Rectangle { x: b.x + corner.x, y: b.y + corner.y, width: W * scale, height: H * scale });
                if let Some((_, shade)) = shade.as_ref() {
                    r.draw_image(picture(shade.clone()), seen);
                }
            });
        }
        let before = ART.replace(Some(Placed { at: b.position(), scene }));
        // Pictures are drawn over the boxes beside them, so the page goes in
        // a layer of its own.
        r.with_layer(*vp, |r| self.content.as_widget().draw(&tree.children[0], r, theme, style, layout.children().next().unwrap(), cursor, vp));
        ART.set(before);
    }
}

// ---------------------------------------------------------------- a card on a page with art

/// A card's surface: frosted glass on the page with the art, the raised
/// surface anywhere else (the standard's rule: glass only over art).
/// The content brings no fill or shadow of its own.
pub struct Surface<'a, M> {
    content: Element<'a, M>,
    radius: f32,
    tint: f32,
}

pub fn surface<'a, M: 'a>(content: impl Into<Element<'a, M>>, radius: f32) -> Element<'a, M> {
    Element::new(Surface { content: content.into(), radius, tint: 0.46 })
}

/// The same for a button that sits straight on the art: a deeper tint keeps
/// its label clear.
pub fn deep<'a, M: 'a>(content: impl Into<Element<'a, M>>, radius: f32) -> Element<'a, M> {
    Element::new(Surface { content: content.into(), radius, tint: 0.72 })
}

/// What a frosted surface was worked out for: its size, place and scene.
type GlassKey = (u32, u32, i32, i32, Scene);

#[derive(Default)]
struct SurfaceState {
    glass: RefCell<Option<(GlassKey, Handle)>>,
}

/// A box moved to whole places, so its thin outline is never cut at an edge.
fn snapped(b: Rectangle) -> Rectangle {
    let (x, y) = (b.x.round(), b.y.round());
    Rectangle { x, y, width: (b.x + b.width).round() - x, height: (b.y + b.height).round() - y }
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
        let (art, blur) = match (ART.get(), BLUR.as_ref()) {
            (Some(a), Some(blur)) if b.width >= 8.0 && b.height >= 8.0 => (a, blur),
            _ => {
                fx::raised_under(r, b, self.radius);
                self.content.as_widget().draw(&tree.children[0], r, theme, style, inner, cursor, vp);
                return;
            }
        };
        if !b.intersects(vp) {
            return;
        }
        let b = snapped(b);
        let radius = self.radius.min(b.width / 2.0).min(b.height / 2.0);
        // The glass is a picture with nothing see-through in it, and a box's
        // shadow is drawn only outside the box: none shows through.
        fx::card_shadows(r, b, radius);
        let at = Point::new(b.x - art.at.x, b.y - art.at.y);
        let key = (b.width.round() as u32, b.height.round() as u32, at.x.round() as i32, at.y.round() as i32, art.scene);
        let mut kept = st.glass.borrow_mut();
        if kept.as_ref().map(|k| k.0) != Some(key) {
            let px = glass(blur, key.0 as usize, key.1 as usize, at, &art.scene, radius, self.tint);
            *kept = Some((key, Handle::from_rgba(key.0, key.1, px)));
        }
        if let Some((_, h)) = kept.as_ref() {
            r.draw_image(picture(h.clone()), b);
        }
        r.with_layer(*vp, |r| {
            self.content.as_widget().draw(&tree.children[0], r, theme, style, inner, cursor, vp);
        });
        // The faint outline, over the glass (pictures are drawn over boxes).
        r.with_layer(*vp, |r| fx::card_outline(r, b, radius));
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

    /// Windows of every shape, with where Home's words begin in them.
    fn scenes() -> Vec<Scene> {
        [(980.0, 720.0), (1440.0, 900.0), (1920.0, 1080.0), (3440.0, 1440.0), (800.0, 1400.0), (760.0, 480.0), (600.0, 900.0), (380.0, 700.0)]
            .map(|(w, h)| Scene { window: Size::new(w, h), words: if w < 760.0 { Point::new(14.0, 86.0) } else { Point::new(288.0, 28.0) } })
            .to_vec()
    }

    fn lum(c: [f32; 3]) -> f32 {
        0.2126 * to_linear(c[0]) + 0.7152 * to_linear(c[1]) + 0.0722 * to_linear(c[2])
    }

    fn contrast(ink: Color, under: f32) -> f32 {
        (lum([ink.r, ink.g, ink.b]) + 0.05) / (under + 0.05)
    }

    #[test]
    fn the_pictures_open_and_match_in_shape() {
        let Pixels(w, h, px) = read(include_bytes!("../../../assets/space/sunrise.png")).unwrap();
        assert_eq!(px.len(), w * h * 3);
        assert!((w as f32 / h as f32 - W / H).abs() < 0.005, "{w}x{h}");
        assert!(w <= 2048 && h <= 2048, "larger would be cut in pieces on the graphics card");
        let b = BLUR.as_ref().unwrap();
        assert_eq!((b.0, b.1), ((W / STEP) as usize, (H / STEP) as usize));
        assert_eq!(b.2.len(), b.0 * b.1 * 3);
    }

    #[test]
    fn the_art_covers_a_window_of_any_shape() {
        for s in scenes() {
            let (at, k) = s.place();
            let Size { width, height } = s.window;
            assert!(at.x <= 0.01 && at.y <= 0.01, "{s:?}: {at:?}");
            assert!(at.x + W * k >= width - 0.01 && at.y + H * k >= height - 0.01, "{s:?}: {at:?} at {k}");
            let sun = (at.x + SUN * k) / width;
            assert!((0.70..0.90).contains(&sun), "{s:?}: the sun is at {sun}");
        }
    }

    #[test]
    fn the_art_goes_to_black_down_the_window() {
        for s in scenes() {
            // Away from the shade behind the words.
            let s = Scene { words: Point::new(-1000.0, -1000.0), ..s };
            let h = s.window.height;
            assert!(s.light(s.window.width, h * 0.6) > 0.99);
            assert!(s.light(s.window.width, h) < 0.09);
        }
    }

    #[test]
    fn words_straight_on_the_art_can_be_read() {
        // The kicker, the greeting and the ring's words against the art,
        // stars left out (a star is a point, not a ground).
        let b = BLUR.as_ref().unwrap();
        for s in scenes() {
            let (at, k) = s.place();
            for (x, y) in (0..40).flat_map(|i| (0..25).map(move |j| (i as f32 * 10.0, j as f32 * 10.0))) {
                let (x, y) = (s.words.x + x, s.words.y + y);
                let under = lum(blurred(b, (x - at.x) / k, (y - at.y) / k)) * s.light(x, y);
                let ratio = contrast(style::ON_ART, under);
                assert!(ratio >= 7.0, "{s:?} at {x},{y}: {ratio}");
            }
        }
    }

    #[test]
    fn words_on_the_glass_can_be_read_wherever_it_sits() {
        // Secondary text on frost against the brightest pixel of the glass,
        // for a card anywhere on the page, the sun behind it too.
        let b = BLUR.as_ref().unwrap();
        for s in scenes() {
            let w = (s.window.width - s.words.x) as usize;
            for y in (0..s.window.height as usize).step_by(60) {
                let px = glass(b, w, 60, Point::new(s.words.x, y as f32), &s, 22.0, 0.46);
                let worst = px.chunks(4).map(|p| lum([0, 1, 2].map(|c| p[c] as f32 / 255.0))).fold(0.0, f32::max);
                let ratio = contrast(style::ON_FROST, worst);
                assert!(ratio >= 4.5, "{s:?} at {y}: {ratio}");
            }
        }
    }

    #[test]
    fn the_glass_has_round_corners() {
        let px = glass(BLUR.as_ref().unwrap(), 200, 100, Point::new(400.0, 300.0), &scenes()[0], 22.0, 0.46);
        assert_eq!(px[3], 0, "the corner is clear");
        assert_eq!(px[(50 * 200 + 100) * 4 + 3], 255, "the middle is not");
    }
}
