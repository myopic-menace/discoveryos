//! The mistake notebook in the window (Jan 2 2027): learning from a
//! correction once the answer to it is there, one line that says so with
//! Undo, and the list under Settings › Memory and taste.

use super::*;
use cosmic::iced::widget::{column, row};
use discovery_core::localai_corrections::{self as fix, Correction};

#[derive(Debug, Clone)]
pub enum Do {
    /// What came of one chat (its id and length); nothing when it was interrupted.
    Learned(String, usize, std::result::Result<Option<Correction>, ()>, Vec<Correction>),
    Undo,
    Switch(bool),
    /// Opens one in Settings, or closes it.
    Open(Box<Correction>),
    Close,
    Rule(String),
    About(String),
    Save,
    Remove(Box<Correction>),
}

#[derive(Default)]
pub struct Notebook {
    /// Chats that wait to be learned from, and the one being read now.
    pub waiting: Vec<Chat>,
    pub reading: Option<(Arc<AtomicBool>, Chat)>,
    /// What was just learned, in which chat, and the list before it.
    pub noted: Option<(String, Correction, Vec<Correction>)>,
    pub form: Option<Form>,
}

pub struct Form {
    was: Correction,
    rule: String,
    about: String,
    error: Option<String>,
}

/// Most chats that wait, and most lines shown before the older ones fold.
const WAIT: usize = 3;
const SHOWN: usize = 6;

impl App {
    /// An answer is there: was it to a correction?
    pub(super) fn learn_from(&mut self, chat: Chat) -> Task<Msg> {
        if fix::worth_a_look(&chat, &self.prefs) {
            self.notebook.waiting.retain(|c| c.id != chat.id || c.msgs.len() != chat.msgs.len());
            self.notebook.waiting.push(chat);
            let over = self.notebook.waiting.len().saturating_sub(WAIT);
            self.notebook.waiting.drain(..over);
        }
        self.learn_next()
    }

    fn learn_next(&mut self) -> Task<Msg> {
        if self.notebook.reading.is_some() || self.answering() || self.computer_running || self.notebook.waiting.is_empty() {
            return Task::none();
        }
        let chat = self.notebook.waiting.remove(0);
        // Only a model on this computer reads it, also in an online chat.
        let here: Vec<Model> = self.models.iter().filter(|m| !m.online).cloned().collect();
        let model = self.model_for(&chat).filter(|m| !m.online).or_else(|| ai::default_model(&here, &self.prefs, self.room));
        let stop = Arc::new(AtomicBool::new(false));
        self.notebook.reading = Some((stop.clone(), chat.clone()));
        if cfg!(test) {
            return Task::none();
        }
        let (home, prefs, id, n) = (self.home.clone(), self.prefs.clone(), chat.id.clone(), chat.msgs.len());
        let work = async move {
            std::thread::spawn(move || {
                let before = fix::all(&home);
                (fix::learn(&home, &prefs, &chat, model.as_ref(), &stop), before)
            }).join().unwrap_or((Ok(None), Vec::new()))
        };
        Task::perform(work, move |(got, before)| Msg::Fix(Do::Learned(id.clone(), n, got, before)))
    }

    /// The next question comes first: what was being read waits.
    pub(super) fn learn_later(&mut self) {
        self.notebook.noted = None;
        if let Some((stop, chat)) = self.notebook.reading.take() {
            stop.store(true, Ordering::Relaxed);
            self.notebook.waiting.insert(0, chat);
        }
    }

    /// The chat was deleted: nothing is learned from it any more.
    pub(super) fn forget_to_learn(&mut self, id: &str) {
        self.notebook.waiting.retain(|c| c.id != id);
        if self.notebook.reading.as_ref().is_some_and(|r| r.1.id == id) {
            if let Some((stop, _)) = self.notebook.reading.take() {
                stop.store(true, Ordering::Relaxed);
            }
        }
    }

    pub(super) fn fix_update(&mut self, d: Do) -> Task<Msg> {
        match d {
            Do::Learned(id, n, got, before) => {
                let this = |c: &Chat| c.id == id && c.msgs.len() == n;
                if self.notebook.reading.as_ref().is_some_and(|r| this(&r.1)) {
                    self.notebook.reading = None;
                }
                if let Ok(c) = got {
                    // Done after all, just before it was told to wait.
                    self.notebook.waiting.retain(|c| !this(c));
                    if let Some(c) = c {
                        self.notebook.noted = Some((id, c, before));
                    }
                }
                let next = self.learn_next();
                // The model goes back to the chat in front.
                if self.notebook.reading.is_none() && !self.answering() {
                    self.sum_up_ahead();
                }
                return Task::batch([next, self.follow_end()]);
            }
            Do::Undo => {
                if let Some((_, c, before)) = self.notebook.noted.take() {
                    if let Err(e) = fix::undo(&self.home, &c, &before) {
                        self.notice = Some(format!("That couldn't be undone ({e})."));
                    }
                }
            }
            Do::Switch(on) => {
                let mut next = self.prefs.clone();
                next.corrections_off = !on;
                if self.commit_prefs(next) && !on {
                    self.learn_later();
                    self.notebook.waiting.clear();
                }
            }
            Do::Open(c) => {
                let open = if self.sheet == Sheet::Settings { Task::none() } else { self.update(Msg::OpenSettingsAt(Tab::Memory)) };
                self.notebook.form = Some(Form { rule: c.rule.clone(), about: c.about.clone(), was: *c, error: None });
                return open;
            }
            Do::Close => self.notebook.form = None,
            Do::Rule(t) => if let Some(f) = &mut self.notebook.form { (f.rule, f.error) = (t, None) },
            Do::About(t) => if let Some(f) = &mut self.notebook.form { (f.about, f.error) = (t, None) },
            Do::Save => {
                if let Some(f) = &mut self.notebook.form {
                    // Only looked at: the rest of what is known about it stays.
                    if f.rule.trim() == f.was.rule && f.about.trim() == f.was.about {
                        self.notebook.form = None;
                        return Task::none();
                    }
                    match fix::edit(&self.home, &f.was, &f.rule, &f.about) {
                        Ok(_) => (self.notebook.form, self.notebook.noted) = (None, None),
                        Err(e) => f.error = Some(e),
                    }
                }
            }
            Do::Remove(c) => match fix::remove(&self.home, &c) {
                Ok(()) => (self.notebook.form, self.notebook.noted) = (None, None),
                Err(e) => self.notice = Some(format!("That couldn't be removed ({e}).")),
            },
        }
        Task::none()
    }

    /// Under the answer: what it will do from now on, and Undo.
    pub(super) fn noted_line(&self) -> Option<Element<'_, Msg>> {
        let (_, c, _) = self.notebook.noted.as_ref().filter(|n| n.0 == self.chat.id && self.busy.is_none())?;
        let words = ui::flush(format!("Noted: {}", discovery_core::library::clip(&fix::to_them(&c.rule), 120).0), Msg::Fix(Do::Open(Box::new(c.clone()))));
        // Undo keeps its place beside long words.
        let most = (self.beside_chats() - ui::px(60.0) - 120.0).clamp(80.0, ui::px(620.0));
        Some(row![symbol("object-select-symbolic", 16, Tone::Good), container(words).width(Length::Shrink).max_width(most), quiet("Undo", Some(Msg::Fix(Do::Undo)))].spacing(8).align_y(Alignment::Center).into())
    }

    /// The list, or the one that is open.
    pub(super) fn corrections_part(&self) -> Element<'_, Msg> {
        if let Some(f) = &self.notebook.form {
            let form = column![
                column![body("What to do"), field("Use Fahrenheit", &f.rule).on_input(|t| Msg::Fix(Do::Rule(t))).on_submit(|_| Msg::Fix(Do::Save))].spacing(6),
                column![body("When"), field("Every answer", &f.about).on_input(|t| Msg::Fix(Do::About(t))).on_submit(|_| Msg::Fix(Do::Save))].spacing(6),
            ].spacing(14).push(f.error.as_ref().map(|e| body(e.clone()).tone(Tone::Warn)));
            let remove = quiet("Remove", Some(sure("Forget this?", "It can't be brought back.", "Forget", Msg::Fix(Do::Remove(Box::new(f.was.clone()))))));
            let (cancel, save) = (btn("Cancel", Some(Msg::Fix(Do::Close))), go("Save", Some(Msg::Fix(Do::Save))));
            let form = form.push(if self.narrow() { ui::buttons(vec![remove, cancel, save]) } else { row![remove, fill(), cancel, save].spacing(8).align_y(Alignment::Center).into() });
            return section("Correction", vec![form.into()]);
        }
        let all = fix::all(&self.home);
        let line = |c: &Correction| -> Element<'_, Msg> {
            let mut when = if c.about.is_empty() { "Every answer".to_string() } else { let about = fix::to_them(&c.about); let mut l = about.chars(); l.next().map(|f| f.to_uppercase().collect::<String>() + l.as_str()).unwrap_or_default() };
            if let Some(p) = self.projects.iter().find(|p| p.id == c.project) {
                when = format!("{when}, {}", p.name);
            }
            let words: Element<Msg> = if self.narrow() {
                column![ui::one_line(body(fix::to_them(&c.rule))), ui::one_line(small(when))].spacing(2).width(Length::Fill).into()
            } else {
                row![ui::one_line(body(fix::to_them(&c.rule))).width(Length::FillPortion(3)), container(ui::one_line(small(when))).width(Length::FillPortion(2)).align_x(Alignment::End)].spacing(16).align_y(Alignment::Center).width(Length::Fill).into()
            };
            let face = row![words, symbol("go-next-symbolic", 16, Tone::Plain)].spacing(12).align_y(Alignment::Center);
            cosmic::widget::button::custom(face).class(ui::plain()).padding([6, 0]).width(Length::Fill).on_press(Msg::Fix(Do::Open(Box::new(c.clone())))).into()
        };
        let mut rows: Vec<Item<Msg>> = vec![switch("Learn when you correct it", "", !self.prefs.corrections_off, Some(|on| Msg::Fix(Do::Switch(on))))];
        rows.extend(all.iter().rev().take(SHOWN).map(|c| line(c).into()));
        if all.len() > SHOWN {
            rows.push(self.fold_head("corrections", "Older", (all.len() - SHOWN).to_string()).into());
            if self.unfolded.contains("corrections") {
                rows.extend(all.iter().rev().skip(SHOWN).map(|c| line(c).into()));
            }
        }
        section("Corrections", rows)
    }
}
