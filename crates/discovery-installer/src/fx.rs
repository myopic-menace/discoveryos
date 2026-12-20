//! Moonglass motion and the things iced has no widget for (5.115): the night
//! sky behind every window (glow, stars, orbits with their moons, a comet
//! every few seconds), the inner line inside each card, new content rising
//! in, and the three effects: shimmer across palette fills, a spark when a
//! choice is made, and glare gliding across glass.
//!
//! Keeping slow computers fast: the sky's still parts are drawn into one
//! picture per window size (away from the window, while it is resized);
//! what moves is a few dots and lines. Nothing is rebuilt to move it: the
//! window is only redrawn, and only as often as what is on screen needs
//! (5.118): 10 frames a second for the twinkle, 20 while a moon (or Home's
//! ring) is in view, 30 while a comet crosses or a shimmer or glare passes,
//! and none at all without the focus. Effects run on a clock that stops while the
//! window is in the background, so nothing jumps when it comes back. Rising
//! in and the spark are short.
//! Everything stops, and appears in place, when the computer asks for less
//! motion (`still`): GNOME's "animations" setting off, `discovery animations
//! off`, or DISCOVERY_ANIMATIONS=off. On computers with two cores or fewer
//! the continuous effects rest too (`calm`).

use crate::style;
use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::Renderer as _;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell, Widget};
use iced::event::{self, Event};
use iced::widget::canvas::{self, gradient, Frame, Path, Stroke};
use iced::{gradient::Linear, window, Border, Color, Element, Length, Point, Rectangle, Shadow, Size, Vector};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- clock and settings

fn epoch() -> Instant {
    static E: OnceLock<Instant> = OnceLock::new();
    *E.get_or_init(Instant::now)
}

/// Seconds since the app started: the one clock every effect runs on.
pub fn clock() -> f32 {
    epoch().elapsed().as_secs_f32()
}

/// True when the computer asks for less motion: everything appears in place.
pub fn still() -> bool {
    static S: OnceLock<bool> = OnceLock::new();
    *S.get_or_init(|| {
        if let Ok(v) = std::env::var("DISCOVERY_ANIMATIONS") {
            return discovery_core::flair::setting_is_off(Some(&v));
        }
        if discovery_core::flair::setting_is_off(std::fs::read_to_string(discovery_core::flair::SETTING_FILE).ok().as_deref()) {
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

/// The continuous effects run only while the window has the focus.
pub fn moving() -> bool {
    !calm() && focused()
}

/// Whether the window has the focus.
pub fn focused() -> bool {
    FOCUSED.load(Ordering::Relaxed)
}

fn ms() -> u64 {
    epoch().elapsed().as_millis() as u64
}

/// Milliseconds spent without the focus, and when the current spell began.
static AWAY_MS: AtomicU64 = AtomicU64::new(0);
static AWAY_SINCE: AtomicU64 = AtomicU64::new(u64::MAX);

/// Seconds of motion: the clock with the time spent in the background left
/// out. The moons, comets and rings run on it, so they carry on from where
/// they stopped when the window comes back instead of jumping ahead.
pub fn motion_clock() -> f32 {
    let now = match AWAY_SINCE.load(Ordering::Relaxed) {
        u64::MAX => ms(),
        since => since,
    };
    now.saturating_sub(AWAY_MS.load(Ordering::Relaxed)) as f32 / 1000.0
}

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

/// When the screen now showing opened, on the motion clock (ms).
static SCREEN_AT: AtomicU64 = AtomicU64::new(0);

/// A new screen opened (rising in): its glass catches the glare once.
pub fn screen_opened() {
    SCREEN_AT.store((motion_clock() * 1000.0) as u64, Ordering::Relaxed);
}

/// The two kinds of frame a window draws: the next as soon as the screen
/// can show it, or one at a set time.
const SMOOTH: f32 = 1.0 / 60.0;
const SWEEP: f32 = 1.0 / 30.0;

/// The Moonglass curve, `cubic-bezier(.45,.05,.25,1)`: slow and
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

// ---------------------------------------------------------------- shimmer, glare, spark

/// Colour of a few stops at `u`, straight between them.
fn base_at(base: &[(f32, Color)], u: f32) -> Color {
    let u = u.clamp(0.0, 1.0);
    for w in base.windows(2) {
        let (a, b) = (w[0], w[1]);
        if u <= b.0 {
            let k = if b.0 > a.0 { (u - a.0) / (b.0 - a.0) } else { 0.0 };
            return style::mix(a.1, b.1, k);
        }
    }
    base.last().map(|s| s.1).unwrap_or(Color::BLACK)
}

/// `base` with a band of white at `c` (half as wide as `h`, `peak` strong)
/// worked into it: at most seven stops, in order.
fn banded(mut g: Linear, base: &[(f32, Color)], band: Option<(f32, f32, f32)>) -> Linear {
    let Some((c, h, peak)) = band.filter(|(c, h, _)| c + h > 0.0 && c - h < 1.0) else {
        for (o, col) in base {
            g = g.add_stop(*o, *col);
        }
        return g;
    };
    let mut at: Vec<f32> = base.iter().map(|s| s.0).chain([c - h, c, c + h]).filter(|u| (0.0..=1.0).contains(u)).collect();
    at.sort_by(|a, b| a.total_cmp(b));
    at.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    for u in at {
        let k = (1.0 - (u - c).abs() / h).max(0.0) * peak;
        g = g.add_stop(u, style::mix(base_at(base, u), Color::WHITE, k));
    }
    g
}

/// The part of each shimmer pass when the band is over the fill (it starts
/// and ends well outside it).
const SHIM_ON: (f32, f32) = (0.625 / 3.15, 2.375 / 3.15);

/// Shimmer: a light sweep crosses the main button every 3.2 seconds
/// (`sk-shim`: the band travels from well before the fill to well after).
/// Frames are asked for only while the band is over it.
pub fn with_shimmer(g: Linear, base: &[(f32, Color)]) -> Linear {
    if !moving() {
        return banded(g, base, None);
    }
    let p = (motion_clock() / 3.2).fract();
    if p < SHIM_ON.0 {
        frame_in((SHIM_ON.0 - p) * 3.2);
        return banded(g, base, None);
    }
    if p > SHIM_ON.1 {
        frame_in((1.0 - p + SHIM_ON.0) * 3.2);
        return banded(g, base, None);
    }
    frame_in(SWEEP);
    banded(g, base, Some((-1.0 + 3.15 * p, 0.375, 0.55)))
}

/// Glare: a reflection glides across the glass once as a screen opens
/// (`sk-glare`, 8 seconds: still for the first 15%, across by 60%, eased in
/// and out). It used to pass every 8 seconds, which kept the window
/// redrawing for nearly half of every minute; Lumen made the same change.
pub fn with_glare(g: Linear, base: &[(f32, Color)]) -> Linear {
    if !moving() {
        return banded(g, base, None);
    }
    let p = (motion_clock() - SCREEN_AT.load(Ordering::Relaxed) as f32 / 1000.0) / 8.0;
    if !(0.0..0.6).contains(&p) {
        return banded(g, base, None);
    }
    if p < 0.15 {
        frame_in((0.15 - p) * 8.0);
        return banded(g, base, None);
    }
    frame_in(SWEEP);
    let k = bezier(0.42, 0.0, 0.58, 1.0, (p - 0.15) / 0.45);
    banded(g, base, Some((-0.5 + 2.0 * k, 0.24, 0.15)))
}

static SPARK_AT: AtomicU64 = AtomicU64::new(u64::MAX);

/// A choice was just made: what is picked sparks for 0.7 seconds.
pub fn spark() {
    if !still() {
        SPARK_AT.store((clock() * 1000.0) as u64, Ordering::Relaxed);
    }
}

/// The spark (`sk-spark`): a ring of the second colour that grows to 14 and
/// fades in 0.7 seconds; nothing otherwise.
pub fn spark_shadow() -> Shadow {
    let at = SPARK_AT.load(Ordering::Relaxed);
    if at == u64::MAX {
        return Shadow::default();
    }
    let age = clock() - at as f32 / 1000.0;
    if !(0.0..0.7).contains(&age) {
        return Shadow::default();
    }
    let k = 1.0 - (1.0 - age / 0.7).powi(2);
    Shadow { color: style::alpha(style::a2(), 0.75 * (1.0 - k)), offset: Vector::ZERO, blur_radius: 2.0 + 14.0 * k }
}

fn sparking() -> bool {
    let at = SPARK_AT.load(Ordering::Relaxed);
    at != u64::MAX && clock() - at as f32 / 1000.0 < 0.8
}

// ---------------------------------------------------------------- the night sky

thread_local! {
    static STILL_SKY: std::cell::RefCell<Option<(SkyKey, iced::widget::image::Handle)>> = const { std::cell::RefCell::new(None) };
}

fn px(c: Color) -> [f32; 3] {
    [c.r * 255.0, c.g * 255.0, c.b * 255.0]
}

/// The sky's still parts, as the standard draws them: the palette's sky top
/// to bottom, its glow top left (90% by 55%) and bottom right (80% by 50%),
/// a quiet starfield, and orbit rings every 120 from the top-right corner,
/// fading out away from it.
pub fn still_sky(w: u32, h: u32, p: &style::Pal) -> Vec<u8> {
    let (wf, hf) = (w as f32, h as f32);
    let (top, bottom) = (px(p.sky_top), px(p.sky));
    let (g1, g2) = (px(style::alpha(p.glow1, 1.0)), px(style::alpha(p.glow2, 1.0)));
    let far = (wf * wf + hf * hf).sqrt();
    let mut buf = vec![0u8; (w * h * 4) as usize];
    // Rows are independent: shared out between the cores (a big window's
    // sky took 50 to 85 ms on one).
    let parts = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8);
    let rows_each = (h as usize).div_ceil(parts).max(1);
    std::thread::scope(|sc| {
        for (i, chunk) in buf.chunks_mut(rows_each * w as usize * 4).enumerate() {
            let y0 = (i * rows_each) as u32;
            sc.spawn(move || sky_rows(chunk, y0, w, wf, hf, far, top, bottom, g1, g2, p));
        }
    });
    // The quiet stars: six in every 200 by 210.
    const QUIET: [(f32, f32, f32, f32); 6] = [(20.0, 30.0, 0.6, 0.9), (120.0, 80.0, 0.5, 0.6), (60.0, 150.0, 0.7, 0.8), (170.0, 20.0, 0.5, 0.5), (90.0, 190.0, 0.5, 0.7), (185.0, 120.0, 0.5, 0.4)];
    let star = [p.star[0] as f32, p.star[1] as f32, p.star[2] as f32];
    let mut ty = 0.0;
    while ty < hf {
        let mut tx = 0.0;
        while tx < wf {
            for (sx, sy, r, a) in QUIET {
                dot(&mut buf, w, h, tx + sx, ty + sy, r, star, a);
            }
            tx += 200.0;
        }
        ty += 210.0;
    }
    buf
}

/// The rows of the still sky from `y0` on, into `out`.
#[allow(clippy::too_many_arguments)]
fn sky_rows(out: &mut [u8], y0: u32, w: u32, wf: f32, hf: f32, far: f32, top: [f32; 3], bottom: [f32; 3], g1: [f32; 3], g2: [f32; 3], p: &style::Pal) {
    let rows = out.len() as u32 / (w * 4);
    for y in y0..y0 + rows {
        let yf = y as f32 + 0.5;
        let v = yf / hf;
        let row = [0, 1, 2].map(|i| top[i] + (bottom[i] - top[i]) * v);
        for x in 0..w {
            let xf = x as f32 + 0.5;
            let mut c = row;
            let blend = |c: &mut [f32; 3], with: [f32; 3], a: f32| {
                if a > 0.0 {
                    for i in 0..3 {
                        c[i] += (with[i] - c[i]) * a;
                    }
                }
            };
            let t1 = ((xf / (0.9 * wf)).powi(2) + (yf / (0.55 * hf)).powi(2)).sqrt();
            blend(&mut c, g1, p.glow1.a * (1.0 - t1 / 0.7).max(0.0));
            let t2 = (((wf - xf) / (0.8 * wf)).powi(2) + ((hf - yf) / (0.5 * hf)).powi(2)).sqrt();
            blend(&mut c, g2, p.glow2.a * (1.0 - t2 / 0.7).max(0.0));
            // Rings 1 wide at 119 to 120, 239 to 240... from the top right.
            let d = ((wf - xf).powi(2) + yf * yf).sqrt();
            let mask = ((0.8 * far - d) / (0.45 * far)).clamp(0.0, 1.0);
            if mask > 0.0 && d > 100.0 {
                let m = d % 120.0;
                let off = (m - 119.5).abs().min(m + 0.5);
                let cov = (1.0 - (off - 0.5)).clamp(0.0, 1.0);
                blend(&mut c, [255.0; 3], 0.1 * cov * mask);
            }
            let i = (((y - y0) * w + x) * 4) as usize;
            out[i] = c[0].round() as u8;
            out[i + 1] = c[1].round() as u8;
            out[i + 2] = c[2].round() as u8;
            out[i + 3] = 255;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn dot(buf: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, r: f32, col: [f32; 3], a: f32) {
    let reach = (r + 1.0).ceil() as i32;
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let (x, y) = (cx as i32 + dx, cy as i32 + dy);
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                continue;
            }
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let k = (1.0 - d / (r + 0.6)).clamp(0.0, 1.0) * a;
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            for c in 0..3 {
                buf[i + c] = (buf[i + c] as f32 + (col[c] - buf[i + c] as f32) * k).round() as u8;
            }
        }
    }
}

type SkyKey = (u32, u32, &'static str);

/// The sky being drawn away from the window: the size and palette wanted
/// next, the one finished, and whether a helper thread is at work.
#[derive(Default)]
struct SkyJob {
    want: Option<(SkyKey, &'static style::Pal)>,
    done: Option<(SkyKey, iced::widget::image::Handle)>,
    busy: bool,
}

static SKY_JOB: std::sync::Mutex<SkyJob> = std::sync::Mutex::new(SkyJob { want: None, done: None, busy: false });

/// The still sky for a `w` by `h` window, and whether it is that size yet.
/// The first is drawn at once. After that (the window resized, maximised or
/// given another palette) the last one is shown stretched while a helper
/// thread draws the new one, so resizing does not stutter.
fn still_handle(w: u32, h: u32) -> (iced::widget::image::Handle, bool) {
    let p = style::pal();
    let key = (w, h, p.id);
    STILL_SKY.with(|s| {
        let mut s = s.borrow_mut();
        let mut job = SKY_JOB.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(done) = job.done.take() {
            *s = Some(done);
        }
        match s.as_ref() {
            Some((k, hd)) if *k == key => return (hd.clone(), true),
            Some((_, hd)) => {
                let hd = hd.clone();
                if job.want.map(|(k, _)| k) != Some(key) {
                    job.want = Some((key, p));
                    if !job.busy {
                        job.busy = true;
                        std::thread::spawn(sky_worker);
                    }
                }
                return (hd, false);
            }
            None => {}
        }
        drop(job);
        let hd = iced::widget::image::Handle::from_rgba(w, h, still_sky(w, h, p));
        *s = Some((key, hd.clone()));
        (hd, true)
    })
}

/// Draws the skies asked for, newest only, until none is waiting.
fn sky_worker() {
    loop {
        let next = {
            let mut job = SKY_JOB.lock().unwrap_or_else(|e| e.into_inner());
            match job.want.take() {
                Some(n) => n,
                None => {
                    job.busy = false;
                    return;
                }
            }
        };
        let ((w, h, id), p) = next;
        let hd = iced::widget::image::Handle::from_rgba(w, h, still_sky(w, h, p));
        let mut job = SKY_JOB.lock().unwrap_or_else(|e| e.into_inner());
        job.done = Some(((w, h, id), hd));
    }
}

fn sky_pending() -> bool {
    let job = SKY_JOB.lock().unwrap_or_else(|e| e.into_inner());
    job.busy || job.done.is_some()
}

/// The bright stars that twinkle: four in every 317 by 293.
const BRIGHT: [(f32, f32, f32, f32); 4] = [(50.0, 60.0, 0.9, 1.0), (240.0, 210.0, 0.75, 0.9), (160.0, 260.0, 1.0, 0.8), (290.0, 40.0, 0.7, 0.9)];

/// Moons: one on the ring 240 out every 48 seconds (the first colour), one
/// on the ring 480 out every 90 seconds (the third), clockwise: ring,
/// period, starting angle, size.
const MOONS: [(f32, f32, f32, f32); 2] = [(240.0, 48.0, 90.0, 5.0), (480.0, 90.0, 180.0, 4.0)];

/// Where moon `i` is at `t`, when it is in the window.
fn moon_at(i: usize, size: Size, t: f32) -> Option<Point> {
    let (r, period, start, _) = MOONS[i];
    let a = (start + 360.0 * (t / period).fract()).to_radians();
    let c = Point::new(size.width + r * a.cos(), r * a.sin());
    (c.x >= -10.0 && c.y <= size.height + 10.0 && c.y >= -10.0).then_some(c)
}

/// Comets: across at 24 degrees, one every 11 seconds and one every 13 (5.5
/// seconds later), each crossing in an eighth of its time: period, delay,
/// height it starts at, length.
const COMETS: [(f32, f32, f32, f32); 2] = [(11.0, 0.0, 0.06, 180.0), (13.0, 5.5, 0.38, 130.0)];
const COMET_ON: f32 = 0.12;

/// How long until the moving sky looks different at `t`: a comet crossing
/// needs 30 frames a second (it moved 50 at a time at 20) and a moon in
/// view 20; otherwise only the twinkle changes, slowly enough for 10, or a
/// comet is about to start.
fn sky_wait(size: Size, t: f32) -> f32 {
    let mut wait: f32 = 0.1;
    for (period, delay, _, _) in COMETS {
        let until = if t < delay {
            delay - t
        } else {
            let q = ((t - delay) / period).fract();
            if q < COMET_ON {
                return SWEEP;
            }
            (1.0 - q) * period
        };
        wait = wait.min(until);
    }
    if (0..MOONS.len()).any(|i| moon_at(i, size, t).is_some()) {
        wait = wait.min(0.05);
    }
    wait
}

/// The sky's moving parts at `t` seconds: the bright stars, the two moons on
/// their orbits and the comets.
fn moving_sky(f: &mut Frame, size: Size, t: f32, live: bool) {
    let p = style::pal();
    let (w, h) = (size.width, size.height);
    let star = Color::from_rgb8(p.star[0], p.star[1], p.star[2]);
    // Twinkle: from full to a quarter and back, 3.6 seconds each way.
    let tw = if live {
        let q = (t / 3.6) % 2.0;
        let q = if q > 1.0 { 2.0 - q } else { q };
        1.0 - 0.75 * bezier(0.42, 0.0, 0.58, 1.0, q)
    } else {
        1.0
    };
    let mut ty = 0.0;
    while ty < h {
        let mut tx = 0.0;
        while tx < w {
            for (sx, sy, r, a) in BRIGHT {
                f.fill(&Path::circle(Point::new(tx + sx, ty + sy), r), style::alpha(star, a * tw));
            }
            tx += 317.0;
        }
        ty += 293.0;
    }
    for (i, (_, _, _, size_)) in MOONS.into_iter().enumerate() {
        let Some(c) = moon_at(i, size, t) else { continue };
        let color = if i == 0 { p.a1 } else { p.a3 };
        f.fill(&Path::circle(c, size_ + 6.0), style::alpha(color, 0.10));
        f.fill(&Path::circle(c, size_ + 2.5), style::alpha(color, 0.30));
        f.fill(&Path::circle(c, size_ * 0.75), color);
    }
    if !live {
        return;
    }
    for (period, delay, top, len) in COMETS {
        if t < delay {
            continue;
        }
        let q = ((t - delay) / period).fract();
        if q >= COMET_ON {
            continue;
        }
        let op = if q < 0.02 { q / 0.02 } else { 1.0 - (q - 0.02) / 0.10 };
        let k = q / 0.12;
        let (dx, dy) = (1.3 * w * k, 0.58 * w * k);
        let ang = 24f32.to_radians();
        let mid = Point::new(-0.2 * w + len / 2.0 + dx, top * h + dy);
        let half = Vector::new(ang.cos() * len / 2.0, ang.sin() * len / 2.0);
        let (tail, head) = (mid - half, mid + half);
        let line = Path::line(tail, head);
        let g = |a: f32| gradient::Linear::new(tail, head).add_stop(0.0, style::alpha(star, 0.0)).add_stop(1.0, style::alpha(star, a * op));
        f.stroke(&line, Stroke { style: canvas::Style::Gradient(g(0.25).into()), width: 5.0, line_cap: canvas::LineCap::Round, ..Stroke::default() });
        f.stroke(&line, Stroke { style: canvas::Style::Gradient(g(0.95).into()), width: 1.5, line_cap: canvas::LineCap::Round, ..Stroke::default() });
    }
}

/// The Moonglass night sky, to put behind a window's content (in a stack).
/// It also keeps the window's effects moving: while motion is on and the
/// window has the focus, it asks for a new frame 20 times a second.
pub struct Backdrop;

pub fn backdrop<'a, M: 'a>() -> Element<'a, M> {
    Element::new(Backdrop)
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
            iced::advanced::image::Image { handle: still_handle(w, h).0, filter_method: iced::advanced::image::FilterMethod::Linear, rotation: iced::Radians(0.0), opacity: 1.0, snap: true },
            b,
        );
        let mut f = Frame::new(r, b.size());
        moving_sky(&mut f, b.size(), motion_clock(), moving());
        r.with_translation(Vector::new(b.x, b.y), |r| r.draw_geometry(f.into_geometry()));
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
                // The next frame: the soonest of what the sky needs, what
                // the drawings on it asked for last time, and the new sky
                // being drawn for a new size.
                let mut next = take_wanted().map(|d| now + d);
                let mut soon = |at: Instant| next = Some(next.map_or(at, |n| n.min(at)));
                if moving() {
                    soon(now + Duration::from_secs_f32(sky_wait(layout.bounds().size(), motion_clock())));
                }
                if sky_pending() {
                    soon(now + Duration::from_millis(30));
                }
                // Never faster than 60 a second, whatever the screen's own
                // rate (and on screens that do not pace frames at all).
                if sparking() {
                    next = Some(now);
                }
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

// ---------------------------------------------------------------- the inner line

/// A card with the inner line (`sk-card::after`): a second hairline 6 inside
/// its edge. `radius` is the card's own.
pub struct Lined<'a, M> {
    content: Element<'a, M>,
    radius: f32,
}

pub fn lined<'a, M: 'a>(content: impl Into<Element<'a, M>>, radius: f32) -> Element<'a, M> {
    Element::new(Lined { content: content.into(), radius })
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
        use iced::advanced::Renderer as _;
        self.content.as_widget().draw(&tree.children[0], r, theme, style, layout.children().next().unwrap(), cursor, vp);
        let b = layout.bounds().shrink(6.0);
        if b.width > 12.0 && b.height > 12.0 {
            r.fill_quad(renderer::Quad { bounds: b, border: Border { color: style::INNER, width: 1.0, radius: (self.radius - 6.0).max(4.0).into() }, shadow: Shadow::default() }, Color::TRANSPARENT);
        }
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, r: &iced::Renderer, t: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, t)
    }
}

// ---------------------------------------------------------------- the sliding highlight

/// A list (a column) whose current item sits on the glass highlight
/// (`sk-ind`), which slides to a new choice in 0.7 seconds on the
/// Moonglass curve instead of jumping. `current` is the index of the current
/// item among the column's children; the items draw no highlight of their own.
pub struct Slider<'a, M> {
    content: Element<'a, M>,
    current: Option<usize>,
}

pub fn slider<'a, M: 'a>(content: impl Into<Element<'a, M>>, current: Option<usize>) -> Element<'a, M> {
    Element::new(Slider { content: content.into(), current })
}

#[derive(Default)]
struct SlideState {
    to: Option<Rectangle>,
    from: Option<Rectangle>,
    start: Option<Instant>,
}

const SLIDE: f32 = 0.7;

fn lerp_rect(a: Rectangle, b: Rectangle, k: f32) -> Rectangle {
    Rectangle { x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k, width: a.width + (b.width - a.width) * k, height: a.height + (b.height - a.height) * k }
}

impl SlideState {
    fn at(&self, now: Instant) -> Option<Rectangle> {
        let to = self.to?;
        match (self.from, self.start) {
            (Some(from), Some(s)) => Some(lerp_rect(from, to, float(now.saturating_duration_since(s).as_secs_f32() / SLIDE))),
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
            let target = self.current.and_then(|i| inner.children().nth(i)).map(|l| l.bounds());
            let st = tree.state.downcast_mut::<SlideState>();
            if target != st.to {
                let was = st.at(now);
                // A new place (not the window resizing, which moves both).
                let moved = matches!((was, target), (Some(a), Some(b)) if (a.x - b.x).abs() < 1.0 && (a.width - b.width).abs() < 1.0 && (a.y - b.y).abs() > 1.0);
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
        // Before the first frame has placed it, the highlight is where the
        // current item is.
        let at = st.at(Instant::now()).or_else(|| self.current.and_then(|i| inner.children().nth(i)).map(|l| l.bounds()));
        if let Some(b) = at {
            r.fill_quad(
                renderer::Quad { bounds: b, border: Border { color: style::ice(0.30), width: 1.0, radius: (b.height / 2.0).into() }, shadow: Shadow::default() },
                style::RAISED,
            );
        }
        self.content.as_widget().draw(&tree.children[0], r, theme, style, inner, cursor, vp);
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'_>, r: &iced::Renderer, t: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, t)
    }
}

// ---------------------------------------------------------------- rising in

/// A column whose blocks rise in when it first shows (`sk-rise`): each comes
/// up 34 over 1.1 seconds on the Moonglass curve, 0.06 seconds after the one
/// before. `key` says which screen it is: a new key rises again, the same one
/// (the screen updating) does not.
pub struct Rise<'a, M> {
    key: u64,
    spacing: f32,
    children: Vec<Element<'a, M>>,
}

const RISE: f32 = 1.1;
const RISE_Y: f32 = 34.0;
const STAGGER: f32 = 0.06;

#[derive(Default)]
struct RiseState {
    key: Option<u64>,
    start: Option<Instant>,
}

impl<'a, M: 'a> Rise<'a, M> {
    pub fn new(key: u64) -> Self {
        Rise { key, spacing: 0.0, children: Vec::new() }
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
    pub fn push_maybe(self, e: Option<impl Into<Element<'a, M>>>) -> Self {
        match e {
            Some(e) => self.push(e),
            None => self,
        }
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
        layout::flex::resolve(layout::flex::Axis::Vertical, r, limits, Length::Fill, Length::Shrink, iced::Padding::ZERO, self.spacing, iced::Alignment::Start, &self.children, &mut tree.children)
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
                screen_opened();
            }
            if let Some(s) = st.start {
                if now.saturating_duration_since(s).as_secs_f32() < RISE + STAGGER * 6.0 {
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
                Some(s) => RISE_Y * (1.0 - float((s - STAGGER * i.min(6) as f32) / RISE)),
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
    fn a_band_keeps_the_stops_in_order_and_within_eight() {
        let base = [(0.0, Color::BLACK), (0.5, Color::from_rgb(0.5, 0.5, 0.5)), (1.0, Color::WHITE)];
        for c in [-0.6, -0.2, 0.0, 0.3, 0.5, 0.9, 1.2, 1.5] {
            let g = banded(Linear::new(iced::Radians(0.0)), &base, Some((c, 0.375, 0.55)));
            let offs: Vec<f32> = g.stops.iter().flatten().map(|s| s.offset).collect();
            assert!(offs.len() >= 2 && offs.len() <= 8, "{c}: {offs:?}");
            assert!(offs.windows(2).all(|w| w[0] < w[1]), "{c}: {offs:?}");
        }
    }

    #[test]
    fn every_row_of_the_still_sky_is_drawn_whatever_the_size() {
        for (w, h) in [(101, 37), (3, 2), (640, 1)] {
            let buf = still_sky(w, h, &style::HOLO);
            assert!(buf.chunks(4).all(|p| p[3] == 255), "{w}x{h}");
        }
    }

    #[test]
    fn the_sky_asks_for_frames_only_as_often_as_it_changes() {
        let size = Size::new(980.0, 720.0);
        // The first comet is crossing.
        assert_eq!(sky_wait(size, 0.5), SWEEP);
        // No comet, the first moon in view.
        assert_eq!(sky_wait(size, 5.0), 0.05);
        // Neither moon in view, no comet: only the twinkle.
        assert_eq!(sky_wait(size, 30.0), 0.1);
        // Just before a comet, the frame comes as it starts.
        let w = sky_wait(size, 32.95);
        assert!(w > 0.0 && w < 0.1, "{w}");
    }

    #[test]
    fn a_new_window_size_is_drawn_away_from_the_window() {
        let (first, exact) = still_handle(64, 48);
        assert!(exact);
        let (shown, exact) = still_handle(80, 60);
        assert!(!exact && shown == first, "the old sky is shown, stretched, meanwhile");
        let t = Instant::now();
        loop {
            let (now, exact) = still_handle(80, 60);
            if exact {
                assert!(now != first);
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(5), "the new sky never came");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn the_still_sky_is_dark_with_faint_rings() {
        let (w, h) = (320, 200);
        let buf = still_sky(w, h, &style::SELENITE);
        assert_eq!(buf.len(), (w * h * 4) as usize);
        // Nothing bright behind the glass: the brightest pixel is a star.
        let mean: f32 = buf.chunks(4).map(|p| p[0] as f32 + p[1] as f32 + p[2] as f32).sum::<f32>() / (w * h) as f32 / 3.0;
        assert!(mean < 24.0, "{mean}");
    }
}
