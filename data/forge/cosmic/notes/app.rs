//! Notes that save themselves: a list at the left, the open note at the right.

use cosmic::app::Task;
use cosmic::iced::{Length, Subscription};
use cosmic::widget::{button, column, container, icon, row, scrollable, text, text_editor};
use cosmic::{Element, theme};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub const ID: &str = "org.example.Notes";
pub const TITLE: &str = "Notes";

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Note {
    pub text: String,
}

impl Note {
    /// The first line that says something.
    fn title(&self) -> &str {
        self.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Empty note")
    }
}

// <part>
pub struct App {
    notes: Vec<Note>,
    open: Option<usize>,
    /// What is in the big box: its text, the cursor, what is chosen.
    writing: text_editor::Content,
    /// When something was typed that isn't saved yet.
    changed: Option<Instant>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    New,
    Open(usize),
    Write(text_editor::Action),
    Remove,
    Tick,
}

impl App {
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::New => {
                self.keep();
                self.notes.insert(0, Note::default());
                self.show(0);
            }
            Msg::Open(i) => {
                self.keep();
                self.show(i);
            }
            Msg::Write(action) => {
                let edits = action.is_edit(); // moving the cursor isn't a change
                self.writing.perform(action);
                if let (true, Some(n)) = (edits, self.open.and_then(|i| self.notes.get_mut(i))) {
                    n.text = self.writing.text();
                    self.changed.get_or_insert_with(Instant::now);
                }
            }
            Msg::Remove => {
                if let Some(i) = self.open.take().filter(|i| *i < self.notes.len()) {
                    self.notes.remove(i);
                    self.keep();
                }
            }
            // Written at most once a second while typing.
            Msg::Tick => self.keep(),
        }
        Task::none()
    }

    fn show(&mut self, i: usize) {
        if let Some(n) = self.notes.get(i) {
            self.writing = text_editor::Content::with_text(&n.text);
            self.open = Some(i);
        }
    }

    fn keep(&mut self) {
        self.changed = None;
        crate::save("notes.json", &self.notes);
    }

    /// The clock only runs while something isn't saved.
    pub fn subscription(&self) -> Subscription<Msg> {
        if self.changed.is_some() { cosmic::iced::time::every(Duration::from_secs(1)).map(|_| Msg::Tick) } else { Subscription::none() }
    }
}

/// Closing the window: keep the last words too.
impl Drop for App {
    fn drop(&mut self) {
        if self.changed.is_some() {
            self.keep();
        }
    }
}
// </part>

impl App {
    pub fn new() -> App {
        App { notes: crate::saved("notes.json"), open: None, writing: text_editor::Content::new(), changed: None }
    }

    // <part>
    pub fn view(&self) -> Element<'_, Msg> {
        let space = theme::spacing();
        let mut names = column::with_capacity(self.notes.len()).spacing(space.space_xxs);
        for (i, n) in self.notes.iter().enumerate() {
            let look = if self.open == Some(i) { theme::Button::Suggested } else { theme::Button::Text };
            let short: String = n.title().chars().take(28).collect();
            names = names.push(button::custom(text::body(short)).class(look).width(Length::Fill).on_press(Msg::Open(i)));
        }
        let page: Element<_> = match self.open {
            Some(_) => text_editor::text_editor(&self.writing).placeholder("Write here").on_action(Msg::Write).height(Length::Fill).into(),
            None => container(text::body(if self.notes.is_empty() { "No notes yet. Press + at the top." } else { "Choose a note." })).center(Length::Fill).into(),
        };
        row::with_capacity(2)
            .push(scrollable(names).width(Length::Fixed(220.0)).height(Length::Fill))
            .push(page)
            .spacing(space.space_s)
            .padding(space.space_s)
            .into()
    }
    // </part>
}

impl crate::Extras for App {
    fn header(&self) -> Vec<Element<'_, Msg>> {
        vec![
            button::icon(icon::from_name("list-add-symbolic")).on_press(Msg::New).into(),
            button::icon(icon::from_name("edit-delete-symbolic")).on_press_maybe(self.open.map(|_| Msg::Remove)).into(),
        ]
    }
}
