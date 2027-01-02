//! What Ground Control knows and does: its pages, everything a button can
//! ask for, and what comes of it. How it looks is in pages.rs.

use crate::ui::{self, El};
use cosmic::app::{Core, CosmicFlags};
use cosmic::dbus_activation::{Details, Message};
use cosmic::iced::clipboard;
use cosmic::iced::futures::channel::{mpsc, oneshot};
use cosmic::iced::futures::{SinkExt, StreamExt};
use cosmic::iced::widget::operation;
use cosmic::iced::widget::scrollable::RelativeOffset;
use cosmic::iced::{self, keyboard, window, Size, Subscription, Task};
use cosmic::widget::{self, nav_bar, Id};
use discovery_core::deploy::{self, State};
use discovery_core::health::{self, Level, Report};
use discovery_core::layout::Layout;
use discovery_core::mouse::{self, Action as MouseAction, Model as MouseModel};
use discovery_core::release::Release;
use discovery_core::{claude, policy, secure, unlock, util};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

mod job;
/// Local AI's: a page follows Tab, arrows go through an open menu.
#[path = "../../local-ai/src/app/keys.rs"]
mod keys;
#[cfg(test)]
mod looks;
mod pages;
use job::{Job, JobMsg};

pub const APP_ID: &str = "org.discoveryos.Welcome";
const REMOTE_HELP: &str = "com.rustdesk.RustDesk";
const DISCOVERY: &str = "/usr/bin/discovery";
const INSTALLER: &str = "/usr/bin/discovery-installer";
const GUIDE: &str = "/usr/share/doc/discovery/guide.html";
const OPEN_ASSISTANT: &str = "/usr/lib/discovery/bin/open-assistant";
const WEEKLY_TIMER: &str = "discovery-auto-update.timer";
/// The scroll area every page is shown in.
static PAGE_SCROLL: LazyLock<Id> = LazyLock::new(|| Id::new("page"));

/// Do something slow (another program, the disk, the internet) on a thread
/// of its own, and say how it went. A thread and not the async runtime's
/// pool: closing the window must never wait for one of these.
fn work<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static, done: impl Fn(T) -> Msg + Send + 'static) -> Task<Msg> {
    Task::future(async move {
        let (tx, rx) = oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.await.ok()
    })
    .and_then(move |t| Task::done(done(t)))
}

/// To the top of the page.
fn to_top() -> Task<Msg> {
    operation::snap_to(PAGE_SCROLL.clone(), RelativeOffset::START)
}

/// The pages, in the side bar's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Home,
    Updates,
    Settings,
    Tools,
    Personal,
    Boxes,
    Ai,
    Apps,
    Android,
    Backup,
    Help,
    Guide,
}

/// Settings › Microphone (5.108): which microphone apps hear, and a test
/// of every microphone at once (5.109).
#[derive(Default)]
struct MicUi {
    open: bool,
    state: Option<discovery_core::mic::State>,
    testing: bool,
    /// The microphones being tested (or last tested), by name, in order.
    tested: Vec<String>,
    /// Each one's level now, and its loudest so far in this test, 0 to 1.
    level: Vec<f32>,
    peak: Vec<f32>,
    /// What each one heard, once the test is over.
    heard: Vec<(discovery_core::mic::Heard, f32)>,
    /// What the last change said, and whether it worked.
    note: Option<(String, bool)>,
}

impl MicUi {
    fn read(&mut self) {
        self.state = discovery_core::mic::state();
    }
}

/// Settings › TV hotspot (5.168): this computer's own Wi-Fi, for watching
/// Jellyfin on a TV without a router. Everett picked one switch (Dec 30 2026).
#[derive(Default)]
struct TvUi {
    open: bool,
    state: Option<discovery_core::tv::State>,
    /// Switching it on or off now.
    busy: Option<&'static str>,
    reading: bool,
    fault: Option<String>,
    /// The code for phones is shown, and what it was drawn from.
    show_code: bool,
    code: Option<(String, widget::svg::Handle)>,
    /// What else runs here, for the hotspot's start page (5.170); looked for
    /// when this is unfolded, and again when asked.
    services: Option<Vec<discovery_core::tv_services::Service>>,
    looking: bool,
    /// The one being switched on or off, by its port.
    setting: Option<u16>,
}

impl TvUi {
    fn take(&mut self, s: discovery_core::tv::State) {
        let text = s.hotspot.as_ref().map(discovery_core::tv::code).unwrap_or_default();
        if self.code.as_ref().map(|(t, _)| t.as_str()) != Some(text.as_str()) {
            self.code = discovery_core::qr::encode(&text).filter(|_| !text.is_empty()).map(|q| (text, widget::svg::Handle::from_memory(q.svg().into_bytes())));
        }
        self.state = Some(s);
    }
}

/// The side bar: page, name, icon, and whether a line goes above it.
const NAV: &[(Page, &str, &str, bool)] = &[
    (Page::Home, "Home", "user-home-symbolic", false),
    (Page::Updates, "Updates", "preferences-updates-and-recovery-symbolic", false),
    (Page::Tools, "Fix a problem", "applications-utilities-symbolic", false),
    (Page::Personal, "Personalization", "preferences-appearance-symbolic", false),
    (Page::Settings, "Settings", "preferences-system-symbolic", false),
    (Page::Apps, "Your apps", "preferences-applications-symbolic", true),
    (Page::Ai, "AI helpers", "chat-symbolic", false),
    (Page::Backup, "Back up your files", "document-open-recent-symbolic", false),
    (Page::Help, "Help and guide", "system-users-symbolic", false),
];

/// The page another one is reached from, for those not in the list at the side.
fn inside(p: Page) -> Option<Page> {
    match p {
        Page::Android | Page::Boxes => Some(Page::Apps),
        Page::Guide => Some(Page::Help),
        _ => None,
    }
}

/// A page's name in the list at the side.
fn page_name(p: Page) -> &'static str {
    NAV.iter().find(|n| n.0 == p).map_or("", |n| n.1)
}

/// Below this width a row's buttons go under its words.
const NARROW: f32 = 640.0;

/// Folders offered with one click; any other can be typed.
const AI_FOLDERS: [&str; 5] = ["Documents", "Pictures", "Music", "Desktop", "Downloads"];
/// Pictures of the mice, numbered like the buttons (Settings › Mouse buttons).
const MICE_PICTURES: &str = "/usr/share/discovery/mice";
/// Still pictures of each unlock screen design.
const PREVIEWS: &str = "/usr/share/discovery/unlock-previews";
/// Small pictures of COSMIC's own app icons, for the icon choice.
const COSMIC_PREVIEWS: &str = "/usr/share/discovery/icon-previews/cosmic";
/// Plays a design for real in a window (its own Plymouth script).
const UNLOCK_PREVIEW: &str = "/usr/lib/discovery/bin/unlock-preview";
const BOX_SCRIPT: &str = "/usr/lib/discovery/bin/box";
/// Ground Control mentions it when boxes take more than this.
const BOXES_BIG: u64 = 15_000_000_000;

/// The dev boxes: (name, days since last used, still made), and the space they use.
#[derive(Debug, Clone, Default)]
pub struct Boxes {
    list: Vec<(String, u64, bool)>,
    bytes: u64,
}

fn read_boxes() -> Boxes {
    let mut b = Boxes::default();
    if let Ok(o) = util::run(&[BOX_SCRIPT, "--list"]) {
        for line in o.out.lines() {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() == 3 {
                b.list.push((f[0].to_string(), f[1].parse().unwrap_or(0), f[2] == "made"));
            }
        }
    }
    if let Some(home) = home() {
        for d in [".local/share/containers", ".local/share/discovery-boxes"] {
            let p = home.join(d);
            if p.exists() {
                if let Ok(o) = util::run(&["du", "-sb", util::path_str(&p)]) {
                    b.bytes += o.out.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
                }
            }
        }
    }
    b
}

/// Fix a problem: (button, name, what it does, discovery command). Each runs
/// in a panel on its page that shows what happened (job.rs).
const TOOL_LIST: &[(&str, &str, &str, &[&str])] = &[
    ("Go back", "Go back a version", "Start the version before this one at the next restart.", &["back"]),
    ("Undo", "Undo last package change", "Return to before the last system program was installed or removed.", &["undo"]),
    ("Repair", "Repair the startup menu", "Put DiscoveryOS back in the computer's startup menu.", &["fix", "boot-entry"]),
    ("Reset", "Reset to how it was installed", "Prepare a version without the packages added since installing. Your files and store apps stay; Go back undoes it.", &["reset"]),
    ("Restart", "Restart into recovery", "Restart once into the recovery menu: go back, undo, check or repair before the desktop starts.", &["recovery", "--restart"]),
    ("Repair", "Repair the app store", "When store apps won't install: check the store's downloaded files, fetch damaged ones again, and retry apps that failed.", &["fix", "app-store"]),
    ("Compare", "Put settings back", "After a change to a system setting went wrong: compare the settings with the last good start and put back all of the differences, or only the ones you pick.", &["undo", "settings"]),
    ("Look", "Free up space", "Clear what is safe to clear: old system versions, downloaded packages, old logs and crash reports. Your files and apps are never touched.", &["space", "free"]),
    ("Choose a drive", "Choose a backup drive", "", &["backup", "choose"]),
    ("Back up now", "Back up now", "", &["backup", "now"]),
    ("Stop", "Stop backing up", "", &["backup", "off"]),
    ("Fix", "Wake from sleep", "When the laptop hangs in sleep and has to be switched off: turn off Discovery's idle power for internal chips and fetch a firmware (BIOS) update. Plug in the charger first.", &["fix", "sleep"]),
];
const TOOL_BACK: usize = 0;
const TOOL_UNDO: usize = 1;
const TOOL_BOOT: usize = 2;
const TOOL_RESET: usize = 3;
const TOOL_RECOVERY: usize = 4;
const TOOL_STORE: usize = 5;
const TOOL_SETTINGS: usize = 6;
const TOOL_SPACE: usize = 7;
const TOOL_BACKUP_CHOOSE: usize = 8;
const TOOL_BACKUP_NOW: usize = 9;
const TOOL_BACKUP_OFF: usize = 10;
const TOOL_SLEEP: usize = 11;

/// The first-run tour: (heading, text). Each has its own drawing in tour_art.rs.
const TOUR: &[(&str, &str)] = &[
    ("Welcome to DiscoveryOS", "A minute's tour of how this computer works. Skip it now and replay it any time from Ground Control."),
    (
        "The panel",
        "The bar at the bottom of the screen holds your apps, the clock, sound, network and battery. Press the Super key and type to find any app, file or setting.",
    ),
    (
        "Tiling",
        "Windows arrange themselves side by side instead of piling up. Drag a window to move it, and use Super with the arrow keys to move between windows. Super + Y turns tiling off and on.",
    ),
    (
        "Getting apps",
        "The COSMIC Store has thousands of apps from Flathub. \"Your apps\" in Ground Control offers the ones picked for DiscoveryOS, the same list as when installing.",
    ),
    (
        "Updates take care of themselves",
        "Each week an update prepares itself in a copy of the system and starts at your next restart, so nothing changes while you work. If one ever gives trouble, the computer goes back by itself. Ground Control's Updates page shows it all.",
    ),
    (
        "Ground Control is here to help",
        "It stays in your apps for as long as you use this computer: whether it is healthy, updates, one-click fixes, the switches and the guide.",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    SignInOnce,
    Hotspot,
    Weekly,
    Fingerprint,
    Pin,
    Scheduler,
    ReadOnly,
    AppArmor,
}

/// What the update run reports, line by line.
#[derive(Debug, Clone)]
pub enum UpdEv {
    Line(String),
    /// The exit code and the last thing it said on stderr.
    End(i32, String),
}

#[derive(Debug, Clone)]
pub enum Msg {
    TourNext,
    TourBack,
    TourTo(usize),
    TourEnd,
    TourAgain,
    Go(Page),
    Focus(bool),
    CloseRequested,
    CheckAgain,
    /// The check when the window opens: it never asks for a password.
    CheckQuietly,
    Checked(Option<Report>),
    CheckFailed(String),
    /// Look at the page again: what it shows is read as it is drawn.
    Look,
    Fix(String),
    Set(Switch, bool),
    UnlockDesign(&'static str),
    UnlockPreview(&'static str),
    PreviewDone(Option<String>),
    Done(Page, Result<String, String>),
    Tool(usize),
    UpdCheck,
    /// Update although Arch's news says a step by hand may be needed.
    UpdAnyway,
    /// Read that news in the browser.
    UpdNews,
    Upd(UpdEv),
    UpdRestart,
    UpdRestarted(bool),
    UpdLater,
    UpdDrop,
    GoBackTo(String),
    Apps,
    Help,
    HelpReady(Result<(), String>),
    Guide,
    Build(usize),
    AtSignIn(bool),
    RollbackKeep,
    RollbackRetry,
    RollbackRetried(Result<String, String>),
    RollbackReport,
    RollbackReported(Result<String, String>),
    BoxesRead(Boxes),
    BoxRemoved(Result<(), String>, Boxes),
    /// A newer DiscoveryOS build on GitHub (or none).
    OnlineChecked(Option<discovery_core::online::Latest>),
    NextWeekly(String),
    BoxOpen(&'static str),
    BoxRemove(String),
    AiFolder(String, bool),
    /// Open the file chooser for a folder to share (false) or never look in (true).
    AiPick(bool),
    AiPicked(bool, Option<PathBuf>),
    ModelsPick,
    ModelsPicked(Option<PathBuf>),
    /// The drives with apps that are plugged in, and whether another drive is
    /// there that could hold some.
    AppDrives(Vec<discovery_core::appdrive::Seen>, bool),
    /// `discovery app-drive`: what to do, the panel's title, and on which drive.
    AppDrive(&'static str, &'static str, String),
    /// Bring a file back: choose a file (false) or a folder (true).
    RestorePick(bool),
    RestorePicked(Option<PathBuf>),
    /// Back up your files › What goes on the drive (5.67).
    BackupFolder(String, bool),
    BackupEverything(bool),
    BackupPick,
    BackupPicked(Option<PathBuf>),
    AiNever(String),
    AiEdit(String, bool),
    AiOpen,
    JobsTick,
    AssistantOpen(&'static str),
    KeyInput(String),
    /// Show or hide the key field under the AI helper tiles.
    KeyOpen(bool),
    KeySave,
    KeyRemove,
    Who(claude::Who),
    LimitInput(String),
    LimitSave,
    AskInput(String),
    AskSend,
    /// The chat page: past chats, a chat, its menu, the model, copying.
    ChatsToggle,
    ChatOpen(String),
    ChatNew,
    ChatCopy,
    ChatForget,
    Pick(ModelPick),
    CopyCmd(usize, usize),
    CopiedClear,
    Answered(Result<(String, String), String>),
    /// Explain this: which item, and what to send.
    Explain(String, String),
    Explained(String, Result<String, String>),
    ExplainClose,
    Icons(String),
    /// One of Moonglass's palettes, for the desktop and these apps (5.115).
    Palette(&'static str),
    /// Add an icon set: a downloaded file (false) or a folder (true).
    IconsAdd(bool),
    IconsAddPicked(Option<PathBuf>),
    IconsAdded(Result<Vec<String>, String>),
    IconsRemove(String),
    /// Open the KDE Store's icon themes in the browser.
    IconsFind,
    /// Fold or unfold: 0 more fixes, 1 every check, 2 versions, 3 the AI
    /// helpers' settings, 5 mouse buttons, 7 app permissions, 8 the
    /// microphone, 9 apps on a drive, 10 the checks that passed, 11 the TV hotspot.
    Fold(u8),
    /// Open or close a line, or the longer words behind its "i", by its key.
    Open(String),
    /// Open or close a row's three dots, by its key; something picked in them.
    Dots(Option<String>),
    /// Tab went on: what it went to, scrolled into sight once it is known.
    Tabbed,
    InSight,
    /// An arrow in an open menu.
    Walk(bool),
    Picked(Box<Msg>),
    /// Settings › Microphone (5.108): listen for a few seconds, each
    /// moment's level, what it heard; unmute or turn up; pick another.
    MicTest,
    MicLevel(usize, f32),
    MicHeard(Vec<(discovery_core::mic::Heard, f32)>),
    MicFix(discovery_core::mic::Problem),
    MicUse(String),
    TvSwitch(bool),
    TvLook,
    TvRead(discovery_core::tv::State),
    TvDone(Result<discovery_core::tv::State, String>),
    TvServices,
    TvFound(Vec<discovery_core::tv_services::Service>),
    TvAllow(u16, bool),
    TvAllowed(Result<(u16, bool), String>),
    TvCode,
    /// Settings › App permissions: allow or not (5.47).
    PermSet(String, discovery_core::perms::Kind, bool),
    /// Open or close an app's folder chooser (5.67).
    PermFolders(String),
    /// What an app may do with some of its folders.
    PermFolder(String, Vec<String>, discovery_core::perms::Mode),
    /// Give an app a folder it did not ask for: the file chooser, then its answer.
    PermAdd(String),
    PermAdded(String, Option<PathBuf>),
    /// Open COSMIC Settings at a page ("wallpaper", "appearance").
    CosmicSettings(&'static str),
    UpgradeNow,
    SecureBoot,
    /// From the command running in a panel (its run, and what it said).
    Job(u32, JobMsg),
    Firmware,
    /// Mouse buttons (Settings): pick a mouse; choose for a button (and a
    /// gesture direction), which saves it; type a key combo; undo the last.
    MouseSel(MouseModel),
    MousePick(&'static str, Option<usize>, MouseChoice),
    MouseCombo(String),
    MouseComboDone,
    MouseSave,
    /// The MX mice are done; what the Pebble did before, when it changes too.
    MouseSaved(Result<String, String>, Option<MouseAction>),
    PebbleSaved(Result<String, String>, MouseAction),
    MouseUndo,
    MouseReconnect,
    MouseReconnected(Result<String, String>),
    /// Settings › System76 Launch keyboard: get or open its configurator.
    LaunchGet,
    AndroidPick,
    AndroidRead(AndroidUi),
    AndroidShow(String, bool),
    AndroidRun(Vec<String>),
    AndroidUser(&'static str, Option<String>),
    AndroidUserDone(Result<String, String>),
    /// Something that can't be taken back: asked first.
    Ask(Sure),
    /// What was said to it: go on, or leave it.
    Asked(bool),
    AndroidPicked(Option<PathBuf>),
    AndroidUnshare(PathBuf),
    LaunchOpen(String),
    BugInput(String),
    BugAi(bool),
    BugSend,
    BugMade(Result<(String, String, String), String>),
    BugOpen,
}

/// One choice in a button's list.
#[derive(Debug, Clone, PartialEq)]
pub enum MouseChoice {
    Default,
    Preset(usize),
    Dictate,
    DictateHold,
    Gestures,
    /// A combo typed earlier, shown as itself.
    Keys(String),
    /// "Another key combo…": shows the box to type one.
    Other,
}

impl std::fmt::Display for MouseChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MouseChoice::Default => write!(f, "As usual"),
            MouseChoice::Preset(i) => write!(f, "{}", mouse::PRESETS[*i].0),
            MouseChoice::Dictate => write!(f, "Dictation, press to start and stop"),
            MouseChoice::DictateHold => write!(f, "Dictation, hold to talk"),
            MouseChoice::Gestures => write!(f, "Gestures: hold and move the mouse"),
            MouseChoice::Keys(k) => write!(f, "{k}"),
            MouseChoice::Other => write!(f, "Another key combo\u{2026}"),
        }
    }
}

impl MouseChoice {
    fn of(a: &MouseAction) -> MouseChoice {
        match a {
            MouseAction::Default => MouseChoice::Default,
            MouseAction::Dictate => MouseChoice::Dictate,
            MouseAction::DictateHold => MouseChoice::DictateHold,
            MouseAction::Gestures(_) => MouseChoice::Gestures,
            MouseAction::Keys(k) => match mouse::PRESETS.iter().position(|p| p.1 == k) {
                Some(i) => MouseChoice::Preset(i),
                None => MouseChoice::Keys(k.clone()),
            },
        }
    }
}

/// Settings › Mouse buttons.
#[derive(Debug, Clone, Default)]
struct MouseUi {
    found: mouse::Found,
    /// As shown (with changes not saved yet), and as last saved.
    conf: mouse::Conf,
    saved: mouse::Conf,
    sel: Option<MouseModel>,
    open: bool,
    /// Typing a key combo for (button, gesture direction).
    typing: Option<(&'static str, Option<usize>)>,
    combo: String,
    busy: bool,
}

impl MouseUi {
    fn read() -> MouseUi {
        let found = mouse::find();
        let now: Vec<MouseModel> = found.mice.iter().map(|(m, _)| *m).collect();
        let conf = home().map(|h| mouse::current(&h, &now)).unwrap_or_default();
        let sel = now.first().copied().or_else(|| conf.mice.keys().next().copied());
        MouseUi { found, saved: conf.clone(), conf, sel, ..MouseUi::default() }
    }
    fn connected(&self, m: MouseModel) -> bool {
        self.found.mice.iter().any(|(x, _)| *x == m)
    }
}

/// Use saved mouse settings for the MX mice (Solaar, no password needed).
fn mouse_apply(conf: mouse::Conf) -> Result<String, String> {
    let h = home().ok_or("Your home folder could not be found.")?;
    mouse::apply_solaar(&h, &conf, &mouse::find()).map_err(|e| sentence_case(&e.0))
}

fn sentence_case(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str() + if s.ends_with(['.', '!', '?']) { "" } else { "." },
        None => String::new(),
    }
}

/// Report a bug (Get help page). Only shown when an AI is set up.
#[derive(Debug, Clone, Default)]
struct BugUi {
    ai: bool,
    input: String,
    no_ai: bool,
    busy: bool,
    /// An app that crashed: the notice about it was pressed (crash.rs).
    crash: Option<discovery_core::crash::Facts>,
    /// Opened for a crash: this comes first on the page, also without an AI.
    first: bool,
    /// The saved file, the write-up and who wrote it; or what went wrong.
    made: Option<Result<(String, String, String), String>>,
    /// Earlier reports: number, title, when, fixed in.
    list: Vec<(u32, String, String, Option<String>)>,
}

impl BugUi {
    fn read() -> BugUi {
        let Some(h) = home() else { return BugUi::default() };
        BugUi {
            ai: claude::ai_set_up(&h),
            list: discovery_core::bug::list(&h).into_iter().map(|r| (r.number, r.title, r.when, r.fixed_in)).collect(),
            ..BugUi::default()
        }
    }

    /// Filled in for the app the notice was about.
    fn for_crash(mut self) -> BugUi {
        let Some(h) = home() else { return self };
        self.crash = discovery_core::crash::Facts::load(&h);
        if let Some(c) = &self.crash {
            self.input = c.sentence();
            self.first = true;
            discovery_core::crash::Facts::forget(&h);
        }
        self
    }
}

/// Make a bug report in the background: (saved file, write-up, who wrote it).
fn make_bug(sentence: String, crash: Option<discovery_core::crash::Facts>, use_ai: bool) -> Result<(String, String, String), String> {
    let h = home().ok_or("Your home folder could not be found.")?;
    let made = match &crash {
        Some(c) => discovery_core::bug::make_crash(&h, &sentence, c, use_ai),
        None => discovery_core::bug::make(&h, &sentence, None, use_ai, None),
    };
    match made {
        Ok(m) => {
            let summary = m.text.split("\n## Cleaned logs").next().unwrap_or("").lines().skip(4).collect::<Vec<_>>().join("\n");
            let by = match (m.by.is_empty(), m.note) {
                (false, Some(n)) => format!("Written up by {} \u{b7} {n}", m.by),
                (false, None) => format!("Written up by {}", m.by),
                (true, Some(n)) => n,
                (true, None) if crash.is_some() => String::new(),
                (true, None) => "Cleaned logs only".to_string(),
            };
            Ok((m.copy.display().to_string(), summary.trim().to_string(), by))
        }
        Err(e) => Err(e.0),
    }
}

/// The Claude half of the AI helpers page.
#[derive(Debug, Clone, Default)]
struct ClaudeUi {
    has_key: bool,
    /// Someone can answer: Claude, or Local AI (claude::available).
    available: bool,
    key_input: String,
    /// The key field is showing (opened by Add key on the Claude tile).
    key_open: bool,
    who: Option<claude::Who>,
    limit_input: String,
    spent: String,
    asked: u64,
    ask_input: String,
    asking: bool,
    /// The chat on the page: its turns, and who wrote each answer.
    turns: Vec<claude::Turn>,
    by: String,
    bys: Vec<String>,
    /// Its file in the chat history (None until the first answer).
    chat_id: Option<String>,
    chats: Vec<claude::ChatInfo>,
    show_chats: bool,
    /// The model picked above the chat ("" = automatic) and the choices.
    pick: String,
    models: Vec<ModelPick>,
    /// The command (turn, part) just copied; usize::MAX = the whole chat.
    copied: Option<(usize, usize)>,
    error: Option<String>,
    /// Explain this: the item it is about, and the answer (None while asking).
    explain: Option<(String, Option<Result<String, String>>)>,
}

impl ClaudeUi {
    fn read() -> ClaudeUi {
        let Some(h) = home() else { return ClaudeUi::default() };
        let s = claude::Settings::load(&h);
        let u = claude::Usage::load(&h);
        let (turns, by) = claude::last(&h).map(|(_, _, t, by)| (t, by)).unwrap_or_default();
        let chats = claude::list_chats(&h);
        // The last question is usually the newest chat: carry on in it.
        let chat_id = chats.first().and_then(|c| claude::load_chat(&h, &c.id)).filter(|c| c.turns == turns).map(|c| c.id);
        ClaudeUi {
            has_key: claude::has_key(&h),
            available: claude::available(&h),
            who: Some(s.who()),
            limit_input: if s.limit() > 0.0 { format!("{}", s.limit()) } else { String::new() },
            spent: claude::month_words(&u, s.limit()),
            asked: u.asked,
            bys: turns.iter().enumerate().map(|(i, t)| if !t.user && i + 1 == turns.len() { by.clone() } else { String::new() }).collect(),
            turns,
            by,
            chat_id,
            chats,
            models: model_picks(&s, claude::has_key(&h)),
            pick: s.pick(),
            ..ClaudeUi::default()
        }
    }
    /// Read the settings again, keeping the chat on the page as it is.
    fn refreshed(self) -> ClaudeUi {
        let n = ClaudeUi::read();
        let pick = if n.models.iter().any(|m| m.key == self.pick) { self.pick } else { String::new() };
        ClaudeUi {
            turns: self.turns,
            by: self.by,
            bys: self.bys,
            chat_id: self.chat_id,
            show_chats: self.show_chats,
            error: self.error,
            explain: self.explain,
            limit_input: self.limit_input,
            ask_input: self.ask_input,
            // A question still on its way, a key being typed.
            asking: self.asking,
            key_input: self.key_input,
            key_open: self.key_open,
            copied: self.copied,
            pick,
            ..n
        }
    }
    fn chat_text(&self) -> String {
        let mut out = String::new();
        for (i, t) in self.turns.iter().enumerate() {
            let who = if t.user { "You".to_string() } else { self.bys.get(i).filter(|b| !b.is_empty()).cloned().unwrap_or_else(|| "Answer".into()) };
            out.push_str(&format!("{who}:\n{}\n\n", shown_question(&t.text)));
        }
        out.trim_end().to_string()
    }
    /// Show "Explain this" buttons and the ask box: a key, or Local AI chosen.
    fn ready(&self) -> bool {
        // Without a key Local AI answers, when it has a model.
        self.has_key || self.available
    }
}

/// One choice in the "Answers from" list above the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelPick {
    /// "" automatic, a Claude model id, or "local:NAME".
    key: String,
    label: String,
}

impl std::fmt::Display for ModelPick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Automatic, the Claude models (with a key), and the models Local AI has.
fn model_picks(s: &claude::Settings, has_key: bool) -> Vec<ModelPick> {
    let mut v = vec![ModelPick { key: String::new(), label: "Automatic".into() }];
    if has_key {
        v.extend(s.claude_models().into_iter().map(|(k, n)| ModelPick { key: k, label: n }));
    }
    if discovery_core::ai::installed(Path::new("/")) {
        v.extend(claude::local_models().into_iter().map(|m| ModelPick { label: format!("{m} (this computer)"), key: format!("local:{m}") }));
    }
    v
}

/// A question as the person typed it (the launcher adds a note for the model).
fn shown_question(t: &str) -> &str {
    t.split("\n\n(Asked from the app launcher").next().unwrap_or(t)
}

/// An answer in blocks: text, and each command (an indented line) on its own.
pub fn answer_blocks(t: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for line in t.lines() {
        let cmd = (line.starts_with("  ") || line.starts_with('\t')) && !line.trim().is_empty();
        if cmd {
            out.push((true, line.trim().to_string()));
        } else {
            match out.last_mut() {
                Some((false, b)) => {
                    b.push('\n');
                    b.push_str(line);
                }
                _ => out.push((false, line.to_string())),
            }
        }
    }
    out.into_iter().map(|(c, b)| (c, if c { b } else { b.trim().to_string() })).filter(|(_, b)| !b.is_empty()).collect()
}

/// "Today", "Yesterday" or "3 days ago", for the chat list.
fn ago_words(when: i64) -> String {
    match (util::now_unix() - when).max(0) / 86_400 {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        d => format!("{d} days ago"),
    }
}

/// What "Explain this" sends for a health check that is not fine.
fn check_log(c: &health::Check) -> String {
    let mut t = format!("A DiscoveryOS health check (discovery doctor) is not fine.\nCheck: {}\nLevel: {:?}\n", c.title, c.level);
    if !c.detail.is_empty() {
        t.push_str(&format!("Detail: {}\n", c.detail));
    }
    if let Some(f) = &c.fix {
        let what = health::fix_about(f).map(|(w, _)| w).unwrap_or("");
        t.push_str(&format!("Ground Control offers a one-click fix: discovery fix {f} ({what})\n"));
    }
    t
}

/// Ask in the background; Ok is (answer, who answered).
fn ask_now(q: claude::Question) -> Result<(String, String), String> {
    let h = home().ok_or("Your home folder could not be found.")?;
    match claude::answer(&h, &q, discovery_core::HELP) {
        Ok(a) => Ok((a.text, match a.note { Some(n) => format!("{} \u{b7} {n}", a.by), None => a.by })),
        Err(e) => {
            let mut m = e.0;
            if let Some(f) = m.get(..1) {
                m = f.to_uppercase() + &m[1..];
            }
            Err(m)
        }
    }
}

/// "Copied" goes back to the copy icon after a moment.
fn copied_later() -> Task<Msg> {
    work(|| {
            std::thread::sleep(Duration::from_millis(1500));
        },
        |_| Msg::CopiedClear,
    )
}

#[derive(Debug, Clone, Default)]
struct Settings {
    /// None: not possible on this computer (the drive is not locked).
    sign_in_once: Option<bool>,
    hotspot: bool,
    weekly: bool,
    fingerprint: Option<bool>,
    /// None: needs a locked drive and Secure Boot first.
    pin: Option<bool>,
    locked: bool,
    secure_boot: SecureBoot,
    scheduler: Option<bool>,
    read_only: bool,
    apparmor: bool,
    unlock: String,
    designs: Vec<&'static str>,
}

/// How far Secure Boot is, for its row in Settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum SecureBoot {
    /// Not a computer that has it (or its tool is not installed).
    #[default]
    No,
    NotSetUp,
    /// The firmware waits for this computer's keys.
    Waiting,
    /// Everything is signed; the switch in the firmware is off.
    Off,
    On,
}

impl SecureBoot {
    fn read() -> SecureBoot {
        if !Path::new("/sys/firmware/efi/efivars").is_dir() || !util::have("sbctl") {
            return SecureBoot::No;
        }
        SecureBoot::of(secure::keys_exist(), secure::setup_mode() == Some(true), secure::secure_boot_on() == Some(true))
    }

    fn of(keys: bool, setup_mode: bool, on: bool) -> SecureBoot {
        match (keys, setup_mode, on) {
            (_, true, _) => SecureBoot::Waiting,
            (false, ..) => SecureBoot::NotSetUp,
            (true, _, false) => SecureBoot::Off,
            (true, _, true) => SecureBoot::On,
        }
    }

    /// (what it says, the button).
    fn words(self) -> Option<(&'static str, Option<&'static str>)> {
        Some(match self {
            SecureBoot::No => return None,
            SecureBoot::NotSetUp => ("Stops a changed system from starting on this computer. Optional; it takes one visit to the firmware settings, explained step by step.", Some("Set up")),
            SecureBoot::Waiting => ("The firmware is ready for this computer's keys. One more press finishes it.", Some("Set up")),
            SecureBoot::Off => ("Everything is signed, but Secure Boot is switched off in the firmware settings.", Some("Turn on")),
            SecureBoot::On => ("On. Only a system signed on this computer starts, and every update signs its own files.", None),
        })
    }
}

/// Read from systemd's own folders: opening Ground Control starts no
/// programs to ask (5.46).
fn unit_enabled(unit: &str) -> bool {
    util::unit_enabled(unit)
}

impl Settings {
    fn read() -> Settings {
        let root = Path::new("/");
        let cmdline = util::read_opt(Path::new("/etc/kernel/cmdline")).unwrap_or_default();
        let locked = cmdline.contains("rd.luks.name=");
        let greeter = util::read_opt(&root.join(policy::GREETER_FILE));
        Settings {
            sign_in_once: match (&greeter, locked) {
                (Some(t), true) => Some(policy::signs_in_automatically(t).is_some()),
                _ => None,
            },
            hotspot: policy::hotspot_updates(root),
            weekly: unit_enabled(WEEKLY_TIMER),
            fingerprint: util::have("fprintd-enroll")
                .then(|| policy::FINGER_SERVICES.iter().any(|s| util::read_opt(&root.join("etc/pam.d").join(s)).map(|t| policy::fingerprint_is_on(&t)).unwrap_or(false))),
            pin: (locked && secure::keys_exist()).then(|| cmdline.contains("tpm2-device=auto")),
            locked,
            secure_boot: SecureBoot::read(),
            scheduler: Path::new("/usr/lib/systemd/system/scx_loader.service").exists().then(|| unit_enabled("scx_loader.service")),
            read_only: discovery_core::readonly::wanted(),
            apparmor: discovery_core::apparmor::wanted(),
            unlock: unlock::current(root).and_then(|f| unlock::short_for(&f).map(str::to_string)).unwrap_or_default(),
            designs: unlock::installed(root),
        }
    }
}

/// One system version kept on the computer.
#[derive(Debug, Clone, Default)]
struct Version {
    id: String,
    when: String,
    packages: String,
    running: bool,
    waiting: bool,
    failed: bool,
}

#[derive(Debug, Clone, Default)]
struct Updates {
    packages: String,
    waiting: Option<String>,
    /// The DiscoveryOS build the waiting version carries ("5.56"), when it
    /// can be read. An upgrade already prepared is then not offered again.
    waiting_build: Option<String>,
    /// Newest first.
    versions: Vec<Version>,
    /// The day the next weekly update is due, such as "Sunday".
    next_weekly: String,
    /// Arch's news an update is waiting on: the headline and its link
    /// (discovery_core::news). The page then offers "Update anyway".
    held: Option<(String, String)>,
    /// After two weeks of waiting, the reminder the page shows with it.
    held_reminder: Option<String>,
}

/// "2026/12/03" or "2026-12-03" as "3 December".
fn day_words(d: &str) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let p: Vec<&str> = d.trim().split(['/', '-']).collect();
    match (p.get(1).and_then(|m| m.parse::<usize>().ok()), p.get(2).and_then(|d| d.parse::<u32>().ok())) {
        (Some(m), Some(day)) if (1..=12).contains(&m) => format!("{day} {}", MONTHS[m - 1]),
        _ => d.to_string(),
    }
}

/// The weekday systemd gives for the timer's next run ("Sun 2026-12-07 …").
fn weekday_name(s: &str) -> String {
    let day = match s.split_whitespace().next().unwrap_or("") {
        "Mon" => "Monday",
        "Tue" => "Tuesday",
        "Wed" => "Wednesday",
        "Thu" => "Thursday",
        "Fri" => "Friday",
        "Sat" => "Saturday",
        "Sun" => "Sunday",
        _ => "",
    };
    day.to_string()
}

impl Updates {
    fn read() -> Updates {
        let l = Layout::from_env();
        let st = State::load(&l);
        let booted = deploy::booted_id().unwrap_or_default();
        let packages = util::read_opt(Path::new("/etc/discovery/pin")).map(|p| day_words(&p)).unwrap_or_default();
        let mut versions: Vec<Version> = st
            .versions
            .iter()
            .map(|m| Version {
                id: m.id.clone(),
                when: deploy::id_when(&m.id),
                packages: day_words(&m.pin),
                running: m.id == booted,
                waiting: st.staged.as_deref() == Some(m.id.as_str()),
                failed: st.failed.contains(&m.id),
            })
            .collect();
        versions.sort_by(|a, b| b.id.cmp(&a.id));
        Updates {
            packages,
            waiting: st.staged.as_deref().map(deploy::id_when),
            waiting_build: deploy::waiting_build(&l),
            held: discovery_core::news::waiting(&l).into_iter().next().map(|i| (i.title, i.link)),
            held_reminder: discovery_core::news::waiting_days(&l).and_then(discovery_core::news::reminder),
            versions,
            // Asked for in the background (next_weekly_day), so the window
            // never waits on another program to open or to come back.
            next_weekly: String::new(),
        }
    }

    /// The weekday the weekly update next prepares itself, or "" when unknown.
    fn next_weekly_day() -> String {
        util::run(&["systemctl", "show", WEEKLY_TIMER, "-p", "NextElapseUSecRealtime", "--value"]).map(|o| weekday_name(&o.out)).unwrap_or_default()
    }
}

/// An update being checked for and prepared from this window.
#[derive(Debug, Clone, Default)]
struct UpdRun {
    running: bool,
    /// Counts runs, so each gets a fresh subscription.
    run: u32,
    pct: f32,
    /// The steps so far, and whether each is done.
    steps: Vec<(String, bool)>,
    detail: String,
    /// Plain lines it printed (the result sentence is the last).
    said: Vec<String>,
    /// Why the last run did not finish.
    failed: Option<String>,
    /// "Update anyway": past a note in Arch's news (discovery update --anyway).
    anyway: bool,
    /// The span of the bar the lines now arriving stand for ("@part 40 100":
    /// the second half of an upgrade); None: all of it.
    part: Option<(f32, f32)>,
}

impl UpdRun {
    /// Read one line of `discovery update --progress-lines`.
    fn line(&mut self, line: &str) {
        let line = strip_ansi(line);
        if let Some(label) = line.strip_prefix("@step ") {
            for s in &mut self.steps {
                s.1 = true;
            }
            self.steps.push((label.trim().to_string(), false));
            self.detail.clear();
        } else if let Some(rest) = line.strip_prefix("@progress ") {
            let (pct, detail) = rest.split_once('\t').unwrap_or((rest, ""));
            if let Ok(p) = pct.trim().parse::<f32>() {
                let (from, to) = self.part.unwrap_or((0.0, 100.0));
                self.pct = self.pct.max(from + (to - from) * p / 100.0);
            }
            self.detail = detail.trim().to_string();
        } else if let Some((from, to)) = line.strip_prefix("@part ").and_then(|r| r.split_once(' ')) {
            self.part = from.trim().parse().ok().zip(to.trim().parse().ok());
        } else if let Some(rest) = line.strip_prefix("@done ") {
            let label = rest.split('\t').next().unwrap_or("").trim();
            if let Some(s) = self.steps.iter_mut().find(|s| s.0 == label) {
                s.1 = true;
            }
        } else if !line.trim().is_empty() {
            self.said.push(line.trim().to_string());
        }
    }

    /// Past checking, into downloading and building the new version.
    fn preparing(&self) -> bool {
        self.steps.iter().any(|(s, _)| !(s.starts_with("Waiting") || s.starts_with("Making a copy") || s.starts_with("Checking for updates")))
    }

    fn installing(&self) -> bool {
        self.steps.iter().any(|(s, _)| s.starts_with("Downloading"))
    }
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for d in chars.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Runs the update with administrator rights and passes on what it says.
fn run_update(tx: mpsc::UnboundedSender<UpdEv>, anyway: bool) {
    let mut cmd = if util::have("pkexec") {
        let mut c = Command::new("pkexec");
        c.arg(DISCOVERY);
        c
    } else {
        Command::new(DISCOVERY)
    };
    cmd.args(["update", "--progress-lines"]).args(anyway.then_some("--anyway")).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.unbounded_send(UpdEv::End(-1, format!("The update could not start: {e}")));
            return;
        }
    };
    let err = child.stderr.take();
    let errs = std::thread::spawn(move || err.map(util::all_of).unwrap_or_default());
    // Everything it says goes to a log too, so a run that stops can be looked at later.
    let mut log = home().and_then(|h| {
        let d = h.join(".local/state/discovery");
        std::fs::create_dir_all(&d).ok()?;
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(d.join("ground-control-update.log")).ok()
    });
    if let Some(out) = child.stdout.take() {
        for line in util::lines_of(out) {
            if let Some(f) = log.as_mut() {
                let _ = writeln!(f, "{line}");
            }
            let _ = tx.unbounded_send(UpdEv::Line(line));
        }
    }
    let status = child.wait();
    let code = status.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1);
    let err = strip_ansi(&errs.join().unwrap_or_default());
    if let Some(f) = log.as_mut() {
        let _ = writeln!(f, "--- errors ---\n{err}\n--- ended: {status:?} ---");
    }
    let last = err.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("").to_string();
    let _ = tx.unbounded_send(UpdEv::End(code, last));
}

pub struct App {
    core: Core,
    /// The side bar, kept in step with `page` by `sync_nav`.
    nav: nav_bar::Model,
    tour: Option<usize>,
    page: Page,
    release: Release,
    updates: Updates,
    upd: UpdRun,
    /// The command running in a panel, or just finished (job.rs).
    job: Option<Job>,
    job_run: u32,
    settings: Settings,
    report: Option<Report>,
    checking: bool,
    /// The page whose command is running, and what it is doing.
    busy: Option<(Page, String)>,
    /// The last result shown on a page.
    note: Option<(Page, String, bool)>,
    help_installed: bool,
    help_busy: bool,
    help_note: String,
    at_sign_in: bool,
    file_history: bool,
    build_open: Option<usize>,
    /// An update that did not start, so the computer went back.
    rollback: Option<deploy::Rollback>,
    boxes: Boxes,
    /// The person's Local AI settings, when Local AI is installed.
    ai: Option<discovery_core::ai::Settings>,
    jobs: Vec<SetupJob>,
    claude: ClaudeUi,
    bug: BugUi,
    /// The icon theme this account uses.
    icons: String,
    /// Icon sets this account added itself.
    icon_sets: Vec<discovery_core::icons::Added>,
    /// Icon-looking archives in Downloads, offered for adding.
    icon_downloads: Vec<PathBuf>,
    /// When the tour page opened: its drawing moves by it.
    tour_since: Instant,
    /// When the state on disk was last read (see `Msg::Focus`).
    read_at: Instant,
    size: Size,
    /// Close once the update being prepared has finished.
    close_after: bool,
    /// A downloaded DiscoveryOS upgrade newer than this build: its file and build number.
    upgrade: Option<(PathBuf, String)>,
    /// A newer signed DiscoveryOS build on GitHub.
    online: Option<discovery_core::online::Latest>,
    /// The lines that are open, by key; every page starts with none. In the
    /// looks check "*" opens them all.
    open: std::collections::BTreeSet<String>,
    /// The row whose three dots are open.
    dots: Option<String>,
    more_fixes: bool,
    mouse: MouseUi,
    all_checks: bool,
    /// The checks that passed, under "Every check".
    good_checks: bool,
    old_versions: bool,
    claude_settings: bool,
    /// Settings › Android is open (5.27).
    /// Settings › App permissions is open, and its apps (5.47).
    perm_open: bool,
    /// The app whose folder chooser is open.
    perm_folders: Option<String>,
    perms: Vec<discovery_core::perms::AppView>,
    /// Settings › Microphone (5.108).
    mic: MicUi,
    tv: TvUi,
    /// The Android page (5.28).
    android: AndroidUi,
    /// What is being asked, on top of the page.
    ask: Option<Sure>,
    /// Change your apps, opened from here, is still open.
    apps_open: Option<Arc<AtomicBool>>,
    /// This account's choice of folders for the backup drive (5.67).
    backup_pick: discovery_core::backup::Choice,
    /// The window is the one in use.
    focused: bool,
    /// Change your apps: the drives with apps on them, as last looked at.
    app_drives: Vec<discovery_core::appdrive::Seen>,
    /// A drive without apps is plugged in too.
    app_drive_more: bool,
    app_drive_open: bool,
}

/// What Change your apps shows of the drives that are plugged in.
fn app_drives(l: &Layout) -> (Vec<discovery_core::appdrive::Seen>, bool) {
    use discovery_core::appdrive;
    let seen = appdrive::plugged(l);
    // Asked only when it matters: without any there is a button already.
    let more = !seen.is_empty() && appdrive::drives(&discovery_core::careful::system_drives(&l.esp)).iter().any(|d| !seen.iter().any(|s| s.uuid == d.uuid) && appdrive::unfit(d).is_none());
    (seen, more)
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// The person's own Local AI settings file.

fn autostart_file() -> Option<PathBuf> {
    home().map(|h| h.join(".config/autostart/org.discoveryos.Welcome.desktop"))
}

/// Gives back whether it still runs; None: it didn't start.
fn spawn(program: &str, args: &[&str]) -> Option<Arc<AtomicBool>> {
    let mut c = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let runs = Arc::new(AtomicBool::new(true));
    let told = runs.clone();
    // Waited for, or each one closed stays on the list of programs as a dead one.
    std::thread::spawn(move || {
        let _ = c.wait();
        told.store(false, Ordering::Relaxed);
    });
    Some(runs)
}

/// What can't be taken back, or closes what is open: asked first (5.187).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sure {
    Restart,
    AndroidReset,
    /// An app in Android: its package and its name.
    AndroidApp(String, String),
    Box(String),
    Chat,
    Key,
    /// An icon set that was added: its folder and its name.
    Icons(String, String),
}

impl Sure {
    /// What happens on a yes.
    fn go(self) -> Msg {
        match self {
            Sure::Restart => Msg::UpdRestart,
            Sure::AndroidReset => Msg::AndroidRun(["android", "reset", "--yes"].map(String::from).to_vec()),
            Sure::AndroidApp(package, _) => Msg::AndroidUser("remove", Some(package)),
            Sure::Box(name) => Msg::BoxRemove(name),
            Sure::Chat => Msg::ChatForget,
            Sure::Key => Msg::KeyRemove,
            Sure::Icons(id, _) => Msg::IconsRemove(id),
        }
    }

    /// The question, what comes with it, and the button that says yes.
    fn words(&self) -> (String, &'static str, &'static str) {
        match self {
            Sure::Restart => ("Restart the computer?".into(), "Save your work first. Everything that is open closes.", "Restart"),
            Sure::AndroidReset => (
                "Remove every Android app and its data?".into(),
                "Android starts over, and the app stores you picked go back in. Your own files and shared folders are not touched.",
                "Reset Android",
            ),
            Sure::AndroidApp(_, name) => (format!("Remove {name}?"), "What it keeps inside Android goes too.", "Remove"),
            Sure::Box(name) => (format!("Remove the {} box?", box_title(name)), "The apps in it go too. Its settings are kept for the next time.", "Remove"),
            Sure::Chat => ("Delete this chat?".into(), "It can't be brought back.", "Delete"),
            Sure::Key => ("Remove the key?".into(), "The Claude helpers stay hidden until you add a key again.", "Remove"),
            Sure::Icons(_, name) => (format!("Remove the {name} icons?"), "To have them again, add them again.", "Remove"),
        }
    }
}

/// A folder's path as it is kept in the settings; None for one with a step
/// back in it (a folder may well be called "Notes..old").
fn plain_path(p: &Path) -> Option<String> {
    let steps_back = p.components().any(|c| c == std::path::Component::ParentDir);
    Some(p.to_string_lossy().trim_end_matches('/').to_string()).filter(|s| !steps_back && !s.is_empty())
}

/// A System76 keyboard (the Launch family) is plugged in: same check as the
/// installer's probe (USB vendor 3384).
fn launch_keyboard_plugged() -> bool {
    std::fs::read_dir("/sys/bus/usb/devices")
        .map(|d| d.flatten().any(|e| std::fs::read_to_string(e.path().join("idVendor")).map(|v| v.trim() == "3384").unwrap_or(false)))
        .unwrap_or(false)
}

/// The Keyboard Configurator's desktop file id, when it is installed (the
/// Arch box exports it as arch-com.system76.keyboardconfigurator.desktop).
fn launch_configurator() -> Option<String> {
    let mut dirs = vec![PathBuf::from("/usr/share/applications")];
    if let Some(h) = home() {
        dirs.push(h.join(".local/share/applications"));
    }
    dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flat_map(|d| d.flatten()).find_map(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        (name.to_lowercase().contains("keyboardconfigurator") && name.ends_with(".desktop")).then_some(name)
    })
}

fn android_installed() -> bool {
    Path::new("/usr/bin/waydroid").exists()
}

/// What the Android page shows (5.28).
#[derive(Debug, Clone, Default)]
pub struct AndroidUi {
    running: bool,
    arm: Option<String>,
    clipboard: bool,
    autostop: bool,
    own_windows: bool,
    apps: Vec<(String, String, bool)>,
}

impl AndroidUi {
    fn read() -> AndroidUi {
        use discovery_core::android as a;
        let root = Path::new("/");
        let apps = home()
            .map(|h| {
                a::tidy_launchers(&h, Path::new("/usr/share/applications"));
                a::launchers(&h, Path::new("/usr/share/applications"))
            })
            .unwrap_or_default();
        AndroidUi {
            running: a::running(),
            arm: a::arm_layer(root),
            clipboard: a::clipboard_on(),
            autostop: a::autostop(root),
            own_windows: util::read_opt(Path::new("/var/lib/waydroid/waydroid.cfg")).is_some_and(|c| a::own_windows(&c)),
            apps,
        }
    }
}

/// The desktop's own file chooser (COSMIC's, through the portal). Gives the
/// folder or file picked, or nothing when it was closed or could not open.
fn pick_path(title: &'static str, folder: bool, done: impl Fn(Option<PathBuf>) -> Msg + Send + 'static) -> Task<Msg> {
    use cosmic::dialog::file_chooser::open::Dialog;
    let pick = async move {
        let mut d = Dialog::new().title(title);
        if let Some(h) = home() {
            d = d.directory(h);
        }
        let picked = if folder { d.open_folder().await } else { d.open_file().await };
        picked.ok().and_then(|f| f.url().to_file_path().ok())
    };
    Task::perform(pick, done)
}

/// One thing on the list of apps being set up in the background.
#[derive(Debug, Clone, PartialEq)]
struct SetupJob {
    id: String,
    name: String,
    done: bool,
    failed: bool,
    error: Option<String>,
    /// Being set up right now.
    now: bool,
    /// Left for Wi-Fi that isn't a phone hotspot (a big download).
    deferred: bool,
    /// How far its download is, while it is the one being set up.
    detail: String,
}

/// The apps being set up, in the order they are worked on (smallest first).
fn read_jobs() -> Vec<SetupJob> {
    let l = Layout::from_env();
    let Some(q) = discovery_core::catalog::Queue::load(&discovery_core::setup::queue_file(&l)) else { return Vec::new() };
    let st = discovery_core::setup::Status::load(&l).unwrap_or_default();
    let working = st.state == "working";
    discovery_core::setup::work_order(&q)
        .iter()
        .filter_map(|id| q.jobs.iter().find(|j| &j.id == id))
        .filter(|j| !j.id.starts_with("always/"))
        .map(|j| SetupJob {
            id: j.id.clone(),
            name: j.name.clone(),
            done: j.done,
            failed: !j.done && j.attempts >= discovery_core::setup::MAX_ATTEMPTS,
            error: j.error.clone(),
            now: working
                && !j.done
                && (st.current == j.name || (st.current == discovery_core::setup::SMALL_BATCH && j.attempts < discovery_core::setup::MAX_ATTEMPTS && discovery_core::setup::estimate_mb(j) < discovery_core::setup::SMALL_MB)),
            deferred: !j.done && st.deferred.contains(&j.name),
            detail: if st.current == j.name { st.detail.clone() } else { String::new() },
        })
        .collect()
}

/// "a, b and c", or "a, b, c and 4 more" past `max` names.
fn name_list(names: &[&str], max: usize) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].to_string(),
        n if n <= max => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
        n => format!("{} and {} more", names[..max].join(", "), n - max),
    }
}


/// Online assistants from the AI use case: (part, name, command typed in a terminal).
const ASSISTANTS: [(&str, &str, &str); 3] = [("ai/claudecode", "Claude Code", "claude"), ("ai/codex", "OpenAI Codex", "codex"), ("ai/gemini", "Gemini CLI", "gemini")];

fn flatpak_has(id: &str) -> bool {
    util::flatpak_app_installed(Path::new("/"), home().as_deref(), id)
}

/// Run `discovery ARGS` with administrator rights, asking for the password
/// in COSMIC's own prompt. The Ok text is the command's last words.
fn as_admin(args: Vec<String>) -> Result<String, String> {
    if !util::have("pkexec") {
        return Err("The password could not be asked for: this computer has no password prompt (polkit is missing).".into());
    }
    let mut argv = vec!["pkexec", DISCOVERY];
    argv.extend(args.iter().map(|s| s.as_str()));
    let o = util::run(&argv).map_err(|e| sentence_case(&e.to_string()))?;
    let last = |t: &str| t.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("").to_string();
    match o.code {
        0 => Ok(no_commands(&last(&o.out))),
        126 | 127 => Err("Cancelled. Nothing was changed.".into()),
        _ => {
            let why = last(&o.err);
            Err(why_words(&no_commands(&if why.is_empty() { last(&o.out) } else { why })))
        }
    }
}

/// What a command says at its end, without the parts that name another
/// command to type: here there are buttons for those.
fn no_commands(said: &str) -> String {
    let typed = |s: &str| ["sudo discovery ", "'discovery ", "'fwupdmgr "].iter().any(|c| s.contains(c));
    let mut t = said.to_string();
    while let Some((a, b)) = t.match_indices(" (").find_map(|(a, _)| t[a..].find(')').map(|n| (a, a + n + 1)).filter(|(a, b)| typed(&t[*a..*b]))) {
        t.replace_range(a..b, "");
    }
    let kept: String = t.split_inclusive(". ").filter(|s| !typed(s)).collect();
    if kept.trim().is_empty() { said.to_string() } else { kept.trim().to_string() }
}

/// Why a discovery command stopped, as a sentence to show: its errors start
/// small and often end without a full stop ("the package manager returned 1").
fn why_words(why: &str) -> String {
    let why = why.trim().trim_start_matches("discovery:").trim_start_matches("error:").trim_start_matches("Stopped:").trim();
    if why.is_empty() {
        "That did not work.".into()
    } else {
        sentence_case(why)
    }
}

/// Run the health check now and read its result. `ask`: the person pressed
/// Check again, so a password may be asked for; the check that runs by itself
/// when the window opens never asks.
fn check_now(ask: bool) -> Result<Option<Report>, String> {
    let l = Layout::from_env();
    // An administrator may start the read-only check without a password.
    // Anyone else is not asked twice (by systemctl, then by the fallback).
    let ok = util::run(&["systemctl", "start", "--no-ask-password", "discovery-doctor.service"]).map(|o| o.code == 0).unwrap_or(false);
    if !ok && ask {
        as_admin(vec!["doctor".into(), "--save".into()])?;
    }
    Ok(Report::load(&l))
}

fn ago(unix: i64) -> String {
    let mins = (util::now_unix() - unix).max(0) / 60;
    match mins {
        0 => "just now".into(),
        1 => "a minute ago".into(),
        m if m < 60 => format!("{m} minutes ago"),
        m if m < 120 => "an hour ago".into(),
        m if m < 60 * 24 => format!("{} hours ago", m / 60),
        _ => util::fmt_time(unix, "on %-d %b at %H:%M", true),
    }
}

fn greeting() -> &'static str {
    match util::fmt_time(util::now_unix(), "%H", true).trim().parse::<u32>().unwrap_or(12) {
        4..=11 => "Good Morning",
        12..=17 => "Good Afternoon",
        _ => "Good Evening",
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Where an update is, for the Updates page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpdState {
    UpToDate,
    Checking,
    Preparing,
    Ready,
    Failed,
}

fn nav_model() -> nav_bar::Model {
    let mut m = nav_bar::Model::default();
    for (page, name, icon, line) in NAV {
        let e = m.insert().text(*name).icon(widget::icon::from_name(*icon)).data(*page).divider_above(*line);
        if *page == Page::Home {
            e.activate();
        }
    }
    m
}

impl App {
    /// Keep the chat in the history (it is created with its first answer).
    fn save_chat(&mut self) {
        let Some(h) = home() else { return };
        let id = self.claude.chat_id.get_or_insert_with(|| format!("c{}-{}", util::now_unix(), std::process::id())).clone();
        let c = claude::Chat { id, title: claude::chat_title(&self.claude.turns), turns: self.claude.turns.clone(), by: self.claude.bys.clone() };
        let _ = claude::save_chat(&h, &c);
        self.claude.chats = claude::list_chats(&h);
    }

    fn new(core: Core, first: bool) -> App {
        // "Opens once": the copy that starts it at sign-in is removed the first time it runs.
        if first {
            if let Some(f) = autostart_file() {
                let _ = std::fs::remove_file(f);
            }
        }
        let l = Layout::from_env();
        let now = Instant::now();
        App {
            core,
            nav: nav_model(),
            tour: first.then_some(0),
            page: Page::Home,
            release: Release::load(),
            updates: Updates::read(),
            upd: UpdRun::default(),
            job: None,
            job_run: 0,
            settings: Settings::read(),
            report: Report::load(&l),
            checking: false,
            busy: None,
            note: None,
            help_installed: flatpak_has(REMOTE_HELP),
            help_busy: false,
            help_note: String::new(),
            at_sign_in: autostart_file().map(|f| f.exists()).unwrap_or(false),
            file_history: unit_enabled("discovery-home-snapshot.timer"),
            build_open: None,
            rollback: deploy::rollback(&l),
            boxes: Boxes::default(),
            ai: discovery_core::ai::installed(Path::new("/")).then(|| home().map(|h| discovery_core::ai::Settings::for_user(&h)).unwrap_or_default()),
            jobs: read_jobs(),
            claude: ClaudeUi::read(),
            bug: BugUi::read(),
            icons: home().map(|h| discovery_core::icons::current(&h)).unwrap_or_default(),
            icon_sets: home().map(|h| discovery_core::icons::added(&h)).unwrap_or_default(),
            icon_downloads: home().map(|h| discovery_core::icons::icon_downloads(&h)).unwrap_or_default(),
            tour_since: now,
            read_at: Instant::now(),
            size: Size::new(980.0, 720.0),
            close_after: false,
            upgrade: None,
            online: None,
            open: Default::default(),
            dots: None,
            more_fixes: false,
            mouse: MouseUi::read(),
            all_checks: false,
            good_checks: false,
            old_versions: false,
            claude_settings: false,
            perm_open: false,
            perm_folders: None,
            perms: Vec::new(),
            mic: MicUi::default(),
            tv: TvUi::default(),
            android: AndroidUi::default(),
            ask: None,
            apps_open: None,
            backup_pick: home().map(|h| discovery_core::backup::Choice::for_home(&h)).unwrap_or_default(),
            focused: true,
            app_drives: Vec::new(),
            app_drive_more: false,
            app_drive_open: false,
        }
        .with_upgrade()
    }

    /// Look for a downloaded upgrade newer than this build.
    fn with_upgrade(mut self) -> Self {
        self.find_upgrade();
        self
    }

    /// The newer build Updates offers, from GitHub or a file downloaded.
    fn newer_build(&self) -> Option<String> {
        use discovery_core::release::newer;
        let on_github = self.online.as_ref().map(|o| o.version.clone());
        let in_a_file = self.upgrade.as_ref().map(|(_, v)| v.clone());
        let best = match (on_github, in_a_file) {
            (Some(a), Some(b)) => Some(if newer(&a, &b) { a } else { b }),
            (a, b) => a.or(b),
        };
        best.filter(|v| self.updates.waiting_build.as_deref().is_none_or(|w| newer(v, w)))
    }

    /// Ask GitHub, in the background, whether a newer build is out.
    fn check_online(&self) -> Task<Msg> {
        let v = self.release.version.clone();
        work(move || { discovery_core::online::newer_than(&v) }, Msg::OnlineChecked)
    }

    fn find_upgrade(&mut self) {
        self.upgrade = home().and_then(|h| discovery_core::release::upgrade_waiting(&h, &self.release.version));
    }

    /// The page has little room beside its rows.
    fn narrow(&self) -> bool {
        let bar = if self.core.nav_bar_active() && !self.core.is_condensed() { 280.0 } else { 0.0 };
        self.size.width - bar < NARROW
    }

    /// Change what is backed up, in the file as it is now.
    fn change_backup_pick(&mut self, edit: impl FnOnce(&mut discovery_core::backup::Choice)) {
        let Some(h) = home() else { return };
        let r = discovery_core::backup::Choice::change(&h, edit);
        let saved = r.is_ok();
        self.backup_pick = r.unwrap_or_else(|_| discovery_core::backup::Choice::for_home(&h));
        self.note = Some(if saved {
            (Page::Backup, format!("Saved. The next backup copies {}.", self.backup_pick.words()), true)
        } else {
            (Page::Backup, "That could not be saved.".into(), false)
        });
    }

    /// Change which folders are shared, in the file as it is now.
    fn change_ai(&mut self, edit: impl FnOnce(&mut discovery_core::ai::Settings)) {
        let (true, Some(h)) = (self.ai.is_some(), home()) else { return };
        let r = discovery_core::ai::Settings::change(&h, edit);
        let saved = r.is_ok();
        self.ai = Some(r.unwrap_or_else(|_| discovery_core::ai::Settings::for_user(&h)));
        self.note = Some(if saved { (Page::Ai, "Saved. It applies to the next question you ask.".into(), true) } else { (Page::Ai, "That could not be saved.".into(), false) });
    }

    fn first_task(&self) -> Task<Msg> {
        // A missing or day-old result is refreshed when the window opens.
        let stale = self.report.as_ref().map(|r| util::now_unix() - r.when > 24 * 3600).unwrap_or(true);
        let boxes = work(|| { read_boxes() }, Msg::BoxesRead);
        let online = self.check_online();
        let weekly = work(|| { Updates::next_weekly_day() }, Msg::NextWeekly);
        let tv = if self.tv.open { Task::batch([Task::done(Msg::TvLook), Task::done(Msg::TvServices)]) } else { Task::none() };
        if stale {
            Task::batch([Task::done(Msg::CheckQuietly), boxes, online, weekly, tv])
        } else {
            Task::batch([boxes, online, weekly, tv])
        }
    }

    /// Why nothing else can be started right now, on the page it was asked for.
    fn say_not_now(&mut self, page: Page) {
        let why = if self.upd.running {
            "An update is being prepared right now. Try this again when it is done."
        } else {
            "Something else is still running. Try this again when it is done."
        };
        self.note = Some((page, why.into(), false));
    }

    fn run_admin(&mut self, page: Page, doing: &str, args: Vec<String>) -> Task<Msg> {
        if !self.free() {
            self.say_not_now(page);
            return Task::none();
        }
        self.busy = Some((page, doing.to_string()));
        self.note = None;
        work(move || { as_admin(args) }, move |r| Msg::Done(page, r))
    }

    /// The same, for a button far down a page that shows its progress and
    /// result in the card at the top (Updates: firmware, going back to an
    /// older version). The page is brought there: left where it was, the
    /// button looked as if it did nothing once the password was typed.
    fn run_admin_at_top(&mut self, page: Page, doing: &str, args: Vec<String>) -> Task<Msg> {
        if !self.free() {
            return Task::none();
        }
        Task::batch([self.run_admin(page, doing, args), to_top()])
    }

    /// The apps being set up, and Local AI once it is there. Read again
    /// whenever something may have changed them: picking apps in Change your
    /// apps, which is a window of its own, or trying failed ones again.
    fn read_setup(&mut self) {
        self.jobs = read_jobs();
        let there = discovery_core::ai::installed(Path::new("/"));
        if !there {
            self.ai = None;
        } else if self.ai.is_none() {
            self.ai = Some(home().map(|h| discovery_core::ai::Settings::for_user(&h)).unwrap_or_default());
            self.claude = std::mem::take(&mut self.claude).refreshed();
        }
    }

    fn reread(&mut self) {
        self.read_at = Instant::now();
        self.read_setup();
        self.file_history = unit_enabled("discovery-home-snapshot.timer");
        self.help_installed = flatpak_has(REMOTE_HELP);
        let l = Layout::from_env();
        self.rollback = deploy::rollback(&l);
        self.settings = Settings::read();
        let next_weekly = std::mem::take(&mut self.updates.next_weekly);
        self.updates = Updates::read();
        self.updates.next_weekly = next_weekly;
        if let Some(rep) = Report::load(&l) {
            self.report = Some(rep);
        }
        self.find_upgrade();
    }

    /// Where a restart was asked for: Home has the button too.
    fn restart_page(&self) -> Page {
        if self.page == Page::Home { Page::Home } else { Page::Updates }
    }

    fn start_update(&mut self) {
        if !self.upd.running {
            let run = self.upd.run + 1;
            self.upd = UpdRun { running: true, run, ..UpdRun::default() };
            if self.note.as_ref().map(|n| n.0 == Page::Updates).unwrap_or(false) {
                self.note = None;
            }
        }
    }

    /// The Pebble's change did not go in (the password prompt was closed,
    /// say): the settings must not claim it did.
    fn pebble_not_done(&mut self, before: MouseAction) {
        self.mouse.saved.set(MouseModel::Pebble, "middle", before.clone());
        self.mouse.conf.set(MouseModel::Pebble, "middle", before);
        if let Some(h) = home() {
            let _ = util::write_atomic(&h.join(mouse::CONF), self.mouse.saved.render().as_bytes(), 0o644);
        }
    }

    fn upd_state(&self) -> UpdState {
        if self.upd.running {
            if self.upd.preparing() {
                UpdState::Preparing
            } else {
                UpdState::Checking
            }
        } else if self.upd.failed.is_some() {
            UpdState::Failed
        } else if self.updates.waiting.is_some() {
            UpdState::Ready
        } else {
            UpdState::UpToDate
        }
    }

    /// The page's name in the side bar is the one marked, and Updates says
    /// when one is ready.
    fn sync_nav(&mut self) {
        let ready = self.updates.waiting.is_some();
        let ids: Vec<_> = self.nav.iter().collect();
        for id in ids {
            let Some(p) = self.nav.data::<Page>(id).copied() else { continue };
            // What runs on a page that is not the one being looked at.
            let job = self.job.as_ref().filter(|j| j.page != self.page && (j.page == p || inside(j.page) == Some(p)));
            let name = page_name(p);
            self.nav.text_set(id, match job {
                Some(j) if j.ask.is_some() => format!("{name} (asks you)"),
                Some(j) if !j.running() => format!("{name} (finished)"),
                _ if p == Page::Updates && ready => "Updates (1 ready)".into(),
                _ => name.to_string(),
            });
            if p == self.page || inside(self.page) == Some(p) {
                self.nav.activate(id);
            }
        }
    }

    /// Another page starts at its top. Every page is shown in the same
    /// scroll area, so without this a page opened as far down as the one
    /// before it had been scrolled, with its title out of sight.
    fn update(&mut self, msg: Msg) -> Task<Msg> {
        let was = self.page;
        let task = self.update_page(msg);
        self.sync_nav();
        // Closed while something was going (see CloseRequested): that is over now.
        if self.close_after && !self.upd.running && self.tv.busy.is_none() && self.free() {
            return iced::exit();
        }
        if self.page == was {
            return task;
        }
        self.open.clear();
        self.dots = None;
        Task::batch([task, to_top()])
    }

    fn update_page(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::TourNext => {
                self.tour = self.tour.map(|i| i + 1).filter(|i| *i < TOUR.len());
                self.tour_since = Instant::now();
            }
            Msg::TourBack => {
                self.tour = self.tour.map(|i| i.saturating_sub(1));
                self.tour_since = Instant::now();
            }
            Msg::TourTo(i) => {
                if self.tour.is_some() && i < TOUR.len() {
                    self.tour = Some(i);
                    self.tour_since = Instant::now();
                }
            }
            Msg::TourEnd => self.tour = None,
            Msg::TourAgain => {
                self.tour = Some(0);
                self.tour_since = Instant::now();
            }
            Msg::Go(p) => {
                // A finished command's panel, and the last result, make way
                // for their page once they have been seen. What ended while
                // another page was open waits there.
                if self.job.as_ref().is_some_and(|j| !j.running() && j.page == self.page) {
                    self.job = None;
                }
                if self.note.as_ref().is_some_and(|n| n.0 == self.page) {
                    self.note = None;
                }
                self.ask = None;
                self.page = p;
                if p == Page::Android {
                    return work(|| { AndroidUi::read() }, Msg::AndroidRead);
                }
            }
            Msg::Focus(on) => {
                self.focused = on;
                if on {
                    self.read_setup();
                }
                // A window left open for days: when it is looked at again it
                // shows what is true now (an update the weekly run prepared,
                // a newer health check), not what was true when it opened.
                if on && !self.upd.running && self.free() && self.read_at.elapsed() > Duration::from_secs(30) {
                    self.reread();
                }
                // Back from the browser: a set just downloaded can be offered.
                if on && self.page == Page::Personal {
                    self.icon_downloads = home().map(|h| discovery_core::icons::icon_downloads(&h)).unwrap_or_default();
                }
                // Back from a box's terminal: one may have been made.
                if on && self.page == Page::Boxes {
                    return work(read_boxes, Msg::BoxesRead);
                }
            }
            Msg::CloseRequested => {
                // Closing would stop the update halfway; it is safe, but wasted work.
                if self.upd.running {
                    self.close_after = true;
                    self.page = Page::Updates;
                    self.note = Some((Page::Updates, "The update is still being prepared. Ground Control closes by itself when it is done.".into(), true));
                } else if let Some(j) = self.job.as_ref().filter(|j| j.running() && j.ask.is_none()) {
                    self.close_after = true;
                    self.page = j.page;
                    self.note = Some((j.page, "This is still running. Ground Control closes by itself when it is done.".into(), true));
                } else if let Some(page) = self.busy.as_ref().map(|b| b.0).filter(|_| !self.close_after) {
                    // A change being made (firmware, dictation, a fix) loses its
                    // footing when the window goes (5.148). Closed a second
                    // time, it goes anyway.
                    self.close_after = true;
                    self.page = page;
                    self.note = Some((page, "This is still running. Ground Control closes by itself when it is done.".into(), true));
                } else if self.tv.busy.is_some() && !self.close_after {
                    // Cut off halfway, the hotspot could be on with nothing to
                    // switch it off later, or the Wi-Fi from before not back.
                    self.close_after = true;
                    self.page = Page::Settings;
                    self.note = Some((Page::Settings, "The TV hotspot is still at it. Ground Control closes by itself when it is done.".into(), true));
                } else {
                    // A command waiting for an answer ends with its window, nothing done.
                    return iced::exit();
                }
            }
            m @ (Msg::CheckAgain | Msg::CheckQuietly) => {
                if !self.checking {
                    self.checking = true;
                    let ask = matches!(m, Msg::CheckAgain);
                    return work(move || { check_now(ask) }, |r| match r {
                        Ok(r) => Msg::Checked(r),
                        Err(why) => Msg::CheckFailed(why),
                    });
                }
            }
            Msg::Checked(r) => {
                self.checking = false;
                if r.is_some() {
                    self.report = r;
                }
            }
            Msg::CheckFailed(why) => {
                self.checking = false;
                let page = if self.page == Page::Tools { Page::Tools } else { Page::Home };
                self.note = Some((page, why, false));
            }
            Msg::Fix(name) => {
                // In a panel that names its steps, like the fixes on Fix a problem.
                return self.start_job(self.page, health::fix_title(&name), &["fix", &name]);
            }
            Msg::Set(which, on) => {
                let word = if on { "on" } else { "off" }.to_string();
                match which {
                    // These ask questions: a finger on the reader, a PIN.
                    Switch::Fingerprint => return self.start_job(Page::Settings, "Fingerprint sign-in", &["fingerprint", &word]),
                    Switch::Pin => return self.start_job(Page::Settings, "PIN unlock", &["pin-unlock", &word]),
                    Switch::SignInOnce => return self.run_admin(Page::Settings, "Changing sign-in\u{2026}", vec!["sign-in-once".into(), word]),
                    Switch::Hotspot => return self.run_admin(Page::Updates, "Changing updates\u{2026}", vec!["hotspot-updates".into(), word]),
                    Switch::Weekly => return self.run_admin(Page::Updates, "Changing updates\u{2026}", vec!["weekly-updates".into(), word]),
                    Switch::Scheduler => return self.run_admin(Page::Tools, "Changing the scheduler\u{2026}", vec!["scheduler".into(), word]),
                    Switch::ReadOnly => return self.run_admin(Page::Settings, "Changing system file protection\u{2026}", vec!["read-only".into(), word]),
                    Switch::AppArmor => return self.run_admin(Page::Settings, "Changing app protection\u{2026}", vec!["apparmor".into(), word]),
                }
            }
            Msg::UnlockPreview(name) => {
                self.note = Some((Page::Personal, "Playing the preview full screen. It closes by itself when it ends.".into(), true));
                return work(move || {
                        // Runs until the preview closes; only a failure has something to say.
                        match Command::new(UNLOCK_PREVIEW).arg(name).stdin(Stdio::null()).stdout(Stdio::null()).output() {
                            Ok(o) if o.status.success() => None,
                            Ok(o) => Some(
                                String::from_utf8_lossy(&o.stderr).lines().last().map(str::to_string).unwrap_or_else(|| "The preview could not open.".into()),
                            ),
                            Err(_) => Some("The preview could not open (its helper is missing).".into()),
                        }
                    },
                    Msg::PreviewDone,
                );
            }
            Msg::PreviewDone(why) => {
                // Only the preview's own note is replaced: a result that
                // arrived on another page while it played stays.
                match why {
                    Some(t) => self.note = Some((Page::Personal, t, false)),
                    None => {
                        if self.note.as_ref().is_some_and(|n| n.0 == Page::Personal && n.1.starts_with("Playing the preview")) {
                            self.note = None;
                        }
                    }
                }
            }
            Msg::UnlockDesign(name) => {
                if self.settings.unlock != name {
                    return self.run_admin(Page::Personal, "Changing the unlock screen\u{2026}", vec!["unlock-screen".into(), name.into()]);
                }
            }
            Msg::Done(page, r) => {
                self.busy = None;
                // Closing the window must not take the reason along.
                if r.as_ref().is_err_and(|why| !why.starts_with("Cancelled")) {
                    self.close_after = false;
                }
                self.reread();
                if page == Page::Android {
                    self.ask = None;
                    self.android = AndroidUi::read();
                }
                self.note = Some(match r {
                    Ok(t) => (page, if t.is_empty() { "Done.".into() } else { t }, true),
                    Err(t) => (page, t, false),
                });
                // A switch may have turned the weekly timer on or off.
                if page == Page::Settings || page == Page::Updates {
                    return work(|| { Updates::next_weekly_day() }, Msg::NextWeekly);
                }
            }
            Msg::Tool(i) => {
                if let Some((_, name, _, args)) = TOOL_LIST.get(i) {
                    return self.start_job(self.page, name, args);
                }
            }
            Msg::UpdCheck => {
                self.page = Page::Updates;
                self.find_upgrade();
                self.start_update();
                return self.check_online();
            }
            Msg::UpdAnyway => {
                self.page = Page::Updates;
                if !self.upd.running {
                    self.start_update();
                    self.upd.anyway = true;
                }
            }
            Msg::UpdNews => {
                if let Some((_, link)) = self.updates.held.clone().filter(|(_, link)| link.starts_with("https://")) {
                    self.launch("xdg-open", &[&link]);
                }
            }
            Msg::OnlineChecked(l) => self.online = l,
            Msg::NextWeekly(day) => self.updates.next_weekly = day,
            Msg::Firmware => {
                return self.run_admin_at_top(Page::Updates, "Looking for firmware updates\u{2026}", vec!["firmware".into(), "update".into()]);
            }
            Msg::UpgradeNow => {
                // A downloaded file of the same build or newer needs no
                // download. One that is not signed by DiscoveryOS is passed
                // over for GitHub's build (upgrade_in_window).
                let file = match (&self.upgrade, &self.online) {
                    (Some((f, v)), o) if o.as_ref().map(|o| !discovery_core::release::newer(&o.version, v)).unwrap_or(true) => Some(util::path_str(f).to_string()),
                    (_, Some(_)) => None,
                    _ => return Task::none(),
                };
                let mut args = vec!["upgrade"];
                args.extend(file.as_deref());
                return self.start_job(Page::Updates, "Upgrade", &args);
            }
            Msg::SecureBoot => return self.start_job(Page::Settings, "Secure Boot", &["secureboot"]),
            Msg::Job(run, m) => return self.job_update(run, m),
            Msg::Fold(5) => {
                // Opening looks for mice again (one may have been turned on since).
                if !self.mouse.open && self.mouse.conf == self.mouse.saved && !self.mouse.busy {
                    let open = self.mouse.open;
                    self.mouse = MouseUi { open, ..MouseUi::read() };
                }
                self.mouse.open = !self.mouse.open;
            }
            Msg::MouseSel(m) => {
                self.mouse.sel = Some(m);
                self.mouse.typing = None;
            }
            Msg::MousePick(id, dir, choice) => {
                let Some(m) = self.mouse.sel else { return Task::none() };
                let a = match choice {
                    MouseChoice::Default => MouseAction::Default,
                    MouseChoice::Preset(i) => MouseAction::Keys(mouse::PRESETS[i].1.to_string()),
                    MouseChoice::Dictate => MouseAction::Dictate,
                    MouseChoice::DictateHold => MouseAction::DictateHold,
                    MouseChoice::Gestures => MouseAction::Gestures(vec![MouseAction::Default; 4]),
                    MouseChoice::Keys(k) => MouseAction::Keys(k),
                    MouseChoice::Other => {
                        self.mouse.typing = Some((id, dir));
                        self.mouse.combo.clear();
                        return Task::none();
                    }
                };
                self.mouse.typing = None;
                if m == MouseModel::Pebble && (!self.free() || self.mouse.busy) {
                    self.say_not_now(Page::Settings);
                    return Task::none();
                }
                match dir {
                    None => self.mouse.conf.set(m, id, a),
                    Some(d) => {
                        if let MouseAction::Gestures(mut g) = self.mouse.conf.get(m, id) {
                            g.resize(4, MouseAction::Default);
                            g[d] = a;
                            self.mouse.conf.set(m, id, MouseAction::Gestures(g));
                        }
                    }
                }
                // Each choice is saved as it is made; one made while another
                // is being saved goes in right after it.
                return self.update(Msg::MouseSave);
            }
            Msg::AndroidPick => return pick_path("A folder Android apps may open", true, Msg::AndroidPicked),
            Msg::AndroidRead(a) => self.android = a,
            Msg::AndroidShow(file, on) => {
                // Only the list changes: the rest is not asked again (asking a
                // running Android takes half a second, which the switch waited on).
                if let Some(h) = home() {
                    let _ = discovery_core::android::set_shown(&h, &file, on);
                    self.android.apps = discovery_core::android::launchers(&h, Path::new("/usr/share/applications"));
                }
            }
            Msg::AndroidRun(args) => return self.run_admin(Page::Android, "Changing Android\u{2026} (it restarts, which takes a minute or two)", args),
            Msg::AndroidUser(what, arg) => {
                if !self.free() {
                    self.say_not_now(Page::Android);
                    return Task::none();
                }
                let doing = match what {
                    "start" => "Starting Android\u{2026}",
                    "stop" => "Stopping Android\u{2026}",
                    "remove" => "Removing the app from Android\u{2026}",
                    _ => "Opening Android\u{2026}",
                };
                self.busy = Some((Page::Android, doing.into()));
                self.note = None;
                return work(move || {
                        let mut a = vec!["android", what];
                        if let Some(x) = &arg {
                            a.push(x.as_str());
                        }
                        let mut argv = vec![DISCOVERY];
                        argv.extend(a);
                        match util::run(&argv) {
                            Ok(o) if o.code == 0 => {
                                if what == "start" {
                                    std::thread::sleep(Duration::from_secs(8));
                                }
                                Ok(o.out.lines().last().unwrap_or("").to_string())
                            }
                            Ok(o) => Err(why_words(o.err.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or(""))),
                            Err(e) => Err(e.to_string()),
                        }
                    },
                    Msg::AndroidUserDone,
                );
            }
            Msg::AndroidUserDone(r) => {
                self.busy = None;
                self.android = AndroidUi::read();
                self.note = match r {
                    Ok(t) => (!t.is_empty()).then_some((Page::Android, t, true)),
                    Err(t) => Some((Page::Android, t, false)),
                };
            }
            Msg::Ask(what) => self.ask = Some(what),
            Msg::Asked(yes) => {
                if let Some(what) = self.ask.take().filter(|_| yes) {
                    return self.update(what.go());
                }
            }
            Msg::AndroidPicked(None) => {}
            Msg::AndroidPicked(Some(path)) => {
                let Some(dir) = plain_path(&path) else { return Task::none() };
                return self.run_admin(Page::Android, "Sharing the folder with Android\u{2026} (the first time takes a few minutes)", vec!["android".into(), "share".into(), dir]);
            }
            Msg::AndroidUnshare(path) => {
                return self.run_admin(Page::Android, "Taking the folder back from Android\u{2026}", vec!["android".into(), "unshare".into(), path.to_string_lossy().to_string()]);
            }
            Msg::LaunchGet => {
                // Set up in the background on the system, like any app from
                // Change your apps (5.26); Home shows how far along it is.
                return self.run_admin(Page::Settings, "Adding Keyboard Configurator\u{2026}", vec!["apps".into(), "--add".into(), "app/keyboardconfig".into()]);
            }
            Msg::LaunchOpen(id) => {
                self.launch("gtk-launch", &[&id]);
            }
            Msg::MouseReconnect => {
                self.mouse.busy = true;
                return work(|| { mouse::restart_solaar(false).map(|_| "Solaar started over. Your mouse buttons should work again.".to_string()).map_err(|e| sentence_case(&e.0)) }, Msg::MouseReconnected);
            }
            Msg::MouseReconnected(r) => {
                self.mouse.busy = false;
                let open = self.mouse.open;
                let edits = self.mouse.conf.clone();
                let saved = self.mouse.saved.clone();
                let sel = self.mouse.sel;
                self.mouse = MouseUi { open, sel, ..MouseUi::read() };
                if edits != saved {
                    self.mouse.conf = edits;
                    self.mouse.saved = saved;
                }
                self.note = Some(match r {
                    Ok(t) => (Page::Settings, t, true),
                    Err(t) => (Page::Settings, t, false),
                });
                if self.mouse.conf != self.mouse.saved {
                    return self.update(Msg::MouseSave);
                }
            }
            Msg::MouseCombo(t) => self.mouse.combo = t,
            Msg::MouseComboDone => {
                if let (Some((id, dir)), Some(k)) = (self.mouse.typing, mouse::normalize(&self.mouse.combo)) {
                    return self.update(Msg::MousePick(id, dir, MouseChoice::Keys(k)));
                }
            }
            Msg::MouseUndo => {
                if let Some(before) = home().and_then(|h| mouse::previous(&h)) {
                    self.mouse.conf = before;
                    return self.update(Msg::MouseSave);
                }
            }
            Msg::MouseSave => {
                if self.mouse.busy {
                    return Task::none();
                }
                let Some(h) = home() else { return Task::none() };
                let c = self.mouse.conf.clone();
                if let Err(e) = c.save(&h) {
                    self.note = Some((Page::Settings, format!("The mouse settings could not be saved: {}.", e.0), false));
                    return Task::none();
                }
                let mx = |x: &mouse::Conf| (x.mice.get(&MouseModel::Mx3).cloned(), x.mice.get(&MouseModel::Mx4).cloned());
                let mx_changed = mx(&c) != mx(&self.mouse.saved);
                // What the Pebble did until now, when that is what changes.
                let before = self.mouse.saved.get(MouseModel::Pebble, "middle");
                let pebble = (c.get(MouseModel::Pebble, "middle") != before).then_some(before);
                self.mouse.saved = c.clone();
                self.mouse.typing = None;
                if mx_changed {
                    self.mouse.busy = true;
                    self.note = Some((Page::Settings, "Saving the mouse buttons\u{2026}".into(), true));
                    return work(move || { mouse_apply(c) }, move |r| Msg::MouseSaved(r, pebble.clone()));
                }
                if pebble.is_some() {
                    return self.update(Msg::MouseSaved(Ok(String::new()), pebble));
                }
            }
            Msg::MouseSaved(r, pebble) => {
                self.mouse.busy = false;
                let ok = r.is_ok();
                self.note = Some(match r {
                    Ok(t) => (Page::Settings, if t.is_empty() { "Saved.".into() } else { t }, true),
                    Err(t) => (Page::Settings, t, false),
                });
                if let Some(before) = pebble {
                    if !ok || self.busy.is_some() {
                        self.pebble_not_done(before);
                        return Task::none();
                    }
                    let mut args = vec!["mouse".to_string(), "keyd".to_string()];
                    args.extend(self.mouse.conf.get(MouseModel::Pebble, "middle").to_conf().split_whitespace().map(String::from));
                    self.busy = Some((Page::Settings, "Changing the Pebble's wheel click\u{2026}".into()));
                    self.note = None;
                    return work(move || { as_admin(args) }, move |r| Msg::PebbleSaved(r, before.clone()));
                }
                if self.mouse.conf != self.mouse.saved {
                    return self.update(Msg::MouseSave);
                }
            }
            Msg::PebbleSaved(r, before) => {
                if r.is_err() {
                    self.pebble_not_done(before);
                }
                return self.update(Msg::Done(Page::Settings, r));
            }
            Msg::AppDrives(d, more) => (self.app_drives, self.app_drive_more) = (d, more),
            Msg::AppDrive(what, title, drive) => {
                let mut args = vec!["app-drive", what];
                if !drive.is_empty() {
                    args.extend(["--drive", &drive]);
                }
                return self.start_job(Page::Apps, title, &args);
            }
            Msg::Fold(9) => self.app_drive_open = !self.app_drive_open,
            Msg::Fold(0) => self.more_fixes = !self.more_fixes,
            Msg::Fold(2) => self.old_versions = !self.old_versions,
            Msg::Fold(3) => self.claude_settings = !self.claude_settings,
            Msg::Open(key) => {
                if !self.open.remove(&key) {
                    self.open.insert(key);
                }
            }
            Msg::Dots(key) => self.dots = key,
            Msg::Tabbed => return Task::perform(async { std::thread::sleep(Duration::from_millis(30)) }, |_| Msg::InSight),
            Msg::InSight => return keys::show(),
            Msg::Walk(down) => return keys::walk(down),
            Msg::Picked(msg) => {
                self.dots = None;
                return self.update_page(*msg);
            }
            Msg::Fold(7) => {
                self.perm_open = !self.perm_open;
                if self.perm_open {
                    if let Some(h) = home() {
                        let _ = discovery_core::perms::refresh(Path::new("/"), &h);
                        self.perms = discovery_core::perms::list(Path::new("/"), &h);
                    }
                }
            }
            Msg::Fold(8) => {
                self.mic.open = !self.mic.open;
                if self.mic.open {
                    self.mic.read();
                }
            }
            Msg::Fold(11) => {
                self.tv.open = !self.tv.open;
                self.tv.show_code = false;
                if self.tv.open {
                    return Task::batch([Task::done(Msg::TvLook), Task::done(Msg::TvServices)]);
                }
            }
            Msg::TvLook => {
                if !self.tv.reading && self.tv.busy.is_none() {
                    self.tv.reading = true;
                    return work(discovery_core::tv::state, Msg::TvRead);
                }
            }
            Msg::TvRead(s) => {
                self.tv.reading = false;
                // Read before a switch that is on its way: out of date.
                if self.tv.busy.is_none() {
                    self.tv.take(s);
                }
            }
            Msg::TvSwitch(on) => {
                if self.tv.busy.is_some() {
                    return Task::none();
                }
                self.tv.busy = Some(if on { "Starting\u{2026}" } else { "Stopping\u{2026}" });
                self.tv.fault = None;
                return work(
                    move || {
                        let me = std::env::var("USER").ok().filter(|u| !u.is_empty());
                        let done = if on { discovery_core::tv::on(me.as_deref(), |_| {}) } else { discovery_core::tv::off().map(|_| discovery_core::tv::state()) };
                        done.map_err(|e| e.to_string())
                    },
                    Msg::TvDone,
                );
            }
            Msg::TvDone(r) => {
                self.tv.busy = None;
                match r {
                    Ok(s) => self.tv.take(s),
                    Err(e) => {
                        // Why has to be read: the window stays after all.
                        if std::mem::take(&mut self.close_after) {
                            self.note = None;
                        }
                        self.tv.fault = Some(sentence_case(&e));
                        return Task::done(Msg::TvLook);
                    }
                }
            }
            Msg::TvServices => {
                if !self.tv.looking {
                    self.tv.looking = true;
                    return work(discovery_core::tv_services::list, Msg::TvFound);
                }
            }
            Msg::TvFound(all) => {
                self.tv.looking = false;
                self.tv.services = Some(all);
            }
            Msg::TvAllow(port, on) => {
                let Some(name) = self.tv.services.iter().flatten().find(|s| s.port == port).map(|s| s.name.clone()) else { return Task::none() };
                if self.tv.setting.is_some() {
                    return Task::none();
                }
                self.tv.setting = Some(port);
                self.tv.fault = None;
                let mut args = vec!["tv".to_string(), if on { "allow" } else { "block" }.into(), port.to_string()];
                args.extend(on.then_some(name));
                return work(move || as_admin(args).map(|_| (port, on)), Msg::TvAllowed);
            }
            Msg::TvAllowed(r) => {
                self.tv.setting = None;
                match r {
                    Ok((port, on)) => {
                        if let Some(s) = self.tv.services.iter_mut().flatten().find(|s| s.port == port) {
                            s.on = on;
                        }
                    }
                    Err(e) => self.tv.fault = Some(e),
                }
            }
            Msg::TvCode => self.tv.show_code = !self.tv.show_code,
            Msg::MicTest => {
                if self.mic.testing {
                    return Task::none();
                }
                self.mic.read();
                let mics = self.mic.state.as_ref().map(|st| st.mics.clone()).unwrap_or_default();
                if mics.is_empty() {
                    return Task::none();
                }
                self.mic.testing = true;
                self.mic.heard.clear();
                self.mic.note = None;
                self.mic.tested = mics.iter().map(|m| m.name.clone()).collect();
                self.mic.level = vec![0.0; mics.len()];
                self.mic.peak = vec![0.0; mics.len()];
                let (tx, rx) = mpsc::unbounded();
                std::thread::spawn(move || {
                    let send = std::sync::Mutex::new(tx);
                    let found = discovery_core::mic::listen_all(&mics, 5, &|i, l| {
                        let _ = send.lock().map(|t| t.unbounded_send(Msg::MicLevel(i, l)));
                    });
                    let _ = send.lock().map(|t| t.unbounded_send(Msg::MicHeard(found)));
                });
                return Task::run(rx, |m| m);
            }
            Msg::MicLevel(i, l) => {
                if let (Some(now), Some(top)) = (self.mic.level.get_mut(i), self.mic.peak.get_mut(i)) {
                    *now = l;
                    *top = top.max(l);
                }
            }
            Msg::MicHeard(found) => {
                self.mic.testing = false;
                self.mic.level.iter_mut().for_each(|l| *l = 0.0);
                self.mic.heard = found;
            }
            Msg::MicFix(p) => {
                if let Some(st) = self.mic.state.clone() {
                    self.mic.note = Some(match discovery_core::mic::fix(&st, &p) {
                        Ok(()) => ("Done. Test it again to hear the difference.".into(), true),
                        Err(e) => (format!("That could not be changed: {e}"), false),
                    });
                }
                self.mic.read();
            }
            Msg::MicUse(name) => {
                self.mic.note = Some(match discovery_core::mic::use_mic(&name) {
                    Ok(()) => ("Every app and website uses this microphone now, also after a restart. A website that was already open needs reloading.".into(), true),
                    Err(e) => (format!("That could not be changed: {e}"), false),
                });
                self.mic.read();
            }
            Msg::PermSet(id, k, v) => self.perm_change(&id, |h| discovery_core::perms::answer(Path::new("/"), h, &id, &[(k, v)])),
            Msg::PermFolders(id) => self.perm_folders = if self.perm_folders.as_deref() == Some(id.as_str()) { None } else { Some(id) },
            Msg::PermFolder(id, entries, mode) => self.perm_change(&id, |h| discovery_core::perms::set_folders(Path::new("/"), h, &id, &entries, mode)),
            Msg::PermAdd(id) => return pick_path("A folder this app may open", true, move |p| Msg::PermAdded(id.clone(), p)),
            Msg::PermAdded(_, None) => {}
            Msg::PermAdded(id, Some(path)) => self.perm_change(&id, |h| {
                let e = discovery_core::perms::folder_entry(h, &path)?;
                discovery_core::perms::set_folders(Path::new("/"), h, &id, &[e], discovery_core::perms::Mode::See)
            }),
            Msg::Fold(10) => self.good_checks = !self.good_checks,
            Msg::Fold(_) => self.all_checks = !self.all_checks,
            Msg::CosmicSettings(page) => {
                self.launch("cosmic-settings", &[page]);
            }
            Msg::Upd(UpdEv::Line(l)) => self.upd.line(&l),
            Msg::Upd(UpdEv::End(code, why)) => {
                self.upd.running = false;
                // The word about closing the window (CloseRequested) is over.
                if self.close_after && self.note.as_ref().is_some_and(|n| n.0 == Page::Updates) {
                    self.note = None;
                }
                self.reread();
                match code {
                    0 => {
                        self.upd.failed = None;
                        let said = self.upd.said.iter().rev().find(|l| l.starts_with("The system is up to date") || l.starts_with("Update ready")).cloned();
                        // An update that waits on Arch's news says so on the page itself.
                        if let Some(s) = said.filter(|_| self.updates.held.is_none()) {
                            self.note = Some((Page::Updates, s, true));
                        }
                    }
                    126 | 127 => {
                        self.upd.failed = None;
                        self.note = Some((Page::Updates, "Cancelled. Nothing was changed.".into(), false));
                    }
                    // "Try again later": the weekly update is being prepared
                    // in the background right now. Not a failure.
                    75 => {
                        self.upd.failed = None;
                        let why = why.trim();
                        self.note = Some((Page::Updates, if why.is_empty() { "An update is already being prepared in the background.".into() } else { why.to_string() }, true));
                    }
                    _ => {
                        let why = if why.is_empty() { self.upd.said.last().cloned().unwrap_or_default() } else { why };
                        let why = why.trim_start_matches("discovery:").trim_start_matches("error:").trim();
                        // The page adds "Nothing was changed" itself: not twice.
                        let why = why.strip_suffix("Nothing was changed.").unwrap_or(why).trim();
                        // Closing the window must not take the reason along.
                        self.close_after = false;
                        self.upd.failed = Some(if why.is_empty() { "It stopped without saying why. What it printed is in ~/.local/state/discovery/ground-control-update.log.".into() } else { sentence_case(why) });
                    }
                }
            }
            Msg::UpdRestart => {
                // A restart can be refused (something asked the computer to wait): say so.
                // From a finished command's panel: what comes of it shows on Updates.
                if self.job.take().is_some() {
                    self.page = Page::Updates;
                }
                self.note = Some((self.restart_page(), "Restarting\u{2026}".into(), true));
                return work(|| { util::run(&["systemctl", "reboot"]).map(|o| o.code == 0).unwrap_or(false) }, Msg::UpdRestarted);
            }
            Msg::UpdRestarted(ok) => {
                if !ok {
                    self.note = Some((self.restart_page(), "The computer could not restart just now. Try again, or restart from the power button in the panel.".into(), false));
                }
            }
            Msg::UpdLater => {
                self.page = Page::Home;
                self.note = Some((Page::Home, "The update starts being used at your next restart.".into(), true));
            }
            Msg::UpdDrop => {
                return self.run_admin(Page::Updates, "Removing the waiting update\u{2026}", vec!["update".into(), "--cancel".into()]);
            }
            Msg::GoBackTo(id) => {
                // In a panel of its own, as Go back a version on Fix a problem
                // is: everything it says shows (that it happens at the next
                // restart), with Restart now beside it. Before, only its last
                // line showed ("Your files in your home folder are not
                // affected."), in the card at the top of a page that was
                // scrolled to its end.
                return self.start_job(Page::Updates, "Go back to this version", &["back", &id]);
            }
            Msg::Apps => {
                // One window of it: pressed again, that one comes forward.
                if self.apps_open.as_ref().is_some_and(|runs| runs.load(Ordering::Relaxed)) {
                    std::thread::spawn(|| crate::front::bring("org.discoveryos.Installer"));
                } else {
                    self.apps_open = self.launch(INSTALLER, &["--apps"]);
                }
            }
            Msg::Help => {
                if self.help_installed {
                    self.launch("flatpak", &["run", REMOTE_HELP]);
                } else if !self.help_busy {
                    self.help_busy = true;
                    self.help_note = "Downloading (about 45 MB)\u{2026}".into();
                    return work(|| {
                            match util::run(&["flatpak", "install", "--noninteractive", "--assumeyes", "flathub", REMOTE_HELP]) {
                                Ok(o) if o.code == 0 => Ok(()),
                                _ => Err("It could not be downloaded. Check that you're online and try again.".to_string()),
                            }
                        },
                        Msg::HelpReady,
                    );
                }
            }
            Msg::HelpReady(r) => {
                self.help_busy = false;
                match r {
                    Ok(()) => {
                        self.help_installed = true;
                        self.help_note = "Ready. It shows an ID and a one-time password: read both to the person helping you.".into();
                        self.launch("flatpak", &["run", REMOTE_HELP]);
                    }
                    Err(why) => self.help_note = why,
                }
            }
            Msg::Guide => {
                self.launch("xdg-open", &[GUIDE]);
            }
            Msg::BugInput(v) => self.bug.input = v,
            Msg::BugAi(on) => self.bug.no_ai = !on,
            Msg::BugSend => {
                let sentence = self.bug.input.trim().to_string();
                if sentence.is_empty() || self.bug.busy {
                    return Task::none();
                }
                self.bug.busy = true;
                self.bug.made = None;
                let use_ai = self.bug.ai && !self.bug.no_ai;
                let crash = self.bug.crash.clone();
                return work(move || { make_bug(sentence, crash, use_ai) }, Msg::BugMade);
            }
            Msg::BugMade(r) => {
                self.bug.busy = false;
                if r.is_ok() {
                    self.bug.input.clear();
                }
                // What was typed stays when the report could not be made (5.78).
                let input = std::mem::take(&mut self.bug.input);
                let crash = self.bug.crash.take().filter(|_| r.is_err());
                let made = Some(r);
                self.bug = BugUi { made, input, crash, first: self.bug.first, no_ai: self.bug.no_ai, ..BugUi::read() };
            }
            Msg::BugOpen => {
                if let Some(h) = home() {
                    self.launch("xdg-open", &[util::path_str(&discovery_core::bug::reports_dir(&h))]);
                }
            }
            Msg::Build(i) => self.build_open = if self.build_open == Some(i) { None } else { Some(i) },
            Msg::AtSignIn(on) => {
                if let Some(f) = autostart_file() {
                    if on {
                        let entry = "[Desktop Entry]\nType=Application\nName=Ground Control\nExec=ground-control\nIcon=org.discoveryos.Welcome\nTerminal=false\n";
                        let _ = util::write_atomic(&f, entry.as_bytes(), 0o644);
                    } else {
                        let _ = std::fs::remove_file(&f);
                    }
                    // The switch shows what is there: a full drive can refuse the file.
                    self.at_sign_in = f.exists();
                }
            }
            Msg::RollbackKeep => {
                return self.run_admin(Page::Home, "Noting your choice\u{2026}", vec!["failed-update".into(), "--ok".into()]);
            }
            Msg::RollbackRetry => {
                // Answer the notice (in the background: it can ask for the
                // password), then prepare the update again right here.
                if self.busy.is_none() {
                    self.busy = Some((Page::Home, "Getting ready to try again\u{2026}".into()));
                    self.note = None;
                    return work(|| { as_admin(vec!["failed-update".into(), "--ok".into()]) }, Msg::RollbackRetried);
                }
            }
            Msg::RollbackRetried(r) => {
                self.busy = None;
                match r {
                    Ok(_) => {
                        self.rollback = deploy::rollback(&Layout::from_env());
                        self.page = Page::Updates;
                        self.start_update();
                    }
                    // Not answered (cancelled at the password): nothing is started.
                    Err(why) => self.note = Some((Page::Home, why, false)),
                }
            }
            Msg::RollbackReport => {
                self.note = Some((Page::Home, "Saving the report\u{2026}".into(), true));
                return work(|| {
                        match util::run(&[DISCOVERY, "failed-update", "--report"]) {
                            Ok(o) if o.code == 0 => Ok(o.out.trim().to_string()),
                            Ok(o) => Err(o.err.trim().to_string()),
                            Err(e) => Err(e.to_string()),
                        }
                    },
                    Msg::RollbackReported,
                );
            }
            Msg::RollbackReported(r) => {
                self.note = Some(match r {
                    Ok(path) => {
                        self.launch("xdg-open", &[&path]);
                        (Page::Home, format!("Saved as {path}. Send that file to whoever is helping you."), true)
                    }
                    Err(why) => (Page::Home, format!("The report could not be saved: {why}"), false),
                });
            }
            Msg::BoxesRead(b) => self.boxes = b,
            Msg::BoxOpen(name) => {
                self.launch("cosmic-term", &["-e", name]);
            }
            Msg::BoxRemove(name) => {
                if !self.free() {
                    self.say_not_now(Page::Boxes);
                    return Task::none();
                }
                self.busy = Some((Page::Boxes, format!("Removing the {} box\u{2026}", box_title(&name))));
                self.note = None;
                return work(move || {
                        let r = match util::run(&[BOX_SCRIPT, "--remove", &name]) {
                            Ok(o) if o.code == 0 => Ok(()),
                            Ok(o) => Err(why_words(o.out.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or(""))),
                            Err(e) => Err(why_words(&e.to_string())),
                        };
                        (r, read_boxes())
                    },
                    |(r, b)| Msg::BoxRemoved(r, b),
                );
            }
            Msg::BoxRemoved(r, b) => {
                self.busy = None;
                self.boxes = b;
                self.note = Some(match r {
                    Ok(()) => (Page::Boxes, "The box and the apps in it are gone. Its settings are kept for the next time.".into(), true),
                    Err(why) => (Page::Boxes, if why.is_empty() { "The box could not be removed.".into() } else { why }, false),
                });
            }
            Msg::Look => {}
            Msg::AiFolder(f, on) => {
                self.change_ai(|s| {
                    s.folders.retain(|x| x != &f);
                    if on {
                        s.folders.push(f);
                        s.files = true;
                    }
                });
            }
            Msg::AiPick(never) => {
                let title = if never { "A folder the assistant must never look in" } else { "A folder the assistant may look in" };
                return pick_path(title, true, move |p| Msg::AiPicked(never, p));
            }
            Msg::AiPicked(_, None) | Msg::ModelsPicked(None) | Msg::RestorePicked(None) => {}
            Msg::AiPicked(never, Some(path)) => {
                // Folders in the home folder are kept by name (Documents/Notes), others in full.
                let f = match home().and_then(|h| path.strip_prefix(&h).ok().map(|r| r.to_string_lossy().to_string())) {
                    Some(rel) if !rel.is_empty() => rel,
                    Some(_) => {
                        self.note = Some((Page::Ai, "Pick a folder inside your home folder, not the whole home folder.".into(), false));
                        return Task::none();
                    }
                    None => path.to_string_lossy().trim_end_matches('/').to_string(),
                };
                if plain_path(Path::new(&f)).is_none() {
                    return Task::none();
                }
                self.change_ai(|s| {
                    s.folders.retain(|x| x != &f);
                    s.never.retain(|x| x != &f);
                    if never {
                        s.never.push(f);
                    } else {
                        s.folders.push(f);
                        s.files = true;
                    }
                });
            }
            Msg::AiNever(f) => {
                self.change_ai(|s| s.never.retain(|x| x != &f));
            }
            Msg::AiEdit(f, on) => {
                let mut flipped = false;
                self.change_ai(|s| {
                    let before = !s.editable().is_empty();
                    s.set_edit(&f, on);
                    flipped = before != !s.editable().is_empty();
                });
                // The chat page learns whether it may change files at all
                // when the files service starts (as `discovery ai edit`).
                if flipped {
                    spawn("systemctl", &["--user", "try-restart", "discovery-ai-files.service", "discovery-ai-webui.service"]);
                }
            }
            Msg::ModelsPick => return pick_path("A folder to keep AI models in", true, Msg::ModelsPicked),
            Msg::ModelsPicked(Some(path)) => {
                let Some(dir) = plain_path(&path) else { return Task::none() };
                return self.run_admin(Page::Ai, "Changing where models are kept\u{2026}", vec!["ai".into(), "models".into(), dir]);
            }
            Msg::RestorePick(folder) => {
                let title = if folder { "The folder to bring back an earlier copy of" } else { "The file to bring back an earlier copy of" };
                return pick_path(title, folder, Msg::RestorePicked);
            }
            Msg::BackupFolder(f, on) => {
                // A folder unticked stays in sight, in the list below.
                if !on && self.backup_pick.folders.contains(&f) {
                    self.open.insert("more-folders".into());
                }
                self.change_backup_pick(|p| {
                    p.folders.retain(|x| x != &f);
                    if on {
                        p.folders.push(f);
                    }
                    p.everything = false;
                });
            }
            Msg::BackupEverything(on) => {
                self.change_backup_pick(|p| p.everything = on);
            }
            Msg::BackupPick => return pick_path("A folder to back up", true, Msg::BackupPicked),
            Msg::BackupPicked(None) => {}
            Msg::BackupPicked(Some(path)) => {
                let Some(h) = home() else { return Task::none() };
                let rel = path.strip_prefix(&h).ok().map(|r| r.to_string_lossy().to_string());
                match rel.as_deref().and_then(discovery_core::backup::clean_folder) {
                    Some(f) => {
                        self.change_backup_pick(|p| {
                            if !p.folders.contains(&f) {
                                p.folders.push(f);
                            }
                            p.everything = false;
                        });
                    }
                    None => self.note = Some((Page::Backup, "Pick a folder inside your home folder. Other drives are never backed up.".into(), false)),
                }
            }
            Msg::RestorePicked(Some(path)) => {
                // It lists the earlier copies and asks which one; the copy
                // is put beside the file, never over it.
                return self.start_job(Page::Backup, "Bring a file back", &["restore", util::path_str(&path)]);
            }
            Msg::JobsTick => self.read_setup(),
            // open-assistant finds tools in ~/.local/bin (a plain `bash -lc`
            // didn't, 5.60) and sets Claude Code up first when it is missing.
            Msg::AssistantOpen(cmd) => {
                let name = ASSISTANTS.iter().find(|a| a.2 == cmd).map(|a| a.1).unwrap_or(cmd);
                self.launch("cosmic-term", &["-e", OPEN_ASSISTANT, name, cmd]);
            }
            Msg::AiOpen => {
                self.launch("local-ai", &[]);
            }
            Msg::KeyInput(k) => self.claude.key_input = k,
            Msg::KeyOpen(open) => {
                self.claude.key_open = open;
                if !open {
                    self.claude.key_input.clear();
                }
            }
            Msg::KeySave => {
                let k = self.claude.key_input.clone();
                let r = home().ok_or_else(|| "no home folder".to_string()).and_then(|h| claude::save_key(&h, &k).map_err(|e| e.0));
                // A key that was not kept stays in its field, to be put right.
                let saved = r.is_ok();
                self.note = Some(match r {
                    Ok(()) => (Page::Ai, "Key saved on this computer, readable only by you.".into(), true),
                    Err(e) => (Page::Ai, format!("Not saved: {e}."), false),
                });
                if saved {
                    self.claude = ClaudeUi { key_input: String::new(), key_open: false, ..std::mem::take(&mut self.claude).refreshed() };
                }
            }
            Msg::KeyRemove => {
                let ok = home().map(|h| claude::remove_key(&h).is_ok()).unwrap_or(false);
                self.note = Some(if ok { (Page::Ai, "Key removed. The Claude helpers are hidden again.".into(), true) } else { (Page::Ai, "The key could not be removed.".into(), false) });
                self.claude = std::mem::take(&mut self.claude).refreshed();
            }
            Msg::Who(w) => {
                // The choice is shown only once it is saved.
                match home().map(|h| claude::set_setting(&h, "who", serde_json::json!(w.key()))) {
                    Some(Ok(_)) => self.claude.who = Some(w),
                    _ => self.note = Some((Page::Ai, "That choice could not be saved. Nothing was changed.".into(), false)),
                }
            }
            // A comma is how much of the world writes the decimal point: "2,50"
            // used to lose it and become 250 (5.55).
            Msg::LimitInput(v) => self.claude.limit_input = v.chars().map(|c| if c == ',' { '.' } else { c }).filter(|c| c.is_ascii_digit() || *c == '.').collect(),
            Msg::LimitSave => {
                // "1.2.3" is not an amount: say so instead of quietly removing the limit.
                let typed = self.claude.limit_input.trim();
                let amount = if typed.is_empty() { Some(0.0) } else { typed.trim_start_matches('$').parse::<f64>().ok().filter(|d| d.is_finite() && *d >= 0.0) };
                let Some(d) = amount else {
                    self.note = Some((Page::Ai, "That is not an amount. Type a number such as 10.".into(), false));
                    return Task::none();
                };
                if let Some(Err(e)) = home().map(|h| claude::set_setting(&h, "monthly_limit", serde_json::json!(d))) {
                    self.note = Some((Page::Ai, format!("The limit could not be saved: {e}"), false));
                    return Task::none();
                }
                self.note = Some((Page::Ai, if d > 0.0 { format!("Claude stops answering after ${d} in a month.") } else { "No monthly limit.".into() }, true));
                let input = self.claude.limit_input.clone();
                self.claude = ClaudeUi { limit_input: input, ..std::mem::take(&mut self.claude).refreshed() };
            }
            Msg::AskInput(q) => self.claude.ask_input = q,
            Msg::AskSend => {
                let typed = self.claude.ask_input.trim().to_string();
                if typed.is_empty() || self.claude.asking {
                    return Task::none();
                }
                self.claude.turns.push(claude::Turn { user: true, text: typed });
                self.claude.bys.push(String::new());
                self.claude.ask_input.clear();
                self.claude.asking = true;
                self.claude.error = None;
                let pick = Some(self.claude.pick.clone()).filter(|p| !p.is_empty());
                let q = claude::Question { kind: claude::Kind::Ask, turns: claude::recent_turns(&self.claude.turns), local: false, pick };
                return work(move || { ask_now(q) }, Msg::Answered);
            }
            Msg::Answered(r) => {
                self.claude.asking = false;
                match r {
                    Ok((a, by)) => {
                        self.claude.turns.push(claude::Turn { user: false, text: a });
                        self.claude.bys.push(by.clone());
                        self.claude.by = by;
                        self.save_chat();
                    }
                    Err(e) => {
                        // The question that got no answer goes back into the
                        // box, so asking again does not send it twice (5.78).
                        if self.claude.turns.last().map_or(false, |t| t.user) {
                            if let Some(t) = self.claude.turns.pop() {
                                self.claude.bys.pop();
                                if self.claude.ask_input.trim().is_empty() {
                                    self.claude.ask_input = t.text;
                                }
                            }
                        }
                        self.claude.error = Some(e);
                    }
                }
                self.claude = std::mem::take(&mut self.claude).refreshed();
            }
            Msg::ChatsToggle => {
                self.claude.show_chats = !self.claude.show_chats;
                if let Some(h) = home() {
                    self.claude.chats = claude::list_chats(&h);
                }
            }
            Msg::ChatOpen(id) => {
                // The answer on its way belongs to the chat that is open.
                if self.claude.asking {
                    return Task::none();
                }
                if let Some(c) = home().and_then(|h| claude::load_chat(&h, &id)) {
                    self.claude.by = c.by.last().cloned().unwrap_or_default();
                    self.claude.turns = c.turns;
                    self.claude.bys = c.by;
                    self.claude.chat_id = Some(c.id);
                    self.claude.error = None;
                    // In a narrow window the list covers the chat, so it closes.
                    if self.narrow() {
                        self.claude.show_chats = false;
                    }
                    }
            }
            Msg::ChatNew => {
                if self.claude.asking {
                    return Task::none();
                }
                self.claude.turns.clear();
                self.claude.bys.clear();
                self.claude.by.clear();
                self.claude.chat_id = None;
                self.claude.error = None;
                self.claude.show_chats = false;
            }
            Msg::ChatCopy => {
                self.claude.copied = Some((usize::MAX, 0));
                return Task::batch([clipboard::write(self.claude.chat_text()), copied_later()]);
            }
            Msg::ChatForget => {
                // With its answer still on the way it would be back in a moment.
                if self.claude.asking {
                    return Task::none();
                }
                if let (Some(h), Some(id)) = (home(), self.claude.chat_id.clone()) {
                    claude::forget_chat(&h, &id);
                    self.claude.chats = claude::list_chats(&h);
                }
                return self.update(Msg::ChatNew);
            }
            Msg::Pick(m) => {
                self.claude.pick = m.key.clone();
                if let Some(h) = home() {
                    let _ = claude::set_setting(&h, "pick", serde_json::json!(m.key));
                }
            }
            Msg::CopyCmd(i, j) => {
                let Some((_, c)) = self.claude.turns.get(i).and_then(|t| answer_blocks(&t.text).into_iter().nth(j)) else { return Task::none() };
                self.claude.copied = Some((i, j));
                return Task::batch([clipboard::write(c), copied_later()]);
            }
            Msg::CopiedClear => self.claude.copied = None,
            Msg::Explain(id, log) => {
                if self.claude.explain.as_ref().map(|e| e.0 == id && e.1.is_none()).unwrap_or(false) {
                    return Task::none();
                }
                self.claude.explain = Some((id.clone(), None));
                let h = home().unwrap_or_default();
                let text = format!("Here is the log:\n<log>\n{}\n</log>", claude::clip(&claude::tidy(&log, &h)));
                let q = claude::Question { kind: claude::Kind::Explain, turns: vec![claude::Turn { user: true, text }], local: false, pick: None };
                return work(move || { ask_now(q).map(|(a, _)| a) }, move |r| Msg::Explained(id.clone(), r));
            }
            Msg::Explained(id, r) => {
                if self.claude.explain.as_ref().map(|e| e.0 == id).unwrap_or(false) {
                    self.claude.explain = Some((id, Some(r)));
                }
                self.claude = std::mem::take(&mut self.claude).refreshed();
            }
            Msg::ExplainClose => self.claude.explain = None,
            Msg::IconsAdd(folder) => {
                let title = if folder { "Choose the folder of an icon set" } else { "Choose a downloaded icon set (.tar.xz, .tar.gz or .zip)" };
                return pick_path(title, folder, Msg::IconsAddPicked);
            }
            Msg::IconsAddPicked(None) => {}
            Msg::IconsAddPicked(Some(path)) => {
                if self.busy.is_some() {
                    return Task::none();
                }
                self.busy = Some((Page::Personal, "Adding the icon set…".into()));
                return work(move || {
                        let h = home().ok_or_else(|| "no home folder".to_string())?;
                        discovery_core::icons::add_from(&h, &path).map_err(|e| e.to_string())
                    },
                    Msg::IconsAdded,
                );
            }
            Msg::IconsFind => {
                self.launch("xdg-open", &[discovery_core::icons::FIND_MORE_URL]);
            }
            Msg::IconsAdded(r) => {
                self.busy = None;
                self.icon_downloads = home().map(|h| discovery_core::icons::icon_downloads(&h)).unwrap_or_default();
                self.icon_sets = home().map(|h| discovery_core::icons::added(&h)).unwrap_or_default();
                match r {
                    Ok(names) if names.len() == 1 => return self.update(Msg::Icons(names[0].clone())),
                    Ok(names) => {
                        let shown: Vec<String> = names.iter().map(|n| self.icon_sets.iter().find(|a| &a.id == n).map(|a| a.name.clone()).unwrap_or_else(|| n.clone())).collect();
                        self.note = Some((Page::Personal, format!("Added {}. Pick one below to use it.", shown.join(", ")), true));
                    }
                    Err(e) => self.note = Some((Page::Personal, format!("The icon set could not be added: {e}."), false)),
                }
            }
            Msg::IconsRemove(id) => {
                let r = home().map(|h| discovery_core::icons::remove(&h, &id).map_err(|e| e.to_string())).unwrap_or_else(|| Err("no home folder".into()));
                self.icon_sets = home().map(|h| discovery_core::icons::added(&h)).unwrap_or_default();
                if let Some(h) = home() {
                    let now = discovery_core::icons::current(&h);
                    if now != self.icons {
                        self.icons = now;
                        discovery_core::icons::refresh_desktop();
                    }
                }
                self.note = Some(match r {
                    Ok(()) => (Page::Personal, "Icon set removed.".into(), true),
                    Err(e) => (Page::Personal, format!("It could not be removed: {e}."), false),
                });
            }
            Msg::Palette(id) => {
                // Duskfall back on the desktop; these apps always have it.
                let ok = home()
                    .map(|h| {
                        discovery_core::zen::follow_palette(&h, id);
                        discovery_core::look::set_palette(&h, id).is_ok()
                    })
                    .unwrap_or(false);
                self.note = Some(if ok {
                    (Page::Personal, "Duskfall is on the desktop. It redraws in a moment; apps already open follow when reopened.".to_string(), true)
                } else {
                    (Page::Personal, "The desktop's colours could not be changed.".to_string(), false)
                });
            }
            Msg::Icons(theme) => {
                let ok = home().map(|h| discovery_core::icons::set(&h, &theme).is_ok()).unwrap_or(false);
                if ok {
                    self.icons = theme.clone();
                    discovery_core::icons::refresh_desktop();
                }
                self.note = Some(if ok { (Page::Personal, "Icons changed. The panel and app library redraw in a moment; apps already open show them when reopened.".into(), true) } else { (Page::Personal, "The icons could not be changed.".into(), false) });
            }
        }
        Task::none()
    }

    /// The tour's drawing goes right to the window's edges; every page keeps
    /// COSMIC's margin.
    fn edges(&mut self) {
        self.core.window.content_container = self.tour.is_none();
    }

    fn subscriptions(&self) -> Subscription<Msg> {
        let mut subs = vec![
            window::close_requests().map(|_| Msg::CloseRequested),
            iced::event::listen_with(|e, _, _| match e {
                iced::Event::Window(window::Event::Focused) => Some(Msg::Focus(true)),
                iced::Event::Window(window::Event::Unfocused) => Some(Msg::Focus(false)),
                _ => None,
            }),
        ];
        // Tab is COSMIC's own; the page only follows it.
        subs.push(iced::event::listen_with(|e, _, _| match e {
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Tab), modifiers, .. }) if !modifiers.control() => Some(Msg::Tabbed),
            _ => None,
        }));
        if self.dots.is_some() {
            subs.push(keyboard::listen().filter_map(|e| match e {
                keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::ArrowDown), .. } => Some(Msg::Walk(true)),
                keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::ArrowUp), .. } => Some(Msg::Walk(false)),
                _ => None,
            }));
        }
        if self.tour.is_some() {
            subs.push(keyboard::listen().filter_map(|e| match e {
                keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::ArrowRight), .. } => Some(Msg::TourNext),
                keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::ArrowLeft), .. } => Some(Msg::TourBack),
                _ => None,
            }));
        }
        // While apps download in the background, their progress is read every few seconds.
        if self.jobs.iter().any(|j| !j.done && !j.failed) {
            subs.push(iced::time::every(Duration::from_secs(3)).map(|_| Msg::JobsTick));
        }
        // A backup drive that is plugged in shows up by itself, and with it
        // the button to back up now.
        if self.page == Page::Backup && self.focused && !self.job_running() {
            subs.push(iced::time::every(Duration::from_secs(2)).map(|_| Msg::Look));
        }
        // Who joins or leaves the TV hotspot.
        if self.page == Page::Settings && self.tv.open && self.focused && self.tv.busy.is_none() {
            subs.push(iced::time::every(Duration::from_secs(4)).map(|_| Msg::TvLook));
        }
        if self.upd.running {
            subs.push(Subscription::run_with((self.upd.run, self.upd.anyway), |(_, anyway)| {
                let anyway = *anyway;
                iced::stream::channel(64, move |mut out: mpsc::Sender<Msg>| async move {
                    let (tx, mut rx) = mpsc::unbounded::<UpdEv>();
                    std::thread::spawn(move || run_update(tx, anyway));
                    while let Some(ev) = rx.next().await {
                        let _ = out.send(Msg::Upd(ev)).await;
                    }
                    std::future::pending::<()>().await;
                })
            }));
        }
        // A drive that is plugged in while Change your apps is open shows up
        // by itself. Only looks at what is written down; nothing is opened.
        if self.page == Page::Apps && self.focused && !self.job_running() {
            subs.push(Subscription::run_with("app-drives", |_| {
                iced::stream::channel(1, move |mut out: mpsc::Sender<Msg>| async move {
                    let (tx, mut rx) = mpsc::unbounded();
                    std::thread::spawn(move || {
                        let l = Layout::from_env();
                        let mut last = None;
                        loop {
                            let now = app_drives(&l);
                            if last.as_ref() != Some(&now) && tx.unbounded_send(now.clone()).is_err() || tx.is_closed() {
                                break;
                            }
                            last = Some(now);
                            std::thread::sleep(Duration::from_secs(2));
                        }
                    });
                    while let Some((d, more)) = rx.next().await {
                        let _ = out.send(Msg::AppDrives(d, more)).await;
                    }
                    std::future::pending::<()>().await;
                })
            }));
        }
        Subscription::batch(subs)
    }

    /// What goes with the page asked for by name, and which page that is.
    fn open_at(&mut self, name: &str) -> Option<Page> {
        let page = page_named(name)?;
        self.tour = None;
        self.tv.open |= name == "tv";
        if name == "crash" {
            self.bug = std::mem::take(&mut self.bug).for_crash();
        }
        Some(page)
    }

    /// Open another program, and say so when it can't be.
    fn launch(&mut self, program: &str, args: &[&str]) -> Option<Arc<AtomicBool>> {
        let runs = spawn(program, args);
        if runs.is_none() {
            self.note = Some((self.page, "It could not be opened.".into(), false));
        }
        runs
    }

    fn free(&self) -> bool {
        self.busy.is_none() && !self.job_running()
    }

    /// Change an app's permissions, say how it went, and read the list again.
    fn perm_change(&mut self, id: &str, f: impl FnOnce(&Path) -> discovery_core::util::Result<()>) {
        let Some(h) = home() else { return };
        let name = self.perms.iter().find(|a| a.id == id).map(|a| a.name.clone()).unwrap_or_else(|| id.to_string());
        self.note = Some(match f(&h) {
            Ok(()) => (Page::Settings, format!("Saved. It applies the next time {name} opens."), true),
            Err(e) => (Page::Settings, format!("That could not be changed: {e}"), false),
        });
        self.perms = discovery_core::perms::list(Path::new("/"), &h);
    }
}

fn box_title(name: &str) -> &str {
    match name {
        "ubuntu" => "Ubuntu",
        "fedora" => "Fedora",
        "debian" => "Debian",
        "arch" => "Arch (AUR apps)",
        other => other,
    }
}

/// What it is started with.
pub struct Flags {
    /// Right after the first sign-in: start with the tour.
    pub first: bool,
    /// The page to open at (`--page NAME`), for the launcher and the menu's
    /// own entries such as "Go back a version".
    pub page: Option<String>,
}

impl CosmicFlags for Flags {
    type SubCommand = String;
    type Args = Vec<String>;
    /// The page goes along to the Ground Control that is already open.
    fn action(&self) -> Option<&String> {
        self.page.as_ref()
    }
}

fn page_named(name: &str) -> Option<Page> {
    Some(match name {
        "ai" => Page::Ai,
        "updates" => Page::Updates,
        // "tv" with the TV hotspot unfolded.
        "settings" | "tv" => Page::Settings,
        "tools" | "fix" => Page::Tools,
        "personalization" | "personal" => Page::Personal,
        "help" | "bug" | "crash" => Page::Help,
        "android" => Page::Android,
        "backup" => Page::Backup,
        "apps" => Page::Apps,
        "boxes" => Page::Boxes,
        "guide" => Page::Guide,
        _ => return None,
    })
}

impl cosmic::Application for App {
    type Executor = cosmic::executor::Default;
    type Flags = Flags;
    type Message = Msg;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, flags: Flags) -> (Self, cosmic::app::Task<Msg>) {
        let mut w = App::new(core, flags.first);
        if let Some(p) = flags.page.as_deref().and_then(|name| w.open_at(name)) {
            w.page = p;
            if p == Page::Android {
                w.android = AndroidUi::read();
            }
        }
        w.sync_nav();
        w.edges();
        let first = w.first_task().map(cosmic::Action::App);
        let title = match w.core.main_window_id() {
            Some(id) => cosmic::ApplicationExt::set_window_title(&mut w, "Ground Control".into(), id),
            None => Task::none(),
        };
        (w, Task::batch([title, first]))
    }

    /// Opened again while it is open: this window comes forward, at the page
    /// that was asked for. Before, each time made another Ground Control.
    fn dbus_activation(&mut self, msg: Message) -> cosmic::app::Task<Msg> {
        std::thread::spawn(|| crate::front::bring(APP_ID));
        let Details::ActivateAction { action, .. } = msg.msg else { return Task::none() };
        match self.open_at(&action) {
            Some(p) => cosmic::Application::update(self, Msg::Go(p)),
            None => Task::none(),
        }
    }

    fn nav_model(&self) -> Option<&nav_bar::Model> {
        self.tour.is_none().then_some(&self.nav)
    }

    fn on_nav_select(&mut self, id: nav_bar::Id) -> cosmic::app::Task<Msg> {
        match self.nav.data::<Page>(id).copied() {
            Some(p) => App::update(self, Msg::Go(p)).map(cosmic::Action::App),
            None => Task::none(),
        }
    }

    fn on_window_resize(&mut self, _: window::Id, width: f32, height: f32) {
        self.size = Size::new(width, height);
    }

    fn on_escape(&mut self) -> cosmic::app::Task<Msg> {
        self.ask = None;
        self.dots = None;
        Task::none()
    }

    /// The window's own close button: something may still be going.
    fn on_app_exit(&mut self) -> Option<Msg> {
        Some(Msg::CloseRequested)
    }

    fn subscription(&self) -> Subscription<Msg> {
        self.subscriptions()
    }

    fn update(&mut self, msg: Msg) -> cosmic::app::Task<Msg> {
        let task = App::update(self, msg).map(cosmic::Action::App);
        self.edges();
        task
    }

    fn view(&self) -> El<'_> {
        self.page_view()
    }

    fn dialog(&self) -> Option<El<'_>> {
        self.dialog_view()
    }
}

pub fn run(flags: Flags) -> iced::Result {
    let settings = cosmic::app::Settings::default()
        .size(Size::new(980.0, 720.0))
        .size_limits(iced::Limits::NONE.min_width(360.0).min_height(420.0))
        .exit_on_close(false);
    cosmic::app::run_single_instance::<App>(settings, flags)
}
#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn blank() -> App {
        let now = Instant::now();
        App {
            core: Core::default(),
            nav: nav_model(),
            tour: Some(0),
            page: Page::Home,
            release: Release::default(),
            updates: Updates::default(),
            upd: UpdRun::default(),
            job: None,
            job_run: 0,
            settings: Settings::default(),
            report: None,
            checking: false,
            busy: None,
            note: None,
            help_installed: false,
            help_busy: false,
            help_note: String::new(),
            at_sign_in: false,
            file_history: false,
            build_open: None,
            rollback: None,
            boxes: Boxes::default(),
            ai: None,
            jobs: Vec::new(),
            tour_since: now,
            read_at: Instant::now(),
            size: Size::new(980.0, 720.0),
            icons: String::new(),
            icon_sets: Vec::new(),
            icon_downloads: Vec::new(),
            claude: ClaudeUi::default(),
            bug: BugUi::default(),
            upgrade: None,
            online: None,
            open: Default::default(),
            dots: None,
            more_fixes: false,
            mouse: MouseUi::default(),
            all_checks: false,
            good_checks: false,
            old_versions: false,
            claude_settings: false,
            perm_open: false,
            perm_folders: None,
            perms: Vec::new(),
            mic: MicUi::default(),
            tv: TvUi::default(),
            android: AndroidUi::default(),
            ask: None,
            apps_open: None,
            backup_pick: Default::default(),
            focused: true,
            app_drives: Vec::new(),
            app_drive_more: false,
            app_drive_open: false,
            close_after: false,
        }
    }

    #[test]
    fn tour_walks_and_ends() {
        let mut w = blank();
        for _ in 0..TOUR.len() - 1 {
            let _ = w.update(Msg::TourNext);
        }
        assert_eq!(w.tour, Some(TOUR.len() - 1));
        let _ = w.update(Msg::TourNext);
        assert_eq!(w.tour, None, "next on the last page ends the tour");
        let _ = w.update(Msg::TourAgain);
        assert_eq!(w.tour, Some(0));
        let _ = w.update(Msg::TourBack);
        assert_eq!(w.tour, Some(0));
        let _ = w.update(Msg::TourTo(3));
        assert_eq!(w.tour, Some(3));
        let _ = w.update(Msg::TourTo(TOUR.len()));
        assert_eq!(w.tour, Some(3), "a page that is not there is not opened");
        // Every page has a drawing made of at least one layer.
        for i in 0..TOUR.len() {
            assert!(!crate::tour_art::tour_layers(i).is_empty());
        }
    }

    #[test]
    fn a_crash_report_is_filled_in() {
        let mut w = blank();
        w.page = Page::Help;
        w.bug = BugUi { crash: Some(discovery_core::crash::Facts { name: "GIMP".into(), ..Default::default() }), first: true, input: "GIMP closed unexpectedly".into(), ..BugUi::default() };
        // It could not be saved: what it was about stays.
        let _ = w.update(Msg::BugMade(Err("no room".into())));
        assert!(w.bug.crash.is_some() && w.bug.input == "GIMP closed unexpectedly");
        let _ = w.update(Msg::BugMade(Ok(("a.md".into(), String::new(), String::new()))));
        assert!(w.bug.crash.is_none() && w.bug.first && w.bug.input.is_empty());
    }

    #[test]
    fn closing_waits_for_what_is_going() {
        let mut w = blank();
        w.busy = Some((Page::Updates, "Installing firmware".into()));
        let _ = w.update(Msg::CloseRequested);
        assert!(w.close_after && w.page == Page::Updates && w.busy.is_some());
        assert!(w.note.as_ref().is_some_and(|n| n.1.contains("still running")));
        // Something else happening meanwhile doesn't end it early.
        let _ = w.update(Msg::Focus(false));
        assert!(w.busy.is_some());
        let _ = w.update(Msg::Done(Page::Updates, Ok(String::new())));
        assert!(w.busy.is_none());
        // The TV hotspot being switched on: waited for, and why it failed is read.
        let mut w = blank();
        w.tv.busy = Some("Starting");
        let _ = w.update(Msg::CloseRequested);
        assert!(w.close_after && w.page == Page::Settings && w.note.is_some());
        let _ = w.update(Msg::TvDone(Err("no Wi-Fi".into())));
        assert!(!w.close_after && w.note.is_none() && w.tv.fault.is_some());
        // Nothing going: it just closes.
        let mut w = blank();
        let _ = w.update(Msg::CloseRequested);
        assert!(!w.close_after);
    }

    #[test]
    fn secure_boot_offers_the_next_step() {
        assert_eq!(SecureBoot::of(false, false, false).words().and_then(|w| w.1), Some("Set up"));
        // Keys lost in a firmware update: they are given back the same way.
        assert_eq!(SecureBoot::of(true, true, false), SecureBoot::Waiting);
        assert_eq!(SecureBoot::of(true, false, false).words().and_then(|w| w.1), Some("Turn on"));
        assert_eq!(SecureBoot::of(true, false, true).words().and_then(|w| w.1), None);
        // Secure Boot on with only the maker's keys is not this computer's.
        assert_eq!(SecureBoot::of(false, false, true), SecureBoot::NotSetUp);
    }

    #[test]
    fn ago_reads_well() {
        assert_eq!(ago(util::now_unix()), "just now");
        assert_eq!(ago(util::now_unix() - 5 * 60), "5 minutes ago");
        assert_eq!(ago(util::now_unix() - 3 * 3600), "3 hours ago");
        assert_eq!(ago(util::now_unix() - 90 * 60), "an hour ago");
        // A clock that was set back since the check: never "-5 minutes ago".
        assert_eq!(ago(util::now_unix() + 3600), "just now");
        // Older than a day it is a date, which still reads after "Checked".
        assert!(ago(util::now_unix() - 3 * 86_400).starts_with("on "));
    }

    #[test]
    fn reads_update_progress() {
        let mut u = UpdRun { running: true, ..UpdRun::default() };
        u.line("@step Making a copy of the system to work on");
        u.line("@progress 4\t");
        assert!(!u.preparing());
        u.line("@done Making a copy of the system to work on\t3s");
        u.line("@step Checking for updates");
        assert!(!u.preparing());
        u.line("@step Downloading and installing updates");
        u.line("@progress 37\t112 of 240 MB");
        assert!(u.preparing() && u.installing());
        assert_eq!(u.pct, 37.0);
        assert_eq!(u.detail, "112 of 240 MB");
        assert_eq!(u.steps.iter().filter(|s| s.1).count(), 2);
        u.line("@progress 30\t");
        assert_eq!(u.pct, 37.0, "never goes backwards");
        u.line("\x1b[1mUpdate ready: packages from 4 December replace those from 1 December.\x1b[0m");
        assert!(u.said.last().unwrap().starts_with("Update ready"));
    }

    #[test]
    fn update_states() {
        let mut w = blank();
        w.tour = None;
        assert_eq!(w.upd_state(), UpdState::UpToDate);
        let _ = w.update(Msg::UpdCheck);
        assert_eq!(w.page, Page::Updates);
        assert_eq!(w.upd_state(), UpdState::Checking);
        let _ = w.update(Msg::Upd(UpdEv::Line("@step Downloading and installing updates".into())));
        assert_eq!(w.upd_state(), UpdState::Preparing);
        let _ = w.update(Msg::Upd(UpdEv::End(1, "discovery: the package mirror did not answer".into())));
        assert_eq!(w.upd_state(), UpdState::Failed);
        // Shown in front of "Nothing was changed, and…": it has to be a sentence.
        assert_eq!(w.upd.failed.as_deref(), Some("The package mirror did not answer."));
        let _ = w.update(Msg::UpdCheck);
        let _ = w.update(Msg::Upd(UpdEv::End(1, "the startup image could not be built. Nothing was changed.".into())));
        assert_eq!(w.upd.failed.as_deref(), Some("The startup image could not be built."), "the page says Nothing was changed once");
    }

    #[test]
    fn an_update_held_by_arch_news_offers_update_anyway() {
        let mut w = blank();
        w.tour = None;
        w.updates.held = Some(("linux-firmware >= 20250613.12fe085f-5 upgrade requires manual intervention".into(), "https://archlinux.org/news/x/".into()));
        assert_eq!(w.upd_state(), UpdState::UpToDate);
        // A check by hand never passes --anyway; the button does, for that run only.
        let _ = w.update(Msg::UpdCheck);
        assert!(w.upd.running && !w.upd.anyway);
        let _ = w.update(Msg::UpdAnyway);
        assert!(!w.upd.anyway, "a run already under way is left as it is");
        let _ = w.update(Msg::Upd(UpdEv::Line("Newer packages are waiting for your OK.".into())));
        let _ = w.update(Msg::Upd(UpdEv::End(0, String::new())));
        let _ = w.update(Msg::UpdAnyway);
        assert_eq!(w.page, Page::Updates);
        assert!(w.upd.running && w.upd.anyway);
        let _ = w.update(Msg::Upd(UpdEv::End(0, String::new())));
        let _ = w.update(Msg::UpdCheck);
        assert!(!w.upd.anyway);
    }

    #[test]
    fn failures_read_as_sentences() {
        assert_eq!(why_words("the package manager returned 1"), "The package manager returned 1.");
        assert_eq!(why_words("discovery: that version is not pinned"), "That version is not pinned.");
        assert_eq!(why_words("Cancelled. Nothing was changed."), "Cancelled. Nothing was changed.");
        assert_eq!(why_words("which folder?"), "Which folder?");
        assert_eq!(why_words("  "), "That did not work.", "never a blank line");
    }

    #[test]
    fn a_refused_restart_says_so() {
        let mut w = blank();
        w.tour = None;
        let _ = w.update(Msg::UpdRestarted(true));
        assert!(w.note.is_none());
        // On the page whose button was pressed: Home has one too.
        for p in [Page::Home, Page::Updates] {
            w.page = p;
            let _ = w.update(Msg::UpdRestarted(false));
            assert!(matches!(&w.note, Some((at, t, false)) if *at == p && t.contains("could not restart")));
        }
    }

    #[test]
    fn a_button_that_cannot_start_now_says_why() {
        let mut w = blank();
        w.tour = None;
        w.upd.running = true;
        w.page = Page::Tools;
        let _ = w.update(Msg::Fix("printer".into()));
        assert!(w.job.is_none());
        assert!(matches!(&w.note, Some((Page::Tools, t, false)) if t.contains("update is being prepared")));
        // Closing the window while it fails keeps the window and the reason.
        w.close_after = true;
        let _ = w.update(Msg::Done(Page::Tools, Err("It broke.".into())));
        assert!(!w.close_after);
        // Being cancelled isn't a failure to stay for.
        w.close_after = true;
        let _ = w.update(Msg::Done(Page::Tools, Err("Cancelled.".into())));
        assert!(w.close_after);
    }

    #[test]
    fn android_and_boxes_show_what_they_are_doing() {
        let mut w = blank();
        w.tour = None;
        let _ = w.update(Msg::AndroidUser("start", None));
        assert!(!w.free(), "a second press waits for the first");
        let _ = w.update(Msg::AndroidUser("stop", None));
        assert!(matches!(&w.busy, Some((Page::Android, t)) if t.contains("Starting")));
        let _ = w.update(Msg::AndroidUserDone(Err("No.".into())));
        assert!(w.free() && matches!(&w.note, Some((Page::Android, t, false)) if t == "No."));
        w.busy = Some((Page::Boxes, "Removing".into()));
        let _ = w.update(Msg::BoxRemoved(Err("In use.".into()), Boxes::default()));
        assert!(w.free() && matches!(&w.note, Some((Page::Boxes, t, false)) if t.contains("In use.")));
    }

    #[test]
    fn results_do_not_ask_for_typed_commands() {
        assert_eq!(no_commands("System files stay writable. Turn it back on with: sudo discovery read-only on"), "System files stay writable.");
        assert_eq!(no_commands("Updates come by themselves ('sudo discovery update' does it now)."), "Updates come by themselves.");
        assert_eq!(no_commands("Kept 3 (of 5) copies. All is well."), "Kept 3 (of 5) copies. All is well.");
        // Better a command than nothing at all.
        assert_eq!(no_commands("Run: sudo discovery fix"), "Run: sudo discovery fix");
    }

    #[test]
    fn folders_with_two_dots_in_their_name_are_fine() {
        assert_eq!(plain_path(Path::new("/home/ev/a..b/")).as_deref(), Some("/home/ev/a..b"));
        assert_eq!(plain_path(Path::new("/home/ev/../root")), None);
        assert_eq!(plain_path(Path::new("/")), None);
    }

    /// 5.78: asking again after a failure does not send the question twice.
    #[test]
    fn a_question_with_no_answer_goes_back_in_the_box() {
        let mut w = blank();
        w.tour = None;
        w.claude.turns.push(claude::Turn { user: true, text: "why is it slow".into() });
        w.claude.bys.push(String::new());
        let _ = w.update(Msg::Answered(Err("offline".into())));
        assert!(w.claude.turns.is_empty() && w.claude.bys.is_empty());
        assert_eq!(w.claude.ask_input, "why is it slow");
        assert!(w.claude.error.is_some());
    }

    #[test]
    fn trying_a_failed_update_again_waits_for_the_answer() {
        let mut w = blank();
        w.tour = None;
        let _ = w.update(Msg::RollbackRetry);
        assert!(w.busy.is_some() && !w.upd.running, "nothing starts before the notice is answered");
        // Cancelled at the password: no update, and the reason is on Home.
        let _ = w.update(Msg::RollbackRetried(Err("Cancelled. Nothing was changed.".into())));
        assert!(w.busy.is_none() && !w.upd.running);
        assert!(matches!(&w.note, Some((Page::Home, _, false))));
        let _ = w.update(Msg::RollbackRetried(Ok(String::new())));
        assert!(w.upd.running);
        assert_eq!(w.page, Page::Updates);
    }

    #[test]
    fn a_limit_that_is_not_a_number_is_not_saved() {
        let mut w = blank();
        let _ = w.update(Msg::LimitInput("1.2.3 a".into()));
        assert_eq!(w.claude.limit_input, "1.2.3", "only digits and dots are kept");
        let _ = w.update(Msg::LimitSave);
        assert!(matches!(&w.note, Some((Page::Ai, t, false)) if t.contains("not an amount")));
    }

    #[test]
    fn the_check_at_opening_does_not_run_twice() {
        let mut w = blank();
        let _ = w.update(Msg::CheckQuietly);
        assert!(w.checking);
        let _ = w.update(Msg::Checked(None));
        assert!(!w.checking && w.report.is_none());
    }

    #[test]
    fn words_for_days() {
        assert_eq!(day_words("2026/12/03"), "3 December");
        assert_eq!(day_words("2026-01-15\n"), "15 January");
        assert_eq!(weekday_name("Sun 2026-12-07 03:12:00 UTC"), "Sunday");
        assert_eq!(weekday_name("n/a"), "");
    }

    #[test]
    fn answers_split_into_text_and_commands() {
        let b = answer_blocks("First check it:\n\n  discovery dictate\n\nThen this.\nAnd that.");
        assert_eq!(b, vec![(false, "First check it:".to_string()), (true, "discovery dictate".to_string()), (false, "Then this.\nAnd that.".to_string())]);
    }

    #[test]
    fn a_new_chat_starts_empty() {
        let mut w = blank();
        w.claude.turns = vec![claude::Turn { user: true, text: "q".into() }, claude::Turn { user: false, text: "a\n\n  discovery doctor".into() }];
        w.claude.bys = vec![String::new(), "Claude Haiku 5.5".into()];
        assert!(w.claude.chat_text().contains("Claude Haiku 5.5:\na"));
        let _ = w.update(Msg::ChatNew);
        assert!(w.claude.turns.is_empty() && w.claude.chat_id.is_none());
    }

    #[test]
    fn add_key_opens_the_field_under_the_tiles() {
        let mut w = blank();
        assert!(!w.claude.key_open, "the tiles start without a key field");
        let _ = w.update(Msg::KeyOpen(true));
        let _ = w.update(Msg::KeyInput("half a key".into()));
        assert!(w.claude.key_open);
        // Cancel closes it and forgets what was typed.
        let _ = w.update(Msg::KeyOpen(false));
        assert!(!w.claude.key_open);
        assert!(w.claude.key_input.is_empty());
    }

    #[test]
    fn explain_this_shows_its_answer() {
        let mut w = blank();
        assert!(w.explain_ui("update".into(), "log".into()).is_none(), "hidden without a key");
        w.claude.has_key = true;
        assert!(w.explain_ui("update".into(), "log".into()).is_some());
        let _ = w.update(Msg::Explain("check:Drive".into(), "log".into()));
        assert_eq!(w.claude.explain, Some(("check:Drive".to_string(), None)));
        let _ = w.update(Msg::Explained("check:Drive".into(), Ok("What happened: fine.".into())));
        assert_eq!(w.claude.explain, Some(("check:Drive".to_string(), Some(Ok("What happened: fine.".to_string())))));
        // An answer for something already closed is dropped.
        let _ = w.update(Msg::ExplainClose);
        let _ = w.update(Msg::Explained("update".into(), Err("x".into())));
        assert_eq!(w.claude.explain, None);
    }

}
