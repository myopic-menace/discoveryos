//! Looks through a folder in the background and says how far it is.

use cosmic::app::Task;
use cosmic::iced::{Alignment, Length, Subscription};
use cosmic::widget::{button, column, indeterminate_circular, row, scrollable, settings, text, text_input};
use cosmic::{Element, theme};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub const ID: &str = "org.example.BigFiles";
pub const TITLE: &str = "Big files";

// <part>
pub type File = (u64, PathBuf);

pub struct App {
    folder: String,
    state: State,
    found: Vec<File>,
}

pub enum State {
    Quiet,
    /// Files seen so far, and the switch that stops it.
    Busy(usize, Arc<AtomicBool>),
}

#[derive(Debug, Clone)]
pub enum Msg {
    Folder(String),
    Look,
    Stop,
    /// From the background: so many files seen.
    Seen(usize),
    Done(Vec<File>),
}

/// The slow part, on a thread of its own. It reports with `say` and looks at
/// `stop` often.
fn biggest(folder: PathBuf, stop: &AtomicBool, mut say: impl FnMut(usize)) -> Vec<File> {
    let mut all: Vec<File> = Vec::new();
    for e in walkdir::WalkDir::new(folder).into_iter().filter_map(Result::ok) {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if let (true, Ok(m)) = (e.file_type().is_file(), e.metadata()) {
            all.push((m.len(), e.into_path()));
            if all.len() % 500 == 0 {
                say(all.len()); // not for every file: the window has to draw each
            }
        }
    }
    all.sort_by(|a, b| b.cmp(a));
    all.truncate(50);
    all
}

impl App {
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Folder(words) => self.folder = words,
            Msg::Look => {
                let stop = Arc::new(AtomicBool::new(false));
                self.state = State::Busy(0, stop.clone());
                self.found.clear();
                let folder = PathBuf::from(self.folder.trim());
                return cosmic::task::stream(cosmic::iced::stream::channel(32, async move |mut out: cosmic::iced::futures::channel::mpsc::Sender<Msg>| {
                    let work = tokio::task::spawn_blocking(move || {
                        let mut to = out.clone();
                        let l = biggest(folder, &stop, |n| drop(to.try_send(Msg::Seen(n))));
                        (l, out)
                    });
                    if let Ok((l, end)) = work.await {
                        out = end;
                        // The answer must arrive: wait for room, unlike try_send.
                        let _ = cosmic::iced::futures::SinkExt::send(&mut out, Msg::Done(l)).await;
                    }
                }));
            }
            Msg::Stop => {
                if let State::Busy(_, stop) = &self.state {
                    stop.store(true, Ordering::Relaxed);
                }
            }
            Msg::Seen(n) => {
                if let State::Busy(seen, _) = &mut self.state {
                    *seen = n;
                }
            }
            Msg::Done(l) => {
                self.found = l;
                self.state = State::Quiet;
            }
        }
        Task::none()
    }
    // </part>

    pub fn new() -> App {
        App { folder: std::env::var("HOME").unwrap_or("/".into()), state: State::Quiet, found: Vec::new() }
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        Subscription::none()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let space = theme::spacing();
        let exists = std::path::Path::new(self.folder.trim()).is_dir();
        let line = row::with_capacity(3).spacing(space.space_s).align_y(Alignment::Center);
        let top = match &self.state {
            State::Quiet => line
                .push(text_input("Folder", &self.folder).on_input(Msg::Folder).on_submit(|_| Msg::Look).width(Length::Fill))
                .push(button::suggested("Look").on_press_maybe(exists.then_some(Msg::Look))),
            State::Busy(n, _) => line
                .push(indeterminate_circular().size(24.0))
                .push(text::body(format!("{n} files so far")).width(Length::Fill))
                .push(button::standard("Stop").on_press(Msg::Stop)),
        };
        let mut list = settings::section().title("The biggest");
        for (size, path) in &self.found {
            list = list.add(settings::item(path.display().to_string(), text::body(size_words(*size))));
        }
        let mut page = column::with_capacity(2).push(top).spacing(space.space_m).padding(space.space_m);
        if !self.found.is_empty() {
            page = page.push(list);
        }
        scrollable(page).height(Length::Fill).into()
    }
}

fn size_words(n: u64) -> String {
    match n {
        0..1_000 => format!("{n} bytes"),
        1_000..1_000_000 => format!("{:.0} KB", n as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}

impl crate::Extras for App {}
