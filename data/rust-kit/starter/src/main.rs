//! The window around the app in `app.rs`. Nothing here needs changing.
//!
//! `--look picture.png` draws the window into a picture without a screen and
//! leaves: a quick way to see that the app starts and how it looks.
//! `--look picture.png 400x620` does so at another size.

mod app;

use app::{App, Msg};
use cosmic::app::{Core, Task};
use cosmic::iced::Subscription;
use cosmic::{Application, ApplicationExt, Element};
use std::path::PathBuf;

struct Window {
    core: Core,
    app: App,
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
        let mut w = Window { core, app: App::new() };
        w.set_header_title(app::TITLE.into());
        let task = match w.core.main_window_id() {
            Some(id) => w.set_window_title(app::TITLE.into(), id),
            None => Task::none(),
        };
        (w, task)
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        self.app.update(msg)
    }

    fn subscription(&self) -> Subscription<Msg> {
        self.app.subscription()
    }

    fn view(&self) -> Element<'_, Msg> {
        self.app.view()
    }
}

/// The app's own folder for what it saves: APP_DATA when that is set, else
/// ~/.local/share/ID.
pub fn folder() -> PathBuf {
    let set = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    set("APP_DATA").unwrap_or_else(|| set("XDG_DATA_HOME").unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")).join(app::ID))
}

/// Read back what `save` kept under this name, or start empty.
pub fn saved<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    std::fs::read(folder().join(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Keep something for the next time the app opens. Written aside first, so
/// a power cut never leaves half a file.
pub fn save<T: serde::Serialize>(name: &str, what: &T) {
    let (to, aside) = (folder().join(name), folder().join(format!("{name}.new")));
    let kept = std::fs::create_dir_all(folder())
        .and_then(|()| std::fs::write(&aside, serde_json::to_vec_pretty(what).unwrap_or_default()))
        .and_then(|()| std::fs::rename(&aside, &to));
    if let Err(e) = kept {
        eprintln!("{} couldn't be saved: {e}", to.display());
    }
}

/// Draw the window into a picture with the software renderer.
fn look(to: &str, size: &str) -> Result<(), String> {
    use cosmic::app::{Action, cosmic::Cosmic};
    use cosmic::iced::advanced::renderer::{Headless, Style};
    use cosmic::iced::runtime::user_interface::{Cache, UserInterface};
    use cosmic::iced::{Color, Pixels, Size, futures::executor::block_on, mouse, window};

    let (w, h) = size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((900u32, 640u32));
    let area = Size::new(w as f32, h as f32);
    let (mut win, _) = Window::init(Core::default(), ());
    let id = window::Id::unique();
    win.core.set_main_window_id(Some(id));
    let mut all = Cosmic::new(win);
    let _ = all.update(cosmic::Action::Cosmic(Action::WindowResize(id, area.width, area.height)));

    let mut r = block_on(<cosmic::Renderer as Headless>::new(cosmic::font::default(), Pixels(14.0), Some("tiny-skia"))).ok_or("no software renderer")?;
    let theme = cosmic::Theme::dark();
    let c = theme.cosmic();
    let (back, on): (Color, Color) = (c.background(false).base.into(), c.background(false).on.into());
    let mut ui = UserInterface::build(all.app.view_main(), area, Cache::new(), &mut r);
    ui.draw(&mut r, &theme, &Style { icon_color: on, text_color: on, scale_factor: 1.0 }, mouse::Cursor::Unavailable);
    let pixels = r.screenshot(Size::new(w, h), 1.0, back);
    image::save_buffer(to, &pixels, w, h, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("--look") => look(args.get(1).map_or("look.png", String::as_str), args.get(2).map_or("", String::as_str)),
        _ => cosmic::app::run::<Window>(cosmic::app::Settings::default(), ()).map_err(|e| e.to_string()),
    };
    if let Err(e) = done {
        eprintln!("{}: {e}", app::ID);
        std::process::exit(1);
    }
}
