//! Settings › Forge: the apps it made, what can be fetched for it, the
//! person's own code from GitHub, and the keys of their phone apps.

use super::*;
use cosmic::iced::widget::{column, row};
use discovery_core::localai_build as build;
use discovery_core::localai_code as code;

#[derive(Default)]
pub struct Forge {
    pub apps: Vec<build::Project>,
    /// The app whose undo points are open.
    pub open: Option<String>,
    pub points: Vec<build::Point>,
    pub settings: code::Settings,
    /// Apps whose code is here, and how many files were changed here.
    pub here: Vec<(String, usize)>,
    pub phone: Vec<code::PhoneApp>,
    pub signed_in: bool,
    /// The extra that says more about itself.
    pub kit: Option<&'static str>,
    /// Saving now: what it's at, and what stops it.
    pub saving: Option<(String, Arc<AtomicBool>)>,
    /// An app is being put back to an undo point, which builds it anew.
    pub going_back: bool,
    /// What came of it the last time.
    pub went: Vec<(String, code::Went)>,
    pub error: Option<String>,
    /// The key file picked for an app, waiting for its password.
    pub key: Option<(String, PathBuf, String)>,
    pub key_error: Option<String>,
    /// The code GitHub shows while signing in.
    pub sign_in: Option<String>,
}

#[derive(Debug, Clone)]
pub enum ForgeMsg {
    Read(Box<Seen>),
    Open(String),
    Points(String),
    Back(String, u32),
    WentBack(Result<String, String>),
    Delete(String),
    Kit(&'static str),
    Deleted(String, Result<(), String>),
    Name(String),
    Folder,
    FolderPicked(Option<PathBuf>),
    Save,
    At(String),
    Saved(Result<Vec<(String, code::Went)>, String>),
    Stop,
    ShowFolder,
    KeyPick(String),
    KeyPicked(String, Option<PathBuf>),
    KeyWord(String),
    KeyGive,
    KeyGiven(Result<String, String>),
    KeyCancel,
    KeyForget(String),
    SignIn,
    SignCode(String),
    SignedIn(bool),
}

/// What the page is drawn from, read away from the window.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    apps: Vec<build::Project>,
    settings: code::Settings,
    here: Vec<(String, usize)>,
    phone: Vec<code::PhoneApp>,
    signed_in: bool,
}

fn see(home: &Path) -> Seen {
    Seen {
        apps: build::projects(home).into_iter().filter(|p| !p.waiting()).collect(),
        settings: code::settings(home),
        here: code::here(home).into_iter().map(|n| { let c = code::changed(home, &n).len(); (n, c) }).collect(),
        phone: code::phone_apps(home),
        signed_in: code::token().is_some(),
    }
}

fn aside<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static, m: impl Fn(Option<T>) -> ForgeMsg + Send + 'static) -> Task<Msg> {
    Task::perform(async move { std::thread::spawn(f).join().ok() }, move |t| Msg::Forge(m(t)))
}

/// GitHub's own program signs in: it shows a code, the browser opens, and it
/// waits until the person has typed the code there.
fn sign_in(tx: &iced::futures::channel::mpsc::UnboundedSender<ForgeMsg>) -> bool {
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    let Ok(mut c) = Command::new("gh").args(["auth", "login", "--hostname", "github.com", "--git-protocol", "https", "--skip-ssh-key", "--web"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn() else { return false };
    if let Some(e) = c.stderr.take() {
        for l in std::io::BufReader::new(e).lines().map_while(Result::ok) {
            if let Some(w) = l.split_whitespace().find(|w| w.len() == 9 && w.as_bytes()[4] == b'-' && w.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')) {
                let _ = tx.unbounded_send(ForgeMsg::SignCode(w.to_string()));
                discovery_core::util::let_go(Command::new("xdg-open").arg("https://github.com/login/device").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()));
            }
        }
    }
    c.wait().is_ok_and(|s| s.success())
}

impl Forge {
    /// Work that is finished without the window too.
    pub fn busy(&self) -> bool {
        self.saving.is_some() || self.going_back
    }
}

impl App {
    pub(super) fn read_forge(&self) -> Task<Msg> {
        if cfg!(test) {
            return Task::none();
        }
        let h = self.home.clone();
        aside(move || see(&h), |s| ForgeMsg::Read(Box::new(s.unwrap_or_default())))
    }

    pub(super) fn update_forge(&mut self, m: ForgeMsg) -> Task<Msg> {
        let h = self.home.clone();
        match m {
            ForgeMsg::Read(s) => {
                let s = *s;
                (self.forge.apps, self.forge.here, self.forge.phone, self.forge.signed_in) = (s.apps, s.here, s.phone, s.signed_in);
                // A name being typed isn't lost to a slow read.
                if self.forge.settings.github.is_empty() || !s.settings.github.is_empty() {
                    self.forge.settings = s.settings;
                }
            }
            ForgeMsg::Open(id) => {
                if let Some(p) = self.forge.apps.iter().find(|p| p.id == id) {
                    return Task::done(Msg::OpenFile(p.made.clone()));
                }
            }
            ForgeMsg::Points(id) => {
                if self.forge.open.as_ref() == Some(&id) {
                    self.forge.open = None;
                } else {
                    self.forge.points = build::points(&h, &id);
                    self.forge.open = Some(id);
                }
            }
            ForgeMsg::Back(..) if self.forge.going_back => {}
            ForgeMsg::Back(id, n) => {
                self.forge.going_back = true;
                return aside(move || build::back_to(&h, &id, n), |r| ForgeMsg::WentBack(r.unwrap_or_else(|| Err("That didn't work.".into()))));
            }
            ForgeMsg::WentBack(r) => {
                self.forge.going_back = false;
                self.notice = Some(r.unwrap_or_else(|e| e));
                if let Some(id) = &self.forge.open {
                    self.forge.points = build::points(&h, id);
                }
                return self.read_forge();
            }
            // Away from the window: what was compiled for it can be gigabytes.
            ForgeMsg::Delete(id) => {
                let of = id.clone();
                return aside(move || build::delete(&h, &id), move |r| ForgeMsg::Deleted(of.clone(), r.unwrap_or_else(|| Err("That didn't work.".into()))));
            }
            ForgeMsg::Deleted(id, r) => {
                match r {
                    Ok(()) => {
                        self.forge.open = None;
                        self.forge.apps.retain(|p| p.id != id);
                    }
                    Err(e) => self.notice = Some(e),
                }
                return self.read_forge();
            }
            ForgeMsg::Kit(k) => self.forge.kit = (self.forge.kit != Some(k)).then_some(k),
            ForgeMsg::Name(n) => self.forge.settings.github = n,
            ForgeMsg::Folder => {
                let at = code::dir(&h);
                return Task::perform(async move { rfd::AsyncFileDialog::new().set_title("A folder for your apps' code").set_directory(if at.is_dir() { at } else { home() }).pick_folder().await.map(|f| f.path().to_path_buf()) }, |p| Msg::Forge(ForgeMsg::FolderPicked(p)));
            }
            ForgeMsg::FolderPicked(p) => {
                if let Some(p) = p {
                    let (old, had) = (code::dir(&h), code::here(&h).len());
                    let new = code::in_folder(&p);
                    self.forge.settings.folder = new.display().to_string();
                    self.forge.error = code::keep_settings(&h, &self.forge.settings).err();
                    if self.forge.error.is_none() && had > 0 && new != old {
                        self.notice = Some(format!("What's saved from now on goes to {}. The code that was here stays in {}: move it over yourself if you changed something in it.", new.display(), old.display()));
                    }
                    return self.read_forge();
                }
            }
            ForgeMsg::Save => {
                if self.forge.saving.is_some() {
                    return Task::none();
                }
                match code::github_name(&self.forge.settings.github) {
                    Some(n) => self.forge.settings.github = n,
                    None if self.forge.signed_in => self.forge.settings.github.clear(),
                    None => {
                        self.forge.error = Some("Type your GitHub name first. It's in the address of your page there: github.com/NAME.".into());
                        return Task::none();
                    }
                }
                if let Err(e) = code::keep_settings(&h, &self.forge.settings) {
                    self.forge.error = Some(e);
                    return Task::none();
                }
                let stop = Arc::new(AtomicBool::new(false));
                self.forge.saving = Some(("Asking GitHub which apps there are\u{2026}".into(), stop.clone()));
                (self.forge.error, self.forge.went) = (None, Vec::new());
                let skip = self.forge.settings.skip.clone();
                let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                if !cfg!(test) {
                    std::thread::spawn(move || {
                        let r = caught(|| code::list(&h, &stop).map(|l| {
                            let l: Vec<code::Listed> = l.into_iter().filter(|x| !skip.contains(&x.name)).collect();
                            code::save_all(&h, &l, &stop, &mut |i, n| {
                                let _ = tx.unbounded_send(ForgeMsg::At(format!("{} of {}: {n}", i + 1, l.len())));
                            })
                        })).unwrap_or_else(|| Err(TRIPPED.into()));
                        let _ = tx.unbounded_send(ForgeMsg::Saved(r));
                    });
                }
                return Task::run(rx, Msg::Forge);
            }
            ForgeMsg::At(w) => {
                if let Some(s) = &mut self.forge.saving {
                    s.0 = w;
                }
            }
            ForgeMsg::Saved(r) => {
                self.forge.saving = None;
                match r {
                    Ok(v) => self.forge.went = v,
                    Err(e) if e == "stopped" => {}
                    Err(e) => self.forge.error = Some(e),
                }
                return self.read_forge();
            }
            ForgeMsg::Stop => {
                if let Some(s) = &self.forge.saving {
                    s.1.store(true, Ordering::Relaxed);
                }
            }
            ForgeMsg::ShowFolder => return Task::done(Msg::OpenFile(code::dir(&h).display().to_string())),
            ForgeMsg::KeyPick(app) => {
                self.forge.key_error = None;
                return Task::perform(async move { let f = rfd::AsyncFileDialog::new().set_title(format!("The key file of {app}")).set_directory(home()).pick_file().await.map(|f| f.path().to_path_buf()); (app, f) }, |(a, p)| Msg::Forge(ForgeMsg::KeyPicked(a, p)));
            }
            ForgeMsg::KeyPicked(app, p) => {
                if let Some(p) = p {
                    self.forge.key = Some((app, p, String::new()));
                }
            }
            ForgeMsg::KeyWord(w) => {
                if let Some(k) = &mut self.forge.key {
                    k.2 = w;
                }
            }
            ForgeMsg::KeyGive => {
                let Some((name, file, word)) = self.forge.key.clone() else { return Task::none() };
                let Some(app) = self.forge.phone.iter().find(|a| a.name == name).cloned() else { return Task::none() };
                return aside(move || code::give_key(&h, &app, &file, &word).map(|()| app.name), |r| ForgeMsg::KeyGiven(r.unwrap_or_else(|| Err("That didn't work.".into()))));
            }
            ForgeMsg::KeyGiven(r) => match r {
                Ok(n) => {
                    self.forge.key = None;
                    self.forge.key_error = None;
                    self.notice = Some(format!("That's the right key. Updates to {n} made here install over the one on your phone."));
                    return self.read_forge();
                }
                Err(e) => self.forge.key_error = Some(e),
            },
            ForgeMsg::KeyCancel => {
                self.forge.key = None;
                self.forge.key_error = None;
            }
            ForgeMsg::KeyForget(package) => {
                code::forget_key(&h, &package);
                return self.read_forge();
            }
            ForgeMsg::SignIn => {
                if !discovery_core::util::have("gh") {
                    discovery_core::util::let_go(std::process::Command::new("pkexec").args(["/usr/bin/discovery", "ai", "tool-helper", "gh"]));
                    self.notice = Some("GitHub's sign-in program is being added. Press Sign in again in a minute.".into());
                    return Task::none();
                }
                self.forge.sign_in = Some(String::new());
                let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                if !cfg!(test) {
                    std::thread::spawn(move || {
                        let ok = sign_in(&tx);
                        let _ = tx.unbounded_send(ForgeMsg::SignedIn(ok));
                    });
                }
                return Task::run(rx, Msg::Forge);
            }
            ForgeMsg::SignCode(c) => self.forge.sign_in = Some(c),
            ForgeMsg::SignedIn(ok) => {
                self.forge.sign_in = None;
                self.notice = Some(if ok { "You're signed in to GitHub. Save your apps' code again to get the private ones too." } else { "The sign-in didn't finish. Try again whenever you like." }.into());
                return self.read_forge();
            }
        }
        Task::none()
    }

    pub(super) fn forge_part(&self) -> Element<'_, Msg> {
        let f = &self.forge;
        let say = |m: ForgeMsg| Some(Msg::Forge(m));
        let mut c = Column::new().spacing(16);
        const ABOUT: &str = "Ask for an app in any chat. Forge asks a few questions, shows a short plan, then builds and tries it piece by piece. Stop any time and carry on later.";

        // The apps it made.
        let mut rows: Vec<Item<Msg>> = Vec::new();
        if f.apps.is_empty() {
            c = c.push(body(ABOUT));
            rows.push(self.item("None yet", "Say \u{201c}make me an app that tells me which plants to water\u{201d} in a chat.", None));
        }
        for p in &f.apps {
            let made = p.pieces.iter().filter(|x| !matches!(x.state, build::State::Todo | build::State::LeftOut)).count();
            let about = if p.goes_on() { format!("{made} of {} pieces", p.pieces.len()) } else if p.kind.phone() { "For your phone".into() } else { String::new() };
            let mut ends = Vec::new();
            if !p.made.is_empty() && !p.kind.phone() {
                ends.push(btn("Open", say(ForgeMsg::Open(p.id.clone()))));
            }
            ends.push(self.dots(Popup::Built, &p.id, "More"));
            rows.push(Item::Row(self.line(&p.name, about, Tone::Plain, ends)));
            if f.open.as_ref() == Some(&p.id) {
                let mut l = Column::new().spacing(8);
                l = l.push(small(if f.going_back { "Going back. A phone app takes a few minutes." } else if f.points.is_empty() { "None yet: there's one after every piece that works." } else { "The app as it was after each step, the newest first. What you entered in it stays." }));
                for x in f.points.iter().rev().take(20) {
                    l = l.push(ui::beside(self.narrow(), label(&x.words, &discovery_core::util::fmt_time(x.at, "%B %-d, %-I:%M %p", true)), Some(btn("Go back to this", say(ForgeMsg::Back(p.id.clone(), x.n)).filter(|_| !f.going_back)))));
                }
                rows.push(l.into());
            }
        }
        c = c.push(section("Apps it made", rows));

        // What can be fetched for it.
        let kits = vec![
            self.kit_row(discovery_core::localai_kit::KEY, "COSMIC desktop apps", RUST_KIT),
            self.kit_row(discovery_core::localai_kit_android::KEY, "Apps for your phone", ANDROID_KIT),
        ];
        let keys: Vec<&'static str> = [discovery_core::localai_kit::KEY, discovery_core::localai_kit_android::KEY].into_iter().chain(discovery_core::localai_guides::Guide::ALL.map(|g| g.key())).collect();
        let kits: Vec<Item<Msg>> = kits.into_iter().chain(discovery_core::localai_guides::Guide::ALL.map(|g| self.kit_row(g.key(), "Examples to build from", g.about()))).flatten().collect();
        let have = keys.iter().filter(|k| addons::ready(&self.home, k)).count();
        let getting = self.addon.as_ref().is_some_and(|a| keys.contains(&a.0));
        let what = match (have, kits.len().saturating_sub(have)) {
            _ if getting => "Getting one\u{2026}".to_string(),
            (0, n) => format!("None yet, {n} to get"),
            (n, 0) => format!("{n} ready"),
            (n, m) => format!("{n} ready, {m} to get"),
        };
        let mut rows = vec![Item::Row(self.fold_head("kits", "Kits and guides", what))];
        if self.unfolded.contains("kits") {
            rows.push(Item::Row(small(ABOUT).into()));
            rows.extend(kits);
        }
        c = c.push(section("", rows));

        // Their own code.
        let busy = f.saving.is_some();
        // What is waited for, or went wrong, shows by itself.
        let open = self.unfolded.contains("code") || busy || f.error.is_some() || f.sign_in.is_some() || f.key.is_some();
        let what = match (&f.saving, f.here.len()) {
            (Some(_), _) => "Saving\u{2026}".to_string(),
            (_, 0) => String::new(),
            (_, n) => format!("{n} app{} here", if n == 1 { "" } else { "s" }),
        };
        let mut mine: Vec<Item<Msg>> = vec![Item::Row(self.fold_head("code", "Your apps' code from GitHub", what))];
        if !open {
            return c.push(section("", mine)).into();
        }
        let save = if busy { btn("Stop", say(ForgeMsg::Stop)) } else { go("Save my apps' code", say(ForgeMsg::Save)) };
        mine.push(column![
            ui::beside(self.narrow(), label("Save the code of all your apps", "Brings them here from GitHub, so Forge can change them without internet. Nothing is sent to GitHub, and your changes here are never written over."), Some(save)),
            row![body("GitHub name"), ui::named("github", field("Like octocat", &f.settings.github).on_input(|t| Msg::Forge(ForgeMsg::Name(t))).on_submit(|_| Msg::Forge(ForgeMsg::Save)))].spacing(10).align_y(Alignment::Center),
        ].spacing(12).into());
        if let Some((w, _)) = &f.saving {
            mine.push(column![small(w.clone())].into());
        }
        if let Some(e) = &f.error {
            mine.push(column![body(e.clone()).tone(Tone::Warn)].into());
        }
        for (n, w) in &f.went {
            let (what, tone) = match w {
                code::Went::Same => continue,
                code::Went::New => ("Saved".to_string(), Tone::Good),
                code::Went::Updated => ("The newest is here now".into(), Tone::Good),
                code::Went::Beside(b) => (format!("You changed it here, so yours stays. The newer one from GitHub is beside it: {b}"), Tone::Accent),
                code::Went::Failed(e) => (e.clone(), Tone::Warn),
            };
            mine.push(column![bold(n.clone()), small(what).tone(tone)].spacing(2).into());
        }
        if !f.here.is_empty() {
            let changed: Vec<String> = f.here.iter().filter(|x| x.1 > 0).map(|x| x.0.clone()).collect();
            let what = if changed.is_empty() { "None of them were changed here".to_string() } else { format!("Changed here: {}", changed.join(", ")) };
            mine.push(self.item(if f.here.len() == 1 { "1 app is here".to_string() } else { format!("{} apps are here", f.here.len()) }, what, Some(btn("Open the folder", say(ForgeMsg::ShowFolder)))));
        }
        mine.push(self.item("Where it's kept", code::dir(&self.home).display().to_string(), Some(btn("Change\u{2026}", (!busy).then_some(Msg::Forge(ForgeMsg::Folder))))));
        let (what, right) = match (&f.sign_in, f.signed_in) {
            (Some(w), _) if w.is_empty() => ("Asking GitHub for a code\u{2026}".to_string(), None),
            (Some(w), _) => (format!("Type this code on the page that opened: {w}"), None),
            (None, true) => ("You're signed in, so they're saved too".into(), None),
            (None, false) => ("Only if you have any: they need you to sign in to GitHub once".into(), Some(btn("Sign in", say(ForgeMsg::SignIn)))),
        };
        mine.push(self.item("Private apps", what, right));
        c = c.push(section("", mine));

        // The keys.
        if !f.phone.is_empty() {
            let mut keys: Vec<Item<Msg>> = Vec::new();
            keys.push(column![small("A phone only takes an update signed with the app's own key. Pick each key file once (it usually ends in .p12). No model or app can read it.")].into());
            for a in &f.phone {
                let right: Element<Msg> = if a.has_key {
                    row![body("Ready").tone(Tone::Good), btn("Remove", Some(sure(&format!("Remove the key of {}?", a.name), "Updates made here can't go over the app on your phone until you add it again. Your own key file isn't touched.", "Remove", Msg::Forge(ForgeMsg::KeyForget(a.package.clone())))))].spacing(10).align_y(Alignment::Center).into()
                } else {
                    btn("Add its key\u{2026}", say(ForgeMsg::KeyPick(a.name.clone())))
                };
                keys.push(self.item(&a.name, if a.has_key { "Updates made here install over the one on your phone" } else { "No key here: an update made here only installs as a new app beside it" }, Some(right)));
                if let Some((_, file, word)) = f.key.as_ref().filter(|k| k.0 == a.name) {
                    let mut l = Column::new().spacing(8);
                    l = l.push(small(format!("The password of {}. It isn't kept.", file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())));
                    l = l.push(row![ui::named("key-word", field("Password", word).password().on_input(|t| Msg::Forge(ForgeMsg::KeyWord(t))).on_submit(|_| Msg::Forge(ForgeMsg::KeyGive))), btn("Cancel", say(ForgeMsg::KeyCancel)), go("Add", (!word.is_empty()).then_some(Msg::Forge(ForgeMsg::KeyGive)))].spacing(8).align_y(Alignment::Center));
                    if let Some(e) = &f.key_error {
                        l = l.push(body(e.clone()).tone(Tone::Warn));
                    }
                    keys.push(l.into());
                }
            }
            c = c.push(section("Keys of your phone apps", keys));
        }
        c.into()
    }
}

const RUST_KIT: &str = "Builds COSMIC desktop apps in Rust without internet: the compiler, its manuals and 27 crates. Other crates need it.";
const ANDROID_KIT: &str = "Builds Android apps in Java without internet: makes new ones, changes yours, and shows them without a phone.";
