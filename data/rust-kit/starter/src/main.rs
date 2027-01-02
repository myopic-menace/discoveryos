//! The window around the app in `app.rs`. Nothing here needs changing.
//!
//! `--look picture.png` draws the window into a picture without a screen, says
//! what is written in it, and leaves: a quick way to see that the app starts
//! and how it looks. `--look picture.png 400x620` does so at another size.
//! More words after that use the app first, as a person would, in order:
//!   "press Add"          the button that says Add ("press Edit #2": the second)
//!   "press (icon 1)"     a button without words, by the name it is listed with
//!   "fill Name = Milk"   the field beside or under Name ("fill 1 = Milk": the first)
//!   "key Enter"          a key: Enter, Escape, Space, Tab, ArrowLeft ... or a letter
//!   "at 120,48"          a press at that place

mod app;

use app::{App, Msg};
use cosmic::app::{Core, Task};
use cosmic::iced::Subscription;
use cosmic::widget::{icon, nav_bar};
use cosmic::{Application, ApplicationExt, Element};
use std::path::PathBuf;

/// What an app may have around its page. `impl crate::Extras for App {}` has
/// none of it; write only the ones the app uses.
pub trait Extras {
    /// A question in front of everything, or None: `dialog().title(..).into()`.
    fn dialog(&self) -> Option<Element<'_, Msg>> {
        None
    }
    /// Buttons in the title bar, on the right.
    fn header(&self) -> Vec<Element<'_, Msg>> {
        Vec::new()
    }
    /// The side menu, as (words, icon name). Empty: no side menu.
    fn places(&self) -> Vec<(String, &'static str)> {
        Vec::new()
    }
    /// Which of the places is open.
    fn place(&self) -> usize {
        0
    }
    /// The person chose a place in the side menu.
    fn go(&mut self, _place: usize) -> Task<Msg> {
        Task::none()
    }
    /// The Escape key: close the dialog or go back.
    fn escape(&mut self) -> Task<Msg> {
        Task::none()
    }
}

struct Window {
    core: Core,
    app: App,
    places: Vec<(String, &'static str)>,
    menu: nav_bar::Model,
}

impl Window {
    /// Make the side menu say what the app says now.
    fn draw_menu(&mut self) {
        let now = self.app.places();
        if now != self.places {
            self.menu.clear();
            for (words, picture) in &now {
                self.menu.insert().text(words.clone()).icon(icon::from_name(*picture).icon());
            }
            self.places = now;
        }
        if !self.places.is_empty() {
            self.menu.activate_position(self.app.place() as u16);
        }
    }
}

impl Application for Window {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Msg;
    const APP_ID: &'static str = app::ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _: ()) -> (Self, Task<Msg>) {
        let mut w = Window { core, app: App::new(), places: Vec::new(), menu: nav_bar::Model::default() };
        w.draw_menu();
        w.set_header_title(app::TITLE.into());
        let task = match w.core.main_window_id() {
            Some(id) => w.set_window_title(app::TITLE.into(), id),
            None => Task::none(),
        };
        (w, task)
    }

    fn subscription(&self) -> Subscription<Msg> {
        self.app.subscription()
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        let task = self.app.update(msg);
        self.draw_menu();
        task
    }

    fn view(&self) -> Element<'_, Msg> {
        self.app.view()
    }

    fn dialog(&self) -> Option<Element<'_, Msg>> {
        self.app.dialog()
    }

    fn header_end(&self) -> Vec<Element<'_, Msg>> {
        self.app.header()
    }

    fn nav_model(&self) -> Option<&nav_bar::Model> {
        (!self.places.is_empty()).then_some(&self.menu)
    }

    fn on_nav_select(&mut self, id: nav_bar::Id) -> Task<Msg> {
        let task = match self.menu.position(id) {
            Some(place) => self.app.go(place.into()),
            None => Task::none(),
        };
        self.draw_menu();
        task
    }

    fn on_escape(&mut self) -> Task<Msg> {
        let task = self.app.escape();
        self.draw_menu();
        task
    }
}

/// The app's own folder for what it saves: APP_DATA when that is set, else
/// ~/.local/share/ID.
pub fn folder() -> PathBuf {
    let set = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    set("APP_DATA").unwrap_or_else(|| set("XDG_DATA_HOME").unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")).join(app::ID))
}

/// Read back what `save` kept under this name, or start empty. What can't be
/// read stays beside it as NAME.unread1, so the next `save` doesn't end it.
pub fn saved<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    let Ok(bytes) = std::fs::read(folder().join(name)) else { return T::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|e| {
        eprintln!("{name} couldn't be read: {e}");
        for aside in (1..100).map(|n| folder().join(format!("{name}.unread{n}"))) {
            match std::fs::read(&aside) {
                Ok(before) if before != bytes => {}
                Ok(_) => break,
                Err(_) => {
                    let _ = std::fs::write(aside, &bytes);
                    break;
                }
            }
        }
        T::default()
    })
}

/// Keep something for the next time the app opens. Written aside first and
/// really on the drive, so a power cut never leaves half a file.
pub fn save<T: serde::Serialize>(name: &str, what: &T) {
    use std::io::Write;
    let (to, aside) = (folder().join(name), folder().join(format!("{name}.new")));
    let keep = || {
        let bytes = serde_json::to_vec_pretty(what)?;
        std::fs::create_dir_all(folder())?;
        let mut file = std::fs::File::create(&aside)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        std::fs::rename(&aside, &to)
    };
    if let Err(e) = keep() {
        eprintln!("{} couldn't be saved: {e}", to.display());
    }
}

/// Drawing the window into a picture, and using it without a screen.
mod look {
    use super::*;
    use cosmic::app::{Action, cosmic::Cosmic};
    use cosmic::iced::advanced::renderer::{Headless, Style};
    use cosmic::iced::advanced::widget::{Id, Operation, operation};
    use cosmic::iced::futures::{StreamExt, executor::block_on};
    use cosmic::iced::keyboard::{self, Key, Modifiers, key::Named};
    use cosmic::iced::runtime::user_interface::{Cache, UserInterface};
    use cosmic::iced::runtime::{self, task};
    use cosmic::iced::{Color, Event, Pixels, Point, Rectangle, Size, mouse, window};
    use std::time::{Duration, Instant};

    /// What is written in the window and where, and the fields in it.
    #[derive(Default)]
    struct Seen {
        words: Vec<(String, Rectangle)>,
        fields: Vec<Rectangle>,
        icons: usize,
    }

    impl Operation for Seen {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn text(&mut self, _: Option<&Id>, area: Rectangle, words: &str) {
            if !words.trim().is_empty() {
                self.words.push((words.trim().to_string(), area));
            }
        }
        fn text_input(&mut self, _: Option<&Id>, area: Rectangle, _: &mut dyn operation::TextInput) {
            self.fields.push(area);
        }
        fn focusable(&mut self, _: Option<&Id>, area: Rectangle, _: &mut dyn operation::Focusable) {
            // A button comes after the words in it; one without any is an icon.
            let small = area.width < 64.0 && area.height < 64.0;
            if small && !self.words.iter().any(|(_, w)| area.contains(w.center())) {
                self.icons += 1;
                self.words.push((format!("(icon {})", self.icons), area));
            }
        }
    }

    struct Looker {
        all: Cosmic<Window>,
        r: cosmic::Renderer,
        cache: Option<Cache>,
        size: Size,
        tokio: cosmic::iced::executor::Default,
    }

    impl Looker {
        /// So tall that nothing is scrolled out of sight.
        fn tall(&self) -> Size {
            Size::new(self.size.width, self.size.height.max(6000.0))
        }

        fn seen(&mut self) -> Seen {
            let (mut seen, area) = (Seen::default(), self.tall());
            let mut ui = UserInterface::build(self.all.app.view_main(), area, self.cache.take().unwrap_or_default(), &mut self.r);
            ui.operate(&self.r, &mut seen);
            self.cache = Some(ui.into_cache());
            seen
        }

        /// Let the app have these events, and do what it then wants done.
        fn give(&mut self, at: Option<Point>, area: Size, events: &[Event]) {
            let mouse = at.map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available);
            for e in events {
                let mut said = Vec::new();
                let mut ui = UserInterface::build(self.all.app.view_main(), area, self.cache.take().unwrap_or_default(), &mut self.r);
                let _ = ui.update(std::slice::from_ref(e), mouse, &mut self.r, &mut cosmic::iced::advanced::clipboard::Null, &mut said);
                self.cache = Some(ui.into_cache());
                for m in said {
                    let after = self.all.update(m);
                    self.finish(after);
                }
            }
        }

        /// Wait for work the app put in the background, three seconds at most.
        fn finish(&mut self, first: cosmic::iced::Task<cosmic::Action<Msg>>) {
            let (mut open, until) = (vec![first], Instant::now() + Duration::from_secs(3));
            while let Some(t) = open.pop() {
                let Some(mut work) = task::into_stream(t) else { continue };
                let (say, hear) = std::sync::mpsc::channel();
                self.tokio.spawn(async move {
                    while let Some(a) = work.next().await {
                        if let runtime::Action::Output(m) = a
                            && say.send(m).is_err()
                        {
                            break;
                        }
                    }
                });
                while let Ok(m) = hear.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    open.push(self.all.update(m));
                }
            }
        }

        fn press(&mut self, at: Point, area: Size) {
            let button = mouse::Button::Left;
            self.give(Some(at), area, &[Event::Mouse(mouse::Event::CursorMoved { position: at }), Event::Mouse(mouse::Event::ButtonPressed(button)), Event::Mouse(mouse::Event::ButtonReleased(button))]);
        }

        fn key(&mut self, key: Key, text: Option<&str>, modifiers: Modifiers) {
            let physical_key = keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified);
            let location = keyboard::Location::Standard;
            let area = self.tall();
            self.give(
                None,
                area,
                &[
                    Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)),
                    Event::Keyboard(keyboard::Event::KeyPressed { key: key.clone(), modified_key: key.clone(), physical_key, location, modifiers, repeat: false, text: text.map(Into::into) }),
                    Event::Keyboard(keyboard::Event::KeyReleased { key: key.clone(), modified_key: key, physical_key, location, modifiers }),
                    Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::empty())),
                ],
            );
        }

        fn step(&mut self, step: &str) -> Result<(), String> {
            let (what, rest) = step.trim().split_once(' ').unwrap_or((step.trim(), ""));
            let rest = rest.trim();
            match what {
                "press" => {
                    let (words, nth) = match rest.rsplit_once(" #").and_then(|(w, n)| Some((w, n.parse::<usize>().ok()?))) {
                        Some((w, n)) => (w.trim(), n.max(1)),
                        None => (rest, 1),
                    };
                    if let Some(i) = self.all.app.places.iter().position(|(w, _)| w == words) {
                        let task = self.all.app.app.go(i);
                        self.all.app.draw_menu();
                        self.finish(task.map(cosmic::Action::from));
                        return Ok(());
                    }
                    let seen = self.seen();
                    // The last drawn is in front: a dialog's button before the page's.
                    let found: Vec<_> = seen.words.iter().filter(|(w, _)| w == words).collect();
                    let Some((_, area)) = found.get(if self.all.app.app.dialog().is_some() { found.len().wrapping_sub(nth) } else { nth - 1 }) else {
                        return Err(format!("nothing says \"{words}\"{}. In the window: {}", if nth > 1 { format!(" {nth} times") } else { String::new() }, seen.said()));
                    };
                    self.press(area.center(), self.tall());
                }
                "fill" => {
                    let (which, words) = rest.split_once('=').ok_or("write it as: fill Name = words")?;
                    let (which, seen) = (which.trim(), self.seen());
                    let place = match which.parse::<usize>() {
                        Ok(n) => seen.fields.get(n.wrapping_sub(1)),
                        Err(_) => seen.words.iter().find(|(w, _)| w.trim_end_matches(':') == which).and_then(|(_, label)| {
                            let far = |f: &&Rectangle| {
                                let down = f.center_y() - label.center_y();
                                if down < -label.height { f32::MAX } else { down.abs() }
                            };
                            seen.fields.iter().min_by(|a, b| far(a).total_cmp(&far(b)))
                        }),
                    };
                    let at = place.ok_or_else(|| format!("no field \"{which}\". The window has {} and says: {}", seen.fields.len(), seen.said()))?.center();
                    self.press(at, self.tall());
                    self.key(Key::Character("a".into()), None, Modifiers::COMMAND);
                    self.key(Key::Named(Named::Backspace), None, Modifiers::empty());
                    for c in words.trim().chars() {
                        let c = c.to_string();
                        self.key(Key::Character(c.as_str().into()), Some(&c), Modifiers::empty());
                    }
                }
                "key" => {
                    let named = match rest {
                        "Enter" => Named::Enter,
                        "Escape" => {
                            let task = self.all.app.on_escape();
                            self.finish(task);
                            return Ok(());
                        }
                        "Space" => {
                            self.key(Key::Character(" ".into()), Some(" "), Modifiers::empty());
                            return Ok(());
                        }
                        "Tab" => Named::Tab,
                        "Backspace" => Named::Backspace,
                        "Delete" => Named::Delete,
                        "ArrowLeft" => Named::ArrowLeft,
                        "ArrowRight" => Named::ArrowRight,
                        "ArrowUp" => Named::ArrowUp,
                        "ArrowDown" => Named::ArrowDown,
                        one if one.chars().count() == 1 => {
                            self.key(Key::Character(one.into()), Some(one), Modifiers::empty());
                            return Ok(());
                        }
                        _ => return Err(format!("no key is called \"{rest}\"")),
                    };
                    self.key(Key::Named(named), None, Modifiers::empty());
                }
                "at" => {
                    let (x, y) = rest.split_once(',').and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?))).ok_or("write it as: at 120,48")?;
                    self.press(Point::new(x, y), self.size);
                }
                _ => return Err("a step starts with press, fill, key or at".into()),
            }
            Ok(())
        }
    }

    impl Seen {
        fn said(&self) -> String {
            self.words.iter().map(|(w, _)| w.replace('\n', " ")).collect::<Vec<_>>().join(" | ")
        }
    }

    pub fn look(to: &str, rest: &[String]) -> Result<(), String> {
        let size = |s: &String| s.split_once('x').and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
        let (w, h) = rest.first().and_then(size).unwrap_or((900, 640));
        let steps = if rest.first().and_then(size).is_some() { &rest[1..] } else { rest };

        let tokio = cosmic::iced::executor::Default::new().map_err(|e| e.to_string())?;
        let r = block_on(<cosmic::Renderer as Headless>::new(cosmic::font::default(), Pixels(14.0), Some("tiny-skia"))).ok_or("no software renderer")?;
        let (mut win, _) = Window::init(Core::default(), ());
        let id = window::Id::unique();
        win.core.set_main_window_id(Some(id));
        let mut l = Looker { all: Cosmic::new(win), r, cache: None, size: Size::new(w as f32, h as f32), tokio };
        let _ = l.all.update(cosmic::Action::Cosmic(Action::WindowResize(id, l.size.width, l.size.height)));
        for s in steps {
            l.step(s).map_err(|e| format!("\"{s}\": {e}"))?;
        }
        println!("{}", l.seen().said());

        let theme = cosmic::Theme::dark();
        let c = theme.cosmic();
        let (back, on): (Color, Color) = (c.background(false).base.into(), c.background(false).on.into());
        let mut ui = UserInterface::build(l.all.app.view_main(), l.size, l.cache.take().unwrap_or_default(), &mut l.r);
        let _ = ui.update(&[Event::Window(window::Event::RedrawRequested(Instant::now()))], mouse::Cursor::Unavailable, &mut l.r, &mut cosmic::iced::advanced::clipboard::Null, &mut Vec::new());
        ui.draw(&mut l.r, &theme, &Style { icon_color: on, text_color: on, scale_factor: 1.0 }, mouse::Cursor::Unavailable);
        let pixels = l.r.screenshot(Size::new(w, h), 1.0, back);
        image::save_buffer(to, &pixels, w, h, image::ColorType::Rgba8).map_err(|e| e.to_string())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("--look") => look::look(args.get(1).map_or("look.png", String::as_str), args.get(2..).unwrap_or_default()),
        _ => cosmic::app::run::<Window>(cosmic::app::Settings::default(), ()).map_err(|e| e.to_string()),
    };
    if let Err(e) = done {
        eprintln!("{}: {e}", app::ID);
        std::process::exit(1);
    }
}
