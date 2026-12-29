//! A window with a side menu, a button in the title bar and a dialog.

use cosmic::app::Task;
use cosmic::iced::{Alignment, Length, Subscription};
use cosmic::widget::{button, column, dialog, icon, row, scrollable, settings, text, text_input, toggler};
use cosmic::{Element, theme};
use serde::{Deserialize, Serialize};

pub const ID: &str = "org.example.SideMenu";
pub const TITLE: &str = "Plants";

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Plant {
    pub name: String,
    pub gone: bool,
}

/// What the person set. Saved as one file.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)] // a setting added later doesn't lose the older ones
pub struct Settings {
    pub show_gone: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { show_gone: true }
    }
}

// <part>
/// The pages in the side menu, in order.
#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Mine,
    Gone,
    Settings,
}
const PAGES: [Page; 3] = [Page::Mine, Page::Gone, Page::Settings];

/// The question in front of the page, when there is one.
pub enum Question {
    New(String),
    Forget(usize),
}
// </part>

pub struct App {
    page: Page,
    question: Option<Question>,
    plants: Vec<Plant>,
    settings: Settings,
}

#[derive(Debug, Clone)]
pub enum Msg {
    New,
    Name(String),
    Add,
    Gone(usize, bool),
    AskForget(usize),
    Forget(usize),
    Close,
    ShowGone(bool),
}

impl App {
    pub fn new() -> App {
        App { page: Page::Mine, question: None, plants: crate::saved("plants.json"), settings: crate::saved("settings.json") }
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::New => self.question = Some(Question::New(String::new())),
            Msg::Name(words) => self.question = Some(Question::New(words)),
            Msg::Add => {
                if let Some(Question::New(name)) = &self.question
                    && !name.trim().is_empty()
                {
                    self.plants.push(Plant { name: name.trim().to_string(), gone: false });
                    self.question = None;
                    self.page = Page::Mine;
                }
            }
            Msg::Gone(i, gone) => {
                if let Some(p) = self.plants.get_mut(i) {
                    p.gone = gone;
                }
            }
            Msg::AskForget(i) => self.question = Some(Question::Forget(i)),
            Msg::Forget(i) => {
                if i < self.plants.len() {
                    self.plants.remove(i);
                }
                self.question = None;
            }
            Msg::Close => self.question = None,
            Msg::ShowGone(on) => {
                self.settings.show_gone = on;
                crate::save("settings.json", &self.settings);
            }
        }
        crate::save("plants.json", &self.plants);
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        Subscription::none()
    }

    /// The pages that are in the menu now.
    fn pages(&self) -> Vec<Page> {
        PAGES.into_iter().filter(|p| *p != Page::Gone || self.settings.show_gone).collect()
    }
}

// <part>
impl crate::Extras for App {
    /// The side menu: words and an icon's name for each page.
    fn places(&self) -> Vec<(String, &'static str)> {
        let alive = self.plants.iter().filter(|p| !p.gone).count();
        self.pages()
            .into_iter()
            .map(|p| match p {
                Page::Mine => (format!("My plants ({alive})"), "emblem-default-symbolic"),
                Page::Gone => ("Gone".to_string(), "user-trash-symbolic"),
                Page::Settings => ("Settings".to_string(), "emblem-system-symbolic"),
            })
            .collect()
    }

    /// The place of the open page in that list.
    fn place(&self) -> usize {
        self.pages().iter().position(|p| *p == self.page).unwrap_or(0)
    }

    fn go(&mut self, place: usize) -> Task<Msg> {
        if let Some(p) = self.pages().get(place) {
            self.page = *p;
        }
        Task::none()
    }

    /// Buttons at the right of the title bar.
    fn header(&self) -> Vec<Element<'_, Msg>> {
        vec![button::icon(icon::from_name("list-add-symbolic")).on_press(Msg::New).into()]
    }

    /// The question in front of everything.
    fn dialog(&self) -> Option<Element<'_, Msg>> {
        Some(match self.question.as_ref()? {
            Question::New(name) => dialog()
                .title("A new plant")
                .control(text_input("Its name", name).on_input(Msg::Name).on_submit(|_| Msg::Add))
                .primary_action(button::suggested("Add").on_press_maybe((!name.trim().is_empty()).then_some(Msg::Add)))
                .secondary_action(button::standard("Cancel").on_press(Msg::Close))
                .into(),
            Question::Forget(i) => dialog()
                .title("Forget this plant?")
                .body(format!("{} is taken off the list for good.", self.plants.get(*i)?.name))
                .primary_action(button::destructive("Forget").on_press(Msg::Forget(*i)))
                .secondary_action(button::standard("Keep").on_press(Msg::Close))
                .into(),
        })
    }

    fn escape(&mut self) -> Task<Msg> {
        self.question = None;
        Task::none()
    }
}
// </part>

impl App {
    pub fn view(&self) -> Element<'_, Msg> {
        let page = match self.page {
            Page::Mine => self.list(false),
            Page::Gone => self.list(true),
            Page::Settings => settings::section()
                .title("Settings")
                .add(settings::item("Show plants that are gone", toggler(self.settings.show_gone).on_toggle(Msg::ShowGone)))
                .into(),
        };
        let space = theme::spacing();
        scrollable(column::with_capacity(1).push(page).padding(space.space_m)).height(Length::Fill).into()
    }

    fn list(&self, gone: bool) -> Element<'_, Msg> {
        let space = theme::spacing();
        let mut list = settings::section().title(if gone { "Gone" } else { "My plants" });
        let mut none = true;
        // `i` is the place in the whole list, so messages name the right plant.
        for (i, p) in self.plants.iter().enumerate().filter(|(_, p)| p.gone == gone) {
            none = false;
            list = list.add(
                row::with_capacity(3)
                    .push(text::body(p.name.as_str()).width(Length::Fill))
                    .push(button::standard(if gone { "Bring back" } else { "It died" }).on_press(Msg::Gone(i, !gone)))
                    .push(button::icon(icon::from_name("edit-delete-symbolic")).on_press(Msg::AskForget(i)))
                    .spacing(space.space_xs)
                    .align_y(Alignment::Center),
            );
        }
        if none {
            list = list.add(text::body(if gone { "None. Well done!" } else { "No plants yet. Press + at the top." }));
        }
        list.into()
    }
}
