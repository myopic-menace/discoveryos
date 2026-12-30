//! A discovery command run inside Ground Control (5.142; it used to open a
//! terminal window). What it says, what it asks and how it ended all show in
//! the page it was started from. The other end is discovery_core::window.

use super::pages::{hero, steps_list};
use super::*;
use crate::ui::{bold, buttons, card, item, page, plain, primary, section, small, symbol, toned, words, Item, Tone};
use cosmic::iced::{Alignment, Length};
use cosmic::widget::{button, column, progress_bar, row, secure_input, settings, Column};
use discovery_core::window::{self as core_window, Ask};
use serde_json::{json, Value};
use std::process::ChildStdin;

/// What the command being run says, as it says it.
#[derive(Debug, Clone)]
pub enum JobMsg {
    Line(String),
    /// The exit code (-1: stopped from outside) and its last line on stderr.
    End(i32, String),
    Answer(Value),
    Tick(usize, bool),
    Typed(String),
    /// Enter in the password field, or its button.
    TypedDone,
    Stop,
    Close,
    /// Open or close what is under "Details".
    Details,
}

/// Where the command is.
#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    Running,
    Stopping,
    Done,
    Failed(String),
}

/// The step a command is at, as it names it (discovery_core::window::step).
#[derive(Debug, Clone, PartialEq)]
struct At {
    n: usize,
    /// 0: nobody knows how many there are.
    of: usize,
    words: String,
    /// How far this one step is (0 to 1), where that can be told.
    frac: Option<f32>,
}

impl At {
    fn parse(l: &str) -> Option<At> {
        let (count, words) = l.strip_prefix(core_window::AT)?.split_once('\t')?;
        let (n, of) = count.split_once(' ')?;
        Some(At { n: n.trim().parse().ok()?, of: of.trim().parse().ok()?, words: words.trim().into(), frac: None })
    }

    fn line(&self) -> String {
        if self.of > 1 {
            format!("Step {} of {}: {}", self.n, self.of, self.words)
        } else {
            format!("{}\u{2026}", sentence_start(&self.words))
        }
    }

    /// How full the bar is; None: it only moves. A step that can't be
    /// measured stands at its middle.
    fn bar(&self) -> Option<f32> {
        let (n, of) = (self.n.max(1) as f32, self.of.max(1) as f32);
        match self.frac {
            Some(f) => Some(((n - 1.0 + f) / of).clamp(0.0, 1.0)),
            None if self.of > 1 => Some(((n - 0.5) / of).clamp(0.0, 1.0)),
            None => None,
        }
    }

    /// Where it was when it stopped.
    fn stopped(&self) -> String {
        let words = self.words.split(" (").next().unwrap_or("");
        if self.of > 1 {
            format!("It stopped at step {} of {}, {words}.", self.n, self.of)
        } else {
            format!("It stopped while {words}.")
        }
    }
}

fn sentence_start(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub struct Job {
    /// Counts runs, so a line from an earlier one is never taken for this one's.
    pub run: u32,
    pub page: Page,
    title: String,
    /// The command after `discovery`, for the log and the tests.
    pub args: Vec<String>,
    pub stage: Stage,
    pub(super) upd: UpdRun,
    at: Option<At>,
    /// The first of the printed lines that is the outcome.
    outcome: Option<usize>,
    /// The first of the printed lines that belongs to the next question.
    fresh: usize,
    /// Everything it did and printed, for "Details".
    log: Vec<String>,
    details: bool,
    pub ask: Option<Ask>,
    ticks: Vec<bool>,
    typed: String,
    /// Closing this stops the command (see discovery_core::window::enter).
    stdin: Option<ChildStdin>,
}

/// Commands that may be stopped halfway: what they did so far is kept or
/// thrown away cleanly. The rest are short and better left to finish.
fn can_stop(args: &[String]) -> bool {
    match args.first().map(String::as_str) {
        Some("upgrade") => true,
        Some("app-drive") => true,
        Some("backup") => args.get(1).is_some_and(|a| a != "off"),
        Some("fingerprint") => args.get(1).is_some_and(|a| a == "on"),
        _ => false,
    }
}

/// What the ticked ones take where they go.
fn room_words(r: &core_window::Room, ticks: &[bool]) -> String {
    let (takes, free) = (r.takes(ticks), util::human_size(r.free));
    match takes {
        0 => format!("{free} free"),
        t if t > r.free => format!("About {} to copy, and only {free} free. Untick some.", util::human_size(t)),
        t => format!("About {} to copy, {free} free", util::human_size(t)),
    }
}

impl Job {
    pub fn running(&self) -> bool {
        matches!(self.stage, Stage::Running | Stage::Stopping)
    }

    fn is_upgrade(&self) -> bool {
        self.args.first().is_some_and(|a| a == "upgrade")
    }

    /// Its last words speak of a restart, so a button for one is offered.
    fn wants_restart(&self) -> bool {
        self.stage == Stage::Done && self.upd.said.iter().rev().take(6).any(|l| l.contains("Restart") || l.contains("restart"))
    }

    fn answer(&mut self, v: Value) {
        self.ask = None;
        self.fresh = self.upd.said.len();
        self.ticks.clear();
        self.typed.clear();
        if let Some(i) = self.stdin.as_mut() {
            let _ = writeln!(i, "{v}").and_then(|_| i.flush());
        }
    }

    pub fn line(&mut self, l: &str) {
        if let Some(a) = Ask::parse(l) {
            self.ticks = match &a {
                Ask::PickMany { options, on, .. } => (0..options.len()).map(|i| on.get(i).copied().unwrap_or(true)).collect(),
                _ => Vec::new(),
            };
            self.ask = Some(a);
        } else if let Some(a) = At::parse(l) {
            self.fresh = self.upd.said.len();
            self.upd.detail.clear();
            self.log.push(a.line());
            self.at = Some(a);
        } else if l == core_window::RESULT {
            self.outcome.get_or_insert(self.upd.said.len());
        } else if let (Some(at), Some((pct, detail))) = (&mut self.at, l.strip_prefix("@progress ").and_then(|r| r.split_once('\t'))) {
            if let Ok(p) = pct.trim().parse::<f32>() {
                at.frac = Some((p / 100.0).clamp(at.frac.unwrap_or(0.0), 1.0));
            }
            if !detail.trim().is_empty() {
                self.upd.detail = detail.trim().into();
            }
        } else {
            let before = self.upd.said.len();
            self.upd.line(l);
            self.log.extend_from_slice(&self.upd.said[before..]);
        }
    }

    /// What to read when it is done. A command that doesn't say which of its
    /// lines those are: all of them.
    fn outcome(&self) -> &[String] {
        let said = &self.upd.said;
        &said[self.outcome.unwrap_or(0).max(said.len().saturating_sub(60)).min(said.len())..]
    }

    /// Whether "Details" would show anything that isn't on the page already.
    fn has_details(&self) -> bool {
        match self.stage {
            Stage::Done => self.outcome.is_some_and(|n| n > 0),
            _ => self.log.iter().any(|l| self.at.as_ref().is_none_or(|a| *l != a.line())),
        }
    }
}

/// Start `discovery --window ARGS` in a process group of its own. What it
/// says arrives on the channel; its input comes back to answer questions.
fn start(program: &str, args: &[String], tx: mpsc::UnboundedSender<JobMsg>) -> std::io::Result<ChildStdin> {
    use std::os::unix::process::CommandExt;
    let mut child = Command::new(program)
        .arg(core_window::FLAG)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let stdin = child.stdin.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
    let err = child.stderr.take();
    let errs = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = err {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let out = child.stdout.take();
    std::thread::spawn(move || {
        if let Some(out) = out {
            for l in BufReader::new(out).split(b'\n').map_while(Result::ok) {
                let _ = tx.unbounded_send(JobMsg::Line(String::from_utf8_lossy(&l).trim_end().to_string()));
            }
        }
        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
        let err = strip_ansi(&errs.join().unwrap_or_default());
        let last = err.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("").to_string();
        let _ = tx.unbounded_send(JobMsg::End(code, last));
    });
    Ok(stdin)
}

impl App {
    pub fn job_running(&self) -> bool {
        self.job.as_ref().is_some_and(Job::running)
    }

    /// Run a discovery command in a panel on `page`.
    pub fn start_job(&mut self, page: Page, title: &str, args: &[&str]) -> Task<Msg> {
        if !self.free() || self.upd.running {
            self.say_not_now(page);
            return Task::none();
        }
        self.page = page;
        self.note = None;
        self.job_run += 1;
        let run = self.job_run;
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let (tx, rx) = mpsc::unbounded();
        let (stage, stdin) = match start(DISCOVERY, &args, tx) {
            Ok(i) => (Stage::Running, Some(i)),
            Err(e) => (Stage::Failed(format!("It could not start ({e}).")), None),
        };
        self.job = Some(Job { run, page, title: title.into(), args, stage, upd: UpdRun::default(), at: None, outcome: None, fresh: 0, log: Vec::new(), details: false, ask: None, ticks: Vec::new(), typed: String::new(), stdin });
        Task::batch([
            Task::run(rx, move |m| Msg::Job(run, m)),
            to_top(),
        ])
    }

    pub fn job_update(&mut self, run: u32, m: JobMsg) -> Task<Msg> {
        let Some(job) = self.job.as_mut().filter(|j| j.run == run) else { return Task::none() };
        match m {
            JobMsg::Line(l) => {
                job.line(&l);
                if matches!(job.ask, Some(Ask::Secret { .. })) && l.starts_with(core_window::ASK) {
                    return widget::text_input::focus(TYPED.clone());
                }
            }
            JobMsg::Answer(v) => job.answer(v),
            JobMsg::Tick(n, on) => {
                if let Some(t) = job.ticks.get_mut(n) {
                    *t = on;
                }
            }
            JobMsg::Typed(t) => job.typed = t,
            JobMsg::TypedDone => {
                if !job.typed.is_empty() {
                    let t = std::mem::take(&mut job.typed);
                    job.answer(Value::String(t));
                }
            }
            JobMsg::Stop => {
                job.stage = Stage::Stopping;
                job.ask = None;
                job.stdin = None;
            }
            JobMsg::Details => job.details = !job.details,
            JobMsg::Close => {
                if !job.running() {
                    self.job = None;
                }
            }
            JobMsg::End(code, why) => return self.job_ended(code, why),
        }
        Task::none()
    }

    fn job_ended(&mut self, code: i32, why: String) -> Task<Msg> {
        let Some(mut job) = self.job.take() else { return Task::none() };
        job.stdin = None;
        job.ask = None;
        let page = job.page;
        let stopped = job.stage == Stage::Stopping;
        // The word about closing the window (CloseRequested) is over.
        if self.close_after && self.note.as_ref().is_some_and(|n| n.0 == page) {
            self.note = None;
        }
        self.reread();
        match code {
            0 if job.is_upgrade() => {
                // The page itself says what is ready, and has the button.
                let said = job.upd.said.iter().rev().find(|l| l.starts_with("This computer has the newest")).cloned();
                self.note = said.map(|s| (page, s, true));
            }
            0 => {
                job.stage = Stage::Done;
                self.job = Some(job);
            }
            // Closed at a question, or at the password prompt (pkexec's own codes).
            core_window::CANCELLED | 126 | 127 => self.note = Some((page, "Cancelled. Nothing was changed.".into(), false)),
            _ if stopped => self.note = Some((page, if job.is_upgrade() { "Stopped. Nothing was changed.".into() } else { "Stopped.".into() }, false)),
            _ => {
                let why = match (why.is_empty(), job.outcome) {
                    (false, _) => why,
                    (true, Some(_)) => job.outcome().join(" "),
                    (true, None) => job.upd.said.last().cloned().unwrap_or_default(),
                };
                job.stage = Stage::Failed(why_words(&why));
                self.job = Some(job);
                // Closing the window must not take the reason along.
                self.close_after = false;
            }
        }
        if self.close_after {
            return iced::exit();
        }
        Task::none()
    }

    pub(super) fn job_page<'a>(&'a self, job: &'a Job) -> Column<'a, Msg, cosmic::Theme> {
        let run = job.run;
        let say = move |m: JobMsg| Msg::Job(run, m);
        let state = match &job.stage {
            Stage::Done => UpdState::UpToDate,
            Stage::Failed(_) => UpdState::Failed,
            _ if job.upd.pct > 0.0 => UpdState::Preparing,
            _ => UpdState::Checking,
        };
        let head = match (&job.stage, &job.ask) {
            (Stage::Failed(_), _) => "It did not finish",
            (Stage::Done, _) => "Done",
            (Stage::Stopping, _) => "Stopping\u{2026}",
            (_, Some(_)) => "One question",
            _ => "Working\u{2026}",
        };
        let gap = cosmic::theme::spacing().space_xs;
        let mut side = column![widget::text::title4(head)].spacing(gap).width(Length::Fill);
        // An update or upgrade lists its steps beside a ring; every other
        // command says the one it is at over a bar.
        let listed = !job.upd.steps.is_empty();
        match &job.stage {
            Stage::Failed(why) => {
                if let Some(a) = &job.at {
                    side = side.push(words(a.stopped()));
                }
                side = side.push(toned(why.clone(), Tone::Warn));
            }
            Stage::Done => {
                if !job.outcome().is_empty() {
                    side = side.push(words(job.outcome().join("\n")));
                }
            }
            _ if job.ask.is_some() => {
                // What it said since the last question belongs to this one.
                let said = &job.upd.said[job.fresh.min(job.upd.said.len())..];
                if !said.is_empty() {
                    side = side.push(words(said.join("\n")));
                }
            }
            _ if listed => side = side.push(steps_list(&job.upd)),
            _ => {
                side = side.push(words(job.at.as_ref().map_or_else(|| "Getting ready\u{2026}".into(), At::line)));
                let bar = match job.at.as_ref().and_then(At::bar) {
                    Some(f) => progress_bar::determinate_linear(f),
                    None => progress_bar::indeterminate_linear(),
                };
                side = side.push(widget::container(bar.width(Length::Fill)).max_width(360));
                if !job.upd.detail.is_empty() {
                    side = side.push(words(job.upd.detail.clone()));
                }
            }
        }
        if job.ask.is_none() && job.has_details() {
            let arrow = symbol(if job.details { "pan-up-symbolic" } else { "pan-down-symbolic" }, 16, Tone::Plain);
            let head = row![small("Details"), arrow].spacing(6).align_y(Alignment::Center);
            // One part of its own, whether open or not: see the password field.
            let mut fold = column![button::custom(head).padding([4, 0]).class(cosmic::theme::Button::Text).on_press(say(JobMsg::Details))].spacing(gap);
            if job.details {
                fold = fold.push(small(job.log[job.log.len().saturating_sub(80)..].join("\n")));
            }
            side = side.push(fold);
        }
        let mut choices = None;
        if let Some(ask) = &job.ask {
            side = side.push(bold(ask.text()));
            let cancel = || plain("Cancel", Some(say(JobMsg::Answer(Value::Null))));
            match ask {
                Ask::Confirm { yes, no, .. } => side = side.push(buttons(vec![primary(yes.clone(), Some(say(JobMsg::Answer(json!(true))))), plain(no.clone(), Some(say(JobMsg::Answer(json!(false)))))])),
                Ask::Pick { options, .. } => {
                    side = side.push(cancel());
                    let row = |(i, o): (usize, &String)| item(false, o.clone(), "", Some(plain("Choose", Some(say(JobMsg::Answer(json!(i)))))));
                    choices = Some(section("", options.iter().enumerate().map(row).collect()));
                }
                Ask::PickMany { options, yes, room, .. } => {
                    let on: Vec<usize> = job.ticks.iter().enumerate().filter(|t| *t.1).map(|t| t.0).collect();
                    let row = |(i, o): (usize, &String)| Item::Press(settings::item::builder(o.clone()).checkbox(job.ticks.get(i).copied().unwrap_or(false), move |v| say(JobMsg::Tick(i, v))));
                    choices = Some(section("", options.iter().enumerate().map(row).collect()));
                    // With a place to fill, none ticked is an answer too: empty it.
                    let ok = room.as_ref().map_or(!on.is_empty(), |r| r.takes(&job.ticks) <= r.free);
                    if let Some(r) = room {
                        let t = room_words(r, &job.ticks);
                        side = if ok { side.push(small(t)) } else { side.push(toned(t, Tone::Warn)) };
                    }
                    side = side.push(buttons(vec![primary(yes.clone(), ok.then(|| say(JobMsg::Answer(json!(on))))), cancel()]));
                }
                Ask::Secret { .. } => {
                    let field = secure_input("", job.typed.as_str(), None, true).id(TYPED.clone()).on_input(move |t| say(JobMsg::Typed(t))).on_submit(move |_| say(JobMsg::TypedDone)).width(320);
                    // In a part of its own: a named part next to lines that come
                    // and go can get a neighbour's state, and the app stops.
                    side = side.push(column![field]).push(buttons(vec![primary("Continue", (!job.typed.is_empty()).then(|| say(JobMsg::TypedDone))), cancel()]));
                }
            }
        } else {
            match &job.stage {
                Stage::Running => {
                    side = side.push(small("You can keep working, and close this window: it finishes first."));
                    if can_stop(&job.args) {
                        side = side.push(plain("Stop", Some(say(JobMsg::Stop))));
                    }
                }
                Stage::Stopping => {}
                Stage::Done if job.wants_restart() => side = side.push(buttons(vec![primary("Restart now", Some(Msg::UpdRestart)), plain("Later", Some(say(JobMsg::Close)))])),
                Stage::Done => side = side.push(primary("Close", Some(say(JobMsg::Close)))),
                Stage::Failed(why) => {
                    side = side.push(primary("Close", Some(say(JobMsg::Close))));
                    let said = &job.log;
                    let log = format!("'discovery {}', run from Ground Control, did not finish.\nWhy, in its own words: {why}\nWhat it printed:\n{}\n", job.args.join(" "), said[said.len().saturating_sub(80)..].join("\n"));
                    side = side.push_maybe(self.explain_ui(format!("job:{}", job.run), log));
                }
            }
        }
        side = side.push_maybe(self.status_line(job.page));
        // No ring at a question (nothing is going on until it is answered), or
        // where there is a bar.
        let body = if job.ask.is_some() || (job.running() && !listed) { side.into() } else { hero(self.narrow(), self.ring(state, job.upd.pct), side) };
        page(job.title.clone(), "").push(card(body)).push_maybe(choices)
    }
}

/// The field a password is typed in.
static TYPED: LazyLock<Id> = LazyLock::new(|| Id::new("job-typed"));

/// A command as it is halfway or over, for the looks check.
#[cfg(test)]
pub(super) fn looks_like(lines: &[&str], details: bool, ask: Option<Ask>, stage: Stage) -> App {
    let mut w = tests::with(&["backup", "now"]);
    if let Some(j) = w.job.as_mut() {
        j.title = "Repair the startup menu".into();
        j.details = details;
        for l in lines {
            j.line(l);
        }
        j.ticks = vec![true, false];
        (j.ask, j.stage) = (ask, stage);
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(args: &[&str]) -> Job {
        Job {
            run: 1,
            page: Page::Tools,
            title: "x".into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            stage: Stage::Running,
            upd: UpdRun::default(),
            at: None,
            outcome: None,
            fresh: 0,
            log: Vec::new(),
            details: false,
            ask: None,
            ticks: Vec::new(),
            typed: String::new(),
            stdin: None,
        }
    }

    pub(super) fn with(args: &[&str]) -> App {
        let mut w = super::super::tests::blank();
        w.tour = None;
        w.page = Page::Tools;
        w.job = Some(job(args));
        w
    }

    #[test]
    fn a_result_waits_on_its_page_until_it_is_seen() {
        let mut w = with(&["fix", "sound"]);
        let _ = w.update(Msg::Go(Page::Home));
        w.job.as_mut().unwrap().stage = Stage::Failed("It broke.".into());
        // Looking around elsewhere does not lose it.
        let _ = w.update(Msg::Go(Page::Updates));
        assert!(w.job.is_some());
        let shown = |w: &App| w.nav.iter().filter_map(|i| w.nav.text(i)).any(|t| t == "Fix a problem (finished)");
        assert!(shown(&w), "{:?}", w.nav.iter().filter_map(|i| w.nav.text(i)).collect::<Vec<_>>());
        let _ = w.update(Msg::Go(Page::Tools));
        assert!(w.job.is_some() && !shown(&w));
        // Seen, and left: it makes way.
        let _ = w.update(Msg::Go(Page::Home));
        assert!(w.job.is_none());
    }

    /// The real pipes: a stand-in command asks, is answered, and is stopped.
    #[test]
    fn a_command_asks_and_is_answered() {
        let d = std::env::temp_dir().join(format!("discovery-job-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let p = d.join("cmd");
        std::fs::write(&p, "#!/bin/bash\necho \"got $*\"\necho '@ask {\"kind\":\"secret\",\"text\":\"PIN\"}'\nread -r a\necho \"answer $a\"\ncat >/dev/null\necho 'why: it stopped' >&2\nexit 3\n").unwrap();
        util::run_ok(&["chmod", "+x", util::path_str(&p)]).unwrap();
        let (tx, mut rx) = mpsc::unbounded();
        // Another test starting a program at this moment can hold the new
        // file open for writing for an instant ("text file busy").
        let i = (0..50).find_map(|_| start(util::path_str(&p), &["fix".into(), "x y".into()], tx.clone()).map_err(|_| std::thread::sleep(Duration::from_millis(20))).ok()).unwrap();
        drop(tx);
        let mut j = job(&["fix"]);
        j.stdin = Some(i);
        let mut end = None;
        while let Some(m) = iced::futures::executor::block_on(rx.next()) {
            match m {
                JobMsg::Line(l) => {
                    j.line(&l);
                    if j.ask.is_some() {
                        j.answer(json!("se\"cret"));
                        assert!(j.ask.is_none());
                        j.stdin = None; // the window closed
                    }
                }
                JobMsg::End(c, why) => end = Some((c, why)),
                _ => unreachable!(),
            }
        }
        assert_eq!(j.upd.said, ["got --window fix x y", r#"answer "se\"cret""#]);
        assert_eq!(end, Some((3, "why: it stopped".into())));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn how_a_command_ended_is_said_plainly() {
        let mut w = with(&["back"]);
        let _ = w.update(Msg::Job(1, JobMsg::Line("The next restart starts the version from Monday.".into())));
        assert!(!w.free(), "nothing else that needs the password starts meanwhile");
        let _ = w.update(Msg::Job(1, JobMsg::End(0, String::new())));
        assert!(w.job.as_ref().is_some_and(|j| j.wants_restart()));
        let _ = w.update(Msg::Job(1, JobMsg::Close));
        assert!(w.job.is_none() && w.free());

        for code in [125, 126, 127] {
            let mut w = with(&["undo"]);
            let _ = w.update(Msg::Job(1, JobMsg::End(code, "Error executing command as another user: Request dismissed".into())));
            assert!(w.job.is_none() && w.note.as_ref().is_some_and(|n| n.1 == "Cancelled. Nothing was changed."));
        }

        let mut w = with(&["undo"]);
        let _ = w.update(Msg::Job(1, JobMsg::End(1, "discovery: an update is waiting".into())));
        assert_eq!(w.job.as_ref().map(|j| j.stage.clone()), Some(Stage::Failed("An update is waiting.".into())));

        // A line of an earlier run is not this run's.
        let mut w = with(&["undo"]);
        let _ = w.update(Msg::Job(7, JobMsg::End(0, String::new())));
        assert!(w.job_running());
    }

    #[test]
    fn a_fix_tells_its_steps_and_not_what_it_prints() {
        let mut j = job(&["fix", "app-store"]);
        assert_eq!((j.at.clone(), j.has_details()), (None, false));
        j.line("@at 1 3\tchecking the files (a few minutes)");
        let bar = |j: &Job| j.at.as_ref().and_then(At::bar).map(|b| (b * 100.0).round());
        assert_eq!((j.at.as_ref().unwrap().line().as_str(), bar(&j)), ("Step 1 of 3: checking the files (a few minutes)", Some(17.0)));
        assert!(!j.has_details(), "the step alone is on the page already");
        j.line("@progress 50.0\t");
        assert_eq!(bar(&j), Some(17.0));
        j.line("@progress 90.0\tTouch it");
        assert_eq!((bar(&j), j.upd.detail.as_str()), (Some(30.0), "Touch it"));
        j.line("Some file was damaged");
        assert!(j.has_details());
        j.line("@at 2 3\tdownloading");
        assert_eq!((bar(&j), j.upd.detail.as_str()), (Some(50.0), ""));
        j.line("@result");
        j.line("Repaired.");
        j.line("@at 3 3\tlooking");
        j.line("@result");
        j.stage = Stage::Done;
        assert_eq!(j.outcome(), ["Repaired."]);
        assert_eq!(j.log, ["Step 1 of 3: checking the files (a few minutes)", "Some file was damaged", "Step 2 of 3: downloading", "Repaired.", "Step 3 of 3: looking"]);

        // Steps nobody can count: a bar that only moves, and no number.
        j.line("@at 0 0\topening the drive");
        assert_eq!((j.at.as_ref().unwrap().line().as_str(), bar(&j)), ("Opening the drive\u{2026}", None));
        // A command that names nothing shows all it said, as ever.
        let mut j = job(&["x"]);
        j.line("One");
        j.line("Two");
        j.stage = Stage::Done;
        assert_eq!((j.outcome(), j.has_details()), (&["One".to_string(), "Two".into()][..], false));
    }

    #[test]
    fn a_fix_that_fails_says_where_and_why() {
        let mut w = with(&["fix", "boot-entry"]);
        for l in ["@at 2 3\tputting the entry back (a minute)", "What bootctl said:", "  no space"] {
            let _ = w.update(Msg::Job(1, JobMsg::Line(l.into())));
        }
        let _ = w.update(Msg::Job(1, JobMsg::End(1, "discovery: the boot loader could not be put back".into())));
        let j = w.job.as_ref().unwrap();
        assert_eq!(j.stage, Stage::Failed("The boot loader could not be put back.".into()));
        assert_eq!(j.at.as_ref().unwrap().stopped(), "It stopped at step 2 of 3, putting the entry back.");
        assert!(j.has_details() && !j.details);
        // Nothing on the error output: the outcome it printed is the reason, whole.
        let mut w = with(&["x"]);
        for l in ["Looking", "@result", "One went wrong.", "Try it again."] {
            let _ = w.update(Msg::Job(1, JobMsg::Line(l.into())));
        }
        let _ = w.update(Msg::Job(1, JobMsg::End(1, String::new())));
        assert_eq!(w.job.as_ref().unwrap().stage, Stage::Failed("One went wrong. Try it again.".into()));
    }

    #[test]
    fn a_question_comes_with_what_was_said_for_it() {
        let mut j = job(&["backup", "choose"]);
        j.line("Room: 20 GB");
        j.line(&Ask::Secret { text: "Password".into() }.line());
        assert_eq!(j.upd.said[j.fresh..], ["Room: 20 GB"]);
        j.answer(json!("x"));
        j.line("That password did not open it.");
        assert_eq!(j.upd.said[j.fresh..], ["That password did not open it."]);
    }

    #[test]
    fn apps_for_a_drive_start_as_ticked_there() {
        let mut j = job(&["app-drive", "choose"]);
        let room = core_window::Room { free: 100_000_000, own: vec![10_000_000, 95_000_000], shared: vec![(20_000_000, vec![0, 1])] };
        j.line(&Ask::PickMany { text: "Which?".into(), options: vec!["A".into(), "B".into()], yes: "Save".into(), on: vec![true, false], room: Some(room.clone()) }.line());
        assert_eq!(j.ticks, [true, false]);
        assert_eq!(room_words(&room, &j.ticks), "About 30 MB to copy, 100 MB free");
        assert!(room_words(&room, &[true, true]).contains("Untick some"));
        assert_eq!(room_words(&room, &[false, false]), "100 MB free");
        j.line(&Ask::PickMany { text: "Which?".into(), options: vec!["A".into(), "B".into()], yes: "Go".into(), on: vec![], room: None }.line());
        assert_eq!(j.ticks, [true, true]);
        assert!(can_stop(&j.args));
    }

    #[test]
    fn an_upgrade_has_one_bar_over_both_halves() {
        let mut j = job(&["upgrade"]);
        for l in ["@part 0 40", "@step Downloading DiscoveryOS 9", "@progress 50\t100 MB of 200 MB"] {
            j.line(l);
        }
        assert_eq!(j.upd.pct, 20.0);
        for l in ["@progress 100\t", "@part 40 100", "@progress 10\t"] {
            j.line(l);
        }
        assert_eq!(j.upd.pct, 46.0);
        // Only words, no number: the bar stays, the words change.
        j.line("@progress \t1.2 GB copied so far");
        assert_eq!((j.upd.pct, j.upd.detail.as_str()), (46.0, "1.2 GB copied so far"));
    }
}
