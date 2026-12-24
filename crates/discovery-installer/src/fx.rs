//! Duskfall motion and the things iced has no widget for (5.120): the dusk
//! fade behind every window, the raised surface's light and shading
//! (`lined`), Glide (new content rising in, the side bar's marker travelling,
//! a pressed control swelling slightly) and the main button's soft glow.
//!
//! Duskfall's background is quiet: no stars, moving glows or anything that
//! keeps moving, so a window with nothing changing on it is not redrawn at
//! all. The fade is drawn into one dithered picture per window size (away
//! from the window, while it is resized). Movement is short and runs on the
//! standard's curve. Everything appears in place, at once, when the computer
//! asks for less motion (`still`): GNOME's "animations" setting off,
//! `discovery animations off`, or DISCOVERY_ANIMATIONS=off.

use crate::style;
use iced::advanced::Renderer as _;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{operation, tree, Operation, Tree};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell, Widget};
use iced::event::{self, Event};
use iced::widget::canvas::{self, Frame};
use iced::{gradient::Linear, window, Border, Color, Element, Length, Rectangle, Shadow, Size, Vector};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- clock and settings

fn epoch() -> Instant {
    static E: OnceLock<Instant> = OnceLock::new();
    *E.get_or_init(Instant::now)
}

/// No graphics driver (a virtual machine, a card Linux doesn't know): each
/// picture is worked out by the processor, and a page sliding in took over a
/// second to appear.
fn no_graphics() -> bool {
    std::env::var("ICED_BACKEND").is_ok_and(|v| v == "tiny-skia")
        || !std::fs::read_dir("/dev/dri").is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("renderD")))
}

/// True when the computer asks for less motion, or is too slow at drawing for
/// it: everything appears in place.
pub fn still() -> bool {
    static S: OnceLock<bool> = OnceLock::new();
    *S.get_or_init(|| {
        if let Ok(v) = std::env::var("DISCOVERY_ANIMATIONS") {
            return discovery_core::flair::setting_is_off(Some(&v));
        }
        if discovery_core::flair::setting_is_off(std::fs::read_to_string(discovery_core::flair::SETTING_FILE).ok().as_deref()) {
            return true;
        }
        if no_graphics() {
            return true;
        }
        // GNOME's "animations" setting (Settings › Accessibility), which
        // GTK apps follow too.
        std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .stderr(std::process::Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "false")
            .unwrap_or(false)
    })
}

/// True on computers where the continuous effects (moons, comets, twinkle,
/// shimmer, glare) rest: two cores or fewer, or less motion asked for.
pub fn calm() -> bool {
    static C: OnceLock<bool> = OnceLock::new();
    still() || *C.get_or_init(|| std::thread::available_parallelism().map(|n| n.get() <= 2).unwrap_or(false))
}

static FOCUSED: AtomicBool = AtomicBool::new(true);

/// Whether the window has the focus.
pub fn focused() -> bool {
    FOCUSED.load(Ordering::Relaxed)
}

fn ms() -> u64 {
    epoch().elapsed().as_millis() as u64
}

/// The one continuous motion Ev kept (5.120): the moon on Home's ring. It
/// runs only while the window has the focus, and never with reduced motion.
pub fn moving() -> bool {
    !calm() && focused()
}

/// Seconds of motion: the clock with the time spent in the background left
/// out, so the moon carries on from where it stopped instead of jumping.
pub fn motion_clock() -> f32 {
    let now = match AWAY_SINCE.load(Ordering::Relaxed) {
        u64::MAX => ms(),
        since => since,
    };
    now.saturating_sub(AWAY_MS.load(Ordering::Relaxed)) as f32 / 1000.0
}

/// Milliseconds spent without the focus, and when the current spell began.
static AWAY_MS: AtomicU64 = AtomicU64::new(0);
static AWAY_SINCE: AtomicU64 = AtomicU64::new(u64::MAX);

fn set_focused(on: bool) {
    if FOCUSED.swap(on, Ordering::Relaxed) == on {
        return;
    }
    if on {
        let since = AWAY_SINCE.swap(u64::MAX, Ordering::Relaxed);
        if since != u64::MAX {
            AWAY_MS.fetch_add(ms().saturating_sub(since), Ordering::Relaxed);
        }
    } else {
        AWAY_SINCE.store(ms(), Ordering::Relaxed);
    }
}

/// The shortest wait until the next frame that something drawn last time
/// asked for, in ms.
static WANT_IN: AtomicU64 = AtomicU64::new(u64::MAX);

/// Something on screen changes again in `secs`: the window draws another
/// frame that long after this one (the backdrop asks for it as the next
/// frame begins, so the frames of everything moving stay in step). Drawings
/// that move call this as they draw, so a window with nothing moving on it
/// is not redrawn at all.
pub fn frame_in(secs: f32) {
    WANT_IN.fetch_min((secs.max(0.0) * 1000.0) as u64, Ordering::Relaxed);
}

fn take_wanted() -> Option<Duration> {
    match WANT_IN.swap(u64::MAX, Ordering::Relaxed) {
        u64::MAX => None,
        ms => Some(Duration::from_millis(ms)),
    }
}

/// The two kinds of frame a window draws: the next as soon as the screen
/// can show it, or one at a set time.
const SMOOTH: f32 = 1.0 / 60.0;

/// The Duskfall curve (Glide), `cubic-bezier(.45,.05,.25,1)`: slow and
/// weightless, never past where it is going.
pub fn float(x: f32) -> f32 {
    bezier(0.45, 0.05, 0.25, 1.0, x)
}

fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let at = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t) * (1.0 - t) + 3.0 * b * t * t * (1.0 - t) + t * t * t;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

// ---------------------------------------------------------------- the dusk fade

thread_local! {
    /// The last backdrop drawn of each kind.
    static STILL_SKY: std::cell::RefCell<Vec<(SkyKey, iced::widget::image::Handle)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn px(c: Color) -> [f32; 3] {
    [c.r * 255.0, c.g * 255.0, c.b * 255.0]
}

/// The backdrop (`.sk-backdrop`, Dusk Fade): sky top to dusk blue to true
/// black, top to bottom, and nothing else. Dark fades band on 8-bit
/// screens, so each pixel is nudged by a fixed pattern (ordered dither) to
/// smooth the steps.
pub fn still_sky(w: u32, h: u32, sky: &style::Sky) -> Vec<u8> {
    const BAYER: [[f32; 4]; 4] = [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];
    let stops: Vec<(f32, [f32; 3])> = sky.stops.iter().map(|(at, c)| (*at, px(*c))).collect();
    let hf = h as f32;
    let mut buf = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let v = (y as f32 + 0.5) / hf;
        let i = (1..stops.len() - 1).find(|i| v < stops[*i].0).unwrap_or(stops.len() - 1);
        let ((from, a), (to, b)) = (stops[i - 1], stops[i]);
        let k = ((v - from) / (to - from).max(1e-3)).clamp(0.0, 1.0);
        let row = [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * k);
        for x in 0..w {
            let d = BAYER[(y % 4) as usize][(x % 4) as usize] / 16.0 - 0.47;
            let i = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                buf[i + c] = (row[c] + d).round().clamp(0.0, 255.0) as u8;
            }
            buf[i + 3] = 255;
        }
    }
    buf
}

type SkyKey = (u32, u32, &'static str);

/// The backdrop being drawn away from the window: the size wanted next, the
/// one finished, and whether a helper thread is at work.
#[derive(Default)]
struct SkyJob {
    want: Option<(SkyKey, &'static style::Sky)>,
    done: Option<(SkyKey, iced::widget::image::Handle)>,
    busy: bool,
}

static SKY_JOB: std::sync::Mutex<SkyJob> = std::sync::Mutex::new(SkyJob { want: None, done: None, busy: false });

/// The backdrop for a `w` by `h` window, and whether it is that size yet.
/// The first is drawn at once. After that (the window resized or
/// maximised) the last one is shown stretched while a helper thread draws
/// the new one, so resizing does not stutter.
fn still_handle(w: u32, h: u32, sky: &'static style::Sky) -> (iced::widget::image::Handle, bool) {
    still_from(&SKY_JOB, w, h, sky)
}

fn still_from(jobs: &'static std::sync::Mutex<SkyJob>, w: u32, h: u32, sky: &'static style::Sky) -> (iced::widget::image::Handle, bool) {
    let key = (w, h, sky.id);
    STILL_SKY.with(|s| {
        let mut s = s.borrow_mut();
        let mut job = jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(done) = job.done.take() {
            s.retain(|(k, _)| k.2 != done.0 .2);
            s.push(done);
        }
        if let Some((_, hd)) = s.iter().find(|(k, _)| *k == key) {
            return (hd.clone(), true);
        }
        if let Some((_, hd)) = s.iter().find(|(k, _)| k.2 == sky.id).or(s.first()) {
            if job.want.as_ref().map(|(k, _)| *k) != Some(key) {
                job.want = Some((key, sky));
                if !job.busy {
                    job.busy = true;
                    std::thread::spawn(move || sky_worker(jobs));
                }
            }
            return (hd.clone(), false);
        }
        drop(job);
        let hd = iced::widget::image::Handle::from_rgba(w, h, still_sky(w, h, sky));
        s.push((key, hd.clone()));
        (hd, true)
    })
}

/// Draws the backdrops asked for, newest only, until none is waiting.
fn sky_worker(jobs: &'static std::sync::Mutex<SkyJob>) {
    loop {
        let next = {
            let mut job = jobs.lock().unwrap_or_else(|e| e.into_inner());
            match job.want.take() {
                Some(n) => n,
                None => {
                    job.busy = false;
                    return;
                }
            }
        };
        let ((w, h, id), sky) = next;
        let hd = iced::widget::image::Handle::from_rgba(w, h, still_sky(w, h, sky));
        let mut job = jobs.lock().unwrap_or_else(|e| e.into_inner());
        job.done = Some(((w, h, id), hd));
    }
}

fn sky_pending() -> bool {
    let job = SKY_JOB.lock().unwrap_or_else(|e| e.into_inner());
    job.busy || job.done.is_some()
}

/// The Duskfall backdrop, to put behind a window's content (in a stack). It
/// also paces the window's frames: drawings that move ask for their next one
/// (`frame_in`), and it asks for it as the next frame begins.
pub struct Backdrop {
    sky: &'static style::Sky,
}

pub fn backdrop<'a, M: 'a>() -> Element<'a, M> {
    Element::new(Backdrop { sky: &style::SKY })
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Backdrop {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&self, _: &mut Tree, _: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(&self, _: &Tree, r: &mut iced::Renderer, _: &iced::Theme, _: &renderer::Style, layout: Layout<'_>, _: mouse::Cursor, _: &Rectangle) {
        use iced::advanced::image::Renderer as _;
        let b = layout.bounds();
        let (w, h) = (b.width.round().max(1.0) as u32, b.height.round().max(1.0) as u32);
        if w < 2 || h < 2 || w > 8192 || h > 8192 {
            return;
        }
        r.draw_image(
            iced::advanced::image::Image { handle: still_handle(w, h, self.sky).0, filter_method: iced::advanced::image::FilterMethod::Linear, rotation: iced::Radians(0.0), opacity: 1.0, snap: true },
            b,
        );
    }

    fn on_event(&mut self, _: &mut Tree, event: Event, layout: Layout<'_>, _: mouse::Cursor, _: &iced::Renderer, _: &mut dyn Clipboard, shell: &mut Shell<'_, M>, _: &Rectangle) -> event::Status {
        match event {
            Event::Window(window::Event::Focused) => {
                set_focused(true);
                shell.request_redraw(window::RedrawRequest::NextFrame);
            }
            Event::Window(window::Event::Unfocused) => {
                set_focused(false);
                // One more frame, so nothing is left half way across.
                shell.request_redraw(window::RedrawRequest::NextFrame);
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                // The next frame: the soonest of what the drawings on it
                // asked for last time, and the new backdrop being drawn for
                // a new size. Nothing else moves on its own.
                let _ = layout;
                let mut next = take_wanted().map(|d| now + d);
                if sky_pending() {
                    let at = now + Duration::from_millis(30);
                    next = Some(next.map_or(at, |n| n.min(at)));
                }
                // Never faster than 60 a second, whatever the screen's own
                // rate (and on screens that do not pace frames at all).
                if let Some(at) = next {
                    shell.request_redraw(window::RedrawRequest::At(at.max(now + Duration::from_secs_f32(SMOOTH))));
                }
            }
            _ => {}
        }
        event::Status::Ignored
    }
}

// ---------------------------------------------------------------- drawings kept

/// A canvas drawing kept between frames (`type State = fx::Kept`): it is
/// worked out again only when what it shows (`key`) or its size changes,
/// not every time the window is redrawn for the sky.
#[derive(Default)]
pub struct Kept {
    cache: canvas::Cache,
    key: std::cell::Cell<Option<u64>>,
}

impl Kept {
    pub fn draw(&self, r: &iced::Renderer, size: Size, key: u64, paint: impl FnOnce(&mut Frame)) -> canvas::Geometry {
        if self.key.get() != Some(key) {
            self.cache.clear();
            self.key.set(Some(key));
        }
        self.cache.draw(r, size, paint)
    }
}

/// A key for `Kept` from what a drawing shows.
pub fn key_of(parts: impl std::hash::Hash) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault};
    BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default().hash_one(parts)
}

/// The bits of a colour, for `key_of`.
pub fn color_key(c: Color) -> [u32; 4] {
    [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]
}

// ---------------------------------------------------------------- the raised surface

/// The card (Duskfall 2.1: one card everywhere) round `content`, a container
/// styled `style::card` or anything else with no fill of its own and corners
/// of `radius`. This draws the whole surface under the content: the upper
/// light (white 9%, up and to the left), the cast shadow and the contact
/// shadow, the frost fill (`#090D1B` at 46%, which lets the dusk fade
/// through), the 145 degree sheen and the faint outline (1 wide inside the
/// edge, white at 13%). iced draws a box's shadow only outside the box, so
/// no shadow shows through the glass.
pub struct Lined<'a, M> {
    content: Element<'a, M>,
    radius: f32,
}

pub fn lined<'a, M: 'a>(content: impl Into<Element<'a, M>>, radius: f32) -> Element<'a, M> {
    Element::new(Lined { content: content.into(), radius })
}

/// A box with no fill of its own, only a shadow: how a second shadow is drawn.
fn shadow_only(r: &mut iced::Renderer, b: Rectangle, radius: f32, shadow: Shadow) {
    r.fill_quad(renderer::Quad { bounds: b, border: Border { color: Color::TRANSPARENT, width: 0.0, radius: radius.into() }, shadow }, Color::TRANSPARENT);
}

/// The sheen at 145 degrees with the faint outline round it
/// (`linear-gradient(145deg, rgba(214,226,255,.14), rgba(160,170,230,.04))`).
fn sheen() -> iced::Background {
    let g = Linear::new(iced::Radians(145f32.to_radians()))
        .add_stop(0.0, style::alpha(style::SHEEN[0], style::ice(0.14).a))
        .add_stop(1.0, style::alpha(style::SHEEN[1], style::ice(0.04).a));
    iced::Background::Gradient(g.into())
}

/// The card's three shadows, all outside it (`-5px -6px 16px` white 9%,
/// `8px 11px 19px -3px` black 80%, `2px 4px 6px` black 38%).
pub fn card_shadows(r: &mut iced::Renderer, b: Rectangle, radius: f32) {
    if b.width > 4.0 && b.height > 4.0 {
        shadow_only(r, b, radius, Shadow { color: style::ice(if style::on_scene() { 0.05 } else { 0.09 }), offset: Vector::new(-5.0, -6.0), blur_radius: 16.0 });
        shadow_only(r, b, radius, style::SHADOW_CARD);
        shadow_only(r, b, radius, Shadow { color: style::shade(0.38), offset: Vector::new(2.0, 4.0), blur_radius: 6.0 });
    }
}

/// The faint outline alone, over a surface drawn some other way.
pub fn card_outline(r: &mut iced::Renderer, b: Rectangle, radius: f32) {
    r.fill_quad(renderer::Quad { bounds: b, border: Border { color: style::OUTLINE_FAINT, width: 1.0, radius: radius.into() }, shadow: Shadow::default() }, Color::TRANSPARENT);
}

/// The whole card under content that has no fill of its own.
pub fn raised_under(r: &mut iced::Renderer, b: Rectangle, radius: f32) {
    let radius = radius.min(b.width / 2.0).min(b.height / 2.0);
    card_shadows(r, b, radius);
    r.fill_quad(renderer::Quad { bounds: b, border: Border { color: Color::TRANSPARENT, width: 0.0, radius: radius.into() }, shadow: Shadow::default() }, style::card_glass());
    if b.width > 12.0 && b.height > 12.0 {
        let fill = if style::on_scene() { iced::Background::Color(Color::TRANSPARENT) } else { sheen() };
        r.fill_quad(renderer::Quad { bounds: b, border: Border { color: style::OUTLINE_FAINT, width: 1.0, radius: radius.into() }, shadow: Shadow::default() }, fill);
    }
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Lined<'_, M> {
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
        let size = node.size();
        layout::Node::with_children(size, vec![node])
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
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        let b = layout.bounds();
        raised_under(r, b, self.radius);
        self.content.as_widget().draw(&tree.children[0], r, theme, style, layout.children().next().unwrap(), cursor, vp);
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, r: &iced::Renderer, t: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, t)
    }
}

// ---------------------------------------------------------------- the soft glow and the press

/// The main button's soft accent glow (`0 10px 26px`, accent 2 at 45%),
/// which iced cannot give a gradient fill, drawn under `content`.
pub struct Glow<'a, M> {
    content: Element<'a, M>,
}

pub fn glow<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    pop(Element::new(Glow { content: content.into() }))
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Glow<'_, M> {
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
        let size = node.size();
        layout::Node::with_children(size, vec![node])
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
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        let b = layout.bounds();
        let interaction = self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, vp, r);
        // Only while it can be pressed: a waiting button has no glow.
        if interaction == mouse::Interaction::Pointer || cursor.is_over(b) {
            let hot = cursor.is_over(b);
            shadow_only(r, b, style::R_PILL.min(b.height / 2.0), Shadow { color: style::alpha(style::a2(), if hot { 0.45 } else { 0.32 }), offset: Vector::new(0.0, 10.0), blur_radius: 26.0 });
        }
        self.content.as_widget().draw(&tree.children[0], r, theme, style, layout.children().next().unwrap(), cursor, vp);
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, r: &iced::Renderer, t: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, t)
    }
}

/// Gives a text box the keyboard without a click (iced 0.13's many-line box
/// has no way to ask for it). `want` is a number that goes up each time the box
/// should get it; None while something else is in front, which also takes it
/// back, so words typed there don't land in a box nobody sees.
pub struct Within<'a, M> {
    content: Element<'a, M>,
}

/// Keeps a picture inside its own place: a drawing's pictures are otherwise
/// painted past its edges when they are larger than it. For drawings only,
/// nothing in it can be pressed.
pub fn within<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Element::new(Within { content: content.into() })
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Within<'_, M> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn layout(&self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget().layout(&mut tree.children[0], r, limits)
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        use iced::advanced::Renderer as _;
        if let Some(b) = layout.bounds().intersection(vp) {
            r.with_layer(b, |r| self.content.as_widget().draw(&tree.children[0], r, theme, style, layout, cursor, &b));
        }
    }
}

pub struct Keyboard<'a, M> {
    content: Element<'a, M>,
    want: Option<u64>,
}

pub fn keyboard<'a, M: 'a>(content: impl Into<Element<'a, M>>, want: Option<u64>) -> Element<'a, M> {
    Element::new(Keyboard { content: content.into(), want })
}

#[derive(Default)]
struct KeyboardState(Option<u64>);

impl<M> Widget<M, iced::Theme, iced::Renderer> for Keyboard<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<KeyboardState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(KeyboardState::default())
    }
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
        let size = node.size();
        layout::Node::with_children(size, vec![node])
    }
    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, op: &mut dyn Operation) {
        self.content.as_widget().operate(&mut tree.children[0], layout.children().next().unwrap(), r, op);
    }
    fn on_event(&mut self, tree: &mut Tree, event: Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &iced::Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, M>, vp: &Rectangle) -> event::Status {
        let inner = layout.children().next().unwrap();
        let had = std::mem::replace(&mut tree.state.downcast_mut::<KeyboardState>().0, self.want);
        if had != self.want {
            // A press on the box (or beside it) that only the box hears of: the
            // place in the text stays, so what it would tell the app is dropped.
            let at = match self.want {
                Some(_) => mouse::Cursor::Available(inner.bounds().center()),
                None => mouse::Cursor::Unavailable,
            };
            let mut unheard = Vec::new();
            for press in [mouse::Event::ButtonPressed(mouse::Button::Left), mouse::Event::ButtonReleased(mouse::Button::Left)] {
                self.content.as_widget_mut().on_event(&mut tree.children[0], Event::Mouse(press), inner, at, r, cb, &mut Shell::new(&mut unheard), vp);
            }
            shell.request_redraw(window::RedrawRequest::NextFrame);
        }
        self.content.as_widget_mut().on_event(&mut tree.children[0], event, inner, cursor, r, cb, shell, vp)
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, vp, r)
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        self.content.as_widget().draw(&tree.children[0], r, theme, style, layout.children().next().unwrap(), cursor, vp);
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, r: &iced::Renderer, t: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, t)
    }
}

/// Pop: a pressed control swells to 1.045 over 160 ms, then eases back over
/// 160 ms (`button:active{transform:scale(1.045)}`). It never holds up the
/// press itself. Nothing swells when the computer asks for less motion.
pub struct Pop<'a, M> {
    content: Element<'a, M>,
}

pub fn pop<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Element::new(Pop { content: content.into() })
}

const PRESS: f32 = 0.16;

#[derive(Default)]
struct PopState {
    at: Option<Instant>,
}

/// How much a press `secs` ago has swollen the control: up to 1.045 and
/// back, each over 160 ms on the Glide curve.
fn pop_scale(secs: f32) -> f32 {
    if !(0.0..2.0 * PRESS).contains(&secs) {
        return 1.0;
    }
    let k = if secs < PRESS { float(secs / PRESS) } else { 1.0 - float((secs - PRESS) / PRESS) };
    1.0 + 0.045 * k
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Pop<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<PopState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(PopState::default())
    }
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
        let size = node.size();
        layout::Node::with_children(size, vec![node])
    }
    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, op: &mut dyn Operation) {
        self.content.as_widget().operate(&mut tree.children[0], layout.children().next().unwrap(), r, op);
    }
    fn on_event(&mut self, tree: &mut Tree, event: Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &iced::Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, M>, vp: &Rectangle) -> event::Status {
        let inner = layout.children().next().unwrap();
        let pressing = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) | Event::Touch(iced::touch::Event::FingerPressed { .. }));
        let redraw = matches!(event, Event::Window(window::Event::RedrawRequested(_)));
        let st = self.content.as_widget_mut().on_event(&mut tree.children[0], event, inner, cursor, r, cb, shell, vp);
        let ps = tree.state.downcast_mut::<PopState>();
        // Only a press the control took (a button that can be pressed).
        if pressing && st == event::Status::Captured && cursor.is_over(layout.bounds()) && !still() {
            ps.at = Some(Instant::now());
            shell.request_redraw(window::RedrawRequest::NextFrame);
        } else if redraw {
            if let Some(at) = ps.at {
                if at.elapsed().as_secs_f32() < 2.0 * PRESS {
                    shell.request_redraw(window::RedrawRequest::NextFrame);
                } else {
                    ps.at = None;
                }
            }
        }
        st
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, vp, r)
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        use iced::advanced::Renderer as _;
        let inner = layout.children().next().unwrap();
        let k = tree.state.downcast_ref::<PopState>().at.map(|a| pop_scale(a.elapsed().as_secs_f32())).unwrap_or(1.0);
        if k > 1.0001 {
            let c = layout.bounds().center();
            let t = iced::Transformation::translate(c.x, c.y) * iced::Transformation::scale(k) * iced::Transformation::translate(-c.x, -c.y);
            r.with_transformation(t, |r| self.content.as_widget().draw(&tree.children[0], r, theme, style, inner, cursor, vp));
        } else {
            self.content.as_widget().draw(&tree.children[0], r, theme, style, inner, cursor, vp);
        }
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, r: &iced::Renderer, t: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, t)
    }
}

// ---------------------------------------------------------------- the sliding highlight

/// A list (a column, or a row with `across`) whose current item is marked by
/// a short bar in the accent gradient, 3 by 20, at its left (under it in a
/// row). The bar keeps its one length and slides to a new choice in 320 ms
/// instead of jumping. `current` is the index of the current item among the
/// list's children.
pub struct Slider<'a, M> {
    content: Element<'a, M>,
    current: Option<usize>,
    across: bool,
}

pub fn slider<'a, M: 'a>(content: impl Into<Element<'a, M>>, current: Option<usize>, across: bool) -> Element<'a, M> {
    Element::new(Slider { content: content.into(), current, across })
}

/// Where the bar sits for an item at `b`.
fn marker(b: Rectangle, across: bool) -> Rectangle {
    if across {
        Rectangle { x: b.center_x() - 10.0, y: b.y + b.height - 3.0, width: 20.0, height: 3.0 }
    } else {
        Rectangle { x: b.x + 4.0, y: b.center_y() - 10.0, width: 3.0, height: 20.0 }
    }
}

#[derive(Default)]
struct SlideState {
    to: Option<Rectangle>,
    from: Option<Rectangle>,
    start: Option<Instant>,
}

const SLIDE: f32 = 0.32;

/// The marker's own curve, `cubic-bezier(.3,.7,.2,1)`.
fn slide_ease(x: f32) -> f32 {
    bezier(0.3, 0.7, 0.2, 1.0, x)
}

fn lerp_rect(a: Rectangle, b: Rectangle, k: f32) -> Rectangle {
    Rectangle { x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k, width: a.width + (b.width - a.width) * k, height: a.height + (b.height - a.height) * k }
}

impl SlideState {
    fn at(&self, now: Instant) -> Option<Rectangle> {
        let to = self.to?;
        match (self.from, self.start) {
            (Some(from), Some(s)) => Some(lerp_rect(from, to, slide_ease(now.saturating_duration_since(s).as_secs_f32() / SLIDE))),
            _ => Some(to),
        }
    }
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Slider<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SlideState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(SlideState::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let node = self.content.as_widget().layout(&mut tree.children[0], r, limits);
        let size = node.size();
        layout::Node::with_children(size, vec![node])
    }
    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, op: &mut dyn Operation) {
        self.content.as_widget().operate(&mut tree.children[0], layout.children().next().unwrap(), r, op);
    }
    fn on_event(&mut self, tree: &mut Tree, event: Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &iced::Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, M>, vp: &Rectangle) -> event::Status {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let inner = layout.children().next().unwrap();
            let target = self.current.and_then(|i| inner.children().nth(i)).map(|l| marker(l.bounds(), self.across));
            let st = tree.state.downcast_mut::<SlideState>();
            if target != st.to {
                let was = st.at(now);
                // A new place (not the window resizing, which moves both).
                let moved = matches!((was, target), (Some(a), Some(b)) if if self.across { (a.y - b.y).abs() < 1.0 } else { (a.x - b.x).abs() < 1.0 });
                st.from = if moved && !still() { was } else { None };
                st.start = st.from.map(|_| now);
                st.to = target;
            }
            if let Some(s) = st.start {
                if now.saturating_duration_since(s).as_secs_f32() < SLIDE {
                    shell.request_redraw(window::RedrawRequest::NextFrame);
                } else {
                    st.start = None;
                    st.from = None;
                }
            }
        }
        self.content.as_widget_mut().on_event(&mut tree.children[0], event, layout.children().next().unwrap(), cursor, r, cb, shell, vp)
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, vp, r)
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        let inner = layout.children().next().unwrap();
        let st = tree.state.downcast_ref::<SlideState>();
        self.content.as_widget().draw(&tree.children[0], r, theme, style, inner, cursor, vp);
        // Before the first frame has placed it, the bar is by the current item.
        let at = st.at(Instant::now()).or_else(|| self.current.and_then(|i| inner.children().nth(i)).map(|l| marker(l.bounds(), self.across)));
        if let Some(b) = at {
            let fill = if self.across { style::aurora_plain() } else { style::aurora_down() };
            r.fill_quad(renderer::Quad { bounds: b, border: Border { color: Color::TRANSPARENT, width: 0.0, radius: 3.0.into() }, shadow: Shadow::default() }, fill);
        }
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, r: &iced::Renderer, t: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, t)
    }
}

// ---------------------------------------------------------------- rising in

/// A column whose blocks rise in when it first shows (`sk-rise`): each comes
/// up 24 over 900 ms on the Glide curve, 65 ms after the one before, up to
/// 325 ms. It never holds up input. `key` says which screen it is: a new key rises again, the same one
/// (the screen updating) does not.
pub struct Rise<'a, M> {
    key: u64,
    spacing: f32,
    children: Vec<Element<'a, M>>,
    /// The blocks from here on rest at the bottom of this height.
    low: Option<(usize, f32)>,
}

const RISE: f32 = 0.9;
const RISE_Y: f32 = 24.0;
const STAGGER: f32 = 0.065;

#[derive(Default)]
struct RiseState {
    key: Option<u64>,
    start: Option<Instant>,
}

impl<'a, M: 'a> Rise<'a, M> {
    pub fn new(key: u64) -> Self {
        Rise { key, spacing: 0.0, children: Vec::new(), low: None }
    }
    pub fn spacing(mut self, s: impl Into<iced::Pixels>) -> Self {
        self.spacing = s.into().0;
        self
    }
    #[allow(clippy::should_implement_trait)]
    pub fn push(mut self, e: impl Into<Element<'a, M>>) -> Self {
        self.children.push(e.into());
        self
    }
    /// Blocks pushed after this rest at the bottom of a page `height` tall
    /// (a longer page just runs on).
    pub fn rest_at_the_bottom(mut self, height: f32) -> Self {
        self.low = Some((self.children.len(), height));
        self
    }
}

impl<'a, M: 'a> From<Rise<'a, M>> for Element<'a, M> {
    fn from(r: Rise<'a, M>) -> Self {
        Element::new(r)
    }
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Rise<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RiseState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(RiseState::default())
    }
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn layout(&self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let node = layout::flex::resolve(layout::flex::Axis::Vertical, r, limits, Length::Fill, Length::Shrink, iced::Padding::ZERO, self.spacing, iced::Alignment::Start, &self.children, &mut tree.children);
        match self.low {
            Some((from, height)) if node.size().height < height => {
                let down = Vector::new(0.0, height - node.size().height);
                let blocks = node.children().iter().enumerate().map(|(i, b)| if i >= from { b.clone().translate(down) } else { b.clone() }).collect();
                layout::Node::with_children(Size::new(node.size().width, height), blocks)
            }
            _ => node,
        }
    }
    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, op: &mut dyn Operation) {
        op.container(None, layout.bounds(), &mut |op| {
            for ((c, t), l) in self.children.iter().zip(&mut tree.children).zip(layout.children()) {
                c.as_widget().operate(t, l, r, op);
            }
        });
    }
    fn on_event(&mut self, tree: &mut Tree, event: Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &iced::Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, M>, vp: &Rectangle) -> event::Status {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let st = tree.state.downcast_mut::<RiseState>();
            if st.key != Some(self.key) {
                st.key = Some(self.key);
                st.start = (!still()).then_some(now);
            }
            if let Some(s) = st.start {
                if now.saturating_duration_since(s).as_secs_f32() < RISE + STAGGER * 5.0 {
                    shell.request_redraw(window::RedrawRequest::NextFrame);
                } else {
                    st.start = None;
                }
            }
        }
        self.children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .map(|((c, t), l)| c.as_widget_mut().on_event(t, event.clone(), l, cursor, r, cb, shell, vp))
            .fold(event::Status::Ignored, event::Status::merge)
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((c, t), l)| c.as_widget().mouse_interaction(t, l, cursor, vp, r))
            .max()
            .unwrap_or_default()
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        use iced::advanced::Renderer as _;
        let st = tree.state.downcast_ref::<RiseState>();
        let since = st.start.map(|s| s.elapsed().as_secs_f32());
        for (i, ((c, t), l)) in self.children.iter().zip(&tree.children).zip(layout.children()).enumerate() {
            let dy = match since {
                Some(s) => RISE_Y * (1.0 - float((s - STAGGER * i.min(5) as f32) / RISE)),
                None => 0.0,
            };
            if dy > 0.05 {
                r.with_translation(Vector::new(0.0, dy), |r| c.as_widget().draw(t, r, theme, style, l, cursor, vp));
            } else {
                c.as_widget().draw(t, r, theme, style, l, cursor, vp);
            }
        }
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, r: &iced::Renderer, t: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        overlay::from_children(&mut self.children, tree, layout, r, t)
    }
}

/// What a sheet or menu over the window is called: Tab stays inside it.
pub const ON_TOP: &str = "on-top";

/// Marks a sheet or menu as `ON_TOP`.
pub fn on_top<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> iced::widget::Container<'a, M> {
    iced::widget::container(content).id(iced::widget::container::Id::new(ON_TOP))
}

/// The Tab key, for a window's subscription: Some(back) if it was Tab.
pub fn is_tab(key: &iced::keyboard::Key, mods: iced::keyboard::Modifiers) -> Option<bool> {
    let tab = matches!(key, iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab));
    (tab && !mods.command() && !mods.alt()).then(|| mods.shift())
}

/// Tab: the keyboard goes to the next button, switch or box (or the one
/// before), and the page scrolls to it.
pub fn tab<M: Send + 'static>(back: bool) -> iced::Task<M> {
    iced::advanced::widget::operate(Tab { back, first: 0, count: 0, at: None }).discard()
}

#[cfg(test)]
pub fn tab_operation(back: bool) -> Box<dyn Operation> {
    Box::new(Tab { back, first: 0, count: 0, at: None })
}

/// Bring the part named `id` into view in whatever scrolls around it.
pub fn show<M: Send + 'static>(id: &'static str) -> iced::Task<M> {
    iced::advanced::widget::operate(Show(TabTo { to: usize::MAX, count: 0, place: Rectangle::default(), pages: 0, next: None, inside: Vec::new(), found: None }, iced::advanced::widget::Id::new(id))).discard()
}

struct Show(TabTo, iced::advanced::widget::Id);
impl Operation for Show {
    fn container(&mut self, id: Option<&iced::advanced::widget::Id>, bounds: Rectangle, children: &mut dyn FnMut(&mut dyn Operation)) {
        let page = self.0.next.take();
        self.0.inside.extend(page);
        if id == Some(&self.1) {
            self.0.found = self.0.inside.last().map(|p| (bounds, *p));
        }
        children(self);
        if page.is_some() {
            self.0.inside.pop();
        }
    }
    fn scrollable(&mut self, state: &mut dyn operation::Scrollable, id: Option<&iced::advanced::widget::Id>, bounds: Rectangle, content: Rectangle, translation: iced::Vector) {
        self.0.scrollable(state, id, bounds, content, translation);
    }
    fn finish(&self) -> operation::Outcome<()> {
        self.0.finish()
    }
}

/// Which one has the keyboard now, and how many there are.
struct Tab {
    back: bool,
    first: usize,
    count: usize,
    at: Option<usize>,
}
impl Operation for Tab {
    fn container(&mut self, id: Option<&iced::advanced::widget::Id>, _: Rectangle, children: &mut dyn FnMut(&mut dyn Operation)) {
        if id == Some(&iced::advanced::widget::Id::new(ON_TOP)) {
            self.first = self.count;
        }
        children(self);
    }
    fn focusable(&mut self, state: &mut dyn operation::Focusable, _: Option<&iced::advanced::widget::Id>) {
        if state.is_focused() {
            self.at = Some(self.count);
        }
        self.count += 1;
    }
    fn finish(&self) -> operation::Outcome<()> {
        if self.count == self.first {
            return operation::Outcome::None;
        }
        let last = self.count - 1;
        let to = match self.at.filter(|a| *a >= self.first) {
            Some(a) if self.back => if a == self.first { last } else { a - 1 },
            Some(a) => if a == last { self.first } else { a + 1 },
            None if self.back => last,
            None => self.first,
        };
        operation::Outcome::Chain(Box::new(TabTo { to, count: 0, place: Rectangle::default(), pages: 0, next: None, inside: Vec::new(), found: None }))
    }
}

/// A page that scrolls: which one it is, where, its content, and how far down it is.
type Page = (usize, Rectangle, Rectangle, iced::Vector);

struct TabTo {
    to: usize,
    count: usize,
    place: Rectangle,
    pages: usize,
    next: Option<Page>,
    inside: Vec<Page>,
    found: Option<(Rectangle, Page)>,
}
impl Operation for TabTo {
    fn container(&mut self, _: Option<&iced::advanced::widget::Id>, bounds: Rectangle, children: &mut dyn FnMut(&mut dyn Operation)) {
        let page = self.next.take();
        let here = std::mem::replace(&mut self.place, bounds);
        self.inside.extend(page);
        children(self);
        if page.is_some() {
            self.inside.pop();
        }
        self.place = here;
    }
    fn scrollable(&mut self, _: &mut dyn operation::Scrollable, _: Option<&iced::advanced::widget::Id>, bounds: Rectangle, content: Rectangle, translation: iced::Vector) {
        self.next = Some((self.pages, bounds, content, translation));
        self.pages += 1;
    }
    fn focusable(&mut self, state: &mut dyn operation::Focusable, _: Option<&iced::advanced::widget::Id>) {
        if self.count == self.to {
            state.focus();
            self.found = self.inside.last().map(|p| (self.place, *p));
        } else {
            state.unfocus();
        }
        self.count += 1;
    }
    fn finish(&self) -> operation::Outcome<()> {
        let Some((at, (page, bounds, content, down))) = self.found else { return operation::Outcome::None };
        // With a little of what is around it: more of it to the side, where
        // a bar's own arrows lie over its ends.
        let way = |at: f32, long: f32, from: f32, seen: f32, start: f32, all: f32, now: f32, around: f32| {
            let room = around.min((seen - long).max(0.0) / 2.0);
            let to = if at - now < from + room {
                at - start - room
            } else if at + long - now > from + seen - room {
                at + long - start - seen + room
            } else {
                now
            };
            to.clamp(0.0, (all - seen).max(0.0))
        };
        let to = operation::scrollable::AbsoluteOffset {
            x: way(at.x, at.width, bounds.x, bounds.width, content.x, content.width, down.x, 48.0),
            y: way(at.y, at.height, bounds.y, bounds.height, content.y, content.height, down.y, 24.0),
        };
        if (to.x - down.x).abs() < 0.5 && (to.y - down.y).abs() < 0.5 {
            return operation::Outcome::None;
        }
        operation::Outcome::Chain(Box::new(ScrollTo { page, count: 0, to }))
    }
}

struct ScrollTo {
    page: usize,
    count: usize,
    to: operation::scrollable::AbsoluteOffset,
}
impl Operation for ScrollTo {
    fn container(&mut self, _: Option<&iced::advanced::widget::Id>, _: Rectangle, children: &mut dyn FnMut(&mut dyn Operation)) {
        children(self);
    }
    fn scrollable(&mut self, state: &mut dyn operation::Scrollable, _: Option<&iced::advanced::widget::Id>, _: Rectangle, _: Rectangle, _: iced::Vector) {
        if self.count == self.page {
            state.scroll_to(self.to);
        }
        self.count += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_starts_and_ends_in_place_and_never_overshoots() {
        assert!(float(0.0).abs() < 1e-3);
        assert!((float(1.0) - 1.0).abs() < 1e-3);
        let mut last = 0.0;
        for i in 0..=100 {
            let v = float(i as f32 / 100.0);
            assert!(v >= last - 1e-4 && v <= 1.0 + 1e-4, "{i}: {v}");
            last = v;
        }
    }

    #[test]
    fn every_row_of_the_backdrop_is_drawn_whatever_the_size() {
        for (w, h) in [(101, 37), (3, 2), (640, 1)] {
            let buf = still_sky(w, h, &style::SKY);
            assert!(buf.chunks(4).all(|p| p[3] == 255), "{w}x{h}");
        }
    }

    #[test]
    fn the_backdrop_is_the_dusk_fade_and_nothing_else() {
        let (w, h) = (64, 400);
        let buf = still_sky(w, h, &style::SKY);
        let at = |y: u32| {
            let row = &buf[(y * w * 4) as usize..((y + 1) * w * 4) as usize];
            let n = w as f32;
            [0, 1, 2].map(|c| row.chunks(4).map(|p| p[c] as f32).sum::<f32>() / n)
        };
        let near = |a: [f32; 3], b: [u8; 3]| (0..3).all(|i| (a[i] - b[i] as f32).abs() < 1.5);
        assert!(near(at(0), [0x04, 0x09, 0x1A]), "{:?}", at(0));
        assert!(near(at(220), [0x14, 0x1F, 0x38]), "{:?}", at(220));
        assert!(near(at(399), [0x00, 0x01, 0x03]), "{:?}", at(399));
        // Quiet: every row is one colour give or take the dither, no stars.
        for y in [10, 150, 300] {
            let row = &buf[(y * w * 4) as usize..((y + 1) * w * 4) as usize];
            let (lo, hi) = row.chunks(4).fold((255u8, 0u8), |(l, h), p| (l.min(p[2]), h.max(p[2])));
            assert!(hi - lo <= 1, "row {y}: {lo}..{hi}");
        }
    }

    #[test]
    fn a_new_window_size_is_drawn_away_from_the_window() {
        // Its own list of what to draw: other tests draw windows meanwhile.
        static JOBS: std::sync::Mutex<SkyJob> = std::sync::Mutex::new(SkyJob { want: None, done: None, busy: false });
        let still_handle = |w, h, sky| still_from(&JOBS, w, h, sky);
        let (first, exact) = still_handle(64, 48, &style::SKY);
        assert!(exact);
        let (shown, exact) = still_handle(80, 60, &style::SKY);
        assert!(!exact && shown == first, "the old backdrop is shown, stretched, meanwhile");
        let t = Instant::now();
        loop {
            let (now, exact) = still_handle(80, 60, &style::SKY);
            if exact {
                assert!(now != first);
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(5), "the new backdrop never came");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn the_marker_keeps_one_length() {
        let item = |y: f32, w: f32| Rectangle { x: 8.0, y, width: w, height: 42.0 };
        let (a, b) = (marker(item(0.0, 200.0), false), marker(item(80.0, 200.0), false));
        for k in [0.0, 0.3, 1.0] {
            let m = lerp_rect(a, b, slide_ease(k));
            assert_eq!((m.width, m.height), (3.0, 20.0));
        }
        let (a, b) = (marker(item(0.0, 90.0), true), marker(item(0.0, 160.0), true));
        assert_eq!((a.width, b.width), (20.0, 20.0), "whatever the item's width");
        assert!(slide_ease(0.5) > 0.5 && (slide_ease(1.0) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn a_press_swells_to_1045_and_settles() {
        assert_eq!(pop_scale(-0.1), 1.0);
        assert!((pop_scale(PRESS) - 1.045).abs() < 1e-3);
        assert!(pop_scale(PRESS * 0.5) > 1.0 && pop_scale(PRESS * 0.5) < 1.045);
        assert!((pop_scale(2.0 * PRESS) - 1.0).abs() < 1e-6);
        assert_eq!(pop_scale(1.0), 1.0);
    }
}
