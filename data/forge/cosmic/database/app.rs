//! Books kept in a database, with a search that is quick in thousands.

mod store;

use cosmic::app::Task;
use cosmic::iced::{Alignment, Length, Subscription};
use cosmic::widget::{button, checkbox, column, icon, row, scrollable, settings, text, text_input};
use cosmic::{Element, theme};
use store::{Book, Store};

pub const ID: &str = "org.example.Books";
pub const TITLE: &str = "Books";

// <part>
const MOST: usize = 200;

pub struct App {
    store: Store,
    /// What is on the screen now, read again after every change.
    shown: Vec<Book>,
    count: i64,
    search: String,
    title: String,
    writer: String,
    wrong: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Search(String),
    Title(String),
    Writer(String),
    Add,
    Read(i64, bool),
    Remove(i64),
}

impl App {
    pub fn new() -> App {
        let store = Store::open(&crate::folder().join("books.db")).expect("the database opens");
        let mut app = App { store, shown: Vec::new(), count: 0, search: String::new(), title: String::new(), writer: String::new(), wrong: None };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        match self.store.find(&self.search, MOST) {
            Ok(l) => self.shown = l,
            Err(e) => self.wrong = Some(format!("The books couldn't be read: {e}")),
        }
        self.count = self.store.count().unwrap_or(0);
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        self.wrong = None;
        let done = match msg {
            Msg::Search(words) => {
                self.search = words;
                Ok(())
            }
            Msg::Title(words) => {
                self.title = words;
                return Task::none();
            }
            Msg::Writer(words) => {
                self.writer = words;
                return Task::none();
            }
            Msg::Add if self.title.trim().is_empty() => return Task::none(),
            Msg::Add => self.store.add(self.title.trim(), self.writer.trim()).map(|_| {
                self.title.clear();
                self.writer.clear();
            }),
            Msg::Read(id, read) => self.store.set_read(id, read),
            Msg::Remove(id) => self.store.remove(id),
        };
        if let Err(e) = done {
            self.wrong = Some(format!("That wasn't saved: {e}"));
        }
        self.refresh();
        Task::none()
    }
    // </part>

    pub fn subscription(&self) -> Subscription<Msg> {
        Subscription::none()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let space = theme::spacing();
        let form = row::with_capacity(3)
            .push(text_input("Title", &self.title).on_input(Msg::Title))
            .push(text_input("Writer", &self.writer).on_input(Msg::Writer).on_submit(|_| Msg::Add))
            .push(button::suggested("Add").on_press_maybe((!self.title.trim().is_empty()).then_some(Msg::Add)))
            .spacing(space.space_s);
        let mut page = column::with_capacity(4).spacing(space.space_m).padding(space.space_m).push(form);
        if let Some(w) = &self.wrong {
            page = page.push(text::body(w.as_str()));
        }
        page = page.push(text_input::search_input("Search", &self.search).on_input(Msg::Search).on_clear(Msg::Search(String::new())));
        let mut list = settings::section().title(if self.shown.len() == MOST { format!("The first {MOST} of {}", self.count) } else { format!("{} of {}", self.shown.len(), self.count) });
        for b in &self.shown {
            let id = b.id; // messages carry the id, never the place in the list
            list = list.add(
                row::with_capacity(3)
                    .push(checkbox(b.read).label(b.title.as_str()).on_toggle(move |on| Msg::Read(id, on)).width(Length::Fill))
                    .push(text::caption(b.writer.as_str()))
                    .push(button::icon(icon::from_name("edit-delete-symbolic")).on_press(Msg::Remove(id)))
                    .spacing(space.space_s)
                    .align_y(Alignment::Center),
            );
        }
        scrollable(page.push(list)).height(Length::Fill).into()
    }
}

impl crate::Extras for App {}
