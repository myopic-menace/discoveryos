//! The small window for the words highlighted in another app
//! (`local-ai --words`, Super + Shift + E): what was highlighted at the top,
//! what can be done with it as buttons, and the answer with Put it in place.
//! The work itself is in discovery_core::localai_words.

use crate::ui::{self, body, bold, btn, card, go, pick, small, Tone, Toned};
use discovery_core::localai::{self as ai, Model};
use discovery_core::localai_words::{self as w, Job};
use cosmic::iced::widget::{column, container, scrollable};
use cosmic::iced::{self, keyboard, Length, Size, Subscription, Task};
use cosmic::widget::{text_input, Id};
use cosmic::{Core, Element};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const SIZE: Size = Size::new(600.0, 640.0);
const BOX: &str = "words-ask";
/// The words themselves, when none were highlighted.
const GIVEN: &str = "words-given";
const PAGE: &str = "words-page";

/// Set when the new words are to be pasted, once the window is gone.
static PASTE: AtomicBool = AtomicBool::new(false);

/// What stops the question being worked on, and whether it has ended.
static WORKING: Mutex<Option<(Arc<AtomicBool>, Arc<AtomicBool>)>> = Mutex::new(None);

/// The window was closed in the middle of an answer: the question, with the
/// highlighted words in it, is a file until its program ends. Neither stays.
fn end_work() {
    let Some((stop, ended)) = discovery_core::util::held(&WORKING).take() else { return };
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
}

/// An answer, whole or still coming.
struct Answer {
    job: Job,
    text: String,
    done: bool,
}

struct Words {
    core: Core,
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
    fn new(core: Core) -> Words {
        Words { core, given: None, typing: false, model: None, ask: String::new(), answers: Vec::new(), waiting: None, n: 0, stop: Arc::default(), error: None, copied: false }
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
        *discovery_core::util::held(&WORKING) = Some((stop.clone(), ended.clone()));
        std::thread::spawn(move || {
            let r = discovery_core::util::caught(|| w::work(&m, &j, &words, &stop, &mut |t| {
                let _ = tx.unbounded_send(Msg::Bit(n, t.to_string()));
            })).unwrap_or_else(|| Err("Something went wrong with that. Try again.".into()));
            ended.store(true, Ordering::Relaxed);
            let _ = tx.unbounded_send(Msg::Done(n, r));
        });
        Task::batch([Task::stream(rx), iced::widget::operation::snap_to(Id::new(PAGE), scrollable::RelativeOffset { x: None, y: Some(0.0) })])
    }

    fn update(&mut self, m: Msg) -> Task<Msg> {
        match m {
            Msg::Highlighted(t) => {
                self.typing = t.is_empty();
                self.given = Some(t);
                return text_input::focus(Id::new(if self.typing { GIVEN } else { BOX }));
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
                if self.typing && self.words().trim().is_empty() {
                    // Nothing to do it to yet.
                    return text_input::focus(Id::new(GIVEN));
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
        }
        Task::none()
    }

    fn can_place(&self) -> bool {
        !self.typing && self.answers.last().is_some_and(|a| a.done && a.job.replaces())
    }

    fn page(&self) -> Element<'_, Msg> {
        let words = self.given.as_deref().unwrap_or("");
        let given: Element<Msg> = if self.typing {
            ui::named(GIVEN, ui::field("Paste or type the words here", words).on_input(Msg::Typed))
        } else {
            // Enough to know it by: the page below is for the answer.
            let t = words.split_whitespace().collect::<Vec<_>>().join(" ");
            card(body(if t.chars().count() > 200 { format!("{}\u{2026}", t.chars().take(200).collect::<String>().trim_end()) } else { t })).into()
        };
        let ready = !words.trim().is_empty() && !self.too_long() && !matches!(self.model, Some(None));
        let free = ready && !self.busy();
        let doing = self.waiting.as_ref().or(self.answers.last().map(|a| &a.job));
        let jobs = ui::buttons(w::JOBS.iter().map(|(j, name)| pick(*name, doing == Some(j), free.then(|| Msg::Do(j.clone())))).collect());
        let ask = ui::named(BOX, ui::field("Or say what to do", &self.ask).on_input(Msg::Ask).on_submit(|_| Msg::AskSend));

        let mut page = column![column![bold(if self.typing { "Nothing is highlighted" } else { "Highlighted" }), given].spacing(8)].spacing(16);
        if self.typing && words.is_empty() {
            page = page.push(small(format!("Highlight words in any app first, then press {}. Or start with some here.", w::SHORTCUT)));
        }
        page = page.push(jobs).push(ask);
        let said: Option<String> = if self.too_long() {
            Some("That's a lot of words for this window. Ask about them in a chat instead.".into())
        } else if matches!(self.model, Some(None)) {
            Some("There's no model on this computer yet, or its engine isn't running. Local AI \u{203a} Settings \u{203a} Models gets one. What you highlight is never sent to an online model.".into())
        } else {
            self.error.clone()
        };
        if let Some(s) = said {
            page = page.push(body(s).tone(if self.error.is_some() { Tone::Bad } else { Tone::Plain }));
        }
        match self.answers.last() {
            Some(a) if a.text.is_empty() => page = page.push(card(body("Reading it\u{2026}"))),
            Some(a) => {
                let words = vec![iced::advanced::text::Span::new(a.text.trim().to_string())];
                page = page.push(card(crate::rich::rich::<(), Msg>(words).size(ui::px(15.0)).line_height(1.45).wrapping(iced::widget::text::Wrapping::WordOrGlyph)));
            }
            None if self.waiting.is_some() => page = page.push(body("Waking up the model\u{2026}")),
            None => {}
        }

        let mut foot: Vec<Element<Msg>> = Vec::new();
        if self.busy() {
            foot.push(btn("Stop", Some(Msg::Stop)));
        } else if self.answers.last().is_some_and(|a| a.done) {
            if self.can_place() {
                foot.push(go("Put it in place", Some(Msg::Place)));
            }
            foot.push(btn(if self.copied { "Copied" } else { "Copy" }, Some(Msg::Copy)));
            foot.push(btn("Go back", Some(Msg::Back)));
        }
        if !words.trim().is_empty() && !self.busy() {
            foot.push(btn("Ask in a chat", Some(Msg::Chat)));
        }
        let by = match &self.model {
            Some(Some(m)) => format!("{}, on this computer", m.label()),
            _ => "Everything stays on this computer".into(),
        };
        let page = scrollable(container(page).padding(ui::sides(0.0, 14.0, 0.0, 0.0))).id(Id::new(PAGE)).height(Length::Fill);
        container(column![page, ui::buttons(foot), small(by)].spacing(12)).padding(ui::sides(8.0, 8.0, 12.0, 16.0)).width(Length::Fill).height(Length::Fill).into()
    }
}

/// What the window is started with.
struct Start {
    given: String,
    home: PathBuf,
    prefs: ai::Prefs,
}

impl cosmic::Application for Words {
    type Executor = cosmic::executor::Default;
    type Flags = Start;
    type Message = Msg;
    const APP_ID: &'static str = crate::app::APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, Start { given, home, prefs }: Start) -> (Self, cosmic::app::Task<Msg>) {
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
        let mut a = Words::new(core);
        a.core.window.show_maximize = false;
        a.core.window.show_minimize = false;
        cosmic::ApplicationExt::set_header_title(&mut a, "Highlighted words".into());
        let title = match a.core.main_window_id() {
            Some(id) => cosmic::ApplicationExt::set_window_title(&mut a, "Local AI: highlighted words".into(), id),
            None => Task::none(),
        };
        (a, Task::batch([title, Task::batch([Task::done(Msg::Highlighted(given)), find]).map(cosmic::Action::App)]))
    }

    fn on_escape(&mut self) -> cosmic::app::Task<Msg> {
        Words::update(self, Msg::Escape).map(cosmic::Action::App)
    }

    fn subscription(&self) -> Subscription<Msg> {
        iced::event::listen_with(|e, _, _| match e {
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Enter), modifiers, .. }) if modifiers.command() => Some(Msg::Enter),
            _ => None,
        })
    }

    fn update(&mut self, msg: Msg) -> cosmic::app::Task<Msg> {
        Words::update(self, msg).map(cosmic::Action::App)
    }

    fn view(&self) -> Element<'_, Msg> {
        self.page()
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
    ui::set_text_size(prefs.text_scale);
    // One size: COSMIC then lets it float over the app instead of tiling it
    // in beside it.
    let size = Size::new(SIZE.width.max(ui::px(SIZE.width)), SIZE.height.max(ui::px(SIZE.height)));
    let settings = cosmic::app::Settings::default().size(size).size_limits(iced::Limits::NONE.min_width(size.width).min_height(size.height).max_width(size.width).max_height(size.height)).resizable(None);
    let r = cosmic::app::run::<Words>(settings, Start { given, home, prefs });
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
        let mut a = Words::new(Core::default());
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
        let mut look = |name: &str, a: Words| {
            let mut c = looks::in_window(a, SIZE);
            for size in [SIZE, Size::new(428.0, 400.0), Size::new(SIZE.width, 3000.0)] {
                looks::resize(&mut c, size);
                out.extend(looks::faults(&format!("Highlighted words, {name}"), &c, size));
            }
            c.app
        };
        look("nothing yet", sample(""));
        look("a line", sample("teh cat"));
        let mut a = sample(&long);
        a.waiting = Some(Job::Fix);
        a = look("waking up", a);
        a.waiting = None;
        answered(&mut a, Job::Friendlier, &long);
        a = look("answered", a);
        answered(&mut a, Job::Explain, "It means that the meeting is tomorrow.");
        a = look("explained", a);
        a.error = Some("The model stopped: the server did not answer in time, and there is nothing to show for it.".into());
        a = look("went wrong", a);
        a.model = Some(None);
        a.error = None;
        look("no model", a);
        look("too long", sample(&"word ".repeat(w::MOST)));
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

    /// Lines come and go above and below the box; two parts once got each
    /// other's state then, and the window was gone as soon as it opened.
    #[test]
    fn lines_that_come_and_go_leave_the_box_alone() {
        let mut cat = looks::Cat::new(1);
        let mut a = Words::new(Core::default());
        a.typing = true;
        let mut c = looks::in_window(a, SIZE);
        cat.look(&c, SIZE);
        for n in 0..64_u32 {
            // Two of the three change between one look and the next.
            let n = n ^ (n / 8);
            c.app.given = (n & 1 == 0).then(|| "teh cat".into());
            c.app.model = (n & 2 == 0).then_some(None);
            c.app.typing = n & 4 == 0;
            cat.look(&c, SIZE);
        }
    }

    #[test]
    #[ignore = "run by itself: tests/run-all.sh"]
    fn pressing_everything_in_highlighted_words() {
        let dir = looks::somewhere_safe("words");
        let mut out = Vec::new();
        for seed in 0..looks::rounds(6) {
            let mut cat = looks::Cat::new(seed);
            let mut a = sample(["", "teh cat", "A longer one.\nWith two lines."][seed as usize % 3]);
            if seed % 2 == 0 {
                answered(&mut a, Job::Fix, "The cat.");
            }
            let mut c = looks::in_window(a, SIZE);
            for _ in 0..40 {
                for m in cat.press(&c, SIZE) {
                    if let cosmic::Action::App(m) = &m {
                        looks::doing(&format!("highlighted words, seed {seed}: {m:?}"));
                    }
                    let _ = c.update(m);
                }
            }
            out.extend(looks::faults("Highlighted words, pressed", &c, SIZE));
        }
        let _ = std::fs::remove_dir_all(dir);
        looks::none(out);
    }
}
