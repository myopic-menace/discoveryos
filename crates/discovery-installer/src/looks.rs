//! The looks check (5.149): every screen is laid out and drawn without a
//! window, at the sizes people use, and the drawing is read back for what
//! looks wrong: words cut off or running out of the window, words on top of
//! each other, columns squeezed to a few letters, and words too small or too
//! faint to read. It runs with the other tests, so before every release.
//!
//! Each window's own file lists its screens and fills them the way a used
//! computer does. LOOKS_DIR=folder also saves a picture of each.

use iced::advanced::widget::operation::Scrollable;
use iced::advanced::widget::{Id, Operation};
use iced::advanced::{mouse, renderer};
use iced::{Color, Element, Pixels, Point, Rectangle, Size, Vector};
use iced_tiny_skia::core::text::Paragraph as _;
use iced_tiny_skia::graphics::text::{Paragraph, Text};
use iced_tiny_skia::graphics::{damage, Viewport};
use std::sync::Once;

/// Window sizes, as the app sees them (the screen's size over its scale):
/// a wide desktop window, a laptop at 100% and 150%, half a laptop screen,
/// and a slim window, which is also what much larger text leaves.
const SIZES: [(f32, f32); 5] = [(1900.0, 1000.0), (1366.0, 700.0), (910.0, 480.0), (683.0, 700.0), (400.0, 620.0)];

/// The same with the window as tall as a whole page, so nothing waits below:
/// for the slimmer sizes, where things get tight.
pub fn sizes(tall: f32) -> impl Iterator<Item = (f32, f32)> {
    SIZES.into_iter().chain(SIZES.into_iter().filter(|s| s.0 < 1000.0).map(move |s| (s.0, tall)))
}

/// A line of words where it is drawn, and how much of the window shows it.
struct Line {
    words: String,
    at: Rectangle,
    shown: Rectangle,
    color: Color,
    size: f32,
    layer: usize,
    typed: bool,
}

/// The parts of the window that scroll sideways.
#[derive(Default)]
struct Sideways(Vec<Rectangle>);

impl Operation for Sideways {
    fn container(&mut self, _: Option<&Id>, _: Rectangle, children: &mut dyn FnMut(&mut dyn Operation)) {
        children(self);
    }
    fn scrollable(&mut self, _: &mut dyn Scrollable, _: Option<&Id>, bounds: Rectangle, content: Rectangle, _: Vector) {
        if content.width > bounds.width + 1.0 {
            self.0.push(Rectangle { x: f32::MIN / 4.0, width: f32::MAX / 2.0, ..bounds });
        }
    }
}

fn fonts() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let mut f = iced_tiny_skia::graphics::text::font_system().write().unwrap();
        for bytes in crate::textimg::FONTS {
            f.load_font(bytes.into());
        }
    });
}

fn lines_of(p: &Paragraph, at: Point, clip: Rectangle, color: Color, layer: usize, out: &mut Vec<Line>, faults: &mut Vec<String>) {
    use iced::alignment::{Horizontal, Vertical};
    let min = p.min_bounds();
    let x = match p.horizontal_alignment() {
        Horizontal::Left => at.x,
        Horizontal::Center => at.x - min.width / 2.0,
        Horizontal::Right => at.x - min.width,
    };
    let y = match p.vertical_alignment() {
        Vertical::Top => at.y,
        Vertical::Center => at.y - min.height / 2.0,
        Vertical::Bottom => at.y - min.height,
    };
    let b = p.buffer();
    let all: String = b.lines.iter().map(|l| l.text()).collect::<Vec<_>>().join(" ");
    let (w, h) = b.size();
    let short: String = all.chars().take(60).collect();
    if w.is_some_and(|w| min.width > w + 1.0) || h.is_some_and(|h| min.height > h + 1.0) {
        faults.push(format!("cut off: {short:?} needs {:.0} by {:.0}, has {:.0} by {:.0}", min.width, min.height, w.unwrap_or(0.0), h.unwrap_or(0.0)));
    }
    let runs: Vec<_> = b.layout_runs().collect();
    if runs.is_empty() && !all.trim().is_empty() {
        faults.push(format!("no room to show it at all: {short:?}"));
    }
    if runs.len() > 3 && min.width < 60.0 && all.len() > 12 {
        faults.push(format!("squeezed into {} lines {:.0} wide: {short:?}", runs.len(), min.width));
    }
    for r in runs {
        let (Some(first), Some(last)) = (r.glyphs.first(), r.glyphs.last()) else { continue };
        let words: String = r.text.get(first.start.min(last.start)..first.end.max(last.end)).unwrap_or("").to_string();
        if words.trim().is_empty() {
            continue;
        }
        // The letters themselves, without the room above and below them.
        let tall = first.font_size.min(r.line_height);
        let left = r.glyphs.iter().map(|g| g.x).fold(f32::INFINITY, f32::min);
        let rect = Rectangle { x: x + left, y: y + r.line_y - tall * 0.72, width: r.line_w, height: tall * 0.74 };
        // A one-line box to type in moves along with what is typed.
        let typed = w.is_none_or(|w| w > 1.0e6);
        out.push(Line { words, at: rect, shown: clip, color, size: first.font_size, layer, typed });
    }
}

/// How well `a` reads on `b`: 1 (not at all) to 21.
fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let lum = |c: [f32; 3]| {
        let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Everything wrong with this screen at this size, in words.
pub fn faults<M: 'static>(name: &str, size: Size, view: Element<'_, M>) -> Vec<String> {
    fonts();
    // Kept from one screen to the next, with the pictures it has read.
    thread_local!(static R: std::cell::RefCell<iced::Renderer> = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(crate::style::BODY, Pixels(16.0))).into());
    R.with_borrow_mut(|r| faults_with(r, name, size, view))
}

fn faults_with<M: 'static>(r: &mut iced::Renderer, name: &str, size: Size, view: Element<'_, M>) -> Vec<String> {
    use iced::advanced::Renderer as _;
    use iced_runtime::user_interface::{Cache, UserInterface};
    r.clear();
    let mut ui = UserInterface::build(view, size, Cache::default(), r);
    let (mut msgs, mut clip) = (Vec::new(), iced::advanced::clipboard::Null);
    let redraw = iced::Event::Window(iced::window::Event::RedrawRequested(std::time::Instant::now()));
    let _ = ui.update(&[redraw], mouse::Cursor::Unavailable, r, &mut clip, &mut msgs);
    ui.draw(r, &crate::style::theme(), &renderer::Style { text_color: crate::style::TEXT }, mouse::Cursor::Unavailable);
    let mut rows = Sideways::default();
    ui.operate(r, &mut rows);
    let iced::Renderer::Secondary(r) = r else { unreachable!() };

    let window = Rectangle::with_size(size);
    let (mut out, mut lines) = (Vec::new(), Vec::new());
    for (n, layer) in r.layers().iter().enumerate() {
        let Some(shown) = layer.bounds.intersection(&window) else { continue };
        for item in &layer.text {
            let group = item.transformation();
            for t in item.as_slice() {
                let Text::Paragraph { paragraph, position, color, transformation, clip_bounds, .. } = t else { continue };
                let Some(p) = paragraph.upgrade() else { continue };
                let shown = shown.intersection(&(*clip_bounds * *transformation)).unwrap_or(Rectangle { width: 0.0, height: 0.0, ..shown });
                lines_of(&p, *position * (group * *transformation), shown, *color, n, &mut lines, &mut out);
            }
        }
    }
    for l in &lines {
        // Up and down a page scrolls; sideways nothing brings the rest back.
        // Except in a row made to be moved sideways (the pages of a slim window).
        if l.typed || rows.0.iter().any(|b| b.contains(l.at.center())) {
            continue;
        }
        let seen = l.at.y >= l.shown.y && l.at.y + l.at.height <= l.shown.y + l.shown.height;
        if seen && l.at.x < l.shown.x + l.shown.width && (l.at.x < l.shown.x - 1.0 || l.at.x + l.at.width > l.shown.x + l.shown.width + 1.0) {
            out.push(format!("runs out of its place: {:?} ends at {:.0}, room to {:.0}", l.words, l.at.x + l.at.width, l.shown.x + l.shown.width));
        }
        if seen && (l.at.x < 3.0 || l.at.x + l.at.width > size.width - 3.0) {
            out.push(format!("touches the window's edge: {:?}", l.words));
        }
        if l.size < 11.0 {
            out.push(format!("too small ({}): {:?}", l.size, l.words));
        }
    }
    // Panels that hide what they are over.
    let panels: Vec<(usize, Rectangle)> = r
        .layers()
        .iter()
        .enumerate()
        .flat_map(|(n, l)| l.quads.iter().filter(|(_, b)| !matches!(b, iced::Background::Color(c) if c.a < 0.6)).map(move |(q, _)| (n, q.bounds)))
        .collect();
    for (i, a) in lines.iter().enumerate() {
        for b in &lines[i + 1..] {
            let Some(x) = a.at.intersection(&b.at).and_then(|x| x.intersection(&a.shown)).and_then(|x| x.intersection(&b.shown)) else { continue };
            let hidden = panels.iter().any(|(n, q)| *n > a.layer && *n <= b.layer && x.is_within(q));
            if x.width > 2.0 && x.height > 2.0 && !hidden {
                out.push(format!("on top of each other: {:?} and {:?}", a.words, b.words));
            }
        }
    }

    let report = |mut out: Vec<String>| {
        out.sort();
        out.dedup();
        out.into_iter().map(|f| format!("{name} at {:.0} by {:.0}: {f}", size.width, size.height)).collect()
    };
    // Colours are the same at every size, and drawing takes a while.
    let pictures = std::env::var("LOOKS_DIR").ok();
    if pictures.is_none() && size.width != SIZES[1].0 && size.width > 540.0 {
        return report(out);
    }
    // Drawn for real: is what is behind the words far enough from their colour?
    let (w, h) = (size.width as u32, size.height as u32);
    let (mut px, mut mask) = (tiny_skia::Pixmap::new(w, h).unwrap(), tiny_skia::Mask::new(w, h).unwrap());
    let none: [&str; 0] = [];
    r.draw(&mut px.as_mut(), &mut mask, &Viewport::with_physical_size(Size::new(w, h), 1.0), &[window], crate::style::VOID, &none);
    // What an open sheet dims is dim on purpose.
    let sheet = r.layers().iter().rposition(|l| l.quads.iter().any(|(q, _)| q.bounds.width >= size.width && q.bounds.height >= size.height));
    for l in &lines {
        let Some(v) = l.at.intersection(&l.shown).filter(|v| v.height > l.at.height * 0.9 && v.width > 4.0) else { continue };
        // What the words stand on, just above and below them (the software
        // renderer keeps its colours blue first).
        let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
        for y in [v.y - 2.0, v.y + v.height + 1.0] {
            for x in (v.x as u32..(v.x + v.width) as u32).step_by(3) {
                if let Some(p) = (y >= 0.0).then(|| px.pixel(x, y as u32)).flatten() {
                    sum = [sum[0] + p.blue() as f32, sum[1] + p.green() as f32, sum[2] + p.red() as f32];
                    n += 255.0;
                }
            }
        }
        if n == 0.0 {
            continue;
        }
        let back = sum.map(|c| c / n);
        let mix = |c: f32, b: f32| c * l.color.a + b * (1.0 - l.color.a);
        let k = contrast([mix(l.color.r, back[0]), mix(l.color.g, back[1]), mix(l.color.b, back[2])], back);
        if k < 3.0 && sheet.is_none_or(|n| l.layer > n) {
            out.push(format!("hard to read ({k:.1} to 1): {:?}", l.words));
        }
    }
    if let Some(dir) = pictures {
        let _ = std::fs::create_dir_all(&dir);
        px.data_mut().chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let _ = px.save_png(format!("{dir}/{}-{w}x{h}.png", name.replace(['/', ' '], "_")));
    }
    report(out)
}

/// Computers without a graphics driver draw only what changed. This shows the
/// screens of a window one after another that way, and says where that ends up
/// looking different from the screen drawn whole: letters cut in half, things
/// left behind.
pub struct Changes {
    name: String,
    size: Size,
    renderer: iced::Renderer,
    cache: Option<iced_runtime::user_interface::Cache>,
    kept: tiny_skia::Pixmap,
    before: Option<Vec<iced_tiny_skia::Layer>>,
    shown: usize,
    pub faults: Vec<String>,
}
impl Changes {
    pub fn new(name: &str, size: Size) -> Self {
        fonts();
        Changes {
            name: name.into(),
            size,
            renderer: iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(crate::style::BODY, Pixels(16.0))),
            cache: Some(Default::default()),
            kept: tiny_skia::Pixmap::new(size.width as u32, size.height as u32).unwrap(),
            before: None,
            shown: 0,
            faults: Vec::new(),
        }
    }

    pub fn show<M: 'static>(&mut self, screen: Element<'_, M>) {
        use iced::advanced::Renderer as _;
        use iced_runtime::user_interface::UserInterface;
        let (w, h) = (self.kept.width(), self.kept.height());
        let (window, view) = (Rectangle::with_size(self.size), Viewport::with_physical_size(Size::new(w, h), 1.0));
        let mut mask = tiny_skia::Mask::new(w, h).unwrap();
        let none: [&str; 0] = [];
        self.renderer.clear();
        let mut ui = UserInterface::build(screen, self.size, self.cache.take().unwrap_or_default(), &mut self.renderer);
        ui.draw(&mut self.renderer, &crate::style::theme(), &renderer::Style { text_color: crate::style::TEXT }, mouse::Cursor::Unavailable);
        self.cache = Some(ui.into_cache());
        let iced::Renderer::Secondary(r) = &mut self.renderer else { unreachable!() };
        let now = r.layers().to_vec();
        let damage = match &self.before {
            Some(b) => damage::group(damage::diff(b, &now, |l| vec![l.bounds], iced_tiny_skia::Layer::damage), window),
            None => vec![window],
        };
        r.draw(&mut self.kept.as_mut(), &mut mask, &view, &damage, crate::style::VOID, &none);
        let mut whole = tiny_skia::Pixmap::new(w, h).unwrap();
        r.draw(&mut whole.as_mut(), &mut mask, &view, &[window], crate::style::VOID, &none);
        self.before = Some(now);
        let (mut spots, mut at) = (0, (u32::MAX, u32::MAX, 0, 0));
        for (i, (a, b)) in self.kept.pixels().iter().zip(whole.pixels()).enumerate() {
            let far = |a: u8, b: u8| a.abs_diff(b) > 24;
            if far(a.red(), b.red()) || far(a.green(), b.green()) || far(a.blue(), b.blue()) {
                let (x, y) = (i as u32 % w, i as u32 / w);
                spots += 1;
                at = (at.0.min(x), at.1.min(y), at.2.max(x), at.3.max(y));
            }
        }
        // (One row of dots at the edge of something cut off is only rounding.)
        if spots > 6 && at.3 > at.1 && at.2 > at.0 {
            let (name, n) = (&self.name, self.shown);
            self.faults.push(format!("{name}, screen {n}: {spots} spots are not as they should be, from {},{} to {},{}", at.0, at.1, at.2, at.3));
            if let Ok(dir) = std::env::var("LOOKS_DIR") {
                let _ = std::fs::create_dir_all(&dir);
                for (what, px) in [("kept", &self.kept), ("whole", &whole)] {
                    let mut px = px.clone();
                    px.data_mut().chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
                    let _ = px.save_png(format!("{dir}/{what}-{}-{n}.png", name.replace(['/', ' '], "_")));
                }
            }
            // On from here as it should be, so one fault is told once.
            self.kept = whole;
        }
        self.shown += 1;
    }
}

/// Fails with the whole list, so one run shows everything there is to fix.
pub fn none(faults: Vec<String>) {
    assert!(faults.is_empty(), "{} things look wrong:\n{}", faults.len(), faults.join("\n"));
}

thread_local!(static NO_SKY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// Looking for something to press draws a window many times over; the sky
/// behind the installer takes longer than all the rest and has no buttons.
pub fn no_sky() -> bool {
    NO_SKY.get()
}

/// Presses something at random, the way a cat on the desk would: a spot that
/// answers to the mouse, now and then with words typed into it or the wheel
/// turned. Gives back what the window was told.
pub fn press<M: 'static>(size: Size, view: Element<'_, M>, dice: &mut Dice) -> Vec<M> {
    use iced::keyboard::{key::Named, Event as Key, Key as K, Location, Modifiers};
    use iced_runtime::user_interface::{Cache, UserInterface};
    fonts();
    thread_local!(static R: std::cell::RefCell<iced::Renderer> = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(crate::style::BODY, Pixels(16.0))).into());
    R.with_borrow_mut(|r| {
        NO_SKY.set(true);
        let mut ui = UserInterface::build(view, size, Cache::default(), r);
        let (mut msgs, mut clip) = (Vec::new(), iced::advanced::clipboard::Null);
        let mut at = Point::ORIGIN;
        let (mut down, mut typing) = (0.0, false);
        for n in 0..60 {
            // A page is scrolled as well, or its lower half never gets a turn.
            if n % 20 == 10 {
                down -= dice.roll(1500) as f32;
                let turn = iced::Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Pixels { x: 0.0, y: down } });
                let _ = ui.update(&[turn], mouse::Cursor::Available(at), r, &mut clip, &mut msgs);
            }
            at = Point::new(dice.roll(size.width as usize) as f32, dice.roll(size.height as usize) as f32);
            // What is under the mouse is only known once it has been drawn.
            let i = ui.draw(r, &crate::style::theme(), &renderer::Style { text_color: crate::style::TEXT }, mouse::Cursor::Available(at));
            typing = i == mouse::Interaction::Text;
            if matches!(i, mouse::Interaction::Pointer | mouse::Interaction::Text | mouse::Interaction::Grab) {
                break;
            }
        }
        let here = mouse::Cursor::Available(at);
        let button = if dice.roll(12) == 0 { mouse::Button::Right } else { mouse::Button::Left };
        for e in [mouse::Event::CursorMoved { position: at }, mouse::Event::ButtonPressed(button), mouse::Event::ButtonReleased(button)] {
            let _ = ui.update(&[iced::Event::Mouse(e)], here, r, &mut clip, &mut msgs);
        }
        if typing {
            let words = ["hello", "0", "99999999999999999999", "\u{1f469}\u{200d}\u{1f680} \u{5b87}\u{5b99}", "../..", " ", "'; \" $(x)", "sam@example.org"];
            let mut keys: Vec<(K, Option<String>)> = words[dice.roll(words.len())].chars().map(|c| (K::Character(c.to_string().into()), Some(c.to_string()))).collect();
            if dice.roll(3) == 0 {
                keys.push((K::Named(Named::Backspace), None));
            }
            if dice.roll(3) == 0 {
                keys.push((K::Named(Named::Enter), Some("\r".into())));
            }
            // One key at a time would need the window told in between; the
            // first is enough for that, the rest is told what they add.
            for (key, text) in keys {
                let e = Key::KeyPressed { key: key.clone(), modified_key: key, physical_key: iced::keyboard::key::Physical::Unidentified(iced::keyboard::key::NativeCode::Unidentified), location: Location::Standard, modifiers: Modifiers::empty(), text: text.map(Into::into) };
                let _ = ui.update(&[iced::Event::Keyboard(e)], here, r, &mut clip, &mut msgs);
            }
        }
        NO_SKY.set(false);
        msgs
    })
}

/// Random numbers that come out the same every time, so a fault found once
/// can be found again.
pub struct Dice(pub u64);
impl Dice {
    pub fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % sides.max(1)
    }
}

/// How often to go round: PRESSING=20 for a long run.
pub fn rounds(usual: u64) -> u64 {
    std::env::var("PRESSING").ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
}

/// Said when something crashes: what was pressed to get there.
pub fn doing(what: &str) {
    static ONCE: Once = Once::new();
    static NOW: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = what.to_string();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |i| {
            before(i);
            eprintln!("while in {}", NOW.lock().unwrap_or_else(|e| e.into_inner()));
        }));
    });
}

/// A home of its own and no programs to start: whatever gets pressed, nothing
/// happens to the computer the test runs on. Only for the tests that
/// tests/run-all.sh runs one at a time (`--ignored pressing`).
pub fn somewhere_safe(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("discovery-pressing-{name}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    for (k, _) in std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("XDG_") || k == "DBUS_SESSION_BUS_ADDRESS" || k == "WAYLAND_DISPLAY" || k == "DISPLAY") {
        std::env::remove_var(k);
    }
    std::env::set_var("HOME", &dir);
    std::env::set_var("PATH", dir.join("no-programs"));
    dir
}

#[test]
fn what_looks_wrong_is_noticed() {
    use iced::widget::{column, container, row, stack, text, Space};
    let size = Size::new(300.0, 200.0);
    let say = |e: Element<'static, ()>| faults("sample", size, e).join("\n");
    let fine = |t: &'static str| text(t).size(15).color(crate::style::TEXT);
    assert_eq!(say(container(column![fine("One"), fine("Two")]).padding(10).into()), "");
    assert!(say(stack![container(fine("One")).padding(10), container(fine("Two")).padding(12)].into()).contains("on top of each other"));
    assert!(say(row![Space::with_width(280), fine("Nowhere to go").wrapping(iced::widget::text::Wrapping::None)].into()).contains("Nowhere"));
    assert!(say(container(fine("Tiny").size(8)).padding(10).into()).contains("too small"));
    assert!(say(container(fine("Faint").color(crate::style::VOID)).padding(10).into()).contains("hard to read"));
}

#[test]
fn drawing_only_what_changed_looks_the_same() {
    use iced::widget::{button, column, container, text, text_input};
    use iced::Length;
    let screen = |typed: &'static str, dot: f32, step: &'static str| -> Element<'static, ()> {
        let spot = container(text("")).width(9).height(9).style(crate::style::card);
        column![
            text_input("Name", typed).size(18).padding(12).on_input(|_| ()),
            button(text("In the middle of it").width(Length::Fill).center()).width(300).padding(12).on_press(()),
            text(step).size(13),
            container(spot).padding(iced::Padding { left: dot, top: 4.0, ..iced::Padding::ZERO }),
        ]
        .spacing(2)
        .padding(20)
        .into()
    };
    let screens = [("treehill", 0.0, "Running"), ("treehill8", 40.0, "Ran a little Python"), ("treehill8-computer", 200.0, "Ran a little Python"), ("tree", 20.0, "Done")];
    let mut c = Changes::new("a made-up window", Size::new(420.0, 260.0));
    for (typed, dot, step) in screens {
        c.show(screen(typed, dot, step));
    }
    none(c.faults);
}

/// Tab goes to everything that can be pressed, one after another and round
/// again, scrolls there, and Enter does what the mouse would.
#[test]
fn everything_can_be_reached_without_a_mouse() {
    use iced::advanced::widget::operation::Outcome;
    use iced::keyboard::{key::Named, Event as Key, Key as K, Location, Modifiers};
    use iced::widget::{button, checkbox, column, pick_list, scrollable, text, text_input, toggler, Space};
    use iced_runtime::user_interface::{Cache, UserInterface};
    fonts();
    let size = Size::new(300.0, 200.0);
    let mut r: iced::Renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(crate::style::BODY, Pixels(16.0)));
    let page: Element<'_, u32> = scrollable(
        column![
            button("One").on_press(1),
            button("Not now"),
            toggler(false).on_toggle(|_| 2),
            Space::with_height(400),
            checkbox("Three", false).on_toggle(|_| 3),
            pick_list(vec!["a", "b", "c"], Some("b"), |p| if p == "c" { 139 } else { 0 }),
            text_input("Name", "").on_input(|_| 5),
            text("The end"),
        ]
        .spacing(10),
    )
    .into();
    let mut ui = UserInterface::build(page, size, Cache::default(), &mut r);
    let mut clip = iced::advanced::clipboard::Null;
    let mut heard = Vec::new();
    let mut down = Vec::new();
    for back in [false, false, false, false, false, false, true] {
        let mut op: Option<Box<dyn Operation>> = Some(crate::fx::tab_operation(back));
        while let Some(mut o) = op.take() {
            ui.operate(&r, &mut o);
            if let Outcome::Chain(next) = o.finish() {
                op = Some(next);
            }
        }
        let press = |k: Named| {
            iced::Event::Keyboard(Key::KeyPressed { key: K::Named(k), modified_key: K::Named(k), physical_key: iced::keyboard::key::Physical::Unidentified(iced::keyboard::key::NativeCode::Unidentified), location: Location::Standard, modifiers: Modifiers::empty(), text: None })
        };
        // Held down, it is still one press (a list goes on to the next).
        let _ = ui.update(&[press(Named::Enter), press(Named::Enter)], mouse::Cursor::Unavailable, &mut r, &mut clip, &mut heard);
        down.push(Pages::of(&mut ui, &r));
    }
    assert_eq!(heard, [1, 2, 3, 139, 139, 1], "{down:?}");
    assert!(down[0] == 0.0 && down[2] > 200.0 && down[5] < 100.0 && down[6] > 200.0, "{down:?}");
}

/// How far down the page is.
#[cfg(test)]
struct Pages(f32);
#[cfg(test)]
impl Pages {
    fn of<M>(ui: &mut iced_runtime::UserInterface<'_, M, iced::Theme, iced::Renderer>, r: &iced::Renderer) -> f32 {
        let mut p = Pages(0.0);
        ui.operate(r, &mut p);
        p.0
    }
}
impl Operation for Pages {
    fn container(&mut self, _: Option<&Id>, _: Rectangle, children: &mut dyn FnMut(&mut dyn Operation)) {
        children(self);
    }
    fn scrollable(&mut self, _: &mut dyn Scrollable, _: Option<&Id>, _: Rectangle, _: Rectangle, down: Vector) {
        self.0 = down.y;
    }
}
