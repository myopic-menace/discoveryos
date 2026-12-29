//! The looks check: a whole window, with its bar, its side and whatever is
//! open in it, is laid out without a screen at the sizes people use, and its
//! words are read back: none may run out of the window or be squeezed into a
//! sliver. It runs with the other tests, so before every release. And a cat
//! on the desk: random presses, which nothing may crash.
//!
//! Each window's own tests list its screens and fill them the way a used
//! computer does. LOOKS_DIR=folder also draws each, dark and light.

use cosmic::app::cosmic::Cosmic;
use cosmic::app::{Action, ApplicationExt};
use cosmic::iced::advanced::renderer::{Headless, Style};
use cosmic::iced::advanced::widget::operation::Scrollable;
use cosmic::iced::advanced::widget::Operation;
use cosmic::iced::futures::executor::block_on;
use cosmic::iced::runtime::user_interface::{Cache, State, UserInterface};
use cosmic::iced::{mouse, window, Color, Event, Pixels, Point, Rectangle, Size, Vector};
use cosmic::widget::Id;
use cosmic::{Application, Theme};
use std::sync::Once;

/// Window sizes, as the app sees them (the screen's size over its scale):
/// a wide desktop window, a laptop at 100% and 150%, half a laptop screen,
/// and a slim window, which is also what much larger text leaves.
const SIZES: [(f32, f32); 5] = [(1900.0, 1000.0), (1366.0, 700.0), (910.0, 480.0), (683.0, 700.0), (400.0, 620.0)];

/// The same with the window as tall as a whole page, so nothing waits below:
/// for the slimmer sizes, where things get tight.
pub fn sizes(tall: f32) -> Vec<Size> {
    SIZES.into_iter().chain(SIZES.into_iter().filter(|s| s.0 < 1000.0).map(|s| (s.0, tall))).map(|(w, h)| Size::new(w, h)).collect()
}

/// The words on a screen, and the parts of it that scroll sideways.
#[derive(Default)]
struct Words {
    all: Vec<(String, Rectangle)>,
    sideways: Vec<Rectangle>,
}

impl Operation for Words {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
        self.all.push((text.to_string(), bounds));
    }
    fn scrollable(&mut self, _: Option<&Id>, bounds: Rectangle, content: Rectangle, _: Vector, _: &mut dyn Scrollable) {
        if content.width > bounds.width + 1.0 {
            self.sideways.push(Rectangle { x: f32::MIN / 4.0, width: f32::MAX / 2.0, y: content.y, height: content.height });
        }
    }
}

fn fonts() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let mut f = cosmic::iced::advanced::graphics::text::font_system().write().unwrap();
        // The desktop's own font; where the ISO is built none is installed.
        for bytes in [
            include_bytes!("../../../assets/fonts/Jost-Regular.ttf").as_slice(),
            include_bytes!("../../../assets/fonts/Jost-SemiBold.ttf").as_slice(),
            include_bytes!("../../../assets/fonts/Jost-Bold.ttf").as_slice(),
        ] {
            f.load_font(bytes.into());
        }
    });
}

fn renderer() -> cosmic::Renderer {
    fonts();
    block_on(<cosmic::Renderer as Headless>::new(cosmic::font::default(), Pixels(14.0), Some("tiny-skia"))).expect("the software renderer")
}

/// The app in a window of this size, the way COSMIC tells it.
pub fn in_window<A: Application>(mut app: A, size: Size) -> Cosmic<A> {
    app.core_mut().set_main_window_id(Some(window::Id::unique()));
    let mut c = Cosmic::new(app);
    resize(&mut c, size);
    c
}

pub fn resize<A: Application>(c: &mut Cosmic<A>, size: Size) {
    let id = c.app.core().main_window_id().expect("a window");
    let beside = |c: &Cosmic<A>| (c.app.core().nav_bar_active(), c.app.core().show_context(), c.app.core().is_condensed());
    let before = beside(c);
    let _ = c.update(cosmic::Action::Cosmic(Action::WindowResize(id, size.width, size.height)));
    // The side and the panel slide in and out: looked at once they are there.
    if beside(c) != before {
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

/// Everything wrong with the window at this size, in words.
pub fn faults<A: Application>(name: &str, c: &Cosmic<A>, size: Size) -> Vec<String> {
    let mut out = Vec::new();
    let mut r = renderer();
    let mut ui = UserInterface::build(c.app.view_main(), size, Cache::new(), &mut r);
    let mut words = Words::default();
    ui.operate(&r, &mut words);
    assert!(!words.all.is_empty(), "{name} at {size:?} shows no words");
    let mut say = |what: String| out.push(format!("{name} at {:.0} by {:.0}: {what}", size.width, size.height));
    for (t, b) in &words.all {
        if words.sideways.iter().any(|s| s.contains(b.center())) {
            continue;
        }
        if b.x < -0.5 || b.x + b.width > size.width + 0.5 {
            say(format!("runs out of the window: {t:?}"));
        }
        let longest = t.split_whitespace().map(|x| x.chars().count()).max().unwrap_or(0).min(30) as f32;
        if t.chars().count() > 24 && b.width < 100.0 || b.width < longest * 3.0 {
            say(format!("squeezed to {:.0}: {t:?}", b.width));
        }
    }
    if let Some(folder) = std::env::var_os("LOOKS_DIR").map(std::path::PathBuf::from) {
        let _ = std::fs::create_dir_all(&folder);
        for (look, theme) in [("dark", Theme::dark()), ("light", Theme::light())] {
            let k = theme.cosmic();
            let (back, text): (Color, Color) = (k.background(false).base.into(), k.background(false).on.into());
            ui.draw(&mut r, &theme, &Style { icon_color: text, text_color: text, scale_factor: 1.0 }, mouse::Cursor::Unavailable);
            let (w, h) = (size.width as u32, size.height as u32);
            let px = r.screenshot(Size::new(w, h), 1.0, back);
            let to = folder.join(format!("{}-{w}x{h}-{look}.png", name.replace(['/', ' ', ','], "_")));
            image::save_buffer(to, &px, w, h, image::ColorType::Rgba8).unwrap();
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Fails with the whole list, so one run shows everything there is to fix.
pub fn none(faults: Vec<String>) {
    assert!(faults.is_empty(), "{} things look wrong:\n{}", faults.len(), faults.join("\n"));
}

/// Someone who presses things at random in one window.
pub struct Cat {
    renderer: cosmic::Renderer,
    /// What the window's parts remember between presses.
    cache: Option<Cache>,
    pub dice: Dice,
}

impl Cat {
    pub fn new(seed: u64) -> Cat {
        Cat { renderer: renderer(), cache: None, dice: Dice(seed) }
    }

    /// Is there a part that scrolls with this name, after what was there before?
    pub fn finds<A: Application>(&mut self, c: &Cosmic<A>, size: Size, name: &'static str) -> bool {
        struct Find(Id, bool);
        impl Operation for Find {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn scrollable(&mut self, id: Option<&Id>, _: Rectangle, _: Rectangle, _: Vector, _: &mut dyn Scrollable) {
                self.1 |= id == Some(&self.0);
            }
        }
        let mut find = Find(Id::new(name), false);
        let mut ui = UserInterface::build(c.app.view_main(), size, self.cache.take().unwrap_or_default(), &mut self.renderer);
        ui.operate(&self.renderer, &mut find);
        self.cache = Some(ui.into_cache());
        find.1
    }

    /// Lays the window out again, with what its parts remember from before.
    pub fn look<A: Application>(&mut self, c: &Cosmic<A>, size: Size) {
        let ui = UserInterface::build(c.app.view_main(), size, self.cache.take().unwrap_or_default(), &mut self.renderer);
        self.cache = Some(ui.into_cache());
    }

    /// Presses a spot that answers to the mouse, now and then with words
    /// typed into it or the wheel turned. Gives back what the window was told.
    pub fn press<A: Application>(&mut self, c: &Cosmic<A>, size: Size) -> Vec<cosmic::Action<A::Message>> {
        use cosmic::iced::keyboard::{key::Named, Event as Key, Key as K, Location, Modifiers};
        let (r, dice) = (&mut self.renderer, &mut self.dice);
        let mut ui = UserInterface::build(c.app.view_main(), size, self.cache.take().unwrap_or_default(), r);
        let (mut msgs, mut clip) = (Vec::new(), cosmic::iced::advanced::clipboard::Null);
        let mut at = Point::ORIGIN;
        let mut typing = false;
        for n in 0..60 {
            // A page is scrolled as well, or its lower half never gets a turn.
            if n % 20 == 10 {
                let turn = mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Pixels { x: 0.0, y: 700.0 - dice.roll(2100) as f32 } };
                let _ = ui.update(&[Event::Mouse(turn)], mouse::Cursor::Available(at), r, &mut clip, &mut msgs);
            }
            at = Point::new(dice.roll(size.width as usize) as f32, dice.roll(size.height as usize) as f32);
            let (state, _) = ui.update(&[Event::Mouse(mouse::Event::CursorMoved { position: at })], mouse::Cursor::Available(at), r, &mut clip, &mut msgs);
            let State::Updated { mouse_interaction: i, .. } = state else { break };
            typing = i == mouse::Interaction::Text;
            if matches!(i, mouse::Interaction::Pointer | mouse::Interaction::Text | mouse::Interaction::Grab) {
                break;
            }
        }
        let here = mouse::Cursor::Available(at);
        let button = if dice.roll(12) == 0 { mouse::Button::Right } else { mouse::Button::Left };
        for e in [mouse::Event::ButtonPressed(button), mouse::Event::ButtonReleased(button)] {
            let _ = ui.update(&[Event::Mouse(e)], here, r, &mut clip, &mut msgs);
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
            for (key, text) in keys {
                let e = Key::KeyPressed {
                    key: key.clone(),
                    modified_key: key,
                    physical_key: cosmic::iced::keyboard::key::Physical::Unidentified(cosmic::iced::keyboard::key::NativeCode::Unidentified),
                    location: Location::Standard,
                    modifiers: Modifiers::empty(),
                    text: text.map(Into::into),
                    repeat: false,
                };
                let _ = ui.update(&[Event::Keyboard(e)], here, r, &mut clip, &mut msgs);
            }
        }
        self.cache = Some(ui.into_cache());
        msgs
    }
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

/// One picture of a window as the person's own theme draws it.
#[cfg(test)]
pub fn draw<A: Application>(a: A, then: Option<A::Message>, size: Size, scale: f32, light: bool, at: mouse::Cursor, to: &std::path::Path) {
    let theme = if light { cosmic::theme::system_light() } else { cosmic::theme::system_dark() };
    let mut c = in_window(a, size);
    let _ = c.update(cosmic::Action::Cosmic(Action::AppThemeChange(theme.clone())));
    if let Some(m) = then {
        let _ = c.update(cosmic::Action::App(m));
        // What opens beside the page slides in.
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    let mut r = renderer();
    let mut ui = UserInterface::build(c.app.view_main(), size, Cache::new(), &mut r);
    // Menus are only laid out once something happens in the window.
    let now = Event::Window(window::Event::RedrawRequested(std::time::Instant::now()));
    let _ = ui.update(&[now], at, &mut r, &mut cosmic::iced::advanced::clipboard::Null, &mut Vec::new());
    let k = theme.cosmic();
    let (back, text): (Color, Color) = (k.background(false).base.into(), k.background(false).on.into());
    ui.draw(&mut r, &theme, &Style { icon_color: text, text_color: text, scale_factor: scale.into() }, at);
    let (w, h) = ((size.width * scale) as u32, (size.height * scale) as u32);
    let px = r.screenshot(Size::new(w, h), scale, back);
    image::save_buffer(to, &px, w, h, image::ColorType::Rgba8).unwrap();
}

/// Runs what the keyboard sets off, all the way to its end.
#[cfg(test)]
pub fn act<A: Application>(c: &Cosmic<A>, size: Size, cache: Cache, what: Vec<Box<dyn Operation>>) -> (Cache, Option<(Rectangle, bool)>) {
    use cosmic::iced::advanced::widget::operation::{Focusable, Outcome};
    /// Where the keyboard is, and whether that is in sight.
    #[derive(Default)]
    struct Where(Option<(Rectangle, bool)>, Vec<Option<(Rectangle, bool)>>);
    impl Operation for Where {
        fn traverse(&mut self, go: &mut dyn FnMut(&mut dyn Operation)) {
            go(self);
        }
        fn pre_operation(&mut self, _: Option<&Id>) {
            self.1.push(self.0.take());
        }
        fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
            if state.is_focused() {
                self.0 = Some((bounds, true));
            }
        }
        fn scrollable(&mut self, _: Option<&Id>, bounds: Rectangle, _: Rectangle, moved: Vector, _: &mut dyn Scrollable) {
            let before = self.1.pop().flatten();
            self.0 = self.0.map(|(b, _)| (b, b.y - moved.y >= bounds.y - 1.0 && (b.y + b.height.min(bounds.height) - moved.y) <= bounds.y + bounds.height + 1.0)).or(before);
        }
    }
    let mut r = renderer();
    let mut ui = UserInterface::build(c.app.view_main(), size, cache, &mut r);
    for mut o in what {
        ui.operate(&r, &mut *o);
        while let Outcome::Chain(next) = o.finish() {
            o = next;
            ui.operate(&r, &mut *o);
        }
    }
    let mut w = Where::default();
    ui.operate(&r, &mut w);
    (ui.into_cache(), w.0)
}

/// A window that remembers what its parts were told, to point at, press and
/// look at as a person does.
#[cfg(test)]
pub struct Seen {
    renderer: cosmic::Renderer,
    cache: Option<Cache>,
    pub size: Size,
    pixels: Vec<u8>,
}

#[cfg(test)]
impl Seen {
    pub fn new(size: Size) -> Seen {
        Seen { renderer: renderer(), cache: None, size, pixels: Vec::new() }
    }

    /// Lets this happen and looks at the window after it. Gives back what the
    /// app was told, and everything in the window that has these words on it.
    pub fn after<A: Application>(&mut self, c: &Cosmic<A>, events: &[Event], at: mouse::Cursor, keyboard: Option<Box<dyn Operation>>, words: &str) -> (Vec<cosmic::Action<A::Message>>, Vec<Rectangle>) {
        let r = &mut self.renderer;
        let mut ui = UserInterface::build(c.app.view_main(), self.size, self.cache.take().unwrap_or_default(), r);
        if let Some(mut o) = keyboard {
            ui.operate(r, &mut *o);
            while let cosmic::iced::advanced::widget::operation::Outcome::Chain(next) = o.finish() {
                o = next;
                ui.operate(r, &mut *o);
            }
        }
        let mut msgs = Vec::new();
        let now = Event::Window(window::Event::RedrawRequested(std::time::Instant::now()));
        for e in events.iter().chain([&now]) {
            let _ = ui.update(std::slice::from_ref(e), at, r, &mut cosmic::iced::advanced::clipboard::Null, &mut msgs);
        }
        let mut all = Words::default();
        ui.operate(r, &mut all);
        ui.draw(r, &Theme::dark(), &Style { icon_color: Color::WHITE, text_color: Color::WHITE, scale_factor: 1.0 }, at);
        self.pixels = r.screenshot(Size::new(self.size.width as u32, self.size.height as u32), 1.0, Color::BLACK);
        self.cache = Some(ui.into_cache());
        (msgs, all.all.into_iter().filter(|(t, _)| t == words).map(|(_, b)| b).collect())
    }

    /// Is something drawn here, rather than one plain color?
    pub fn drawn(&self, at: Rectangle) -> bool {
        let w = self.size.width as usize;
        let mut dots = (at.y as usize..(at.y + at.height) as usize).flat_map(|y| (at.x as usize..(at.x + at.width) as usize).map(move |x| (y * w + x) * 4)).map(|n| &self.pixels[n..n + 3]);
        let first = dots.next().expect("a part inside the window");
        dots.any(|d| d != first)
    }
}
