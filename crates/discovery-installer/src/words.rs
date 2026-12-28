//! The small window for the words highlighted in another app
//! (`local-ai --words`, Super + Shift + E): what was highlighted at the top,
//! what can be done with it as buttons, and the answer with Put it in place.
//! The work itself is in discovery_core::localai_words.

use crate::style::{self, BOLD, MUTED, TEXT, TEXT2};
use discovery_core::localai::{self as ai, Model};
use discovery_core::localai_words::{self as w, Job};
use iced::widget::{button, column, container, scrollable, text, text_input, Row};
use iced::{keyboard, window, Alignment, Element, Length, Padding, Size, Subscription, Task};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const SIZE: Size = Size::new(600.0, 640.0);
const BOX: &str = "words-ask";
const PAGE: &str = "words-page";

/// Set when the new words are to be pasted, once the window is gone.
static PASTE: AtomicBool = AtomicBool::new(false);

/// What stops the question being worked on, and whether it has ended.
static WORKING: Mutex<Option<(Arc<AtomicBool>, Arc<AtomicBool>)>> = Mutex::new(None);

/// The window was closed in the middle of an answer: the question, with the
/// highlighted words in it, is a file until its program ends. Neither stays.
fn end_work() {
    let Some((stop, ended)) = WORKING.lock().ok().and_then(|mut w| w.take()) else { return };
    stop.store(true, Ordering::Relaxed);
    let began = std::time::Instant::now();
    while !ended.load(Ordering::Relaxed) && began.elapsed().as_millis() < 1000 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[derive(Debug, Clone)]
enum Msg {
    /// What was highlighted, and the model to ask.
    Highlighted(String),
    Model(Option<Model>),
    /// Words typed here, when nothing was highlighted.
    Typed(String),
    Ask(String),
    AskSend,
    Do(Job),
    /// A bit of the answer to question number .0, and its end.
    Bit(usize, String),
    Done(usize, Result<String, String>),
    Stop,
    Back,
    Place,
    Copy,
    Chat,
    /// Enter outside the box.
    Enter,
    Escape,
    Tab(bool),
}

/// An answer, whole or still coming.
struct Answer {
    job: Job,
    text: String,
    done: bool,
}

struct Words {
    /// None until the desktop has said what is highlighted.
    given: Option<String>,
    /// Nothing was highlighted, so the words are typed or pasted here.
    typing: bool,
    /// None: still looking. Some(None): there is no model on this computer.
    model: Option<Option<Model>>,
    ask: String,
    answers: Vec<Answer>,
    /// A button pressed before the model was found.
    waiting: Option<Job>,
    n: usize,
    stop: Arc<AtomicBool>,
    error: Option<String>,
    copied: bool,
}

/// Work done on a thread of its own, its result as a message.
fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, msg: impl Fn(Option<T>) -> Msg + Send + 'static) -> Task<Msg> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    Task::perform(rx, move |r| msg(r.ok()))
}

impl Words {
    fn new() -> Words {
        Words { given: None, typing: false, model: None, ask: String::new(), answers: Vec::new(), waiting: None, n: 0, stop: Arc::default(), error: None, copied: false }
    }

    fn busy(&self) -> bool {
        self.waiting.is_some() || self.answers.last().is_some_and(|a| !a.done)
    }

    /// The words the next button works on: the last rewrite, so that Shorter
    /// after Friendlier makes the friendly one shorter, else what was given.
    fn words(&self) -> &str {
        self.answers.iter().rev().find(|a| a.done && a.job.replaces()).map(|a| a.text.as_str()).or(self.given.as_deref()).unwrap_or("")
    }

    fn too_long(&self) -> bool {
        self.given.as_ref().is_some_and(|g| g.chars().count() > w::MOST)
    }

    fn start(&mut self, job: Job) -> Task<Msg> {
        self.error = None;
        self.copied = false;
        if self.busy() || self.words().trim().is_empty() || self.too_long() {
            return Task::none();
        }
        let m = match &self.model {
            None => {
                self.waiting = Some(job);
                return Task::none();
            }
            Some(None) => return Task::none(),
            Some(Some(m)) => m.clone(),
        };
        self.n += 1;
        self.stop = Arc::default();
        let (n, words, stop, j) = (self.n, self.words().to_string(), self.stop.clone(), job.clone());
        self.answers.push(Answer { job, text: String::new(), done: false });
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        let ended = Arc::new(AtomicBool::new(false));
        if let Ok(mut w) = WORKING.lock() {
            *w = Some((stop.clone(), ended.clone()));
        }
        std::thread::spawn(move || {
            let r = w::work(&m, &j, &words, &stop, &mut |t| {
                let _ = tx.unbounded_send(Msg::Bit(n, t.to_string()));
            });
            ended.store(true, Ordering::Relaxed);
            let _ = tx.unbounded_send(Msg::Done(n, r));
        });
        Task::batch([Task::stream(rx), scrollable::snap_to(scrollable::Id::new(PAGE), scrollable::RelativeOffset::START)])
    }

    fn update(&mut self, m: Msg) -> Task<Msg> {
        match m {
            Msg::Highlighted(t) => {
                self.typing = t.is_empty();
                self.given = Some(t);
                return text_input::focus(text_input::Id::new(BOX));
            }
            Msg::Model(m) => {
                let there = m.is_some();
                self.model = Some(m);
                if let Some(j) = self.waiting.take().filter(|_| there) {
                    return self.start(j);
                }
            }
            Msg::Typed(t) => {
                // What was made from the old words no longer fits them.
                if !self.busy() {
                    self.answers.clear();
                    self.given = Some(t);
                }
            }
            Msg::Ask(t) => self.ask = t,
            Msg::AskSend => {
                let t = self.ask.trim().to_string();
                if t.is_empty() {
                    return self.update(Msg::Enter);
                }
                if !self.busy() && !self.words().trim().is_empty() {
                    self.ask.clear();
                    return self.start(Job::Own(t));
                }
            }
            Msg::Do(j) => return self.start(j),
            Msg::Bit(n, t) => {
                if let Some(a) = self.answers.last_mut().filter(|a| n == self.n && !a.done) {
                    a.text.push_str(&t);
                }
            }
            Msg::Done(n, r) => {
                if n != self.n {
                    return Task::none();
                }
                match r {
                    Ok(t) => {
                        if let Some(a) = self.answers.last_mut() {
                            a.text = t;
                            a.done = true;
                        }
                    }
                    Err(e) => {
                        self.answers.pop();
                        self.error = Some(e);
                    }
                }
            }
            Msg::Stop => {
                self.stop.store(true, Ordering::Relaxed);
                self.waiting = None;
                // Its last words are no longer listened to.
                self.n += 1;
                if self.answers.last().is_some_and(|a| !a.done) {
                    self.answers.pop();
                }
            }
            Msg::Back => {
                if !self.busy() {
                    self.answers.pop();
                    self.copied = false;
                }
            }
            Msg::Enter if self.can_place() => return self.update(Msg::Place),
            Msg::Enter => {}
            Msg::Place => {
                if let Some(a) = self.answers.last().filter(|a| a.done) {
                    // While this window is still in front: the clipboard is
                    // only handed to the app that has the keyboard.
                    if w::copy(&a.text) {
                        PASTE.store(true, Ordering::Relaxed);
                        return iced::exit();
                    }
                    self.error = Some("The clipboard didn't take the words. Highlight them here and copy them.".into());
                }
            }
            Msg::Copy => {
                if let Some(a) = self.answers.last().filter(|a| a.done) {
                    self.copied = w::copy(a.text.trim());
                    if !self.copied {
                        self.error = Some("The clipboard didn't take the words. Highlight them here and copy them.".into());
                    }
                }
            }
            Msg::Chat => {
                // Handed over as a file, the way "Open with" does it.
                let f = discovery_core::util::runtime_dir().join("Highlighted words.txt");
                let made = discovery_core::util::write_atomic(&f, self.given.as_deref().unwrap_or("").as_bytes(), 0o600).is_ok();
                if made && std::process::Command::new("local-ai").arg(&f).spawn().is_ok() {
                    self.stop.store(true, Ordering::Relaxed);
                    return iced::exit();
                }
                self.error = Some("Local AI couldn't be opened.".into());
            }
            Msg::Escape => {
                if self.busy() {
                    return self.update(Msg::Stop);
                }
                return iced::exit();
            }
            Msg::Tab(back) => return if back { iced::widget::focus_previous() } else { iced::widget::focus_next() },
        }
        Task::none()
    }

    fn can_place(&self) -> bool {
        !self.typing && self.answers.last().is_some_and(|a| a.done && a.job.replaces())
    }

    fn view(&self) -> Element<'_, Msg> {
        let words = self.given.as_deref().unwrap_or("");
        let given: Element<Msg> = if self.typing {
            text_input("Paste or type the words here", words).on_input(Msg::Typed).padding(12).size(14.5).style(style::input).into()
        } else {
            // Enough to know it by: the page below is for the answer.
            let t = words.split_whitespace().collect::<Vec<_>>().join(" ");
            let shown = if t.chars().count() > 200 { format!("{}\u{2026}", t.chars().take(200).collect::<String>().trim_end()) } else { t };
            crate::fx::lined(container(text(shown).size(14.5).color(TEXT2).wrapping(text::Wrapping::WordOrGlyph)).padding([12, 16]).width(Length::Fill).style(style::card), style::R_S)
        };
        let ready = !words.trim().is_empty() && !self.too_long() && !matches!(self.model, Some(None));
        let free = ready && !self.busy();
        let doing = self.waiting.as_ref().or(self.answers.last().map(|a| &a.job));
        let jobs = Row::with_children(w::JOBS.iter().map(|(j, name)| button(text(*name).font(style::pick_font(doing == Some(j))).size(14)).padding([8, 13]).style(style::pick(doing == Some(j))).on_press_maybe(free.then(|| Msg::Do(j.clone()))).into())).spacing(8);
        let ask = text_input("Or say what to do: translate to Spanish, make it a list\u{2026}", &self.ask).id(text_input::Id::new(BOX)).on_input(Msg::Ask).on_submit(Msg::AskSend).padding(12).size(14.5).style(style::input);

        let title = if self.typing { "Nothing is highlighted" } else { "Highlighted" };
        let mut top = column![column![style::kicker(title, false), given].spacing(8)].spacing(14);
        if self.typing && words.is_empty() {
            top = top.push(text(format!("Highlight words in any app first, then press {}. Or start with some here.", w::SHORTCUT)).size(13.5).color(MUTED));
        }
        top = top.push(jobs.wrap()).push(ask);

        let mut page = column![top].spacing(14);
        let said: Option<String> = if self.too_long() {
            Some("That's a lot of words for this window. Ask about them in a chat instead.".into())
        } else if matches!(self.model, Some(None)) {
            Some("There's no model on this computer yet, or its engine isn't running. Local AI \u{203a} Settings \u{203a} Models gets one. What you highlight is never sent to an online model.".into())
        } else {
            self.error.clone()
        };
        if let Some(s) = said {
            page = page.push(text(s).size(14).color(if self.error.is_some() { style::RED } else { TEXT2 }));
        }
        match self.answers.last() {
            Some(a) => {
                let words = if a.text.is_empty() { "Reading it\u{2026}".to_string() } else { a.text.trim().to_string() };
                let body = crate::sel_rich::rich::<(), Msg>(vec![iced::advanced::text::Span::new(words)]).size(15.5).line_height(1.45).color(if a.text.is_empty() { MUTED } else { TEXT }).wrapping(text::Wrapping::WordOrGlyph);
                page = page.push(crate::fx::lined(container(body).padding([14, 18]).width(Length::Fill).style(style::card), style::R_S));
            }
            None if self.waiting.is_some() => page = page.push(text("Waking up the model\u{2026}").size(14.5).color(MUTED)),
            None => {}
        }

        let small = |t: &'static str, m: Msg| button(text(t).size(14)).padding([10, 14]).style(style::plain).on_press(m);
        let mut foot = Row::new().spacing(8).align_y(Alignment::Center);
        if self.busy() {
            foot = foot.push(small("Stop", Msg::Stop));
        } else if self.answers.last().is_some_and(|a| a.done) {
            if self.can_place() {
                foot = foot.push(button(text("Put it in place").font(BOLD).size(14.5)).padding([10, 16]).style(style::primary).on_press(Msg::Place));
            }
            foot = foot.push(small(if self.copied { "Copied" } else { "Copy" }, Msg::Copy)).push(small("Go back", Msg::Back));
        }
        if !words.trim().is_empty() && !self.busy() {
            foot = foot.push(small("Ask in a chat", Msg::Chat));
        }
        let by = match &self.model {
            Some(Some(m)) => format!("{}, on this computer", m.label()),
            _ => "Everything stays on this computer".into(),
        };
        let foot = column![foot.wrap(), text(by).size(13).color(MUTED)].spacing(10);
        let page = scrollable(container(page).padding(Padding { right: 14.0, ..Padding::ZERO })).id(scrollable::Id::new(PAGE)).height(Length::Fill).style(style::scroll);

        iced::widget::stack![crate::fx::backdrop(), container(column![page, foot].spacing(14)).padding(22).width(Length::Fill).height(Length::Fill).style(style::clear)].into()
    }

    fn subscription(&self) -> Subscription<Msg> {
        iced::event::listen_with(|e, status, _| {
            let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = e else { return None };
            match key.as_ref() {
                keyboard::Key::Named(keyboard::key::Named::Escape) => Some(Msg::Escape),
                keyboard::Key::Named(keyboard::key::Named::Enter) if modifiers.command() => Some(Msg::Enter),
                keyboard::Key::Named(keyboard::key::Named::Tab) if status == iced::event::Status::Ignored => Some(Msg::Tab(modifiers.shift())),
                _ => None,
            }
        })
    }
}

pub fn run() -> iced::Result {
    // Pressing the shortcut twice doesn't open two.
    let lock = discovery_core::util::runtime_dir().join("discovery-local-ai-words.lock");
    let Ok(held) = discovery_core::util::Lock::take(&lock) else { return Ok(()) };
    // Asked before there is a window of our own to take the keyboard.
    let given = w::highlighted();
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
    let prefs = ai::load_prefs(&home);
    let scale = prefs.text_scale as f64;
    let r = iced::application("Local AI: highlighted words", Words::update, Words::view)
        .subscription(Words::subscription)
        .theme(|_| style::theme())
        .font(crate::textimg::FONTS[0])
        .font(crate::textimg::FONTS[1])
        .font(crate::textimg::FONTS[2])
        .font(crate::textimg::FONTS[3])
        .font(crate::textimg::FONTS[4])
        .font(crate::textimg::FONTS[5])
        .font(crate::textimg::FONTS[6])
        .font(crate::textimg::FONTS[7])
        .font(crate::textimg::FONTS[8])
        .default_font(style::BODY)
        .antialiasing(true)
        .scale_factor(move |_| scale)
        .window(window::Settings {
            size: Size::new(SIZE.width * scale as f32, SIZE.height * scale as f32),
            // One size: COSMIC then lets it float over the app instead of
            // tiling it in beside it.
            resizable: false,
            position: window::Position::Centered,
            platform_specific: window::settings::PlatformSpecific { application_id: crate::localai_app::APP_ID.to_string(), ..Default::default() },
            ..Default::default()
        })
        .run_with(move || {
            let find = aside(
                move || {
                    let m = w::model(&home, &prefs);
                    if let Some(m) = m.clone() {
                        std::thread::spawn(move || w::get_ready(&m));
                    }
                    m
                },
                |m| Msg::Model(m.flatten()),
            );
            (Words::new(), Task::batch([Task::done(Msg::Highlighted(given)), find]))
        });
    end_work();
    drop(held);
    if r.is_ok() && PASTE.load(Ordering::Relaxed) {
        w::paste_in_front();
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks;

    fn sample(given: &str) -> Words {
        let mut a = Words::new();
        let _ = a.update(Msg::Highlighted(given.into()));
        a.model = Some(Some(Model { id: "a".into(), name: "A Model With A Very Long Name Instruct".into(), size: "35B".into(), ..Default::default() }));
        a
    }

    fn answered(a: &mut Words, job: Job, t: &str) {
        a.n += 1;
        a.answers.push(Answer { job, text: String::new(), done: false });
        let _ = a.update(Msg::Done(a.n, Ok(t.into())));
    }

    #[test]
    fn looks_right() {
        let long = "Hi all, their is a meeting tommorow at 3 and everyone need to bring there reports. ".repeat(12);
        let mut out = Vec::new();
        let mut look = |name: &str, a: &Words| {
            for (x, y) in [(SIZE.width, SIZE.height), (428.0, 400.0), (SIZE.width, 3000.0)] {
                out.extend(looks::faults(&format!("Highlighted words, {name}"), Size::new(x, y), a.view()));
            }
        };
        look("nothing yet", &sample(""));
        look("a line", &sample("teh cat"));
        let mut a = sample(&long);
        a.waiting = Some(Job::Fix);
        look("waking up", &a);
        a.waiting = None;
        answered(&mut a, Job::Friendlier, &long);
        look("answered", &a);
        answered(&mut a, Job::Explain, "It means that the meeting is tomorrow.");
        look("explained", &a);
        a.error = Some("The model stopped: the server did not answer in time, and there is nothing to show for it.".into());
        look("went wrong", &a);
        a.model = Some(None);
        a.error = None;
        look("no model", &a);
        look("too long", &sample(&"word ".repeat(w::MOST)));
        looks::none(out);
    }

    #[test]
    fn the_next_button_works_on_the_last_rewrite() {
        let mut a = sample("one two three");
        answered(&mut a, Job::Friendlier, "one, two and three!");
        assert_eq!(a.words(), "one, two and three!");
        assert!(a.can_place());
        // An explanation isn't put in place, nor worked on.
        answered(&mut a, Job::Explain, "Numbers.");
        assert!(!a.can_place());
        assert_eq!(a.words(), "one, two and three!");
        let _ = a.update(Msg::Back);
        let _ = a.update(Msg::Back);
        assert_eq!(a.words(), "one two three");
        // Stopped: what still comes in is not listened to.
        a.n += 1;
        a.answers.push(Answer { job: Job::Fix, text: String::new(), done: false });
        let n = a.n;
        let _ = a.update(Msg::Stop);
        let _ = a.update(Msg::Bit(n, "late".into()));
        let _ = a.update(Msg::Done(n, Ok("late".into())));
        assert!(a.answers.is_empty() && !a.busy());
    }

    #[test]
    fn closing_the_window_ends_the_question_first() {
        let (stop, ended) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        *WORKING.lock().unwrap() = Some((stop.clone(), ended.clone()));
        let (s, e) = (stop.clone(), ended.clone());
        std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            e.store(true, Ordering::Relaxed);
        });
        end_work();
        assert!(stop.load(Ordering::Relaxed) && ended.load(Ordering::Relaxed));
        // Nothing was asked: nothing to wait for.
        let began = std::time::Instant::now();
        end_work();
        assert!(began.elapsed().as_millis() < 50);
    }

    #[test]
    #[ignore = "run by itself: tests/run-all.sh"]
    fn pressing_everything_in_highlighted_words() {
        let dir = looks::somewhere_safe("words");
        let mut out = Vec::new();
        for seed in 0..looks::rounds(6) {
            let mut dice = looks::Dice(seed);
            let mut a = sample(["", "teh cat", "A longer one.\nWith two lines."][seed as usize % 3]);
            if seed % 2 == 0 {
                answered(&mut a, Job::Fix, "The cat.");
            }
            for _ in 0..40 {
                for m in looks::press(SIZE, a.view(), &mut dice) {
                    looks::doing(&format!("highlighted words, seed {seed}: {m:?}"));
                    let _ = a.update(m);
                }
            }
            out.extend(looks::faults("Highlighted words, pressed", SIZE, a.view()));
        }
        let _ = std::fs::remove_dir_all(dir);
        looks::none(out);
    }
}
