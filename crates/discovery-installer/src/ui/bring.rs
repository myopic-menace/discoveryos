//! "Bring your files back?" (5.153): the step that is there only when a
//! drive with a Discovery backup, or a locked one that could have one, is
//! plugged in. What is picked here fills in the steps after it.

use super::{h1, lede, small, App, Msg, Step};
use crate::backend::Back;
use crate::probe::{self, Drive};
use crate::repair;
use crate::style::{self, soft, BOLD, DISPLAY, MUTED, TEXT2};
use discovery_core::bringback::{Pick, Someone, Source};
use iced::futures::SinkExt;
use crate::keys::{self, button};
use iced::widget::{column, container, row, text, text_input, toggler, Column, Row};
use iced::{Alignment, Element, Length, Subscription, Task};
use std::collections::BTreeSet;

/// What the backup filled in, as it was before.
#[derive(Debug, Clone)]
struct Before {
    apps: BTreeSet<String>,
    extras: BTreeSet<String>,
    parts: BTreeSet<String>,
    name: String,
    user: String,
    user_edited: bool,
    host: String,
    host_edited: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Bring {
    pub sources: Vec<Source>,
    looking: bool,
    /// Drives came or went during that look: another one follows.
    again: bool,
    /// The step has been shown with the drives that are here now.
    seen: bool,
    /// Drive, computer and person.
    pick: Option<(String, String, String)>,
    /// The other apps as well, not only those the installer has itself.
    others: bool,
    size: Option<u64>,
    /// The locked drive being opened, by its lock's id.
    lock: String,
    pw: String,
    busy: bool,
    error: String,
    before: Option<Before>,
    /// "Finish this after restarting" was pressed.
    later: bool,
    /// How it ended.
    pub back: Back,
    pub left: String,
}

#[derive(Debug, Clone)]
pub enum Do {
    /// Drives were plugged in or pulled out.
    Drives,
    Found(Result<Vec<Source>, String>),
    Fresh,
    Pick(usize, usize),
    Lock(String),
    Pw(String),
    Open,
    Opened(Result<Source, String>),
    Others(bool),
    Size(Result<u64, String>),
    Later,
}

fn ask<T: for<'a> serde::Deserialize<'a> + Send + 'static>(args: Vec<String>, input: Option<String>, to: fn(Result<T, String>) -> Do) -> Task<Msg> {
    Task::perform(
        async move {
            let args: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            repair::ask::<T>("--restore", &args, input.as_deref())
        },
        move |r| Msg::Bring(to(r)),
    )
}

/// Told whenever a drive comes or goes (the names of all file systems change
/// then), and once at the start.
pub fn plugs() -> Subscription<Msg> {
    Subscription::run_with_id(
        "plugs",
        iced::stream::channel(4, |mut out| async move {
            let (tx, mut rx) = iced::futures::channel::mpsc::unbounded::<()>();
            std::thread::spawn(move || {
                let mut was: Option<Vec<std::ffi::OsString>> = None;
                loop {
                    let mut now: Vec<_> = std::fs::read_dir("/dev/disk/by-uuid").map(|d| d.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
                    now.sort();
                    if was.as_ref() != Some(&now) {
                        was = Some(now);
                        if tx.unbounded_send(()).is_err() {
                            return;
                        }
                    } else if tx.is_closed() {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_secs(2));
                }
            });
            use iced::futures::StreamExt;
            while rx.next().await.is_some() {
                if out.send(Msg::Bring(Do::Drives)).await.is_err() {
                    return;
                }
            }
        }),
    )
}

pub fn demo_sources(locked: bool) -> Vec<Source> {
    let someone = |person: &str, name: &str, computer: &str, when: &str, folders: &[&str]| Someone {
        computer: computer.into(),
        person: person.into(),
        name: name.into(),
        snapshot: "2026-12-07_2145".into(),
        when: when.into(),
        stamp: "2026-12-07_2145".into(),
        folders: folders.iter().map(|s| s.to_string()).collect(),
        described: true,
        look: true,
        mouse: true,
        apps: vec!["signal".into(), "vlc".into(), "obsidian".into()],
        parts: vec!["games/steam".into()],
        other_apps: vec![("org.kde.krita".into(), "Krita".into()), ("org.gimp.GIMP".into(), "GIMP".into())],
        packages: vec!["htop".into()],
        ..Default::default()
    };
    if locked {
        return vec![Source { uuid: "demo-lock".into(), luks_uuid: "demo-lock".into(), name: "Backup drive".into(), disk: "/dev/demo3".into(), locked: true, people: Vec::new() }];
    }
    let mut old = someone("bea", "Bea Rivera", "kitchen", "14 June 2025", &["Documents", "Pictures"]);
    (old.described, old.look, old.mouse) = (false, false, false);
    (old.apps, old.parts, old.other_apps, old.packages) = Default::default();
    vec![Source {
        uuid: "demo".into(),
        name: "Backup drive".into(),
        disk: "/dev/demo1".into(),
        people: vec![someone("sam", "Sam Rivera", "study", "7 December 2026", &["Documents", "Desktop", "Pictures", "Music", "Projects", "Videos"]), old],
        ..Default::default()
    }]
}

/// "Documents, Pictures and 4 more folders"
fn folder_words(v: &[String]) -> String {
    match v.len() {
        0 => "Settings only".to_string(),
        1 => v[0].clone(),
        n if n > 4 => format!("{} and {} more folders", v[..3].join(", "), n - 3),
        n => format!("{} and {}", v[..n - 1].join(", "), v[n - 1]),
    }
}

/// What comes back, in one line.
fn holds(s: &Someone) -> String {
    let mut more = Vec::new();
    let apps = s.apps.len() + s.other_apps.len() + s.packages.len();
    if s.described && apps > 0 {
        more.push(format!("{apps} app{}", if apps == 1 { "" } else { "s" }));
    }
    if s.look {
        more.push("how the desktop looked".to_string());
    }
    if s.mouse {
        more.push("mouse buttons".to_string());
    }
    let folders = folder_words(&s.folders);
    if more.is_empty() { format!("{folders}.") } else { format!("{folders}. Also {}.", more.join(", ")) }
}

impl App {
    /// The step is there only when it could be of use.
    pub(super) fn bring_offered(&self) -> bool {
        !self.bring.sources.is_empty()
    }

    fn bring_from(&self) -> Option<(&Source, &Someone)> {
        let (uuid, computer, person) = self.bring.pick.as_ref()?;
        let s = self.bring.sources.iter().find(|s| s.uuid == *uuid)?;
        Some((s, s.people.iter().find(|p| p.computer == *computer && p.person == *person)?))
    }

    pub(super) fn bring_pick(&self) -> Option<Pick> {
        self.bring_from().map(|(s, p)| s.pick(p, self.bring.others))
    }

    /// The drive the chosen backup is on: nothing may be installed there.
    pub(super) fn has_the_backup(&self, d: &Drive) -> bool {
        self.bring_from().is_some_and(|(s, _)| s.disk == d.path)
    }

    /// What the list of drives says about one with a backup on it.
    pub(super) fn backup_words(&self, d: &Drive) -> Option<&'static str> {
        if self.has_the_backup(d) {
            return Some("Holds the backup you are bringing back, so it can't be chosen.");
        }
        self.bring.sources.iter().any(|s| s.disk == d.path && !s.people.is_empty()).then_some("Has a Discovery backup on it.")
    }

    pub(super) fn bring_reset(&mut self) {
        if let Some(b) = self.bring.before.take() {
            (self.apps, self.extras, self.parts) = (b.apps, b.extras, b.parts);
            (self.name, self.user, self.user_edited) = (b.name, b.user, b.user_edited);
            (self.host, self.host_edited) = (b.host, b.host_edited);
            self.refresh_code();
        }
        self.bring.pick = None;
        self.bring.size = None;
    }

    pub(super) fn bring_choose(&mut self, s: &Source, p: &Someone) -> Task<Msg> {
        self.bring_reset();
        self.bring.before = Some(Before {
            apps: self.apps.clone(),
            extras: self.extras.clone(),
            parts: self.parts.clone(),
            name: self.name.clone(),
            user: self.user.clone(),
            user_edited: self.user_edited,
            host: self.host.clone(),
            host_edited: self.host_edited,
        });
        self.bring.pick = Some((s.uuid.clone(), p.computer.clone(), p.person.clone()));
        self.bring.others = true;
        self.bring.lock.clear();
        // Fills in the steps that follow; all of it can still be changed there.
        self.apps.extend(p.apps.iter().filter(|a| self.catalog.apps().any(|x| x.id == **a)).cloned());
        for e in &self.catalog.extras {
            let prefix = format!("{}/", e.id);
            let theirs: Vec<String> = p.parts.iter().filter(|k| k.starts_with(&prefix)).cloned().collect();
            if !theirs.is_empty() {
                self.extras.insert(e.id.clone());
                self.parts.retain(|k| !k.starts_with(&prefix));
                self.parts.extend(theirs);
            }
        }
        if self.name.trim().is_empty() && p.name != p.person {
            self.name = p.name.clone();
        }
        if !self.user_edited && crate::backend::valid_username(&p.person) && !probe::username_taken(&p.person, &self.taken) {
            self.user = p.person.clone();
            self.user_edited = true;
        }
        if !self.host_edited && crate::backend::valid_hostname(&p.computer) {
            self.host = p.computer.clone();
            self.host_edited = true;
        }
        self.refresh_code();
        // Never the drive the files come from.
        if self.drive.and_then(|i| self.drives.get(i)).is_some_and(|d| d.path == s.disk) {
            self.drive = None;
            self.mode = None;
        }
        if self.demo {
            self.bring.size = Some(214_000_000_000);
            return Task::none();
        }
        let pick = serde_json::to_string(&s.pick(p, false)).unwrap_or_default();
        ask(vec!["size".into()], Some(pick), Do::Size)
    }

    pub(super) fn bring_do(&mut self, what: Do) -> Task<Msg> {
        match what {
            Do::Drives => {
                if self.bring.looking {
                    self.bring.again = true;
                } else if !self.demo {
                    self.bring.looking = true;
                    return ask(vec!["find".into()], None, Do::Found);
                }
            }
            Do::Found(found) => {
                self.bring.looking = false;
                // An older answer must not change what an installation uses.
                if matches!(self.step, Step::Installing | Step::Done) {
                    return Task::none();
                }
                let more = if std::mem::take(&mut self.bring.again) { self.bring_do(Do::Drives) } else { Task::none() };
                let Ok(found) = found else { return more };
                let known: BTreeSet<&str> = self.bring.sources.iter().flat_map(|s| [s.uuid.as_str(), s.luks_uuid.as_str()]).collect();
                if found.iter().any(|s| !known.contains(s.uuid.as_str())) && self.step != Step::Restore {
                    self.bring.seen = false;
                }
                // A picked backup whose drive was pulled out stays picked: its
                // files come when it is plugged in again.
                let mut keep: Vec<Source> = self.bring_from().map(|(s, _)| s.clone()).into_iter().collect();
                keep.retain(|k| !found.iter().any(|f| f.uuid == k.uuid));
                self.bring.sources = found;
                self.bring.sources.extend(keep);
                if self.step == Step::Restore && !self.bring_offered() {
                    self.step = Step::Region;
                }
                return more;
            }
            Do::Fresh => {
                self.bring_reset();
                self.bring.lock.clear();
                self.bring.error.clear();
            }
            Do::Pick(i, n) => {
                if let Some((s, p)) = self.bring.sources.get(i).and_then(|s| Some((s.clone(), s.people.get(n)?.clone()))) {
                    self.bring.error.clear();
                    return self.bring_choose(&s, &p);
                }
            }
            Do::Lock(id) => {
                self.bring_reset();
                self.bring.lock = id;
                self.bring.pw.clear();
                self.bring.error.clear();
            }
            Do::Pw(p) => self.bring.pw = p,
            Do::Open => {
                if !self.demo && !self.bring.busy && !self.bring.pw.is_empty() {
                    self.bring.busy = true;
                    self.bring.error.clear();
                    let pw = std::mem::take(&mut self.bring.pw);
                    return ask(vec!["open".into(), self.bring.lock.clone()], Some(pw), Do::Opened);
                }
            }
            Do::Opened(r) => {
                self.bring.busy = false;
                match r {
                    Ok(s) => {
                        // Something else may have been picked while it was
                        // being opened: that stays.
                        let meant = self.bring.lock == s.luks_uuid;
                        self.bring.sources.retain(|x| x.luks_uuid != s.luks_uuid);
                        self.bring.sources.insert(0, s.clone());
                        if !meant {
                            return Task::none();
                        }
                        self.bring.lock.clear();
                        // One backup on it is surely the one that was meant.
                        if let (1, Some(p)) = (s.people.len(), s.people.first()) {
                            return self.bring_choose(&s, &p.clone());
                        }
                    }
                    Err(_) if self.bring.lock.is_empty() => {}
                    Err(why) => self.bring.error = why,
                }
            }
            Do::Others(on) => self.bring.others = on,
            Do::Size(n) => self.bring.size = n.ok().filter(|_| self.bring.pick.is_some()),
            Do::Later => {
                self.bring.later = true;
                if !self.demo {
                    return ask::<bool>(vec!["later".into()], None, |_| Do::Pw(String::new()));
                }
            }
        }
        Task::none()
    }

    /// A locked drive was picked but not opened: going on would leave the
    /// files behind without a word.
    pub(super) fn bring_waits(&self) -> bool {
        !self.bring.lock.is_empty()
    }

    pub(super) fn bring_unopened(&mut self) {
        if !self.bring.busy {
            self.bring.error = "Open the drive with its password first, or pick Start fresh.".into();
        }
    }

    /// Lock what was unlocked here, as the window closes.
    pub(super) fn bring_close(&self) {
        if !self.demo && self.bring.sources.iter().any(|s| !s.luks_uuid.is_empty() && !s.locked) {
            let _ = repair::ask::<bool>("--restore", &["close"], None);
        }
    }

    /// Forward or back, past the step when there is nothing for it.
    pub(super) fn turn(&mut self, by: isize) {
        self.step = self.step.shift(by);
        if self.step == Step::Restore && !self.bring_offered() {
            self.step = self.step.shift(by);
        }
        if self.step == Step::Restore {
            self.bring.seen = true;
        }
    }

    /// A drive that was plugged in after the step had gone by.
    pub(super) fn bring_strip(&self) -> Option<Element<'_, Msg>> {
        let late = !self.bring.seen && matches!(self.step, Step::Region | Step::Drive | Step::Account | Step::Extras | Step::Apps | Step::Review);
        if !late || self.bring.pick.is_some() || !self.bring.sources.iter().any(|s| !s.people.is_empty()) {
            return None;
        }
        Some(
            container(
                row![
                    text("A drive with a Discovery backup is plugged in.").size(14.5),
                    button(text("Bring your files back").size(14.5)).padding(0).style(style::link).on_press(Msg::Goto(Step::Restore))
                ]
                .spacing(10)
                .wrap(),
            )
            .padding([10, 14])
            .width(Length::Fill)
            .style(style::note)
            .into(),
        )
    }

    pub(super) fn bring_step(&self) -> Element<'_, Msg> {
        let b = &self.bring;
        let choice = |on: bool, title: String, body: String, msg: Do| {
            button(column![text(title).font(DISPLAY).size(17), text(body).size(14).color(TEXT2)].spacing(3))
                .padding([14, 20])
                .width(Length::Fill)
                .style(style::row_card(on))
                .on_press(Msg::Bring(msg))
        };
        let mut list = Column::new().spacing(10);
        list = list.push(choice(b.pick.is_none() && b.lock.is_empty(), "Start fresh".into(), "A new computer with nothing on it yet.".into(), Do::Fresh));
        for (i, s) in b.sources.iter().enumerate() {
            if s.locked {
                let on = b.lock == s.luks_uuid;
                let body = "This drive is locked. If your backup is on it, open it with its password.";
                list = list.push(choice(on, s.name.clone(), body.into(), Do::Lock(s.luks_uuid.clone())));
                if on {
                    list = list.push(self.bring_lock());
                }
                continue;
            }
            for (n, p) in s.people.iter().enumerate() {
                let on = self.bring_from().is_some_and(|(x, y)| x.uuid == s.uuid && y.computer == p.computer && y.person == p.person);
                let title = format!("{}, from {}", p.name, p.computer);
                let when = if p.when.is_empty() { String::new() } else { format!("Backed up on {}. ", p.when) };
                list = list.push(choice(on, title, format!("{when}{}", holds(p)), Do::Pick(i, n)));
                if on {
                    list = list.push(self.bring_chosen(p));
                }
            }
        }
        if !b.error.is_empty() && b.lock.is_empty() {
            list = list.push(container(text(&b.error).size(14.5)).padding(12).width(Length::Fill).style(style::warn));
        }
        let found = if b.sources.iter().any(|s| !s.people.is_empty()) { "A backup drive is plugged in." } else { "A drive that may hold your backup is plugged in." };
        let mut col = column![
            h1("Bring your files back?"),
            lede(format!("{found} This computer can start with the files and apps from your last one.")),
            list,
        ]
        .spacing(14);
        if b.pick.is_some() {
            col = col.push(small("The backup is only read, never changed. Leave its drive plugged in: the files are copied at the end of the installation.", MUTED));
        }
        col.into()
    }

    fn bring_lock(&self) -> Element<'_, Msg> {
        let b = &self.bring;
        let mut go = button(style::label(if b.busy { "Opening\u{2026}" } else { "Open" }, 14.5)).padding([12, 24]).height(48).style(style::primary);
        if !b.busy && !b.pw.is_empty() {
            go = go.on_press(Msg::Bring(Do::Open));
        }
        let pw = text_input("The drive's password", &b.pw).on_input(|t| Msg::Bring(Do::Pw(t))).on_submit(Msg::Bring(Do::Open)).secure(true).padding(11).size(15).style(style::input);
        let mut col = column![Row::new().spacing(12).align_y(Alignment::Center).push(pw).push(go)].spacing(8);
        if !b.error.is_empty() {
            col = col.push(container(text(&b.error).size(14.5)).padding(12).width(Length::Fill).style(style::warn));
        }
        let layout = self.layout.as_ref().map(|k| k.name.as_str()).unwrap_or("English (US)");
        col = col.push(small(format!("Typing uses the keyboard you picked: {layout}."), MUTED));
        container(col).padding(16).width(Length::Fill).style(style::inset).into()
    }

    /// Under the chosen backup: how much it is, and what comes along.
    fn bring_chosen<'a>(&'a self, p: &'a Someone) -> Element<'a, Msg> {
        let mut col = Column::new().spacing(10);
        let much = match self.bring.size {
            Some(n) => format!("{} of files. ", discovery_core::util::human_size(n)),
            None => String::new(),
        };
        let then = if p.described {
            "Its apps and settings are already filled in on the next pages. You can still change them."
        } else {
            "This backup is from an older DiscoveryOS that kept no list of apps, so you pick those yourself."
        };
        col = col.push(text(format!("{much}{then}")).size(14.5));
        let names: Vec<&str> = p.other_apps.iter().map(|x| x.1.as_str()).chain(p.packages.iter().map(|s| s.as_str())).collect();
        if !names.is_empty() {
            let shown = names.iter().take(8).copied().collect::<Vec<_>>().join(", ");
            let shown = if names.len() > 8 { format!("{shown} and {} more", names.len() - 8) } else { shown };
            col = col.push(
                row![
                    column![text("The other apps you had added").font(BOLD).size(14.5), text(shown).size(14).color(TEXT2)].spacing(2).width(Length::Fill),
                    keys::press(toggler(self.bring.others).on_toggle(|on| Msg::Bring(Do::Others(on))).size(24).style(style::switch))
                ]
                .spacing(16)
                .align_y(Alignment::Center),
            );
        }
        container(col).padding(16).width(Length::Fill).style(style::inset).into()
    }

    /// For the last look before installing.
    pub(super) fn bring_review(&self) -> Option<String> {
        let (s, p) = self.bring_from()?;
        let size = self.bring.size.map(|n| format!(", {}", discovery_core::util::human_size(n))).unwrap_or_default();
        Some(format!("{}\u{2019}s files from {} ({}{size}), on {}. Leave that drive plugged in.", p.name, p.computer, p.when, s.name))
    }

    /// Under the ring while files come back: DiscoveryOS itself is ready.
    pub(super) fn bring_progress(&self) -> Option<Element<'_, Msg>> {
        if !self.stage.starts_with("Bringing back") {
            return None;
        }
        let words = text("DiscoveryOS is installed. Your files can also finish after the restart, while you use the computer.").size(14.5).color(TEXT2);
        let link: Element<'_, Msg> = if self.bring.later {
            text("Stopping here\u{2026}").size(14.5).color(soft()).into()
        } else {
            button(text("Finish this after restarting").size(14.5)).padding(0).style(style::link).on_press(Msg::Bring(Do::Later)).into()
        };
        Some(column![words, link].spacing(6).into())
    }

    /// On the last page: where the files are.
    pub(super) fn bring_done(&self) -> Option<String> {
        let (s, _) = self.bring_from()?;
        Some(match self.bring.back {
            Back::All if self.bring.left.is_empty() => "Your files are back.".to_string(),
            Back::All => format!("Your files are back, except {}, which stayed on {}.", self.bring.left, s.name),
            Back::Later => format!("Leave {} plugged in. The rest of your files comes back by itself after the restart.", s.name),
            Back::Unplugged => format!("{} was unplugged. Plug it in again after the restart and the rest of your files comes back by itself.", s.name),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks;
    use iced::Size;

    fn app(locked: bool) -> App {
        let mut a = App::new();
        a.demo = true;
        a.drives = probe::demo_drives();
        a.bring.sources = demo_sources(locked);
        a
    }

    #[test]
    fn the_step_is_only_there_with_a_backup() {
        let mut a = App::new();
        a.demo = true;
        a.step = Step::Keyboard;
        a.turn(1);
        assert_eq!(a.step, Step::Region);
        a.turn(-1);
        assert_eq!(a.step, Step::Keyboard);
        let mut a = app(false);
        a.step = Step::Keyboard;
        a.turn(1);
        assert_eq!(a.step, Step::Restore);
        assert!(a.config().restore.is_none(), "nothing comes back unless it is chosen");
    }

    #[test]
    fn a_picked_backup_fills_in_the_rest_and_keeps_its_drive_safe() {
        let mut a = app(false);
        let was = (a.apps.clone(), a.parts.clone());
        a.drive = Some(1);
        let _ = a.update(Msg::Bring(Do::Pick(0, 0)));
        assert_eq!((a.user.as_str(), a.host.as_str(), a.name.as_str()), ("sam", "study", "Sam Rivera"));
        assert!(a.apps.contains("signal") && a.extras.contains("games"));
        assert!(a.drive.is_none(), "the backup's own drive stayed picked");
        let _ = a.update(Msg::Drive(1));
        assert!(a.drive.is_none());
        let _ = a.update(Msg::Drive(0));
        assert_eq!(a.drive, Some(0));
        let p = a.config().restore.unwrap();
        assert!(p.valid() && p.other_apps.len() == 2 && p.packages == ["htop"]);
        let _ = a.update(Msg::Bring(Do::Others(false)));
        assert!(a.config().restore.unwrap().other_apps.is_empty());
        // Second thoughts: all as it was.
        let _ = a.update(Msg::Bring(Do::Fresh));
        assert!(a.config().restore.is_none());
        assert_eq!((a.apps.clone(), a.parts.clone(), a.user.as_str()), (was.0, was.1, ""));
    }

    #[test]
    fn a_locked_drive_is_not_passed_by_without_a_word() {
        let mut a = app(true);
        a.step = Step::Restore;
        let _ = a.update(Msg::Bring(Do::Lock("demo-lock".into())));
        let _ = a.update(Msg::Next);
        assert!(a.step == Step::Restore && !a.bring.error.is_empty());
        let _ = a.update(Msg::Bring(Do::Fresh));
        let _ = a.update(Msg::Next);
        assert_eq!(a.step, Step::Region);
    }

    #[test]
    fn a_name_that_is_typed_wins() {
        let mut a = app(false);
        let _ = a.update(Msg::Name("Robin".into()));
        let _ = a.update(Msg::User("robin".into()));
        let _ = a.update(Msg::Bring(Do::Pick(0, 0)));
        assert_eq!((a.name.as_str(), a.user.as_str()), ("Robin", "robin"));
    }

    #[test]
    fn a_drive_that_comes_during_a_look_is_looked_at_too() {
        let mut a = app(false);
        a.demo = false;
        let _ = a.update(Msg::Bring(Do::Drives));
        // The second part of the same drive shows up a moment later.
        let _ = a.update(Msg::Bring(Do::Drives));
        let _ = a.update(Msg::Bring(Do::Found(Ok(Vec::new()))));
        assert!(a.bring.looking, "nothing would look at it any more");
        let _ = a.update(Msg::Bring(Do::Found(Ok(demo_sources(false)))));
        assert!(!a.bring.looking && a.bring_offered());
    }

    #[test]
    fn a_pulled_out_drive_keeps_the_pick() {
        let mut a = app(false);
        let _ = a.update(Msg::Bring(Do::Pick(0, 0)));
        let _ = a.update(Msg::Bring(Do::Found(Ok(Vec::new()))));
        assert!(a.config().restore.is_some());
        let mut a = app(false);
        a.step = Step::Restore;
        let _ = a.update(Msg::Bring(Do::Found(Ok(Vec::new()))));
        assert_eq!(a.step, Step::Region);
    }

    #[test]
    fn it_looks_right_at_every_size() {
        let mut out = Vec::new();
        let views: [(&str, bool, fn(&mut App)); 8] = [
            ("found", false, |_| ()),
            ("picked", false, |a| drop(a.update(Msg::Bring(Do::Pick(0, 0))))),
            ("older", false, |a| drop(a.update(Msg::Bring(Do::Pick(0, 1))))),
            ("locked", true, |a| {
                a.bring.lock = "demo-lock".into();
                a.bring.error = "That password did not open it. Try again.".into();
            }),
            ("drive", false, |a| {
                drop(a.update(Msg::Bring(Do::Pick(0, 0))));
                a.step = Step::Drive;
            }),
            ("late", false, |a| a.step = Step::Account),
            ("installing", false, |a| {
                drop(a.update(Msg::Bring(Do::Pick(0, 0))));
                a.step = Step::Installing;
                a.progress = 72.0;
                a.stage = "Bringing back your files".into();
            }),
            ("done", false, |a| {
                drop(a.update(Msg::Bring(Do::Pick(0, 0))));
                a.step = Step::Done;
                (a.bring.back, a.bring.left) = (Back::All, "Videos and Projects".into());
            }),
        ];
        for (name, locked, set) in views {
            for (x, y) in [(1366.0, 700.0), (683.0, 1100.0), (400.0, 1100.0)] {
                let mut a = app(locked);
                a.narrow = x < 680.0;
                a.step = Step::Restore;
                set(&mut a);
                out.extend(looks::faults(&format!("Installer bring back {name}"), Size::new(x, y), a.view()));
            }
        }
        looks::none(out);
    }
}
