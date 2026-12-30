//! A list to search and sort, and deleting that can be undone.

use cosmic::app::Task;
use cosmic::iced::{Alignment, Length, Subscription};
use cosmic::widget::{button, column, dropdown, icon, row, scrollable, settings, text, text_input};
use cosmic::{Element, theme};
use serde::{Deserialize, Serialize};

pub const ID: &str = "org.example.Recipes";
pub const TITLE: &str = "Recipes";

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Recipe {
    pub name: String,
    pub minutes: u32,
}

// <part>
const ORDERS: [&str; 2] = ["By name", "Quickest first"];

pub struct App {
    recipes: Vec<Recipe>,
    search: String,
    order: usize,
    /// What was deleted last and where it was, for Undo.
    deleted: Option<(usize, Recipe)>,
    // The form at the top.
    name: String,
    minutes: String,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Search(String),
    Order(usize),
    Name(String),
    Minutes(String),
    Add,
    Remove(usize),
    Undo,
}

/// The places (in the whole list) of what the search finds, in the chosen order.
pub fn found(recipes: &[Recipe], search: &str, order: usize) -> Vec<usize> {
    let words: Vec<String> = search.to_lowercase().split_whitespace().map(String::from).collect();
    let mut l: Vec<usize> = (0..recipes.len())
        .filter(|&i| {
            let name = recipes[i].name.to_lowercase();
            words.iter().all(|w| name.contains(w.as_str()))
        })
        .collect();
    l.sort_by(|&a, &b| {
        let (a, b) = (&recipes[a], &recipes[b]);
        let names = a.name.to_lowercase().cmp(&b.name.to_lowercase());
        match order {
            1 => a.minutes.cmp(&b.minutes).then(names), // b.cmp(&a) is the other way round
            _ => names,
        }
    });
    l
}
// </part>

impl App {
    pub fn new() -> App {
        App { recipes: crate::saved("recipes.json"), search: String::new(), order: 0, deleted: None, name: String::new(), minutes: String::new() }
    }

    // <part>
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Search(words) => self.search = words,
            Msg::Order(o) => self.order = o,
            Msg::Name(words) => self.name = words,
            Msg::Minutes(words) => self.minutes = words,
            Msg::Add => {
                if let (false, Ok(minutes)) = (self.name.trim().is_empty(), self.minutes.trim().parse()) {
                    self.recipes.push(Recipe { name: self.name.trim().into(), minutes });
                    self.name.clear();
                    self.minutes.clear();
                }
            }
            Msg::Remove(i) => {
                if i < self.recipes.len() {
                    self.deleted = Some((i, self.recipes.remove(i)));
                }
            }
            Msg::Undo => {
                if let Some((i, r)) = self.deleted.take() {
                    self.recipes.insert(i.min(self.recipes.len()), r);
                }
            }
        }
        crate::save("recipes.json", &self.recipes);
        Task::none()
    }
    // </part>

    pub fn subscription(&self) -> Subscription<Msg> {
        Subscription::none()
    }

    // <part>
    pub fn view(&self) -> Element<'_, Msg> {
        let space = theme::spacing();
        let l = found(&self.recipes, &self.search, self.order);
        let tools = row::with_capacity(2)
            .push(text_input::search_input("Search", &self.search).on_input(Msg::Search).on_clear(Msg::Search(String::new())).width(Length::Fill))
            .push(dropdown(&ORDERS, Some(self.order), Msg::Order))
            .spacing(space.space_s)
            .align_y(Alignment::Center);
        let mut list = settings::section().title(format!("{} of {}", l.len(), self.recipes.len()));
        for i in l.iter().copied() {
            let r = &self.recipes[i];
            list = list.add(
                row::with_capacity(3)
                    .push(text::body(r.name.as_str()).width(Length::Fill))
                    .push(text::caption(format!("{} min", r.minutes)))
                    .push(button::icon(icon::from_name("edit-delete-symbolic")).on_press(Msg::Remove(i)))
                    .spacing(space.space_s)
                    .align_y(Alignment::Center),
            );
        }
        if l.is_empty() {
            list = list.add(text::body(if self.recipes.is_empty() { "No recipes yet." } else { "Nothing found." }));
        }
        let page = column::with_capacity(3).push(self.form()).push(tools).push(list).spacing(space.space_m).padding(space.space_m);
        // Undo stays in sight under the list until something else is deleted.
        let undo = self.deleted.as_ref().map(|(_, r)| {
            row::with_capacity(2)
                .push(text::body(format!("{} deleted", r.name)).width(Length::Fill))
                .push(button::text("Undo").on_press(Msg::Undo))
                .padding(space.space_s)
                .align_y(Alignment::Center)
        });
        column::with_capacity(2).push(scrollable(page).height(Length::Fill)).push_maybe(undo).into()
    }
    // </part>

    fn form(&self) -> Element<'_, Msg> {
        let ready = !self.name.trim().is_empty() && self.minutes.trim().parse::<u32>().is_ok();
        settings::section()
            .add(settings::item("Name", text_input("Pancakes", &self.name).on_input(Msg::Name)))
            .add(settings::item("Minutes", text_input("20", &self.minutes).on_input(Msg::Minutes).on_submit(|_| Msg::Add)))
            .add(button::suggested("Add").on_press_maybe(ready.then_some(Msg::Add)))
            .into()
    }
}

impl crate::Extras for App {}
