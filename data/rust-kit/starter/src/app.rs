//! What the app is: its state, what can happen, and how it looks.
//! This is the file to change. `main.rs` holds the window and stays as it is.

use cosmic::app::Task;
use cosmic::iced::{Alignment, Length};
use cosmic::widget::{button, checkbox, column, row, scrollable, settings, text, text_input};
use cosmic::{Element, theme};
use serde::{Deserialize, Serialize};

/// The app's own id, also the name of its settings folder. No spaces.
pub const ID: &str = "org.example.Starter";
/// The name at the top of the window.
pub const TITLE: &str = "Starter";

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Entry {
    pub words: String,
    pub done: bool,
}

/// Everything the app remembers while it is open.
pub struct App {
    typing: String,
    entries: Vec<Entry>,
}

/// Everything that can happen.
#[derive(Debug, Clone)]
pub enum Msg {
    Typing(String),
    Add,
    Done(usize, bool),
    Remove(usize),
}

impl App {
    pub fn new() -> App {
        App { typing: String::new(), entries: crate::saved("list.json") }
    }

    /// Something happened: change the state. Return `Task::none()` unless
    /// there is slow work to do in the background (`cosmic::task::future`).
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Typing(words) => self.typing = words,
            Msg::Add => {
                let words = std::mem::take(&mut self.typing);
                if !words.trim().is_empty() {
                    self.entries.push(Entry { words: words.trim().to_string(), done: false });
                }
            }
            Msg::Done(i, done) => {
                if let Some(e) = self.entries.get_mut(i) {
                    e.done = done;
                }
            }
            Msg::Remove(i) => {
                if i < self.entries.len() {
                    self.entries.remove(i);
                }
            }
        }
        crate::save("list.json", &self.entries);
        Task::none()
    }

    /// The window's contents, drawn from the state.
    pub fn view(&self) -> Element<'_, Msg> {
        let space = theme::spacing();

        let add = row::with_capacity(2)
            .push(text_input("Something to remember", &self.typing).on_input(Msg::Typing).on_submit(|_| Msg::Add))
            .push(button::suggested("Add").on_press_maybe((!self.typing.trim().is_empty()).then_some(Msg::Add)))
            .spacing(space.space_xs)
            .align_y(Alignment::Center);

        let mut list = settings::section().title("My list");
        if self.entries.is_empty() {
            list = list.add(text::body("Nothing here yet"));
        }
        for (i, e) in self.entries.iter().enumerate() {
            list = list.add(
                row::with_capacity(3)
                    .push(checkbox(e.done).on_toggle(move |on| Msg::Done(i, on)))
                    .push(text::body(e.words.as_str()).width(Length::Fill))
                    .push(button::destructive("Remove").on_press(Msg::Remove(i)))
                    .spacing(space.space_s)
                    .align_y(Alignment::Center),
            );
        }

        scrollable(column::with_capacity(2).push(add).push(list).spacing(space.space_m).padding(space.space_m)).height(Length::Fill).into()
    }
}
