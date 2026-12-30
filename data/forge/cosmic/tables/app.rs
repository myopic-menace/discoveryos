//! Brings in a spreadsheet and saves one, with the desktop's own file window.

use cosmic::app::Task;
use cosmic::dialog::file_chooser::{self, FileFilter};
use cosmic::iced::{Length, Subscription};
use cosmic::widget::{button, column, row, scrollable, settings, text};
use cosmic::{Element, theme};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const ID: &str = "org.example.Weights";
pub const TITLE: &str = "Weights";

// <part>
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Weight {
    pub day: chrono::NaiveDate,
    pub kg: f64,
}

/// Rows of a CSV file. Columns are found by a part of their heading, because
/// every program names them otherwise. Also says how many rows made no sense.
pub fn read(file: &str) -> Result<(Vec<Weight>, usize), String> {
    let first = file.lines().next().unwrap_or("");
    let comma = if first.matches(';').count() > first.matches(',').count() { b';' } else { b',' };
    let mut csv = csv::ReaderBuilder::new().delimiter(comma).flexible(true).trim(csv::Trim::All).from_reader(file.trim_start_matches('\u{feff}').as_bytes());
    let heads = csv.headers().map_err(|e| e.to_string())?.clone();
    let column = |part: &str| heads.iter().position(|h| h.to_lowercase().contains(part));
    let (Some(day), Some(kg)) = (column("date"), column("weight")) else {
        return Err("The file needs a column called Date and one called Weight.".into());
    };
    let (mut good, mut bad) = (Vec::new(), 0);
    for r in csv.records() {
        let row = r.ok().and_then(|r| {
            let d = r.get(day)?;
            let day = ["%Y-%m-%d", "%m/%d/%Y", "%d.%m.%Y"].iter().find_map(|f| chrono::NaiveDate::parse_from_str(d, f).ok())?;
            Some(Weight { day, kg: r.get(kg)?.replace(',', ".").parse().ok()? })
        });
        match row {
            Some(w) => good.push(w),
            None => bad += 1,
        }
    }
    Ok((good, bad))
}

pub fn write(l: &[Weight]) -> Result<String, csv::Error> {
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.write_record(["Date", "Weight"])?;
    for w in l {
        csv.write_record([w.day.to_string(), w.kg.to_string()])?;
    }
    Ok(String::from_utf8(csv.into_inner().map_err(|e| e.into_error())?).unwrap_or_default())
}

/// Ask for a file to open. None: the person closed the window.
async fn ask_open() -> Result<Option<PathBuf>, String> {
    let kinds = FileFilter::new("Spreadsheets").glob("*.csv");
    match file_chooser::open::Dialog::new().title("Bring in weights").filter(kinds).open_file().await {
        Ok(r) => Ok(r.url().to_file_path().ok()),
        Err(file_chooser::Error::Cancelled) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

async fn ask_save(name: String) -> Result<Option<PathBuf>, String> {
    match file_chooser::save::Dialog::new().title("Save the weights".to_string()).file_name(name).save_file().await {
        Ok(r) => Ok(r.url().and_then(|u| u.to_file_path().ok())),
        Err(file_chooser::Error::Cancelled) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Bring,
    Brought(Result<Option<String>, String>),
    Save,
    Saved(Result<bool, String>),
}

impl App {
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Bring => {
                return cosmic::task::future(async {
                    Msg::Brought(match ask_open().await {
                        Ok(Some(p)) => tokio::fs::read_to_string(p).await.map(Some).map_err(|e| e.to_string()),
                        Ok(None) => Ok(None),
                        Err(e) => Err(e),
                    })
                });
            }
            Msg::Brought(Ok(None)) => {}
            Msg::Brought(Ok(Some(file))) => self.said = self.take(&file),
            Msg::Save => {
                let file = match write(&self.weights) {
                    Ok(f) => f,
                    Err(e) => {
                        self.said = e.to_string();
                        return Task::none();
                    }
                };
                return cosmic::task::future(async move {
                    Msg::Saved(match ask_save("weights.csv".into()).await {
                        Ok(Some(p)) => tokio::fs::write(p, file).await.map(|()| true).map_err(|e| e.to_string()),
                        Ok(None) => Ok(false),
                        Err(e) => Err(e),
                    })
                });
            }
            Msg::Saved(Ok(done)) => self.said = if done { "Saved.".into() } else { String::new() },
            Msg::Brought(Err(e)) | Msg::Saved(Err(e)) => self.said = format!("That didn't work: {e}"),
        }
        Task::none()
    }

    /// Adds what is new and says what happened.
    fn take(&mut self, file: &str) -> String {
        let (new, bad) = match read(file) {
            Ok(r) => r,
            Err(why) => return why,
        };
        let before = self.weights.len();
        for w in new {
            if !self.weights.iter().any(|x| x.day == w.day) {
                self.weights.push(w);
            }
        }
        self.weights.sort_by_key(|w| std::cmp::Reverse(w.day));
        crate::save("weights.json", &self.weights);
        format!("{} added, {bad} not understood", self.weights.len() - before)
    }
}
// </part>

pub struct App {
    weights: Vec<Weight>,
    said: String,
}

impl App {
    pub fn new() -> App {
        App { weights: crate::saved("weights.json"), said: String::new() }
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        Subscription::none()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let space = theme::spacing();
        let tools = row::with_capacity(2)
            .push(button::suggested("Bring in a file").on_press(Msg::Bring))
            .push(button::standard("Save as a file").on_press_maybe((!self.weights.is_empty()).then_some(Msg::Save)))
            .spacing(space.space_s);
        let mut list = settings::section();
        for w in &self.weights {
            list = list.add(settings::item(w.day.format("%b %-d, %Y").to_string(), text::body(format!("{} kg", w.kg))));
        }
        if self.weights.is_empty() {
            list = list.add(text::body("No weights yet."));
        }
        let page = column::with_capacity(3).push(tools).push(text::body(self.said.as_str())).push(list).spacing(space.space_s).padding(space.space_m);
        scrollable(page).height(Length::Fill).into()
    }
}

impl crate::Extras for App {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_other_programs_write() {
        let (l, bad) = read("\u{feff}\"Date\";\"Weight (kg)\"\n2026-03-05;\"71,5\"\n3/6/2026;72\nsometime;70\n").unwrap();
        assert_eq!((l.len(), bad, l[0].kg), (2, 1, 71.5));
        assert_eq!(read(&write(&l).unwrap()).unwrap().0, l);
        assert!(read("a,b\n1,2").is_err());
    }
}
