//! The app itself: this is the file to change. It has six marked parts:
//! NAME, STATE, MESSAGES, UPDATE, CLOCK and VIEW. `main.rs` holds the window and
//! what saves files, and stays as it is.

use cosmic::app::Task;
use cosmic::iced::{Alignment, Length, Subscription};
use cosmic::widget::{button, checkbox, column, dropdown, row, scrollable, settings, text, text_input};
use cosmic::{Element, theme};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------- NAME

/// The app's own id, also the name of the folder it saves in. No spaces.
pub const ID: &str = "org.example.Starter";
/// The name at the top of the window.
pub const TITLE: &str = "Starter";

// ---------------------------------------------------------------- STATE

/// One thing on the list. What is saved needs Serialize, Deserialize and
/// Default; `serde(default)` lets it gain a field later and still be read.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Thing {
    pub name: String,
    pub price: f64,
    pub kind: usize,
    pub done: bool,
}

/// The choices in the form's menu; `Thing::kind` is a place in this list.
const KINDS: [&str; 3] = ["Everyday", "Treat", "Gift"];

/// Which page is open.
pub enum Page {
    List,
    /// The form, for a new thing (None) or the one at this place.
    Form(Option<usize>),
}

/// What is typed in the form, as text until it is checked.
#[derive(Default)]
pub struct Form {
    name: String,
    price: String,
    kind: usize,
    wrong: Option<String>,
}

/// Everything the app remembers while it is open.
pub struct App {
    page: Page,
    things: Vec<Thing>,
    form: Form,
}

impl App {
    /// The app as it opens, with what was saved last time.
    pub fn new() -> App {
        App { page: Page::List, things: crate::saved("things.json"), form: Form::default() }
    }
}

// ---------------------------------------------------------------- MESSAGES

/// Everything that can happen: each button and field sends one of these.
#[derive(Debug, Clone)]
pub enum Msg {
    New,
    Edit(usize),
    Done(usize, bool),
    Remove(usize),
    Name(String),
    Price(String),
    Kind(usize),
    Save,
    Back,
}

// ---------------------------------------------------------------- UPDATE

impl App {
    /// Something happened: change the state, and save what must be kept.
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::New => {
                self.form = Form::default();
                self.page = Page::Form(None);
            }
            Msg::Edit(i) => {
                if let Some(t) = self.things.get(i) {
                    self.form = Form { name: t.name.clone(), price: t.price.to_string(), kind: t.kind, wrong: None };
                    self.page = Page::Form(Some(i));
                }
            }
            Msg::Done(i, done) => {
                if let Some(t) = self.things.get_mut(i) {
                    t.done = done;
                }
                crate::save("things.json", &self.things);
            }
            Msg::Remove(i) => {
                if i < self.things.len() {
                    self.things.remove(i);
                }
                crate::save("things.json", &self.things);
                self.page = Page::List;
            }
            Msg::Name(words) => self.form.name = words,
            Msg::Price(words) => self.form.price = words,
            Msg::Kind(k) => self.form.kind = k,
            Msg::Save => self.keep_form(),
            Msg::Back => self.page = Page::List,
        }
        Task::none()
    }

    /// Check the form; keep it and go back to the list, or say what's wrong.
    fn keep_form(&mut self) {
        let name = self.form.name.trim().to_string();
        let price = match self.form.price.trim() {
            "" => Ok(0.0),
            p => p.parse::<f64>(),
        };
        let (false, Ok(price)) = (name.is_empty(), price) else {
            self.form.wrong = Some("Give it a name, and a price like 4.50 or none.".into());
            return;
        };
        let thing = Thing { name, price, kind: self.form.kind, done: false };
        match self.page {
            Page::Form(Some(i)) if i < self.things.len() => self.things[i] = Thing { done: self.things[i].done, ..thing },
            _ => self.things.push(thing),
        }
        crate::save("things.json", &self.things);
        self.page = Page::List;
    }
}

// ---------------------------------------------------------------- CLOCK

impl App {
    /// Messages that come by themselves, like a clock's ticks or keys. None here.
    pub fn subscription(&self) -> Subscription<Msg> {
        Subscription::none()
    }
}

// ---------------------------------------------------------------- AROUND THE PAGE

/// A side menu, buttons in the title bar, a dialog, the Escape key: see
/// `Extras` in main.rs. This app only uses Escape.
impl crate::Extras for App {
    fn escape(&mut self) -> Task<Msg> {
        self.page = Page::List;
        Task::none()
    }
}

// ---------------------------------------------------------------- VIEW

impl App {
    /// The window's contents, drawn anew from the state after every message.
    pub fn view(&self) -> Element<'_, Msg> {
        let page = match self.page {
            Page::List => self.list_page(),
            Page::Form(which) => self.form_page(which),
        };
        scrollable(page).height(Length::Fill).into()
    }

    fn list_page(&self) -> Element<'_, Msg> {
        let space = theme::spacing();
        // An empty `sum()` of f64 is -0.0, which shows as "-0.00"; a fold starts at 0.0.
        let total = self.things.iter().filter(|t| !t.done).fold(0.0, |sum, t| sum + t.price);

        let top = row::with_capacity(2)
            .push(text::title3("My list").width(Length::Fill))
            .push(button::suggested("Add").on_press(Msg::New))
            .align_y(Alignment::Center);

        let mut list = settings::section();
        if self.things.is_empty() {
            list = list.add(text::body("Nothing here yet. Press Add to start."));
        }
        for (i, t) in self.things.iter().enumerate() {
            let words = column::with_capacity(2).push(text::body(t.name.as_str())).push(text::caption(format!("{} \u{b7} {:.2}", KINDS[t.kind.min(KINDS.len() - 1)], t.price))).width(Length::Fill);
            list = list.add(
                row::with_capacity(3)
                    .push(checkbox(t.done).on_toggle(move |on| Msg::Done(i, on)))
                    .push(words)
                    .push(button::standard("Edit").on_press(Msg::Edit(i)))
                    .spacing(space.space_s)
                    .align_y(Alignment::Center),
            );
        }

        column::with_capacity(3).push(top).push(list).push(text::body(format!("Still to buy: {total:.2}"))).spacing(space.space_m).padding(space.space_m).into()
    }

    fn form_page(&self, which: Option<usize>) -> Element<'_, Msg> {
        let space = theme::spacing();
        let f = &self.form;

        let fields = settings::section()
            .add(settings::item("Name", text_input("Coffee", &f.name).on_input(Msg::Name).on_submit(|_| Msg::Save).width(Length::Fixed(260.0))))
            .add(settings::item("Price", text_input("4.50", &f.price).on_input(Msg::Price).on_submit(|_| Msg::Save).width(Length::Fixed(260.0))))
            .add(settings::item("Kind", dropdown(&KINDS, Some(f.kind), Msg::Kind)));

        let mut buttons = row::with_capacity(3).push(button::suggested("Save").on_press(Msg::Save)).push(button::standard("Back").on_press(Msg::Back)).spacing(space.space_xs);
        if let Some(i) = which {
            buttons = buttons.push(button::destructive("Remove").on_press(Msg::Remove(i)));
        }

        let mut page = column::with_capacity(4).push(text::title3(if which.is_some() { "Change it" } else { "Something new" })).push(fields).spacing(space.space_m).padding(space.space_m);
        if let Some(wrong) = &f.wrong {
            page = page.push(text::body(wrong.as_str()));
        }
        page.push(buttons).into()
    }
}
