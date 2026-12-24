//! A discovery command run inside Ground Control (5.142; it used to open a
//! terminal window). What it says, what it asks and how it ended all show in
//! the page it was started from. The other end is discovery_core::window.

use super::*;
use discovery_core::window::{self as core_window, Ask};
use iced::widget::{column, row};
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
}

/// Where the command is.
#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    Running,
    Stopping,
    Done,
    Failed(String),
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
        } else {
            self.upd.line(l);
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

impl Welcome {
    pub fn job_running(&self) -> bool {
        self.job.as_ref().is_some_and(Job::running)
    }

    /// Run a discovery command in a panel on `page`.
    pub fn start_job(&mut self, page: Page, title: &str, args: &[&str]) -> Task<Msg> {
        if !self.free() || self.upd.running {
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
        self.job = Some(Job { run, page, title: title.into(), args, stage, upd: UpdRun::default(), ask: None, ticks: Vec::new(), typed: String::new(), stdin });
        Task::batch([
            Task::run(rx, move |m| Msg::Job(run, m)),
            scrollable::scroll_to(scrollable::Id::new(PAGE_SCROLL), scrollable::AbsoluteOffset { x: 0.0, y: 0.0 }),
        ])
    }

    pub fn job_update(&mut self, run: u32, m: JobMsg) -> Task<Msg> {
        let Some(job) = self.job.as_mut().filter(|j| j.run == run) else { return Task::none() };
        match m {
            JobMsg::Line(l) => {
                job.line(&l);
                if matches!(job.ask, Some(Ask::Secret { .. })) && l.starts_with(core_window::ASK) {
                    return text_input::focus(text_input::Id::new(TYPED));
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
                let why = if why.is_empty() { job.upd.said.pop().unwrap_or_default() } else { why };
                job.stage = Stage::Failed(why_words(&why));
                self.job = Some(job);
            }
        }
        if self.close_after {
            return iced::exit();
        }
        Task::none()
    }

    pub fn job_page<'a>(&'a self, job: &'a Job) -> Element<'a, Msg> {
        let n = self.narrow();
        let say = |m: JobMsg| Msg::Job(job.run, m);
        let state = match &job.stage {
            Stage::Done => UpdState::UpToDate,
            Stage::Failed(_) => UpdState::Failed,
            _ if job.upd.pct > 0.0 => UpdState::Preparing,
            _ => UpdState::Checking,
        };
        let size = if n { 104.0 } else { 132.0 };
        let ring = Canvas::new(UpdateRing { state, pct: job.upd.pct, since: self.started }).width(size).height(size);

        let mut side = Column::new().spacing(12).width(Length::Fill);
        let head = match (&job.stage, &job.ask) {
            (Stage::Failed(_), _) => "It did not finish",
            (Stage::Done, _) => "Done",
            (Stage::Stopping, _) => "Stopping\u{2026}",
            (_, Some(_)) => "One question",
            _ => "Working\u{2026}",
        };
        side = side.push(text(head).font(DISPLAY).size(if n { 18.0 } else { 20.0 }).color(TEXT));
        if let Stage::Failed(why) = &job.stage {
            side = side.push(text(why.clone()).size(14.5).color(AMBER));
        }
        if !job.upd.steps.is_empty() && job.running() {
            side = side.push(steps_list(&job.upd, self.started));
        } else {
            if !job.upd.said.is_empty() {
                let said = &job.upd.said;
                let from = said.len().saturating_sub(60);
                side = side.push(text(said[from..].join("\n")).size(14).color(TEXT2));
            }
            if job.running() && !job.upd.detail.is_empty() {
                side = side.push(small(job.upd.detail.clone()));
            }
        }

        if let Some(ask) = &job.ask {
            let mut q = Column::new().spacing(12).push(text(ask.text().to_string()).font(BOLD).size(14.5));
            q = match ask {
                Ask::Confirm { yes, no, .. } => q.push(row![btn(yes.clone(), Some(say(JobMsg::Answer(json!(true))))), btn_q(no.clone(), Some(say(JobMsg::Answer(json!(false)))))].spacing(10).wrap()),
                Ask::Pick { options, .. } => {
                    let rows = options.iter().enumerate().map(|(i, o)| list_row(o.clone(), "", Some(btn_q("Choose", Some(say(JobMsg::Answer(json!(i))))).into()))).collect();
                    q.push(list(rows)).push(btn_q("Cancel", Some(say(JobMsg::Answer(Value::Null)))))
                }
                Ask::PickMany { options, yes, room, .. } => {
                    let run = job.run;
                    let mut ticks = Column::new().spacing(8);
                    for (i, o) in options.iter().enumerate() {
                        ticks = ticks.push(checkbox(o.clone(), job.ticks.get(i).copied().unwrap_or(false)).size(18).spacing(8).text_size(14.5).style(style::tick).on_toggle(move |v| Msg::Job(run, JobMsg::Tick(i, v))));
                    }
                    let on: Vec<usize> = job.ticks.iter().enumerate().filter(|t| *t.1).map(|t| t.0).collect();
                    // With a place to fill, none ticked is an answer too: empty it.
                    let ok = room.as_ref().map_or(!on.is_empty(), |r| r.takes(&job.ticks) <= r.free);
                    let go = ok.then(|| say(JobMsg::Answer(json!(on))));
                    let end = row![btn(yes.clone(), go), btn_q("Cancel", Some(say(JobMsg::Answer(Value::Null))))].spacing(10).wrap();
                    match room {
                        None => q.push(ticks).push(end),
                        // Above the list: it can be longer than the window.
                        Some(r) => q.push(text(room_words(r, &job.ticks)).size(14).color(if ok { TEXT2 } else { AMBER })).push(end).push(ticks),
                    }
                }
                Ask::Secret { .. } => {
                    let run = job.run;
                    let field = text_input("", &job.typed)
                        .id(text_input::Id::new(TYPED))
                        .secure(true)
                        .on_input(move |t| Msg::Job(run, JobMsg::Typed(t)))
                        .on_submit(say(JobMsg::TypedDone))
                        .padding(10)
                        .size(14.5)
                        .width(Length::Fill)
                        .style(style::input);
                    q.push(container(field).max_width(360))
                        .push(row![btn("Continue", (!job.typed.is_empty()).then(|| say(JobMsg::TypedDone))), btn_q("Cancel", Some(say(JobMsg::Answer(Value::Null))))].spacing(10).wrap())
                }
            };
            side = side.push(q);
        } else {
            match &job.stage {
                Stage::Running => {
                    side = side.push(small("You can keep working, and close this window: it finishes first."));
                    if can_stop(&job.args) {
                        side = side.push(btn_q("Stop", Some(say(JobMsg::Stop))));
                    }
                }
                Stage::Stopping => {}
                Stage::Done if job.wants_restart() => side = side.push(row![btn("Restart now", Some(Msg::UpdRestart)), btn_q("Later", Some(say(JobMsg::Close)))].spacing(10).wrap()),
                Stage::Done => side = side.push(btn("Close", Some(say(JobMsg::Close)))),
                Stage::Failed(why) => {
                    side = side.push(btn("Close", Some(say(JobMsg::Close))));
                    let said = &job.upd.said;
                    let log = format!("'discovery {}', run from Ground Control, did not finish.\nWhy, in its own words: {why}\nWhat it printed:\n{}\n", job.args.join(" "), said[said.len().saturating_sub(80)..].join("\n"));
                    if let Some(e) = self.explain_ui(format!("job:{}", job.run), log) {
                        side = side.push(e);
                    }
                }
            }
        }
        if let Some(l) = self.status_line(job.page) {
            side = side.push(l);
        }
        // No ring at a question: nothing is going on until it is answered.
        let hero: Element<'_, Msg> = if job.ask.is_some() {
            side.into()
        } else if n { column![container(ring).center_x(Length::Fill), side].spacing(14).into() } else { row![ring, side].spacing(28).align_y(Alignment::Start).into() };
        crate::fx::Rise::new(1000 + job.run as u64)
            .spacing(20)
            .push(self.heading(job.title.clone(), ""))
            .push(crate::fx::lined(container(hero).padding(20).width(Length::Fill).style(hero_style), style::R_S))
            .into()
    }
}

/// The page's scroll area, and the field a password is typed in.
pub const PAGE_SCROLL: &str = "page";
const TYPED: &str = "job-typed";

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
            ask: None,
            ticks: Vec::new(),
            typed: String::new(),
            stdin: None,
        }
    }

    fn with(args: &[&str]) -> Welcome {
        let mut w = super::super::tests::blank();
        w.tour = None;
        w.page = Page::Tools;
        w.job = Some(job(args));
        w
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
