//! Ground Control: the place to look after an installed computer without a
//! terminal, for as long as it is used. It opens once after the first
//! sign-in, starting with a short illustrated tour, and stays in the apps
//! afterwards. (Called "Welcome to DiscoveryOS" before build 5; the app id
//! is unchanged so panel pins and autostart entries keep working.)
//!
//! Build 5.7 gave it a side bar of pages and a Home page of tiles, and moved
//! updates inside it (the separate Discovery Update app is gone). The layout
//! follows the approved demo, mockups/ground-control/ground-control-demo.html.
//!
//! Everything it changes goes through the same `discovery` commands as the
//! terminal (asking for the password with pkexec), so the two never disagree.

use crate::even_row::even_row;
use crate::gc_art::{self, HealthRing, Icon, IconArt, Mark, TourArt, UpdState, UpdateRing};
use crate::style::{self, alpha, AMBER, soft, BOLD, DISPLAY, EDGE, GREEN, MUTED, RAISED, RED, TEAL, TEXT, TEXT2};
use discovery_core::deploy::{self, State};
use discovery_core::health::{self, Level, Report};
use discovery_core::layout::Layout;
use discovery_core::release::Release;
use discovery_core::{claude, policy, secure, unlock, util};
use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, StreamExt};
use iced::widget::canvas::Canvas;
use discovery_core::mouse::{self, Action as MouseAction, Model as MouseModel};
use iced::widget::{button, checkbox, column, container, pick_list, row, scrollable, text_input, toggler, Column, Row, Space};
// Text anyone can select and copy (5.41); button labels keep iced's own.
use crate::sel_text::{text, SelText};
use iced::{window, Alignment, Background, Border, Color, Element, Length, Shadow, Size, Subscription, Task, Theme};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

mod job;
use job::{Job, JobMsg, PAGE_SCROLL};

pub const APP_ID: &str = "org.discoveryos.Welcome";
/// Whether this computer has a battery of its own (read once: it does not change).
const REMOTE_HELP: &str = "com.rustdesk.RustDesk";
const DISCOVERY: &str = "/usr/bin/discovery";
const GUIDE: &str = "/usr/share/doc/discovery/guide.html";
const OPEN_ASSISTANT: &str = "/usr/lib/discovery/bin/open-assistant";
const WEEKLY_TIMER: &str = "discovery-auto-update.timer";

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

/// The side bar: None draws a dividing line.
/// The pages along the top of a narrow window, and the open one in it.
const TOP_BAR: &str = "top-bar";
const TOP_HERE: &str = "top-bar-here";

const NAV: &[Option<(Page, &str, Icon)>] = &[
    Some((Page::Home, "Home", Icon::Home)),
    Some((Page::Updates, "Updates", Icon::Updates)),
    Some((Page::Tools, "Fix a problem", Icon::Tools)),
    Some((Page::Personal, "Personalization", Icon::Palette)),
    Some((Page::Settings, "Settings", Icon::Settings)),
    None,
    Some((Page::Apps, "Change your apps", Icon::Apps)),
    Some((Page::Android, "Android", Icon::Phone)),
    Some((Page::Boxes, "Dev boxes", Icon::Box)),
    Some((Page::Ai, "AI helpers", Icon::Ai)),
    Some((Page::Backup, "Back up your files", Icon::Back)),
    Some((Page::Help, "Get help", Icon::Help)),
    Some((Page::Guide, "Guide and what's new", Icon::Guide)),
];

/// Every card in a grid of cards has this height, so the tiles line up
/// (the longest text in a 260-wide column still fits).
const CARD_H: f32 = 176.0;

/// Below this width the side bar becomes a row of buttons across the top.
const NARROW: f32 = 760.0;
/// The room the side bar takes: a sheet of glass `BAR` wide, floating `FLOAT`
/// from the window's edges, with the page passing behind it.
const SIDE_W: f32 = 252.0;
const BAR: f32 = 224.0;
const FLOAT: f32 = 14.0;
/// The row across the top in a narrow window, and how far it floats.
const TOP_H: f32 = 56.0;
const TOP_FLOAT: f32 = 10.0;
/// Pages are never wider than this.
const PAGE_W: f32 = 1100.0;
/// Home is wider, so its row of tiles runs under the planet.
const HOME_W: f32 = 1480.0;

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
/// in a panel on its page that shows what happened (welcome/job.rs).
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
    ("Bring back", "Bring everything back", "", &["backup", "restore"]),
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
const TOOL_BRING_BACK: usize = 12;

/// The first-run tour: (heading, text). Each has its own drawing in gc_art.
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
        "The COSMIC Store has thousands of apps from Flathub. \"Change your apps\" in Ground Control offers the ones picked for DiscoveryOS, the same list as when installing.",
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
    Resized(Size),
    /// The pages along the top were moved, or have just been laid out: is
    /// there more to the left, and to the right?
    TopBar(bool, bool),
    TopBarMore(f32),
    /// Tab, or Shift + Tab for back.
    Tab(bool),
    CloseRequested,
    CheckAgain,
    /// The check when the window opens: it never asks for a password.
    CheckQuietly,
    Checked(Option<Report>),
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
    ChatMenu,
    ChatCopy,
    ChatForget,
    Pick(ModelPick),
    AnswerAct(usize, usize, iced::widget::text_editor::Action),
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
    /// Fold or unfold: 0 more fixes, 1 every check, 2 older versions,
    /// 3 Claude settings, 4 Local AI settings, 8 the microphone.
    Fold(u8),
    /// Settings › Microphone (5.108): listen for a few seconds, each
    /// moment's level, what it heard; unmute or turn up; pick another.
    MicTest,
    MicLevel(usize, f32),
    MicHeard(Vec<(discovery_core::mic::Heard, f32)>),
    MicFix(discovery_core::mic::Problem),
    MicUse(String),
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
    /// gesture direction); type a key combo; save; undo the last save.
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
    AndroidResetAsk(bool),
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
            MouseChoice::Default => write!(f, "What it does normally"),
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
}

/// Make a bug report in the background: (saved file, write-up, who wrote it).
fn make_bug(sentence: String, use_ai: bool) -> Result<(String, String, String), String> {
    let h = home().ok_or("Your home folder could not be found.")?;
    match discovery_core::bug::make(&h, &sentence, None, use_ai, None) {
        Ok(m) => {
            let summary = m.text.split("\n## Cleaned logs").next().unwrap_or("").lines().skip(4).collect::<Vec<_>>().join("\n");
            let by = match (m.by.is_empty(), m.note) {
                (false, Some(n)) => format!("Written up by {} \u{b7} {n}", m.by),
                (false, None) => format!("Written up by {}", m.by),
                (true, Some(n)) => n,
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
    menu: bool,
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
            // A question still on its way, a key being typed, an open menu.
            asking: self.asking,
            key_input: self.key_input,
            key_open: self.key_open,
            menu: self.menu,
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
fn answer_blocks(t: &str) -> Vec<(bool, String)> {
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
    let day = discovery_core::localai_today::local_days;
    match (day(util::now_unix()) - day(when)).max(0) {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        d => format!("{d} days ago"),
    }
}

/// Text that can be selected and copied but not changed.
fn read_only_style(_: &Theme, _: iced::widget::text_editor::Status) -> iced::widget::text_editor::Style {
    iced::widget::text_editor::Style {
        background: Color::TRANSPARENT.into(),
        border: bordered(Color::TRANSPARENT, 0.0, 0.0),
        icon: TEXT2,
        placeholder: MUTED,
        value: TEXT,
        selection: alpha(soft(), 0.35),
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
    Task::perform(
        async {
            std::thread::sleep(Duration::from_millis(1500));
        },
        |_| Msg::CopiedClear,
    )
}

/// An answer, with the command lines picked out.
fn answer_text<'a>(t: &str) -> Element<'a, Msg> {
    let mut col = Column::new().spacing(4);
    for line in t.lines() {
        let cmd = (line.starts_with("  ") || line.starts_with('\t')) && !line.trim().is_empty();
        if cmd {
            col = col.push(container(text(line.trim().to_string()).size(13.5).font(iced::Font::MONOSPACE).color(soft())).padding([4, 10]).style(style::chip));
        } else if line.trim().is_empty() {
            col = col.push(Space::with_height(4));
        } else {
            col = col.push(text(line.to_string()).size(14).color(TEXT));
        }
    }
    col.into()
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

/// Set once fprintd has said that this computer has no fingerprint reader.
static NO_FINGER_READER: AtomicBool = AtomicBool::new(false);

/// Asked off to the side: the first question starts fprintd, which takes a
/// moment, and Home shouldn't wait for it.
fn ask_for_finger_reader() {
    std::thread::spawn(|| {
        let user = std::env::var("USER").unwrap_or_default();
        if let Ok(o) = util::run(&["timeout", "10", "fprintd-list", &user]) {
            NO_FINGER_READER.store(no_finger_reader(&format!("{}{}", o.out, o.err)), Ordering::Relaxed);
        }
    });
}

fn no_finger_reader(said: &str) -> bool {
    said.to_lowercase().contains("no devices available")
}

/// Looked for only while no backup drive is chosen: a new computer, or a new
/// install after the old drive died.
fn old_copies() -> Option<String> {
    discovery_core::backup::load(&Layout::from_env()).is_none().then(discovery_core::bring_back::in_sight).flatten()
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
    let errs = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = err {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    // Everything it says goes to a log too, so a run that stops can be looked at later.
    let mut log = home().and_then(|h| {
        let d = h.join(".local/state/discovery");
        std::fs::create_dir_all(&d).ok()?;
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(d.join("ground-control-update.log")).ok()
    });
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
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

pub struct Welcome {
    /// Each answer of the chat in blocks that can be selected (empty for questions).
    answers: Vec<Vec<(bool, iced::widget::text_editor::Content)>>,
    tour: Option<usize>,
    page: Page,
    /// Pages past the left and right end of the bar along the top (5.149).
    top_more: (bool, bool),
    release: Release,
    updates: Updates,
    upd: UpdRun,
    /// The command running in a panel, or just finished (welcome/job.rs).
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
    /// For the drawings: when the window opened and when the tour page
    /// opened. The drawings read the time themselves as they are drawn.
    started: Instant,
    tour_since: Instant,
    focused: bool,
    /// When the state on disk was last read (see `Msg::Focus`).
    read_at: Instant,
    size: Size,
    /// Close once the update being prepared has finished.
    close_after: bool,
    /// A downloaded DiscoveryOS upgrade newer than this build: its file and build number.
    upgrade: Option<(PathBuf, String)>,
    /// A newer signed DiscoveryOS build on GitHub.
    online: Option<discovery_core::online::Latest>,
    more_fixes: bool,
    mouse: MouseUi,
    all_checks: bool,
    old_versions: bool,
    claude_settings: bool,
    /// Settings › Android is open (5.27).
    android_open: bool,
    /// Settings › App permissions is open, and its apps (5.47).
    perm_open: bool,
    /// The app whose folder chooser is open.
    perm_folders: Option<String>,
    perms: Vec<discovery_core::perms::AppView>,
    /// Settings › Microphone (5.108).
    mic: MicUi,
    /// The Android page (5.28).
    android: AndroidUi,
    android_reset_ask: bool,
    local_settings: bool,
    /// This account's choice of folders for the backup drive (5.67).
    backup_pick: discovery_core::backup::Choice,
    /// An open drive that holds copies from before, while none is chosen (5.149).
    old_copies: Option<String>,
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// The person's own Local AI settings file.
fn ai_file() -> Option<PathBuf> {
    home().map(|h| h.join(".config/discovery/ai.json"))
}

fn autostart_file() -> Option<PathBuf> {
    home().map(|h| h.join(".config/autostart/org.discoveryos.Welcome.desktop"))
}

fn spawn(program: &str, args: &[&str]) {
    let _ = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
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
async fn pick_path(title: &'static str, folder: bool) -> Option<PathBuf> {
    let mut d = rfd::AsyncFileDialog::new().set_title(title);
    if let Some(h) = home() {
        d = d.set_directory(h);
    }
    let picked = if folder { d.pick_folder().await } else { d.pick_file().await };
    picked.map(|f| f.path().to_path_buf())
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
        0 => Ok(last(&o.out)),
        126 | 127 => Err("Cancelled. Nothing was changed.".into()),
        _ => {
            let why = last(&o.err);
            Err(why_words(&if why.is_empty() { last(&o.out) } else { why }))
        }
    }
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
fn check_now(ask: bool) -> Option<Report> {
    let l = Layout::from_env();
    // An administrator may start the read-only check without a password.
    // Anyone else is not asked twice (by systemctl, then by the fallback).
    let ok = util::run(&["systemctl", "start", "--no-ask-password", "discovery-doctor.service"]).map(|o| o.code == 0).unwrap_or(false);
    if !ok && ask {
        let _ = as_admin(vec!["doctor".into(), "--save".into()]);
    }
    Report::load(&l)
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

fn level_color(l: Level) -> Color {
    match l {
        Level::Good => GREEN,
        Level::Note => AMBER,
        Level::Problem => RED,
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

// ---------------------------------------------------------------- looks
//
// Skyglass (5.114): the sky carries the screen and everything sits on frosted
// glass. The side bar is part of the window; the current page sits on the
// glass highlight with a mint icon. The headline is in the aurora, and so is
// the one main button per screen.

fn bordered(color: Color, width: f32, radius: f32) -> Border {
    Border { color, width, radius: radius.into() }
}

fn edge_line(_: &Theme) -> container::Style {
    container::Style { background: Some(style::FAINT.into()), ..Default::default() }
}

fn hero_style(_: &Theme) -> container::Style {
    // The one card that sums up the page: lit window glass.
    style::hero_card(&Theme::Dark)
}

fn card_style(t: &Theme) -> container::Style {
    style::card(t)
}

fn pill_style(_: &Theme) -> container::Style {
    // A count on the side bar: accent gradient, ink.
    container::Style { background: Some(style::aurora_plain()), text_color: Some(style::ink()), border: bordered(Color::TRANSPARENT, 0.0, 999.0), ..Default::default() }
}

/// A page in the side bar: bare on the glass, a faint lift under the pointer.
/// The current one is marked by `fx::slider`'s bar and its colour.
fn nav_style(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: (hot && !on).then(|| style::ice(0.07).into()),
            text_color: TEXT,
            border: bordered(Color::TRANSPARENT, 0.0, style::R_BTN),
            shadow: Shadow::default(),
        }
    }
}

/// A tile on Home, whose surface is `art::surface`'s: a faint lift under the
/// pointer and nothing else of its own.
fn home_tile_style(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style { background: hot.then(|| style::ice(0.05).into()), text_color: TEXT, border: bordered(Color::TRANSPARENT, 0.0, style::R_S), shadow: Shadow::default() }
}

/// The action beside Home's ring, on its own glass straight over the art.
fn btn_on_art<'a>(label: impl Into<String>, msg: Option<Msg>) -> Element<'a, Msg> {
    let on = msg.is_some();
    let b = button(style::label(&label.into(), 13.5)).padding([12, 20]).height(44).on_press_maybe(msg).style(move |t: &Theme, s| {
        let mut x = home_tile_style(t, s);
        x.border.radius = style::R_PILL.into();
        x.text_color = if on { TEXT } else { style::ON_FROST };
        x
    });
    crate::fx::pop(crate::art::deep(b, style::R_PILL))
}

/// A card on Home, frosted over the art.
fn home_card<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    crate::art::surface(container(content).padding(20).width(Length::Fill), style::R_S)
}

fn tile_style(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if hot { style::ice(0.06).into() } else { style::card_glass() }),
        text_color: TEXT,
        border: bordered(Color::TRANSPARENT, 0.0, style::R_S),
        shadow: style::SHADOW_CARD,
    }
}

/// The main button: the aurora fill (one per screen).
fn btn_style(t: &Theme, s: button::Status) -> button::Style {
    style::primary(t, s)
}

/// The second button beside it: a glass pill.
fn btn_q_style(t: &Theme, s: button::Status) -> button::Style {
    style::plain(t, s)
}

fn icon<'a>(i: Icon, size: f32, color: Color) -> Element<'a, Msg> {
    Canvas::new(IconArt { icon: i, color }).width(size).height(size).into()
}

/// An icon in its round badge, as on the setting cards.
fn icon_tile<'a>(i: Icon, size: f32) -> Element<'a, Msg> {
    container(icon(i, size * 0.56, TEXT)).width(size).height(size).center_x(size).center_y(size).style(style::badge).into()
}

/// The main button (`sk-btn-primary`): uppercase, tracked, with its soft
/// glow, swelling slightly when pressed.
fn btn<'a>(label: impl Into<String>, msg: Option<Msg>) -> Element<'a, Msg> {
    crate::fx::glow(button(style::label(&label.into(), 13.5)).padding([12, 22]).height(44).style(btn_style).on_press_maybe(msg))
}

/// A second action (`sk-btn-glass`).
fn btn_q<'a>(label: impl Into<String>, msg: Option<Msg>) -> Element<'a, Msg> {
    crate::fx::pop(button(style::label(&label.into(), 13.5)).padding([12, 20]).height(44).style(btn_q_style).on_press_maybe(msg))
}

fn small(s: impl Into<String>) -> SelText {
    text(s.into()).size(13.5).color(MUTED)
}

/// A section under the page heading.
fn section<'a>(title: &'a str, body: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    // A kicker: small caps in muted, never a sentence.
    column![style::kicker(title, false), body.into()].spacing(10).into()
}

/// The steps of an update or upgrade: a dot each, the current one blinking.
fn steps_list<'a>(upd: &UpdRun, started: Instant) -> Element<'a, Msg> {
    let mut steps = Column::new().spacing(6);
    for (label, done) in &upd.steps {
        let now = !*done;
        let dot: Element<'_, Msg> = if *done {
            container(Space::new(8, 8)).style(style::tile(TEAL, 4.0)).into()
        } else {
            // The step being worked on blinks, twice a second.
                container(Space::new(8, 8))
                .style(move |_: &Theme| {
                    let half = started.elapsed().as_secs_f32() * 2.0;
                    if crate::fx::focused() {
                        crate::fx::frame_in((1.0 - half.fract()) / 2.0);
                    }
                    let on = half as u32 % 2 == 0;
                    container::Style { border: bordered(if on { soft() } else { style::DIVIDER }, 1.5, 4.0), ..Default::default() }
                })
                .into()
        };
        steps = steps.push(row![dot, text(label.clone()).size(14).color(if now { TEXT } else { TEXT2 })].spacing(10).align_y(Alignment::Center));
    }
    if !upd.detail.is_empty() {
        steps = steps.push(small(upd.detail.clone()));
    }
    steps.into()
}

/// Rows in one rounded card, with a line between each.
fn list<'a>(rows: Vec<Element<'a, Msg>>) -> Element<'a, Msg> {
    crate::fx::lined(container(lines(rows)).width(Length::Fill).style(card_style), style::R_S)
}

fn lines<'a>(rows: Vec<Element<'a, Msg>>) -> Column<'a, Msg> {
    let mut col = Column::new();
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            col = col.push(container(Space::new(Length::Fill, 1)).style(edge_line));
        }
        col = col.push(container(r).padding([14, 20]).width(Length::Fill));
    }
    col
}

/// The Local AI fold's summary: how many folders, and what it may do there.
fn ai_shared_words(a: &discovery_core::ai::Settings) -> String {
    if !a.files || a.folders.is_empty() {
        return "No folders shared".to_string();
    }
    let n = a.folders.len();
    let e = a.editable().len();
    let what = match e {
        0 => "read only".to_string(),
        _ if e == n => "read and edit".to_string(),
        _ => format!("{e} of them read and edit"),
    };
    format!("{} shared, {what}", plural(n, "folder", "folders"))
}

/// A row of a list: a bold line and a quieter one, and something on the right.
fn list_row<'a>(title: impl Into<String>, about: impl Into<String>, right: Option<Element<'a, Msg>>) -> Element<'a, Msg> {
    let about: String = about.into();
    let mut words = column![text(title.into()).font(BOLD).size(14.5)].spacing(3).width(Length::Fill);
    if !about.is_empty() {
        words = words.push(small(about));
    }
    match right {
        Some(e) => crate::even_row::beside(words, e, 14.0, 170.0).into(),
        None => words.into(),
    }
}

/// One row in its own card, centred top to bottom: the AI helper tiles,
/// which `even_row` stretches to the same height.
fn tile_card<'a>(r: Element<'a, Msg>) -> Element<'a, Msg> {
    crate::fx::lined(container(r).padding(20).width(Length::Fill).align_y(Alignment::Center).style(card_style), style::R_S).into()
}

/// Lay items out in `cols` equal columns.
fn grid<'a>(items: Vec<Element<'a, Msg>>, cols: usize, gap: f32) -> Element<'a, Msg> {
    let cols = cols.max(1);
    let mut out = Column::new().spacing(gap);
    let mut it = items.into_iter().peekable();
    while it.peek().is_some() {
        let mut r = Row::new().spacing(gap);
        for _ in 0..cols {
            match it.next() {
                Some(e) => r = r.push(container(e).width(Length::FillPortion(1))),
                None => r = r.push(Space::with_width(Length::FillPortion(1))),
            }
        }
        out = out.push(r);
    }
    out.into()
}

impl Welcome {
    fn new(first: bool) -> Welcome {
        let mut w = Welcome::new_inner(first);
        w.sync_answers();
        w
    }

    /// Make the selectable blocks for the chat's answers again.
    fn sync_answers(&mut self) {
        self.answers = self
            .claude
            .turns
            .iter()
            .map(|t| if t.user { Vec::new() } else { answer_blocks(&t.text).into_iter().map(|(c, b)| (c, iced::widget::text_editor::Content::with_text(&b))).collect() })
            .collect();
    }

    /// Keep the chat in the history (it is created with its first answer).
    fn save_chat(&mut self) {
        let Some(h) = home() else { return };
        let id = self.claude.chat_id.get_or_insert_with(|| format!("c{}-{}", util::now_unix(), std::process::id())).clone();
        let c = claude::Chat { id, title: claude::chat_title(&self.claude.turns), turns: self.claude.turns.clone(), by: self.claude.bys.clone() };
        let _ = claude::save_chat(&h, &c);
        self.claude.chats = claude::list_chats(&h);
    }

    fn new_inner(first: bool) -> Welcome {
        // "Opens once": the copy that starts it at sign-in is removed the first time it runs.
        if first {
            if let Some(f) = autostart_file() {
                let _ = std::fs::remove_file(f);
            }
        }
        let l = Layout::from_env();
        let now = Instant::now();
        Welcome {
            answers: Vec::new(),
            tour: first.then_some(0),
            page: Page::Home,
            top_more: (false, false),
            release: Release::load(),
            updates: Updates::read(),
            upd: UpdRun::default(),
            job: None,
            job_run: 0,
            settings: {
                if util::have("fprintd-list") {
                    ask_for_finger_reader();
                }
                Settings::read()
            },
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
            started: now,
            tour_since: now,
            focused: true,
            read_at: Instant::now(),
            size: Size::new(980.0, 720.0),
            close_after: false,
            upgrade: None,
            online: None,
            more_fixes: false,
            mouse: MouseUi::read(),
            all_checks: false,
            old_versions: false,
            claude_settings: false,
            android_open: false,
            perm_open: false,
            perm_folders: None,
            perms: Vec::new(),
            mic: MicUi::default(),
            android: AndroidUi::default(),
            android_reset_ask: false,
            local_settings: false,
            old_copies: old_copies(),
            backup_pick: home().map(|h| discovery_core::backup::Choice::for_home(&h)).unwrap_or_default(),
        }
        .with_upgrade()
    }

    /// Look for a downloaded upgrade newer than this build.
    fn with_upgrade(mut self) -> Self {
        self.find_upgrade();
        self
    }

    /// Ask GitHub, in the background, whether a newer build is out.
    fn check_online(&self) -> Task<Msg> {
        let v = self.release.version.clone();
        Task::perform(async move { discovery_core::online::newer_than(&v) }, Msg::OnlineChecked)
    }

    fn find_upgrade(&mut self) {
        self.upgrade = home().and_then(|h| discovery_core::release::upgrade_waiting(&h, &self.release.version));
    }

    /// "Explain this" for one failed item, or its answer once asked.
    fn explain_ui(&self, id: String, log: String) -> Option<Element<'_, Msg>> {
        if !self.claude.ready() {
            return None;
        }
        match &self.claude.explain {
            Some((on, answer)) if *on == id => {
                let body: Element<'_, Msg> = match answer {
                    None => small("Asking\u{2026}").into(),
                    Some(Ok(a)) => answer_text(a),
                    Some(Err(e)) => text(e.clone()).size(14).color(AMBER).into(),
                };
                Some(
                    container(column![body, row![Space::with_width(Length::Fill), button(text("Close").size(13.5).color(TEXT2)).padding([4, 10]).style(style::ghost).on_press(Msg::ExplainClose)]].spacing(6))
                        .padding([12, 14])
                        .width(Length::Fill)
                        .style(style::chip)
                        .into(),
                )
            }
            _ => Some(button(text("Explain this").size(13.5).color(soft())).padding([4, 0]).style(style::ghost).on_press(Msg::Explain(id, log)).into()),
        }
    }

    fn narrow(&self) -> bool {
        self.size.width < NARROW
    }

    /// Keep a Local AI change. The file helper reads it again for every question.
    fn save_backup_pick(&mut self) {
        let saved = home().map(|h| self.backup_pick.save(&h).is_ok()).unwrap_or(false);
        self.note = Some(if saved {
            (Page::Backup, format!("Saved. The next backup copies {}.", self.backup_pick.words()), true)
        } else {
            (Page::Backup, "That could not be saved.".into(), false)
        });
    }

    fn save_ai(&mut self) {
        if let (Some(s), Some(f)) = (&self.ai, ai_file()) {
            let saved = f.parent().map(|d| std::fs::create_dir_all(d).is_ok()).unwrap_or(false) && s.save(&f).is_ok();
            self.note = Some(if saved { (Page::Ai, "Saved. It applies to the next question you ask.".into(), true) } else { (Page::Ai, "That could not be saved.".into(), false) });
        }
    }

    fn first_task(&self) -> Task<Msg> {
        // A missing or day-old result is refreshed when the window opens.
        let stale = self.report.as_ref().map(|r| util::now_unix() - r.when > 24 * 3600).unwrap_or(true);
        let boxes = Task::perform(async { read_boxes() }, Msg::BoxesRead);
        let online = self.check_online();
        let weekly = Task::perform(async { Updates::next_weekly_day() }, Msg::NextWeekly);
        if stale {
            Task::batch([Task::done(Msg::CheckQuietly), boxes, online, weekly])
        } else {
            Task::batch([boxes, online, weekly])
        }
    }

    fn run_admin(&mut self, page: Page, doing: &str, args: Vec<String>) -> Task<Msg> {
        if !self.free() {
            return Task::none();
        }
        self.busy = Some((page, doing.to_string()));
        self.note = None;
        Task::perform(async move { as_admin(args) }, move |r| Msg::Done(page, r))
    }

    /// The same, for a button far down a page that shows its progress and
    /// result in the card at the top (Updates: firmware, going back to an
    /// older version). The page is brought there: left where it was, the
    /// button looked as if it did nothing once the password was typed.
    fn run_admin_at_top(&mut self, page: Page, doing: &str, args: Vec<String>) -> Task<Msg> {
        if !self.free() {
            return Task::none();
        }
        Task::batch([self.run_admin(page, doing, args), scrollable::snap_to(scrollable::Id::new(PAGE_SCROLL), scrollable::RelativeOffset::START)])
    }

    fn reread(&mut self) {
        self.read_at = Instant::now();
        let l = Layout::from_env();
        self.rollback = deploy::rollback(&l);
        self.settings = Settings::read();
        self.old_copies = old_copies();
        let next_weekly = std::mem::take(&mut self.updates.next_weekly);
        self.updates = Updates::read();
        self.updates.next_weekly = next_weekly;
        if let Some(rep) = Report::load(&l) {
            self.report = Some(rep);
        }
        self.find_upgrade();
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
    /// say): the settings must not claim it did, and Save offers it again.
    fn pebble_not_done(&mut self, before: MouseAction) {
        self.mouse.saved.set(MouseModel::Pebble, "middle", before);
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

    /// Another page starts at its top. Every page is shown in the same
    /// scroll area, so without this a page opened as far down as the one
    /// before it had been scrolled, with its title out of sight.
    fn update(&mut self, msg: Msg) -> Task<Msg> {
        let was = self.page;
        let task = self.update_page(msg);
        // Closed while something was going (see CloseRequested): that is over now.
        if self.close_after && !self.upd.running && self.free() {
            return iced::exit();
        }
        if self.page == was {
            return task;
        }
        Task::batch([task, scrollable::snap_to(scrollable::Id::new(PAGE_SCROLL), scrollable::RelativeOffset::START), crate::fx::show(TOP_HERE)])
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
                self.page = p;
                // A finished command's panel makes way for its page.
                if self.job.as_ref().is_some_and(|j| !j.running()) {
                    self.job = None;
                }
                if p == Page::Android {
                    return Task::perform(async { AndroidUi::read() }, Msg::AndroidRead);
                }
            }
            Msg::Focus(on) => {
                self.focused = on;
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
            }
            Msg::Resized(s) => {
                self.size = s;
                return crate::fx::show(TOP_HERE);
            }
            Msg::TopBar(left, right) => {
                let first = std::mem::replace(&mut self.top_more, (left, right)) == (false, false);
                if first {
                    return crate::fx::show(TOP_HERE);
                }
            }
            Msg::TopBarMore(by) => return scrollable::scroll_by(scrollable::Id::new(TOP_BAR), scrollable::AbsoluteOffset { x: by * self.size.width * 0.6, y: 0.0 }),
            Msg::Tab(back) => return crate::fx::tab(back),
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
                } else {
                    // A command waiting for an answer ends with its window, nothing done.
                    return iced::exit();
                }
            }
            m @ (Msg::CheckAgain | Msg::CheckQuietly) => {
                if !self.checking {
                    self.checking = true;
                    let ask = matches!(m, Msg::CheckAgain);
                    return Task::perform(async move { check_now(ask) }, Msg::Checked);
                }
            }
            Msg::Checked(r) => {
                self.checking = false;
                if r.is_some() {
                    self.report = r;
                }
            }
            Msg::Fix(name) => {
                return self.run_admin(if self.page == Page::Tools { Page::Tools } else { Page::Home }, "Fixing\u{2026} (this can take a minute)", vec!["fix".into(), name]);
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
                return Task::perform(
                    async move {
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
                self.reread();
                if page == Page::Android {
                    self.android_reset_ask = false;
                    self.android = AndroidUi::read();
                }
                self.note = Some(match r {
                    Ok(t) => (page, if t.is_empty() { "Done.".into() } else { t }, true),
                    Err(t) => (page, t, false),
                });
                // A switch may have turned the weekly timer on or off.
                if page == Page::Settings || page == Page::Updates {
                    return Task::perform(async { Updates::next_weekly_day() }, Msg::NextWeekly);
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
                if let Some((_, link)) = self.updates.held.as_ref().filter(|(_, link)| link.starts_with("https://")) {
                    spawn("xdg-open", &[link]);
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
            }
            Msg::AndroidPick => return Task::perform(pick_path("A folder Android apps may open", true), Msg::AndroidPicked),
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
                self.note = None;
                return Task::perform(
                    async move {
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
                self.android = AndroidUi::read();
                self.note = Some(match r {
                    Ok(t) => (Page::Android, if t.is_empty() { "Done.".into() } else { t }, true),
                    Err(t) => (Page::Android, t, false),
                });
            }
            Msg::AndroidResetAsk(on) => self.android_reset_ask = on,
            Msg::AndroidPicked(None) => {}
            Msg::AndroidPicked(Some(path)) => {
                let dir = path.to_string_lossy().trim_end_matches('/').to_string();
                if !dir.starts_with('/') || dir.contains("..") {
                    return Task::none();
                }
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
                spawn("gtk-launch", &[&id]);
            }
            Msg::MouseReconnect => {
                self.mouse.busy = true;
                return Task::perform(async { mouse::restart_solaar(false).map(|_| "Solaar started over. Your mouse buttons should work again.".to_string()).map_err(|e| sentence_case(&e.0)) }, Msg::MouseReconnected);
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
                    return Task::perform(async move { mouse_apply(c) }, move |r| Msg::MouseSaved(r, pebble.clone()));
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
                    return Task::perform(async move { as_admin(args) }, move |r| Msg::PebbleSaved(r, before.clone()));
                }
            }
            Msg::PebbleSaved(r, before) => {
                if r.is_err() {
                    self.pebble_not_done(before);
                }
                return self.update(Msg::Done(Page::Settings, r));
            }
            Msg::Fold(0) => self.more_fixes = !self.more_fixes,
            Msg::Fold(2) => self.old_versions = !self.old_versions,
            Msg::Fold(3) => self.claude_settings = !self.claude_settings,
            Msg::Fold(4) => self.local_settings = !self.local_settings,
            Msg::Fold(6) => self.android_open = !self.android_open,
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
            Msg::PermAdd(id) => return Task::perform(pick_path("A folder this app may open", true), move |p| Msg::PermAdded(id.clone(), p)),
            Msg::PermAdded(_, None) => {}
            Msg::PermAdded(id, Some(path)) => self.perm_change(&id, |h| {
                let e = discovery_core::perms::folder_entry(h, &path)?;
                discovery_core::perms::set_folders(Path::new("/"), h, &id, &[e], discovery_core::perms::Mode::See)
            }),
            Msg::Fold(_) => self.all_checks = !self.all_checks,
            Msg::CosmicSettings(page) => spawn("cosmic-settings", &[page]),
            Msg::Upd(UpdEv::Line(l)) => self.upd.line(&l),
            Msg::Upd(UpdEv::End(code, why)) => {
                self.upd.running = false;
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
                self.note = Some((Page::Updates, "Restarting\u{2026}".into(), true));
                return Task::perform(async { util::run(&["systemctl", "reboot"]).map(|o| o.code == 0).unwrap_or(false) }, Msg::UpdRestarted);
            }
            Msg::UpdRestarted(ok) => {
                if !ok {
                    self.note = Some((Page::Updates, "The computer could not restart just now. Try again, or restart from the power button in the panel.".into(), false));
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
                if let Ok(exe) = std::env::current_exe() {
                    spawn(&exe.to_string_lossy(), &["--apps"]);
                }
            }
            Msg::Help => {
                if self.help_installed {
                    spawn("flatpak", &["run", REMOTE_HELP]);
                } else if !self.help_busy {
                    self.help_busy = true;
                    self.help_note = "Downloading (about 45 MB)\u{2026}".into();
                    return Task::perform(
                        async {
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
                        spawn("flatpak", &["run", REMOTE_HELP]);
                    }
                    Err(why) => self.help_note = why,
                }
            }
            Msg::Guide => spawn("xdg-open", &[GUIDE]),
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
                return Task::perform(async move { make_bug(sentence, use_ai) }, Msg::BugMade);
            }
            Msg::BugMade(r) => {
                self.bug.busy = false;
                if r.is_ok() {
                    self.bug.input.clear();
                }
                // What was typed stays when the report could not be made (5.78).
                let input = std::mem::take(&mut self.bug.input);
                let made = Some(r);
                self.bug = BugUi { made, input, no_ai: self.bug.no_ai, ..BugUi::read() };
            }
            Msg::BugOpen => {
                if let Some(h) = home() {
                    spawn("xdg-open", &[util::path_str(&discovery_core::bug::reports_dir(&h))]);
                }
            }
            Msg::Build(i) => self.build_open = if self.build_open == Some(i) { None } else { Some(i) },
            Msg::AtSignIn(on) => {
                if let Some(f) = autostart_file() {
                    if on {
                        let entry = "[Desktop Entry]\nType=Application\nName=Ground Control\nExec=discovery-installer --welcome\nIcon=org.discoveryos.Welcome\nTerminal=false\n";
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
                    return Task::perform(async { as_admin(vec!["failed-update".into(), "--ok".into()]) }, Msg::RollbackRetried);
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
                return Task::perform(
                    async {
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
                        spawn("xdg-open", &[&path]);
                        (Page::Home, format!("Saved as {path}. Send that file to whoever is helping you."), true)
                    }
                    Err(why) => (Page::Home, format!("The report could not be saved: {why}"), false),
                });
            }
            Msg::BoxesRead(b) => self.boxes = b,
            Msg::BoxOpen(name) => spawn("cosmic-term", &["-e", name]),
            Msg::BoxRemove(name) => {
                return Task::perform(
                    async move {
                        let _ = util::run(&[BOX_SCRIPT, "--remove", &name]);
                        read_boxes()
                    },
                    Msg::BoxesRead,
                );
            }
            Msg::AiFolder(f, on) => {
                if let Some(s) = &mut self.ai {
                    s.folders.retain(|x| x != &f);
                    if on {
                        s.folders.push(f);
                        s.files = true;
                    }
                }
                self.save_ai();
            }
            Msg::AiPick(never) => {
                let title = if never { "A folder the assistant must never look in" } else { "A folder the assistant may look in" };
                return Task::perform(pick_path(title, true), move |p| Msg::AiPicked(never, p));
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
                if f.is_empty() || f.contains("..") {
                    return Task::none();
                }
                if let Some(s) = &mut self.ai {
                    s.folders.retain(|x| x != &f);
                    s.never.retain(|x| x != &f);
                    if never {
                        s.never.push(f);
                    } else {
                        s.folders.push(f);
                        s.files = true;
                    }
                }
                self.save_ai();
            }
            Msg::AiNever(f) => {
                if let Some(s) = &mut self.ai {
                    s.never.retain(|x| x != &f);
                }
                self.save_ai();
            }
            Msg::AiEdit(f, on) => {
                let mut flipped = false;
                if let Some(s) = &mut self.ai {
                    let before = !s.editable().is_empty();
                    s.set_edit(&f, on);
                    flipped = before != !s.editable().is_empty();
                }
                self.save_ai();
                // The chat page learns whether it may change files at all
                // when the files service starts (as `discovery ai edit`).
                if flipped {
                    spawn("systemctl", &["--user", "try-restart", "discovery-ai-files.service", "discovery-ai-webui.service"]);
                }
            }
            Msg::ModelsPick => return Task::perform(pick_path("A folder to keep AI models in", true), Msg::ModelsPicked),
            Msg::ModelsPicked(Some(path)) => {
                let dir = path.to_string_lossy().trim_end_matches('/').to_string();
                if !dir.starts_with('/') || dir.contains("..") {
                    return Task::none();
                }
                return self.run_admin(Page::Ai, "Changing where models are kept\u{2026}", vec!["ai".into(), "models".into(), dir]);
            }
            Msg::RestorePick(folder) => {
                let title = if folder { "The folder to bring back an earlier copy of" } else { "The file to bring back an earlier copy of" };
                return Task::perform(pick_path(title, folder), Msg::RestorePicked);
            }
            Msg::BackupFolder(f, on) => {
                let p = &mut self.backup_pick;
                p.folders.retain(|x| x != &f);
                if on {
                    p.folders.push(f);
                }
                p.everything = false;
                self.save_backup_pick();
            }
            Msg::BackupEverything(on) => {
                self.backup_pick.everything = on;
                self.save_backup_pick();
            }
            Msg::BackupPick => return Task::perform(pick_path("A folder to back up", true), Msg::BackupPicked),
            Msg::BackupPicked(None) => {}
            Msg::BackupPicked(Some(path)) => {
                let Some(h) = home() else { return Task::none() };
                let rel = path.strip_prefix(&h).ok().map(|r| r.to_string_lossy().to_string());
                match rel.as_deref().and_then(discovery_core::backup::clean_folder) {
                    Some(f) => {
                        if !self.backup_pick.folders.contains(&f) {
                            self.backup_pick.folders.push(f);
                        }
                        self.backup_pick.everything = false;
                        self.save_backup_pick();
                    }
                    None => self.note = Some((Page::Backup, "Pick a folder inside your home folder. Other drives are never backed up.".into(), false)),
                }
            }
            Msg::RestorePicked(Some(path)) => {
                // It lists the earlier copies and asks which one; the copy
                // is put beside the file, never over it.
                return self.start_job(Page::Backup, "Bring a file back", &["restore", util::path_str(&path)]);
            }
            Msg::JobsTick => {
                self.jobs = read_jobs();
                if self.ai.is_none() && discovery_core::ai::installed(Path::new("/")) {
                    self.ai = Some(home().map(|h| discovery_core::ai::Settings::for_user(&h)).unwrap_or_default());
                }
            }
            // open-assistant finds tools in ~/.local/bin (a plain `bash -lc`
            // didn't, 5.60) and sets Claude Code up first when it is missing.
            Msg::AssistantOpen(cmd) => {
                let name = ASSISTANTS.iter().find(|a| a.2 == cmd).map(|a| a.1).unwrap_or(cmd);
                spawn("cosmic-term", &["-e", OPEN_ASSISTANT, name, cmd])
            }
            Msg::AiOpen => spawn("local-ai", &[]),
            Msg::KeyInput(k) => self.claude.key_input = k,
            Msg::KeyOpen(open) => {
                self.claude.key_open = open;
                if !open {
                    self.claude.key_input.clear();
                }
            }
            Msg::KeySave => {
                let k = std::mem::take(&mut self.claude.key_input);
                let r = home().ok_or_else(|| "no home folder".to_string()).and_then(|h| claude::save_key(&h, &k).map_err(|e| e.0));
                self.note = Some(match r {
                    Ok(()) => (Page::Ai, "Key saved on this computer, readable only by you.".into(), true),
                    Err(e) => (Page::Ai, format!("Not saved: {e}."), false),
                });
                self.claude = ClaudeUi { key_input: String::new(), ..ClaudeUi::read() };
            }
            Msg::KeyRemove => {
                let ok = home().map(|h| claude::remove_key(&h).is_ok()).unwrap_or(false);
                self.note = Some(if ok { (Page::Ai, "Key removed. The Claude helpers are hidden again.".into(), true) } else { (Page::Ai, "The key could not be removed.".into(), false) });
                self.claude = ClaudeUi::read();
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
                self.answers.push(Vec::new());
                self.claude.ask_input.clear();
                self.claude.asking = true;
                self.claude.error = None;
                self.claude.menu = false;
                let pick = Some(self.claude.pick.clone()).filter(|p| !p.is_empty());
                let q = claude::Question { kind: claude::Kind::Ask, turns: claude::recent_turns(&self.claude.turns), local: false, pick };
                return Task::perform(async move { ask_now(q) }, Msg::Answered);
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
                self.sync_answers();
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
                    self.claude.menu = false;
                    // In a narrow window the list covers the chat, so it closes.
                    if self.narrow() {
                        self.claude.show_chats = false;
                    }
                    self.sync_answers();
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
                self.claude.menu = false;
                self.claude.show_chats = false;
                self.answers.clear();
            }
            Msg::ChatMenu => self.claude.menu = !self.claude.menu,
            Msg::ChatCopy => {
                self.claude.menu = false;
                self.claude.copied = Some((usize::MAX, 0));
                return Task::batch([iced::clipboard::write(self.claude.chat_text()), copied_later()]);
            }
            Msg::ChatForget => {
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
            Msg::AnswerAct(i, j, a) => {
                // Select, scroll and copy; never change the answer.
                if !a.is_edit() {
                    if let Some((_, c)) = self.answers.get_mut(i).and_then(|b| b.get_mut(j)) {
                        c.perform(a);
                    }
                }
            }
            Msg::CopyCmd(i, j) => {
                let Some((_, c)) = self.answers.get(i).and_then(|b| b.get(j)) else { return Task::none() };
                self.claude.copied = Some((i, j));
                return Task::batch([iced::clipboard::write(c.text().trim_end().to_string()), copied_later()]);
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
                return Task::perform(async move { ask_now(q).map(|(a, _)| a) }, move |r| Msg::Explained(id.clone(), r));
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
                return Task::perform(pick_path(title, folder), Msg::IconsAddPicked);
            }
            Msg::IconsAddPicked(None) => {}
            Msg::IconsAddPicked(Some(path)) => {
                if self.busy.is_some() {
                    return Task::none();
                }
                self.busy = Some((Page::Personal, "Adding the icon set…".into()));
                return Task::perform(
                    async move {
                        let h = home().ok_or_else(|| "no home folder".to_string())?;
                        discovery_core::icons::add_from(&h, &path).map_err(|e| e.to_string())
                    },
                    Msg::IconsAdded,
                );
            }
            Msg::IconsFind => spawn("xdg-open", &[discovery_core::icons::FIND_MORE_URL]),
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

    fn subscription(&self) -> Subscription<Msg> {
        let mut subs = vec![
            window::resize_events().map(|(_, s)| Msg::Resized(s)),
            window::close_requests().map(|_| Msg::CloseRequested),
            iced::event::listen_with(|e, _, _| match e {
                iced::Event::Window(window::Event::Focused) => Some(Msg::Focus(true)),
                iced::Event::Window(window::Event::Unfocused) => Some(Msg::Focus(false)),
                _ => None,
            }),
        ];
        subs.push(iced::keyboard::on_key_press(|key, mods| crate::fx::is_tab(&key, mods).map(Msg::Tab)));
        if self.tour.is_some() {
            subs.push(iced::keyboard::on_key_press(|key, _| match key {
                iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowRight) => Some(Msg::TourNext),
                iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft) => Some(Msg::TourBack),
                _ => None,
            }));
        }
        // While apps download in the background, their progress is read every few seconds.
        if self.jobs.iter().any(|j| !j.done && !j.failed) {
            subs.push(Subscription::run_with_id(
                "jobs",
                iced::stream::channel(1, move |mut out| async move {
                    let (mut tx, mut rx) = mpsc::channel::<()>(1);
                    std::thread::spawn(move || loop {
                        std::thread::sleep(Duration::from_secs(3));
                        match tx.try_send(()) {
                            Err(e) if e.is_disconnected() => break,
                            _ => {}
                        }
                    });
                    while rx.next().await.is_some() {
                        let _ = out.send(Msg::JobsTick).await;
                    }
                }),
            ));
        }
        // The drawings that move (the tour, the update ring, Home's orbit)
        // read the time as they are drawn and ask fx::backdrop for frames,
        // so the page is not rebuilt to move them (it was, 30 times a second
        // in the tour and 20 on Updates).
        if self.upd.running {
            let anyway = self.upd.anyway;
            subs.push(Subscription::run_with_id(
                ("update", self.upd.run),
                iced::stream::channel(64, move |mut out| async move {
                    let (tx, mut rx) = mpsc::unbounded::<UpdEv>();
                    std::thread::spawn(move || run_update(tx, anyway));
                    while let Some(ev) = rx.next().await {
                        let _ = out.send(Msg::Upd(ev)).await;
                    }
                    std::future::pending::<()>().await;
                }),
            ));
        }
        Subscription::batch(subs)
    }

    // ------------------------------------------------------------------ view

    /// The working line or last result on a page.
    fn status_line(&self, page: Page) -> Option<Element<'_, Msg>> {
        if let Some((p, doing)) = &self.busy {
            if *p == page {
                return Some(text(doing.clone()).size(14).color(soft()).into());
            }
        }
        if let Some((p, t, ok)) = &self.note {
            if *p == page {
                return Some(text(t.clone()).size(14).color(if *ok { GREEN } else { AMBER }).into());
            }
        }
        None
    }

    fn free(&self) -> bool {
        self.busy.is_none() && !self.job_running()
    }

    /// Columns for tiles at least `min` wide in the pane.
    /// One height for cards side by side; one under the other, each its own
    /// (half of every card stood empty in a narrow window).
    fn card_h(&self) -> Length {
        if self.cols(260.0) > 1 { CARD_H.into() } else { Length::Shrink }
    }

    fn cols(&self, min: f32) -> usize {
        if self.narrow() {
            return if min < 240.0 { 2 } else { 1 };
        }
        let pane = (self.size.width - SIDE_W).min(PAGE_W) - 72.0;
        (((pane + 20.0) / (min + 20.0)).floor() as usize).max(1)
    }

    /// The room round a page.
    fn page_pad(&self) -> iced::Padding {
        if self.narrow() {
            iced::Padding { top: TOP_FLOAT + TOP_H + 20.0, right: 14.0, bottom: 20.0, left: 14.0 }
        } else {
            iced::Padding::from([28.0, 36.0])
        }
    }

    fn view(&self) -> Element<'_, Msg> {
        if let Some(i) = self.tour {
            return self.tour_view(i);
        }
        let job = self.job.as_ref().filter(|j| j.page == self.page);
        let pane: Element<'_, Msg> = match self.page {
            _ if job.is_some() => job.map(|j| self.job_page(j)).unwrap_or_else(|| self.home_page()),
            Page::Home => self.home_page(),
            Page::Updates => self.updates_page(),
            Page::Settings => self.settings_page(),
            Page::Tools => self.tools_page(),
            Page::Personal => self.personal_page(),
            Page::Boxes => self.boxes_page(),
            Page::Ai => self.ai_page(),
            Page::Apps => self.apps_page(),
            Page::Backup => self.backup_page(),
            Page::Help => self.help_page(),
            Page::Guide => self.guide_page(),
            Page::Android => self.android_page(),
        };
        // The page runs the whole window and the side bar floats over it, so
        // Home's art passes behind the glass as it scrolls.
        let n = self.narrow();
        let pad = self.page_pad();
        let home = self.page == Page::Home && job.is_none();
        let left = if n { 0.0 } else { SIDE_W };
        let pane = container(container(pane).padding(pad).width(Length::Fill).max_width(if home { HOME_W } else { PAGE_W })).padding(iced::Padding { left, ..iced::Padding::ZERO }).width(Length::Fill);
        let pane: Element<'_, Msg> = if home { crate::art::on_art(pane, self.size, iced::Point::new(left + pad.left, pad.top)) } else { pane.into() };
        let pane = scrollable(pane).id(scrollable::Id::new(PAGE_SCROLL)).height(Length::Fill).width(Length::Fill).style(style::scroll);
        let bar = container(iced::widget::opaque(self.side_bar())).padding(if n { TOP_FLOAT } else { FLOAT });
        iced::widget::stack![crate::fx::backdrop(), container(pane).width(Length::Fill).height(Length::Fill).style(style::clear), bar].into()
    }

    fn side_bar(&self) -> Element<'_, Msg> {
        let narrow = self.narrow();
        let ready = self.updates.waiting.is_some();
        let nav_button = |p: Page, label: &'static str, i: Icon| {
            let on = self.page == p;
            let mut r = Row::new().spacing(12).align_y(Alignment::Center);
            // Duskfall: sentence case, the current page's icon in mint.
            r = r.push(icon(i, 20.0, if on { style::a1() } else { style::ON_FROST })).push(text(label).font(if on { style::MEDIUM } else { style::BODY }).size(if narrow { 14.0 } else { 15.0 }).color(if on { style::a1() } else { TEXT }));
            if p == Page::Updates && ready {
                if !narrow {
                    r = r.push(iced::widget::horizontal_space());
                }
                r = r.push(container(text("1").font(BOLD).size(11.5)).padding([1, 8]).style(pill_style));
            }
            let b = button(r).padding(if narrow { [8, 12] } else { [11, 14] }).style(nav_style(on)).on_press(Msg::Go(p));
            if narrow {
                let b = container(b);
                Element::from(if on { b.id(container::Id::new(TOP_HERE)) } else { b })
            } else {
                b.width(Length::Fill).into()
            }
        };
        if narrow {
            let mut r = Row::new().spacing(6);
            let mut current = None;
            for (at, (p, label, i)) in NAV.iter().flatten().filter(|n| n.0 != Page::Android || android_installed()).enumerate() {
                if *p == self.page {
                    current = Some(at);
                }
                r = r.push(nav_button(*p, label, *i));
            }
            let pages = scrollable(crate::fx::slider(r.padding(8), current, true)).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(0).scroller_width(0)))
                .id(scrollable::Id::new(TOP_BAR))
                .on_scroll(|v| {
                    let (x, most) = (v.absolute_offset().x, v.content_bounds().width - v.bounds().width);
                    Msg::TopBar(x > 1.0, x < most - 1.0)
                });
            // An arrow at an end with more pages past it: without one the
            // bar ended after Settings and the other pages looked gone.
            let end = |there: bool, by: f32, arrow: &'static str| there.then(|| button(container(text(arrow).size(24).font(style::MEDIUM)).center_x(Length::Fill).center_y(Length::Fill)).padding(0).width(40).height(TOP_H - 2.0).style(style::bar_end(by < 0.0)).on_press(Msg::TopBarMore(by)));
            let ends = Row::new().push_maybe(end(self.top_more.0, -1.0, "\u{2039}")).push(iced::widget::horizontal_space()).push_maybe(end(self.top_more.1, 1.0, "\u{203a}"));
            let pages = iced::widget::stack![container(pages).center_y(TOP_H), ends];
            return crate::art::outlined(container(pages).width(Length::Fill).height(TOP_H).center_y(TOP_H).style(style::nav_glass), style::R_S);
        }
        let who = row![
            iced::widget::image(gc_art::ICON.clone()).width(32).height(32),
            column![text("GROUND CONTROL").font(style::HEADLINE).size(13), text(format!("Build {}", self.release.version)).size(12.5).color(style::ON_FROST)].spacing(2)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let mut col = Column::new().spacing(4).push(container(who).padding(iced::Padding { top: 6.0, right: 0.0, bottom: 22.0, left: 8.0 }));
        // The current page's marker slides there (fx::slider); count the
        // column's children to say which it is.
        let (mut at, mut current) = (1, None);
        for n in NAV {
            col = match n {
                Some((Page::Android, _, _)) if !android_installed() => continue,
                Some((p, label, i)) => {
                    if *p == self.page {
                        current = Some(at);
                    }
                    col.push(nav_button(*p, label, *i))
                }
                None => col.push(container(Space::new(Length::Fill, 1)).padding([8, 8])),
            };
            at += 1;
        }
        let pages = scrollable(crate::fx::slider(col.padding([16, 8]), current, false)).style(style::scroll);
        crate::art::outlined(container(pages).width(BAR).height(Length::Fill).style(style::nav_glass), style::R_S)
    }

    fn heading<'a>(&self, title: impl Into<String>, sub: impl Into<String>) -> Element<'a, Msg> {
        // Duskfall: the page title in tracked capitals (`sk-h1`), the line
        // under it muted.
        let sub: String = sub.into();
        let mut c = Column::new().spacing(8).push(style::aurora_title(&title.into(), if self.narrow() { 20.0 } else { 22.0 }));
        if !sub.is_empty() {
            c = c.push(text(sub).size(14.5).color(MUTED));
        }
        c.into()
    }

    fn tile<'a>(&self, page: Page, i: Icon, title: &'a str, about: String, color: Color) -> Element<'a, Msg> {
        let words = column![icon(i, 22.0, TEXT), text(title.to_uppercase()).font(style::CARD_HEAD).size(style::TITLE).color(style::soft()), text(about).size(14).color(color)].spacing(9);
        // At least this tall; `even_row` stretches a row's tiles to its tallest.
        let b = button(row![Space::new(0, 106), words]).padding(16).width(Length::Fill).style(home_tile_style).on_press(Msg::Go(page));
        crate::art::surface(b, style::R_S)
    }

    /// The checks that are not fine, problems first, each with its one-click fix.
    fn needs_look(&self) -> Option<Vec<Element<'_, Msg>>> {
        let free = self.free();
        let quiet = if self.page == Page::Home { style::ON_FROST } else { MUTED };
        if let Some(r) = &self.report {
            let mut rows: Vec<Element<'_, Msg>> = Vec::new();
            let mut sorted: Vec<_> = r.checks.iter().filter(|c| c.level != Level::Good).collect();
            sorted.sort_by_key(|c| if c.level == Level::Problem { 0 } else { 1 });
            let mut first = true;
            for c in sorted {
                let mut col = Column::new().spacing(6).push(
                    row![container(Space::new(9, 9)).style(style::tile(level_color(c.level), 4.5)), text(c.title.clone()).font(BOLD).size(14.5).width(Length::Fill)]
                        .spacing(10)
                        .align_y(Alignment::Center),
                );
                if !c.detail.is_empty() {
                    col = col.push(small(c.detail.clone()).color(quiet));
                }
                if let Some(f) = &c.fix {
                    // One main button on the page: the first fix.
                    let fix = if std::mem::take(&mut first) { btn } else { btn_q };
                    let (what, undo) = health::fix_about(f).unwrap_or(("", ""));
                    // Only promise an undo where there is something to undo.
                    let tail = if undo.starts_with("Nothing to undo") { "It asks for your password." } else { "It asks for your password and can be undone." };
                    col = col.push(row![small(format!("{what} {tail}")).color(quiet).width(Length::Fill), fix("Fix", free.then(|| Msg::Fix(f.clone())))].spacing(12).align_y(Alignment::Center));
                }
                if let Some(e) = self.explain_ui(format!("check:{}", c.title), check_log(c)) {
                    col = col.push(e);
                }
                rows.push(col.into());
            }
            if !rows.is_empty() {
                return Some(rows);
            }
        }
        None
    }

    // ---------------------------------------------------------------- home

    fn home_page(&self) -> Element<'_, Msg> {
        let n = self.narrow();
        let free = self.free();
        // Skyglass: the day as a kicker, the greeting in the aurora, no more words.
        let today = util::fmt_time(util::now_unix(), "%A \u{00b7} %b %-d", true);
        let mut page = crate::fx::Rise::new(self.page as u64)
            .spacing(20)
            .push(column![text(today.to_uppercase()).font(style::KICKER).size(11.5).color(style::ON_ART), style::aurora_title(greeting(), if n { 20.0 } else { 22.0 })].spacing(8));

        if let Some(r) = self.rollback.as_ref().filter(|r| !r.answered) {
            let mut b = column![
                text("An update did not start, so your computer went back").font(DISPLAY).size(20).color(AMBER),
                text(format!(
                    "The update prepared {} did not start properly, so you are using the version from {}. Nothing was lost: your files, apps and settings are as they were.",
                    deploy::id_when(&r.failed),
                    deploy::id_when(&r.running)
                ))
                .size(14.5)
                .color(style::ON_FROST),
                text("What next?").font(BOLD).size(15).color(TEXT),
                {
                    let keep = btn("Keep using this version", free.then_some(Msg::RollbackKeep));
                    let why = small("Recommended. Next week's update brings newer packages, which usually fix it.").color(style::ON_FROST).width(Length::Fill);
                    let both: Element<'_, Msg> = if self.narrow() { column![keep, why].spacing(8).into() } else { row![keep, why].spacing(14).align_y(Alignment::Center).into() };
                    both
                },
                row![btn_q("Try the update again", free.then_some(Msg::RollbackRetry)), btn_q("Save a report", Some(Msg::RollbackReport))].spacing(10).wrap(),
            ]
            .spacing(10);
            if let Some(l) = self.status_line(Page::Home) {
                b = b.push(l);
            }
            page = page.push(home_card(b));
        }

        // The hero: the ring and how things are.
        let (mark, title, about) = match &self.report {
            None => (Mark::Unknown, "Not checked yet".to_string(), "It checks by itself soon after the computer starts.".to_string()),
            Some(r) => {
                // Skyglass: one short line; the checks that need a look are listed below.
                let about = format!("Checked {}", ago(r.when));
                match r.worst() {
                    Level::Good => (Mark::Good, "All good".to_string(), about),
                    Level::Note => (Mark::Note, "All good, with a note".to_string(), about),
                    Level::Problem => {
                        let k = r.problems();
                        (Mark::Problem, format!("{} need{} a look", plural(k, "thing", "things"), if k == 1 { "s" } else { "" }), about)
                    }
                }
            }
        };
        // The ring straight on the art, one concise line and when, and the
        // action under them on its own glass.
        let ring_size = if n { 104.0 } else if self.size.width < 1200.0 { 156.0 } else { 184.0 };
        let ring = Canvas::new(HealthRing { mark }).width(ring_size).height(ring_size);
        let hero_text = column![style::kicker("This computer", true), text(title).font(DISPLAY).size(if n { 22.0 } else { 28.0 }).color(TEXT), text(about).size(14).color(style::ON_ART)].spacing(5);
        let check = btn_on_art(if self.checking { "Checking\u{2026}" } else { "Check again" }, (!self.checking).then_some(Msg::CheckAgain));
        let hero = row![ring, column![hero_text, check].spacing(14).width(Length::Fill)].spacing(if n { 18 } else { 26 }).align_y(Alignment::Center);
        let top = if n { 6.0 } else if ring_size > 160.0 { 40.0 } else { 14.0 };
        page = page.push(container(hero).padding(iced::Padding { top, ..iced::Padding::ZERO }).width(Length::Fill));

        // Up next: a prepared update, in the aurora edge, with the main button.
        if let Some(waiting) = &self.updates.waiting {
            let what = match self.updates.waiting_build.as_deref().filter(|b| discovery_core::release::newer(b, &self.release.version)) {
                Some(b) => format!("Build {b} is ready"),
                None => "An update is ready".to_string(),
            };
            let _ = waiting;
            let body = row![
                icon_tile(Icon::Updates, 40.0),
                column![style::kicker("Up next", true), text(what).font(DISPLAY).size(21).color(TEXT), text("Restart when it suits you.").size(14).color(style::ON_FROST)].spacing(4).width(Length::Fill),
                btn("Restart", Some(Msg::UpdRestart)),
            ]
            .spacing(16)
            .align_y(Alignment::Center);
            page = page.push(home_card(body));
        }

        // What needs a look, with its one-click fix.
        if let Some(l) = self.needs_look() {
            let head = container(style::kicker("Needs a look", false)).padding(iced::Padding { top: 18.0, right: 20.0, bottom: 2.0, left: 20.0 });
            page = page.push(crate::art::surface(column![head, lines(l)].width(Length::Fill), style::R_S));
        }
        if self.rollback.as_ref().map(|r| r.answered).unwrap_or(true) {
            if let Some(l) = self.status_line(Page::Home) {
                page = page.push(home_card(l));
            }
        }

        // The tiles, resting at the bottom of the window with the planet
        // above them. A longer page scrolls.
        let pad = self.page_pad();
        page = page.rest_at_the_bottom(self.size.height - pad.top - pad.bottom);
        let u = &self.updates;
        let (upd_about, upd_color) = match &u.waiting {
            Some(_) => ("Ready to restart".to_string(), GREEN),
            None if self.upd.running => ("Preparing\u{2026}".to_string(), soft()),
            // Not "Up to date" right after an update that did not finish.
            None if self.upd.failed.is_some() => ("Last one didn't finish".to_string(), AMBER),
            None if u.held.is_some() => ("Waiting for your OK".to_string(), AMBER),
            None => (format!("Up to date \u{00b7} {}", self.release.version), style::ON_FROST),
        };
        let history = if self.file_history { ("Every hour".to_string(), style::ON_FROST) } else { ("Not keeping copies".to_string(), AMBER) };
        let boxes = if self.boxes.list.is_empty() {
            None
        } else {
            let names: Vec<String> = self.boxes.list.iter().filter(|b| b.2).map(|b| box_title(&b.0).to_string()).collect();
            let what = if names.is_empty() { "None made right now".to_string() } else { names.join(" and ") };
            let size = if self.boxes.bytes > 0 { format!(" \u{00b7} {}", util::human_size(self.boxes.bytes)) } else { String::new() };
            Some((format!("{what}{size}"), if self.boxes.bytes > BOXES_BIG { AMBER } else { style::ON_FROST }))
        };
        let ai = match &self.ai {
            _ if self.claude.has_key => format!("Claude \u{00b7} {}", self.claude.spent),
            None => "Add Claude or Local AI".to_string(),
            Some(a) if a.files && !a.folders.is_empty() => match a.editable().len() {
                0 => format!("Reads {}", a.folders.join(", ")),
                n if n == a.folders.len() => format!("Reads and edits {}", a.folders.join(", ")),
                n => format!("Reads {} folders, edits {n}", a.folders.len()),
            },
            Some(_) => "Can't see your files".to_string(),
        };
        // Four tiles; Dev boxes joins them once there is one.
        let mut tiles = vec![
            self.tile(Page::Updates, Icon::Updates, "Updates", upd_about, upd_color),
            self.tile(Page::Backup, Icon::Back, "File history", history.0, history.1),
            self.tile(Page::Apps, Icon::Apps, "Your apps", "Add apps".to_string(), style::ON_FROST),
            self.tile(Page::Ai, Icon::Ai, "AI helpers", ai, style::ON_FROST),
        ];
        if let Some(b) = boxes {
            tiles.push(self.tile(Page::Boxes, Icon::Box, "Dev boxes", b.0, b.1));
        }
        // Four tiles sit four or two across, never three and one.
        let wide = if n { self.size.width - 28.0 } else { (self.size.width - SIDE_W).min(HOME_W) - 72.0 };
        let gap = if wide > 900.0 { 20.0 } else { 14.0 };
        let cols = match ((wide + gap) / (150.0 + gap)) as usize {
            0 | 1 => 1,
            2 | 3 => 2,
            k => k.min(tiles.len()),
        };
        let mut rows = Column::new().spacing(gap);
        let mut left = tiles.into_iter().peekable();
        while left.peek().is_some() {
            let mut r: Vec<Element<'_, Msg>> = left.by_ref().take(cols).collect();
            r.resize_with(cols, || Space::with_width(Length::Fill).into());
            rows = rows.push(even_row(r, gap));
        }
        page = page.push(rows);
        if let Some(l) = self.setup_progress() {
            page = page.push(l);
        }

        page = page.push(
            row![
                text("Something not right?").size(14.5).color(MUTED),
                button(text("Fix a problem \u{203a}").size(14.5)).padding([8, 4]).style(style::link).on_press(Msg::Go(Page::Tools))
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        page.into()
    }

    // ---------------------------------------------------------------- updates

    fn updates_page(&self) -> Element<'_, Msg> {
        let n = self.narrow();
        let free = self.free();
        let u = &self.updates;
        let st = self.upd_state();
        let ver = &self.release.version;
        let when_next = if !self.settings.weekly {
            "Weekly updates are off, so check here now and then.".to_string()
        } else if u.next_weekly.is_empty() {
            "The next update prepares itself in the background within a week.".to_string()
        } else {
            format!("The next update prepares itself on {}.", u.next_weekly)
        };
        // Arch's news says the next update may need a step by hand: it waits
        // for the person's word (discovery_core::news).
        let held = u.held.as_ref().filter(|_| st == UpdState::UpToDate);
        let (head, about): (String, String) = match st {
            UpdState::UpToDate if held.is_some() => (
                "An update is waiting for your OK".into(),
                format!(
                    "Arch Linux, where the packages come from, says it may need a step done by hand: \u{201c}{}\u{201d}. Nothing has changed.{} If you update anyway and the new version has trouble starting, the computer goes back to this one by itself.",
                    held.map(|h| h.0.as_str()).unwrap_or_default(),
                    u.held_reminder.as_deref().map(|r| format!(" {r}")).unwrap_or_default()
                ),
            ),
            UpdState::UpToDate => (
                "You're up to date".into(),
                format!("DiscoveryOS build {ver}{}. {when_next}", if u.packages.is_empty() { String::new() } else { format!(", packages from {}", u.packages) }),
            ),
            UpdState::Checking => ("Checking for updates\u{2026}".into(), "Looking for newer packages. Keep working: nothing changes until you restart.".into()),
            UpdState::Preparing if self.upd.installing() => (
                "Preparing the update".into(),
                "It is being set up in a copy of the system, so you can keep working. Nothing changes until you restart.".into(),
            ),
            UpdState::Preparing => ("Updating your apps".into(), "Apps from the store update right away and need no restart.".into()),
            UpdState::Ready => (
                // After an upgrade, say which build is waiting (5.56).
                match u.waiting_build.as_deref().filter(|b| discovery_core::release::newer(b, ver)) {
                    Some(b) => format!("DiscoveryOS {b} is ready"),
                    None => "An update is ready".into(),
                },
                format!(
                    "Prepared {}. Restart when it suits you. If it ever gives trouble, the computer goes back to this version by itself.",
                    u.waiting.clone().unwrap_or_default()
                ),
            ),
            UpdState::Failed => (
                "The update could not be prepared".into(),
                format!("{} Nothing was changed, and the computer keeps using this version.", self.upd.failed.clone().unwrap_or_default()),
            ),
        };
        let mut side = Column::new().spacing(10).push(style::kicker("System updates", true)).push(text(head).font(DISPLAY).size(if n { 20.0 } else { 24.0 }).color(TEXT)).push(text(about).size(14.5).color(TEXT2));
        if st == UpdState::Preparing {
            side = side.push(steps_list(&self.upd, self.started));
        }
        let buttons: Element<'_, Msg> = match st {
            UpdState::UpToDate if held.is_some() => {
                let mut r = Row::new().spacing(10).push(btn("Update anyway", free.then_some(Msg::UpdAnyway)));
                if held.map(|h| h.1.starts_with("https://")).unwrap_or(false) {
                    r = r.push(btn_q("Read the news", Some(Msg::UpdNews)));
                }
                r.push(btn_q("Check again", free.then_some(Msg::UpdCheck))).wrap().into()
            }
            UpdState::UpToDate => btn("Check for updates", free.then_some(Msg::UpdCheck)).into(),
            UpdState::Checking => btn("Checking\u{2026}", None).into(),
            UpdState::Preparing => small("You can keep working, and close this window: it finishes first.").into(),
            UpdState::Ready => row![btn("Restart now", Some(Msg::UpdRestart)), btn_q("Later", Some(Msg::UpdLater)), btn_q("Don't use it", free.then_some(Msg::UpdDrop))].spacing(10).wrap().into(),
            UpdState::Failed => row![btn("Try again", free.then_some(Msg::UpdCheck)), btn_q("Fix a problem", Some(Msg::Go(Page::Tools)))].spacing(10).wrap().into(),
        };
        side = side.push(buttons);
        if st == UpdState::Failed {
            let mut log = format!("A DiscoveryOS update (discovery update, run from Ground Control) did not finish.\nWhy, in its own words: {}\nSteps: {}\nWhat it printed:\n", self.upd.failed.clone().unwrap_or_default(), self.upd.steps.iter().map(|(l, d)| format!("{l}{}", if *d { " (done)" } else { " (stopped here)" })).collect::<Vec<_>>().join(", "));
            let said = &self.upd.said;
            for l in &said[said.len().saturating_sub(80)..] {
                log.push_str(l);
                log.push('\n');
            }
            if let Some(e) = self.explain_ui("update".into(), log) {
                side = side.push(e);
            }
        }
        if let Some(l) = self.status_line(Page::Updates) {
            side = side.push(l);
        }
        let ring_size = if n { 132.0 } else { 180.0 };
        let ring = Canvas::new(UpdateRing { state: st, pct: self.upd.pct, since: self.started }).width(ring_size).height(ring_size);
        let hero: Element<'_, Msg> = if n {
            column![container(ring).center_x(Length::Fill), side].spacing(14).into()
        } else {
            row![ring, side.width(Length::Fill)].spacing(28).align_y(Alignment::Center).into()
        };

        let s = &self.settings;
        let switch = |on: bool, which: Switch| -> Element<'_, Msg> { toggler(on).size(24).style(style::switch_showing(on)).on_toggle_maybe(free.then_some(move |v| Msg::Set(which, v))).into() };

        // The version in use and one waiting are always shown; the ones kept
        // only to go back to are folded away (5.15).
        let mut versions: Vec<Element<'_, Msg>> = Vec::new();
        let mut older: Vec<Element<'_, Msg>> = Vec::new();
        let booted = u.versions.iter().find(|v| v.running).map(|v| v.id.clone()).unwrap_or_default();
        for v in &u.versions {
            let what = if v.running {
                "In use"
            } else if v.waiting {
                "Ready for the next restart"
            } else if v.failed {
                "Did not start"
            } else {
                "Kept to go back to"
            };
            let can_go = !v.running && !v.waiting && !v.failed && !booted.is_empty() && v.id < booted;
            let to = if v.running || v.waiting { &mut versions } else { &mut older };
            to.push(list_row(
                format!("Prepared {}", v.when),
                format!("Packages from {} \u{00b7} {what}", v.packages),
                can_go.then(|| btn_q("Go back to this", free.then(|| Msg::GoBackTo(v.id.clone()))).into()),
            ));
        }

        let mut page = crate::fx::Rise::new(self.page as u64)
            .spacing(20)
            .push(self.heading("Updates", "The system and your apps keep themselves up to date. You can also check by hand."))
            .push(crate::fx::lined(container(hero).padding(20).width(Length::Fill).style(hero_style), style::R_S));
        // A newer DiscoveryOS build downloaded (Check for updates looks for one too).
        let from_file = self.upgrade.as_ref().filter(|(_, v)| self.online.as_ref().map(|o| !discovery_core::release::newer(&o.version, v)).unwrap_or(true));
        // Not when the version waiting for a restart already carries that
        // build (5.56: the card stayed after an upgrade, beside "Restart now").
        let prepared = |v: &str| u.waiting_build.as_deref().map(|w| !discovery_core::release::newer(v, w)).unwrap_or(false);
        let ready: Option<(String, String)> = match (from_file.filter(|(_, v)| !prepared(v)), self.online.as_ref().filter(|o| !prepared(&o.version))) {
            (Some((file, v)), _) => {
                let name = file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                Some((v.clone(), format!("Found in your downloads: {name}. It checks the file, shows its progress, and tells you when to restart. Your files, apps and settings stay.")))
            }
            (None, Some(o)) => Some((
                o.version.clone(),
                format!("From GitHub{}. It downloads the build, makes sure it is signed by DiscoveryOS, shows its progress, and tells you when to restart. Your files, apps and settings stay.", o.size_note(", ", "")),
            )),
            _ => None,
        };
        if let Some((v, how)) = ready {
            let about = column![
                text(format!("DiscoveryOS {v} is ready to install")).font(DISPLAY).size(if n { 17.0 } else { 19.0 }).color(TEXT),
                small(how),
            ]
            .spacing(4);
            let b = btn("Upgrade now", free.then_some(Msg::UpgradeNow));
            let card: Element<'_, Msg> = if n { column![about, b].spacing(12).into() } else { row![about.width(Length::Fill), b].spacing(16).align_y(Alignment::Center).into() };
            page = page.push(container(card).padding([16, 18]).width(Length::Fill).style(|_: &Theme| container::Style {
                background: Some(Background::Color(alpha(TEAL, 0.08))),
                border: bordered(alpha(TEAL, 0.35), 1.0, style::R_S),
                ..Default::default()
            }));
        }
        page = page
            .push(section(
                "Apps from the store",
                list(vec![list_row(
                    "Apps update by themselves",
                    "Apps from Flathub update in the background each day and need no restart. Checking for updates here updates them too.",
                    None,
                )]),
            ))
            .push(section(
                "Firmware",
                list(vec![list_row(
                    "Firmware from the computer's maker",
                    "Fixes for the computer itself (BIOS, battery, ports), checked when you ask. Plug in the charger first; an update finishes during the next restart.",
                    Some(btn_q("Check and install", free.then_some(Msg::Firmware)).into()),
                )]),
            ))
            .push(section(
                "When updates happen",
                list(vec![
                    list_row("Prepare updates every week", "In the background, and only on mains power. A late week catches up the next time the computer is on.", Some(switch(s.weekly, Switch::Weekly))),
                    list_row("Also over a phone hotspot", "Lets the weekly update use mobile data. Checking by hand always works.", Some(switch(s.hotspot, Switch::Hotspot))),
                ]),
            ));
        if !versions.is_empty() {
            page = page.push(section("Versions on this computer", list(versions)));
        }
        if !older.is_empty() {
            let count = plural(older.len(), "version", "versions");
            page = page.push(self.fold("Older versions", format!("{count} kept to go back to"), self.old_versions, 2, list(older)));
        }
        page.into()
    }

    // ---------------------------------------------------------------- settings

    fn settings_page(&self) -> Element<'_, Msg> {
        let free = self.free();
        let s = &self.settings;
        let card = |i: Icon, title: &'static str, about: String, state: Option<bool>, which: Switch| -> Element<'_, Msg> {
            let mut hd = Row::new().spacing(12).align_y(Alignment::Center).push(icon_tile(i, 34.0)).push(text(title).font(BOLD).size(15).width(Length::Fill));
            if let Some(on) = state {
                hd = hd.push(toggler(on).size(24).style(style::switch_showing(on)).on_toggle_maybe(free.then_some(move |v| Msg::Set(which, v))));
            }
            crate::fx::lined(container(column![hd, small(about)].spacing(10)).padding(20).width(Length::Fill).height(self.card_h()).style(card_style), style::R_S).into()
        };
        let mut cards = vec![
            card(
                Icon::Shield,
                "Type the password once",
                match s.sign_in_once {
                    Some(_) => "After unlocking the drive, go straight to the desktop. The lock screen still asks for the password.".into(),
                    None => "Only possible when the drive is locked with a password.".into(),
                },
                s.sign_in_once,
                Switch::SignInOnce,
            ),
        ];
        if let Some(on) = s.fingerprint.filter(|on| *on || !NO_FINGER_READER.load(Ordering::Relaxed)) {
            cards.push(card(Icon::Help, "Fingerprint sign-in", "Accept a finger at sign-in and password prompts. Turning it on records a finger first.".into(), Some(on), Switch::Fingerprint));
        }
        cards.push(card(
            Icon::Settings,
            "PIN unlock",
            match s.pin {
                Some(_) => "Unlock the drive with a short PIN held by the security chip.".into(),
                None if !s.locked => "Only possible when the drive is locked with a password.".into(),
                None => "Unlock the drive with a short PIN held by the security chip. Needs Secure Boot first, further down this page.".into(),
            },
            s.pin,
            Switch::Pin,
        ));
        cards.push(card(Icon::Shield, "Protect system files", "Keep the system read-only, so scripts and mistakes cannot change it. Updates and installing system programs still work and keep an undo copy.".into(), Some(s.read_only), Switch::ReadOnly));
        cards.push(card(
            Icon::Shield,
            "Guard network services",
            "Printer discovery and the hotspot's address service may only do what they need, so a flaw in one cannot reach the rest of the computer. Apps and games are not limited.".into(),
            Some(s.apparmor),
            Switch::AppArmor,
        ));
        let mut page = crate::fx::Rise::new(self.page as u64)
            .spacing(20)
            .push(self.heading("Settings", "Sign-in and protection. Each switch asks for your password and can be turned back."))
            .push(grid(cards, self.cols(260.0), 20.0));
        if let Some(l) = self.status_line(Page::Settings) {
            page = page.push(l);
        }
        if let Some((about, action)) = s.secure_boot.words() {
            page = page.push(list(vec![list_row("Secure Boot", about, action.map(|a| btn_q(a, free.then_some(Msg::SecureBoot)).into()))]));
        }
        if !self.mouse.found.mice.is_empty() || !self.mouse.conf.mice.is_empty() {
            page = page.push(self.fold("Mouse buttons", "What the extra buttons of your mouse do".into(), self.mouse.open, 5, self.mouse_section()));
        }
        let mic_about = match self.mic.state.as_ref().and_then(|st| st.current()) {
            Some(m) => m.description.clone(),
            None => "Which microphone apps hear, and a test".into(),
        };
        page = page.push(self.fold("Microphone", mic_about, self.mic.open, 8, self.mic_section()));
        if Path::new("/usr/bin/flatpak").exists() {
            page = page.push(self.fold("App permissions", "What each App Store app may use".into(), self.perm_open, 7, self.perm_section()));
        }
        if launch_keyboard_plugged() {
            let (about, action): (&str, Element<'_, Msg>) = match launch_configurator() {
                Some(id) => ("Change its keys, lights and firmware in Keyboard Configurator. Settings are saved on the keyboard itself.", btn_q("Open", Some(Msg::LaunchOpen(id))).into()),
                None => ("Its keys, lights and firmware are changed with System76's Keyboard Configurator. Get it sets it up in the background (about 10 minutes); Home shows how far along it is.", btn_q("Get it", self.free().then_some(Msg::LaunchGet)).into()),
            };
            page = page.push(list(vec![list_row("System76 Launch keyboard", about, Some(action))]));
        }
        page = page.push(section(
            "Ground Control",
            list(vec![list_row(
                "Open Ground Control when I sign in",
                "Find it any time as Ground Control in your apps.",
                Some(toggler(self.at_sign_in).size(24).style(style::switch).on_toggle(Msg::AtSignIn).into()),
            )]),
        ));
        page.into()
    }

    /// The Android page (5.28): Android on and off, its switches, which of
    /// its apps are in the app list (none until picked), shared folders.
    fn android_page(&self) -> Element<'_, Msg> {
        let free = self.free();
        let a = &self.android;
        let mut page = crate::fx::Rise::new(self.page as u64).spacing(20).push(self.heading("Android", "Phone apps on this computer. Nothing from Android is in your app list until you pick it here."));
        if let Some(l) = self.status_line(Page::Android) {
            page = page.push(l);
        }
        let state = if a.running { "Android is running" } else { "Android is stopped" };
        let about = if a.running { "It stops by itself when no Android app has been open for a while, if that switch is on." } else { "It starts when you open an Android app, or here." };
        let buttons: Element<'_, Msg> = if a.running {
            row![btn_q("Open Android", Some(Msg::AndroidUser("open", None))), btn_q("Stop", Some(Msg::AndroidUser("stop", None)))].spacing(8).into()
        } else {
            row![btn_q("Start", Some(Msg::AndroidUser("start", None)))].spacing(8).into()
        };
        page = page.push(list(vec![list_row(state, about, Some(buttons))]));
        let card = |title: &'static str, about: String, on: bool, set: Vec<String>, unset: Vec<String>| -> Element<'_, Msg> {
            let t = toggler(on).size(24).style(style::switch_showing(on)).on_toggle_maybe(free.then_some(move |v: bool| Msg::AndroidRun(if v { set.clone() } else { unset.clone() })));
            let hd = Row::new().spacing(12).align_y(Alignment::Center).push(icon_tile(Icon::Phone, 34.0)).push(text(title).font(BOLD).size(15).width(Length::Fill)).push(t);
            crate::fx::lined(container(column![hd, small(about)].spacing(10)).padding(20).width(Length::Fill).height(self.card_h()).style(card_style), style::R_S).into()
        };
        let v = |x: &[&str]| -> Vec<String> { x.iter().map(|s| s.to_string()).collect() };
        let cards = vec![
            card("Apps made for phone chips", match &a.arm { Some(l) => format!("On ({l}). Lets phone-only apps and games install, such as Kilonotes."), None => "Lets phone-only apps and games install, such as Kilonotes. Off now.".into() }, a.arm.is_some(), v(&["android", "arm", "on"]), v(&["android", "arm", "off"])),
            card("Copy and paste", "Copy in an Android app and paste on the desktop, and the other way round.".into(), a.clipboard, v(&["android", "clipboard", "on"]), v(&["android", "clipboard", "off"])),
            card("Stop by itself", format!("Android stops {} minutes after its last app closes, to save battery and memory.", discovery_core::android::AUTOSTOP_MINUTES), a.autostop, v(&["android", "autostop", "on"]), v(&["android", "autostop", "off"])),
            card("Apps in their own windows", "Each Android app opens in its own window, like your other apps. Off: inside Android's full screen.".into(), a.own_windows, v(&["android", "windows", "own"]), v(&["android", "windows", "full"])),
        ];
        page = page.push(grid(cards, self.cols(260.0), 20.0));
        if a.arm.is_some() {
            page = page.push(list(vec![list_row(
                "An app still says it isn't compatible?",
                "Some apps work with only one of the two translation layers. This swaps to the other one.",
                Some(btn_q("Try the other one", free.then(|| Msg::AndroidRun(v(&["android", "arm", "other"])))).into()),
            )]));
        }
        let mut rows: Vec<Element<'_, Msg>> = Vec::new();
        for (file, name, shown) in &a.apps {
            let f = file.clone();
            let mut right = Row::new().spacing(10).align_y(Alignment::Center);
            if let Some(pkg) = file.strip_prefix("waydroid.").and_then(|x| x.strip_suffix(".desktop")) {
                right = right.push(btn_q("Remove", (free && a.running).then(|| Msg::AndroidUser("remove", Some(pkg.to_string())))));
            }
            right = right.push(toggler(*shown).size(24).style(style::switch).on_toggle(move |on| Msg::AndroidShow(f.clone(), on)));
            rows.push(list_row(name.clone(), if *shown { "In your app list" } else { "Not in your app list" }, Some(right.into())));
        }
        let apps_body: Element<'_, Msg> = if rows.is_empty() {
            small("No Android apps yet. Open an .apk file, or an app store in Android, to add some.").into()
        } else {
            column![small("Switch on the ones you want in the app list. Removing an app needs Android running."), list(rows)].spacing(10).into()
        };
        page = page.push(section("In your app list", apps_body));
        page = page.push(section("Folders Android can see", self.android_section()));
        let reset: Element<'_, Msg> = if self.android_reset_ask {
            list(vec![list_row(
                "Remove every Android app and its data?",
                "Android starts over, and the app stores you picked go back in. Your own files and shared folders are not touched.",
                Some(row![btn_q("Cancel", Some(Msg::AndroidResetAsk(false))), button(text("Reset Android").font(BOLD).size(14.5)).padding([11, 18]).style(style::danger).on_press_maybe(free.then(|| Msg::AndroidRun(v(&["android", "reset", "--yes"]))))].spacing(8).into()),
            )])
        } else {
            list(vec![list_row("Reset Android", "Start Android over when it misbehaves. Asks first.", Some(btn_q("Reset\u{2026}", free.then_some(Msg::AndroidResetAsk(true))).into()))])
        };
        page = page.push(section("Start over", reset));
        page.into()
    }

    /// Settings › Android: folders shared into Android (Waydroid). Nothing
    /// is shared until a folder is added here (5.26).
    fn android_section(&self) -> Element<'_, Msg> {
        let free = self.free();
        let me = std::env::var("USER").unwrap_or_default();
        let shares: Vec<_> = discovery_core::android::load(Path::new("/")).into_iter().filter(|s| s.user == me).collect();
        let mut rows: Vec<Element<'_, Msg>> = Vec::new();
        for sh in shares {
            let name = discovery_core::android::name_in_android(&sh.path);
            let shown = home().and_then(|h| sh.path.strip_prefix(&h).ok().map(|r| r.to_string_lossy().to_string())).unwrap_or_else(|| sh.path.to_string_lossy().to_string());
            rows.push(list_row(shown, format!("In Android: Files › {}/{}", discovery_core::android::SHARE_DIR, name), Some(btn_q("Stop sharing", free.then(|| Msg::AndroidUnshare(sh.path.clone()))).into())));
        }
        let mut col = Column::new().spacing(14).push(small("Android apps can't see your files unless you share a folder here. A shared folder shows in Android's Files app under Computer, and apps can open and save files in it."));
        if !rows.is_empty() {
            col = col.push(list(rows));
        }
        col.push(row![btn_q("Share a folder\u{2026}", free.then_some(Msg::AndroidPick))]).into()
    }

    /// Settings › Microphone (5.108): the microphone apps hear, anything
    /// that keeps it from hearing, a five-second test with a level meter,
    /// and the other microphones to pick from.
    fn mic_section(&self) -> Element<'_, Msg> {
        use discovery_core::mic::{self, Heard, Problem};
        let m = &self.mic;
        let mut col = Column::new().spacing(14);
        let Some(st) = &m.state else {
            return small("The sound server isn't answering, so no microphone can be read. Signing out and in again restarts it.").into();
        };
        if let Some(p) = st.problem() {
            let label = match &p {
                Problem::Muted => Some("Unmute"),
                Problem::Quiet(_) => Some("Turn up"),
                p if p.fixable() => Some("Use the first microphone"),
                _ => None,
            };
            let fix = label.map(|l| -> Element<'_, Msg> { btn_q(l, (!m.testing).then(|| Msg::MicFix(p.clone()))).into() });
            col = col.push(list(vec![list_row("Something keeps apps from hearing you", p.say(), fix)]));
        }
        // The test's results line up with the microphones only while the
        // same ones are plugged in.
        let same = m.tested == st.mics.iter().map(|x| x.name.clone()).collect::<Vec<_>>();
        let results: &[(Heard, f32)] = if same && !m.testing { &m.heard } else { &[] };
        if let Some(b) = mic::better(st, results).and_then(|b| st.mics.get(b)) {
            let now = st.current().map(|c| format!("Apps use {}, which doesn't hear you well.", c.description)).unwrap_or_else(|| "Apps don't use a microphone that hears you.".into());
            col = col.push(list(vec![list_row(
                format!("{} hears you clearly", b.description),
                format!("{now} Use this one instead, for every app and website."),
                Some(btn_q("Use this one", Some(Msg::MicUse(b.name.clone()))).into()),
            )]));
        }
        let head = if m.testing {
            "Listening to every microphone for 5 seconds. Say something in your normal voice…".to_string()
        } else if results.is_empty() {
            "Test listens to every microphone at once for 5 seconds, so you can see which ones hear you. Talk during it and watch the bars.".into()
        } else {
            "The test is done. The bars show the loudest each one heard.".into()
        };
        let test = btn_q(if m.testing { "Listening…" } else { "Test" }, (!m.testing).then_some(Msg::MicTest));
        let mut rows: Vec<Element<'_, Msg>> = vec![row![small(head).width(Length::Fill), test].spacing(14).align_y(Alignment::Center).into()];
        for (i, x) in st.mics.iter().enumerate() {
            let in_use = x.name == st.default;
            let shown = if !same {
                0.0
            } else if m.testing {
                m.level.get(i).copied().unwrap_or(0.0)
            } else {
                m.peak.get(i).copied().unwrap_or(0.0)
            };
            let meter = iced::widget::progress_bar(0.0..=1.0, shown).height(style::BAR).style(style::meter);
            let setting = if x.unplugged { "nothing plugged into it".to_string() } else if x.muted { "muted".into() } else { format!("turned to {}%", x.volume) };
            let about = format!("{}{setting}", if in_use { "In use by every app · " } else { "" });
            let right: Option<Element<'_, Msg>> = if in_use { None } else { Some(btn_q("Use this one", (!m.testing).then(|| Msg::MicUse(x.name.clone()))).into()) };
            let mut c = column![list_row(x.description.clone(), about, right), meter].spacing(8);
            if let Some((h, _)) = results.get(i) {
                let (words, colour) = match h {
                    Heard::Fine => ("Heard you clearly.", GREEN),
                    Heard::Quiet => ("Heard you, but quietly.", TEXT2),
                    Heard::Faint => ("Heard only the faintest sound: not you.", AMBER),
                    Heard::Silence => ("Only silence: it's switched off somewhere, or not a working microphone.", AMBER),
                    Heard::Nothing => ("Couldn't be opened.", AMBER),
                };
                c = c.push(text(words).size(13.5).color(colour));
            }
            rows.push(c.into());
        }
        col = col.push(list(rows));
        if let Some((t, ok)) = &m.note {
            col = col.push(text(t.clone()).size(13.5).color(if *ok { GREEN } else { RED }));
        }
        col.into()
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

    /// Settings › App permissions: one line for each App Store app that asks
    /// for something, its switches in four columns that line up (5.67; a
    /// grid of labelled switches from 5.47). Files are said in plain words,
    /// never as paths; "Choose folders" opens a choice for each folder.
    fn perm_section(&self) -> Element<'_, Msg> {
        use discovery_core::perms::{self, Kind, Mode, KINDS};
        const CELL: f32 = 92.0;
        // The four columns need room beside the names; without it each app
        // gets its switches in a row under its name.
        let narrow = self.narrow() || self.size.width - SIDE_W - 72.0 < 760.0;
        let mut col = Column::new().spacing(12);
        if self.perms.is_empty() {
            col = col.push(small("No App Store app asks for the internet, camera, microphone or your files."));
            return col.into();
        }
        let label = |k: Kind| match k {
            Kind::Net => "Internet",
            Kind::Camera => "Camera",
            Kind::Mic => "Microphone",
            Kind::Files => "Files",
        };
        let line = || container(Space::new(Length::Fill, 1)).style(edge_line);
        let mut card = Column::new();
        if !narrow {
            let mut head = Row::new().align_y(Alignment::Center).push(text("App").font(BOLD).size(12.5).color(MUTED).width(Length::Fill));
            for k in KINDS {
                head = head.push(text(label(k)).font(BOLD).size(12.5).color(MUTED).width(CELL).align_x(Alignment::Center));
            }
            card = card.push(container(head).padding([9, 16]).width(Length::Fill));
        }
        // Apps that still have a question come first.
        let asking = |a: &perms::AppView| KINDS.into_iter().any(|k| a.wants.has(k) && a.answers.get(k).is_none());
        let mut apps: Vec<&perms::AppView> = self.perms.iter().collect();
        apps.sort_by_key(|a| !asking(a));
        for (i, a) in apps.into_iter().enumerate() {
            if i > 0 || !narrow {
                card = card.push(line());
            }
            let open = self.perm_folders.as_deref() == Some(a.id.as_str());
            let asks = asking(a);
            let mut who = Column::new().spacing(2).width(Length::Fill);
            let mut name = Row::new().spacing(10).align_y(Alignment::Center).push(text(a.name.clone()).font(DISPLAY).size(15.5).color(TEXT));
            if asks {
                name = name.push(text("New, asks when it opens").font(BOLD).size(12).color(AMBER));
            }
            who = who.push(name);
            if a.wants.has(Kind::Files) {
                let words = format!("Files: {}.", perms::files_now(&a.wants, &a.answers));
                let id = a.id.clone();
                let choose = button(text(if open { "Done" } else { "Choose folders" }).font(BOLD).size(13.5)).padding([0, 2]).style(style::link).on_press(Msg::PermFolders(id));
                if narrow || words.chars().count() > 60 {
                    who = who.push(small(words)).push(choose);
                } else {
                    who = who.push(row![small(words), choose].spacing(6).align_y(Alignment::Center));
                }
            }
            let mut cells: Vec<Element<'_, Msg>> = Vec::new();
            for k in KINDS {
                let control: Element<'_, Msg> = if a.wants.has(k) {
                    let id = a.id.clone();
                    toggler(a.answers.get(k) == Some(true)).size(22).style(style::switch).on_toggle(move |v| Msg::PermSet(id.clone(), k, v)).into()
                } else {
                    // The app never asked for this.
                    container(container(Space::new(6, 6)).style(|_: &Theme| container::Style { background: Some(style::DIVIDER.into()), border: bordered(Color::TRANSPARENT, 0.0, 3.0), ..Default::default() })).height(22).align_y(Alignment::Center).into()
                };
                cells.push(if narrow {
                    column![control, text(label(k)).size(11.5).color(MUTED)].spacing(4).align_x(Alignment::Center).width(Length::FillPortion(1)).into()
                } else {
                    container(control).width(CELL).align_x(Alignment::Center).into()
                });
            }
            let body: Element<'_, Msg> = if narrow {
                column![who, Row::with_children(cells)].spacing(10).into()
            } else {
                let mut r = Row::new().align_y(Alignment::Center).push(who);
                for c in cells {
                    r = r.push(c);
                }
                r.into()
            };
            let mut block = Column::new().spacing(12).push(body);
            if open && a.wants.has(Kind::Files) {
                let mut rows: Vec<Element<'_, Msg>> = Vec::new();
                for g in perms::file_groups(&a.wants, &a.answers) {
                    let about = if g.added { "Added by you".to_string() } else { g.detail.join(", ") };
                    let (id, entries) = (a.id.clone(), g.entries.clone());
                    let pick = pick_list(Mode::ALL.to_vec(), Some(g.mode), move |m| Msg::PermFolder(id.clone(), entries.clone(), m)).padding([7, 12]).text_size(14.0).style(style::select).menu_style(style::dropdown);
                    let mut what = Column::new().spacing(3).width(Length::Fill).push(text(g.label).font(BOLD).size(14.5));
                    if !about.is_empty() {
                        what = what.push(small(about));
                    }
                    rows.push(row![what, pick].spacing(14).align_y(Alignment::Center).into());
                }
                rows.push(row![button(text("Add a folder\u{2026}").font(BOLD).size(14)).padding([2, 2]).style(style::link).on_press(Msg::PermAdd(a.id.clone()))].into());
                let mut inner = Column::new();
                for (j, r) in rows.into_iter().enumerate() {
                    if j > 0 {
                        inner = inner.push(line());
                    }
                    inner = inner.push(container(r).padding([9, 12]).width(Length::Fill));
                }
                block = block.push(container(inner).width(Length::Fill).style(style::inset));
            }
            card = card.push(container(block).padding([11, 20]).width(Length::Fill));
        }
        col.push(crate::fx::lined(container(card).width(Length::Fill).style(card_style), style::R_S)).push(small("New apps ask the first time they open. Apps that came with DiscoveryOS are not listed.")).into()
    }

    /// Settings › Mouse buttons: the mouse's picture, numbered, and a choice
    /// for each button (folded away, since most people never need it).
    fn mouse_section(&self) -> Element<'_, Msg> {
        let mu = &self.mouse;
        let free = self.free() && !mu.busy;
        let mut col = Column::new().spacing(14);
        let models: Vec<MouseModel> = mouse::MODELS.into_iter().filter(|m| mu.connected(*m) || mu.conf.mice.contains_key(m)).collect();
        if models.len() > 1 {
            let mut r = Row::new().spacing(8);
            for m in &models {
                let on = mu.sel == Some(*m);
                let label = if mu.connected(*m) { m.name().to_string() } else { format!("{} (not connected)", m.name()) };
                r = r.push(button(text(label).size(14)).padding([8, 14]).style(move |t: &Theme, st| {
                    let mut x = tile_style(t, st);
                    if on {
                        x.border = bordered(TEAL, 1.5, style::R_S);
                    }
                    x
                }).on_press(Msg::MouseSel(*m)));
            }
            col = col.push(scrollable(r).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(0).scroller_width(0))));
        }
        let Some(m) = mu.sel else { return col.push(small("Turn the mouse on, then open this again.")).into() };
        if m.solaar() && !mouse::solaar_installed() {
            col = col.push(list_row("Solaar is needed", "The MX Master's extra buttons are changed through Solaar. Add it in Change your apps, then come back.", Some(btn_q("Change your apps", Some(Msg::Apps)).into())));
        }
        // One choice list for a button (or one direction of its gestures).
        let picker = |id: &'static str, dir: Option<usize>, a: &MouseAction, gestures: bool| -> Element<'_, Msg> {
            let mut opts = vec![MouseChoice::Default];
            opts.extend((0..mouse::PRESETS.len()).map(MouseChoice::Preset));
            opts.push(MouseChoice::Dictate);
            if m.solaar() && dir.is_none() {
                opts.push(MouseChoice::DictateHold);
            }
            if gestures && dir.is_none() {
                opts.push(MouseChoice::Gestures);
            }
            let cur = MouseChoice::of(a);
            if let MouseChoice::Keys(_) = cur {
                opts.push(cur.clone());
            }
            opts.push(MouseChoice::Other);
            pick_list(opts, Some(cur), move |c| Msg::MousePick(id, dir, c))
                .padding([8, 12])
                .text_size(14.0)
                .width(Length::Fill)
                .style(style::select)
                .menu_style(style::dropdown)
                .into()
        };
        let typing_box = |id: &'static str, dir: Option<usize>| -> Option<Element<'_, Msg>> {
            if mu.typing != Some((id, dir)) {
                return None;
            }
            let ok = mouse::normalize(&mu.combo).is_some();
            Some(
                column![
                    row![
                        text_input("For example Ctrl+Alt+T", &mu.combo).on_input(Msg::MouseCombo).on_submit(Msg::MouseComboDone).padding(9).size(14.5).style(style::input),
                        btn_q("Use it", ok.then_some(Msg::MouseComboDone))
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    small("Keys joined with +: Ctrl, Super, Shift, Alt, then one key such as T, Down, Enter or F5."),
                ]
                .spacing(4)
                .into(),
            )
        };
        let mut rows: Vec<Element<'_, Msg>> = Vec::new();
        for (i, b) in m.buttons().into_iter().enumerate() {
            let a = mu.conf.get(m, b.id);
            let title = format!("{}  {}", i + 1, b.name);
            let mut cell = Column::new().spacing(8);
            // The picture takes the left side, so each choice sits under its button's name.
            cell = cell.push(list_row(title, b.place, None)).push(picker(b.id, None, &a, b.gestures));
            if let Some(t) = typing_box(b.id, None) {
                cell = cell.push(t);
            }
            if let MouseAction::Gestures(g) = &a {
                cell = cell.push(small("Hold the button and move the mouse. A press without moving does nothing."));
                for (d, name) in mouse::DIRECTIONS.iter().enumerate() {
                    let ga = g.get(d).cloned().unwrap_or(MouseAction::Default);
                    cell = cell.push(row![text(format!("Move {}", name.to_lowercase())).size(14).color(TEXT2).width(Length::Fixed(92.0)), picker(b.id, Some(d), &ga, false)].spacing(8).align_y(Alignment::Center));
                    if let Some(t) = typing_box(b.id, Some(d)) {
                        cell = cell.push(t);
                    }
                }
            }
            rows.push(cell.into());
        }
        match m {
            MouseModel::Mx3 => rows.push(list_row("Thumb wheel", "Scrolls sideways. More choices for it are planned.", None)),
            MouseModel::Mx4 => {
                rows.push(list_row("Thumb wheel", "Scrolls sideways. More choices for it are planned.", None));
                rows.push(list_row("Haptic panel", "Solaar can't change what a press of it does yet.", None));
            }
            MouseModel::Pebble => {}
        }
        let picture = Path::new(MICE_PICTURES).join(format!("{}.png", m.id()));
        let buttons_list = list(rows);
        if picture.exists() {
            let img = iced::widget::image(iced::widget::image::Handle::from_path(picture)).height(if self.narrow() { 220 } else { 270 });
            if self.narrow() {
                col = col.push(container(img).center_x(Length::Fill)).push(buttons_list);
            } else {
                col = col.push(row![container(img).width(Length::FillPortion(2)).center_x(Length::FillPortion(2)), container(buttons_list).width(Length::FillPortion(3))].spacing(16));
            }
        } else {
            col = col.push(buttons_list);
        }
        let changed = mu.conf != mu.saved;
        let undo = home().map(|h| mouse::previous(&h).is_some()).unwrap_or(false);
        let mut actions = Row::new().spacing(8).align_y(Alignment::Center).push(btn(if mu.busy { "Saving\u{2026}" } else { "Save" }, (free && changed).then_some(Msg::MouseSave)));
        if undo {
            actions = actions.push(btn_q("Undo last save", free.then_some(Msg::MouseUndo)));
        }
        if m.solaar() && mouse::solaar_installed() {
            actions = actions.push(btn_q("Reconnect mice", free.then_some(Msg::MouseReconnect)));
        }
        col = col.push(actions);
        let how = if m.solaar() {
            "Saved as Solaar rules, so they work in every app. Solaar runs hidden in the background and starts over by itself after a dock, receiver or sleep. Reconnect mice does the same by hand."
        } else {
            "Saved for keyd, which turns the click into keys for every app. Changing it asks for your password."
        };
        col.push(small(how)).into()
    }

    // ---------------------------------------------------------------- personalization

    /// The unlock screen and the icons (they were on Settings before 5.14),
    /// and the way to COSMIC's own look settings.
    fn personal_page(&self) -> Element<'_, Msg> {
        let free = self.free();
        let s = &self.settings;
        let mut page = crate::fx::Rise::new(self.page as u64).spacing(20).push(self.heading("Personalization", "How DiscoveryOS looks, from the first screen you see."));
        if let Some(l) = self.status_line(Page::Personal) {
            page = page.push(l);
        }
        // Duskfall has one palette and no theme picker (5.120). The card says
        // which look the desktop has, and puts Duskfall back on a desktop
        // that has another (an earlier look put back with `discovery look`).
        {
            let on_desk = home().map(|h| discovery_core::look::is_duskfall(&h)).unwrap_or(true);
            let swatch = container(Space::new(Length::Fill, 40)).style(|_: &Theme| container::Style { background: Some(style::aurora_plain()), border: bordered(Color::TRANSPARENT, 0.0, style::R_BTN), ..Default::default() });
            let mut about = row![
                column![
                    row![text("Duskfall").font(BOLD).size(15), text(if on_desk { "In use" } else { "In these apps" }).size(12.5).color(if on_desk { GREEN } else { MUTED })].spacing(8).align_y(Alignment::Center),
                    small("Soft raised surfaces, quiet motion and one sweep of colour, on the desktop and in these apps.")
                ]
                .spacing(4)
                .width(Length::Fill)
            ]
            .spacing(14)
            .align_y(Alignment::Center);
            if !on_desk {
                about = about.push(btn_q("Use on the desktop", Some(Msg::Palette("duskfall"))));
            }
            let body = column![swatch, about].spacing(14);
            page = page.push(section("Look", crate::fx::lined(container(body).padding(20).width(Length::Fill).style(card_style), style::R_S)));
        }
        if !s.designs.is_empty() {
            let mut picks = Vec::new();
            for name in &s.designs {
                let label = match *name {
                    "orbit" => "Orbit",
                    "horizon" => "Horizon",
                    "koi" => "Koi",
                    other => other,
                };
                // A still picture of each design (tools/make-unlock-previews.py), so it can be seen before picking.
                let picture = Path::new(PREVIEWS).join(format!("{name}.png"));
                let in_use = s.unlock == *name;
                let mut tile = Column::new().spacing(6);
                if picture.exists() {
                    tile = tile.push(iced::widget::image(iced::widget::image::Handle::from_path(picture)).width(Length::Fill).height(110));
                }
                tile = tile.push(row![text(label).font(BOLD).size(14), text(if in_use { "In use" } else { "" }).size(12.5).color(GREEN)].spacing(8).align_y(Alignment::Center));
                let b = button(tile).padding(8).width(Length::Fill).style(move |t: &Theme, st| {
                    let mut x = tile_style(t, st);
                    if in_use {
                        x.border = bordered(TEAL, 1.5, style::R_S);
                    }
                    x
                });
                let b = b.on_press_maybe(free.then_some(Msg::UnlockDesign(name)));
                picks.push(column![b, button(text("Play it").size(13.5)).padding([6, 10]).style(style::link).on_press(Msg::UnlockPreview(name))].spacing(2).align_x(Alignment::Center).into());
            }
            page = page.push(section(
                "Unlock screen",
                column![small("What you see when typing the drive password at startup. Pick one to use it from the next start; Play it shows it full screen."), grid(picks, self.cols(170.0).min(4), 20.0)].spacing(10),
            ));
        }
        if Path::new("/").join(discovery_core::icons::THEME_INDEX).exists() {
            let pick = |theme: String, label: String, about: Element<'static, Msg>, preview: Element<'static, Msg>| -> Element<'static, Msg> {
                let in_use = self.icons == theme;
                let tile = column![preview, row![text(label).font(BOLD).size(14), text(if in_use { "In use" } else { "" }).size(12.5).color(GREEN)].spacing(8).align_y(Alignment::Center), about].spacing(8);
                button(tile)
                    .padding(12)
                    .width(Length::Fill)
                    .style(move |t: &Theme, st| {
                        let mut x = tile_style(t, st);
                        if in_use {
                            x.border = bordered(TEAL, 1.5, style::R_S);
                        }
                        x
                    })
                    .on_press(Msg::Icons(theme))
                    .into()
            };
            let picture = |f: PathBuf| -> Element<'static, Msg> {
                if f.extension().map_or(false, |x| x == "svg") {
                    iced::widget::svg(iced::widget::svg::Handle::from_path(f)).width(36).height(36).into()
                } else {
                    iced::widget::image(iced::widget::image::Handle::from_path(f)).width(36).height(36).into()
                }
            };
            // The same four apps on every card, so the sets can be compared.
            const SAME_APPS: [&str; 4] = ["com.system76.CosmicFiles", "com.system76.CosmicTerm", "com.system76.CosmicEdit", "com.system76.CosmicStore"];
            // COSMIC's own icons for the same kind of apps, so the two can be compared.
            let mut cosmic = Row::new().spacing(8);
            let mut shown = 0;
            for name in SAME_APPS {
                let f = Path::new(COSMIC_PREVIEWS).join(format!("{name}.png"));
                if f.exists() {
                    cosmic = cosmic.push(iced::widget::image(iced::widget::image::Handle::from_path(f)).width(36).height(36));
                    shown += 1;
                }
            }
            let theirs: Element<'static, Msg> = if shown > 0 { cosmic.into() } else { container(text("The plain icons COSMIC comes with").size(13.5).color(TEXT2)).height(36).center_y(36).into() };
            let mut cards = Vec::new();
            for (theme, name, about) in discovery_core::icons::SETS {
                if theme == discovery_core::icons::COSMIC {
                    continue;
                }
                let dir = Path::new("/usr/share/icons").join(theme);
                if !dir.join("index.theme").exists() {
                    continue;
                }
                // A set that inherits Starlight (Nebula) shows Starlight's picture where it has none.
                let mut row_ = Row::new().spacing(8);
                for app in SAME_APPS {
                    if let Some(f) = discovery_core::icons::preview_icon(&dir, app).or_else(|| discovery_core::icons::preview_icon(&Path::new("/usr/share/icons").join(discovery_core::icons::DISCOVERY), app)) {
                        row_ = row_.push(picture(f));
                    }
                }
                cards.push(pick(theme.to_string(), name.to_string(), small(about).into(), row_.into()));
            }
            let cosmic_about = discovery_core::icons::SETS.iter().find(|s| s.0 == discovery_core::icons::COSMIC).map(|s| s.2).unwrap_or("");
            cards.push(pick(discovery_core::icons::COSMIC.into(), "COSMIC".into(), small(cosmic_about).into(), theirs));
            // Sets this account added: the same four apps where the set has them.
            for set in &self.icon_sets {
                let mut row_ = Row::new().spacing(8);
                let mut shown = 0;
                for name in SAME_APPS {
                    if let Some(f) = discovery_core::icons::preview_icon(&set.dir, name) {
                        row_ = row_.push(picture(f));
                        shown += 1;
                    }
                }
                let preview: Element<'static, Msg> = if shown > 0 { row_.into() } else { container(text("No preview for this set").size(13.5).color(TEXT2)).height(36).center_y(36).into() };
                let about = row![text("Added by you.").size(13).color(TEXT2), button(text("Remove").size(13)).padding([0, 4]).style(style::link).on_press(Msg::IconsRemove(set.id.clone()))].spacing(6).align_y(Alignment::Center);
                cards.push(pick(set.id.clone(), set.name.clone(), about.into(), preview));
            }
            let mut rows = vec![
                list_row(
                    "Find more icon sets",
                    "Hundreds on the KDE Store, in your browser. Download one, come back here, and add it below.",
                    Some(btn_q("Browse", Some(Msg::IconsFind)).into()),
                ),
            ];
            // Archives just downloaded that look like icon sets: one click to add.
            for f in &self.icon_downloads {
                let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                rows.push(list_row(name, "In your Downloads", Some(btn_q("Add", free.then_some(Msg::IconsAddPicked(Some(f.clone())))).into())));
            }
            rows.push(list_row(
                "Add an icon set",
                "One you downloaded (.tar.xz, .tar.gz or .zip) or a folder. It is added for you only.",
                Some(row![btn_q("Choose a file", free.then_some(Msg::IconsAdd(false))), btn_q("A folder", free.then_some(Msg::IconsAdd(true)))].spacing(8).into()),
            ));
            let add = list(rows);
            page = page.push(section(
                "Icons",
                column![
                    small("The icons for apps, folders and files. COSMIC Settings, under Appearance, has the same choice."),
                    grid(cards, self.cols(250.0).clamp(1, 3), 20.0),
                    add
                ]
                .spacing(12),
            ));
        }
        page = page.push(section(
            "Also in COSMIC Settings",
            list(vec![
                list_row("Wallpaper", "Discovery's pictures, your own, or a slideshow.", Some(btn_q("Open", Some(Msg::CosmicSettings("wallpaper"))).into())),
                list_row("Colours, light or dark, and window style", "COSMIC Settings, Appearance.", Some(btn_q("Open", Some(Msg::CosmicSettings("appearance"))).into())),
            ]),
        ));
        page.into()
    }

    // ---------------------------------------------------------------- fix a problem

    /// A folding part of Fix a problem: a header that opens and closes, and what is in it.
    fn fold<'a>(&self, title: &'a str, about: String, open: bool, which: u8, body: Element<'a, Msg>) -> Element<'a, Msg> {
        let head = button(
            row![
                text(title).font(BOLD).size(15).color(TEXT),
                text(about).size(13.5).color(MUTED).width(Length::Fill),
                text(if open { "Hide" } else { "Show" }).size(14).color(soft())
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding([14, 20])
        .width(Length::Fill)
        .style(style::link)
        .on_press(Msg::Fold(which));
        let mut c = Column::new().push(head);
        if open {
            c = c.push(container(body).padding(iced::Padding { top: 0.0, right: 16.0, bottom: 16.0, left: 16.0 }));
        }
        crate::fx::lined(container(c).width(Length::Fill).style(card_style), style::R_S).into()
    }

    /// Fix a problem: what is wrong first, then the three usual fixes; the
    /// rare ones and every check are folded away (calmer since 5.14).
    fn tools_page(&self) -> Element<'_, Msg> {
        let free = self.free();
        let mut page = crate::fx::Rise::new(self.page as u64).spacing(20).push(self.heading("Fix a problem", "Each fix asks for your password when it needs it. One that changes a setting can be undone."));
        match (self.needs_look(), &self.report) {
            (Some(l), _) => page = page.push(list(l)),
            (None, r) => {
                let (title, about) = match r {
                    None => ("Not checked yet".to_string(), "The check runs by itself a few minutes after the computer starts.".to_string()),
                    Some(r) => ("Nothing needs fixing".to_string(), format!("The health check ran {} and every check passed.", ago(r.when))),
                };
                let calm = row![container(Space::new(10, 10)).style(style::tile(if r.is_some() { GREEN } else { MUTED }, 5.0)), column![text(title).font(BOLD).size(15), small(about)].spacing(2)]
                    .spacing(14)
                    .align_y(Alignment::Center);
                let checked = r.is_some();
                page = page.push(container(calm).padding([16, 18]).width(Length::Fill).style(move |t: &Theme| {
                    if checked {
                        container::Style { background: Some(Background::Color(alpha(GREEN, 0.07))), border: bordered(alpha(GREEN, 0.3), 1.0, style::R_S), ..Default::default() }
                    } else {
                        card_style(t)
                    }
                }));
            }
        }
        if let Some(l) = self.status_line(Page::Tools) {
            page = page.push(l);
        }
        let tool_row = |i: usize| -> Element<'_, Msg> {
            let (verb, label, about, _) = TOOL_LIST[i];
            list_row(label, about, Some(btn_q(verb, free.then_some(Msg::Tool(i))).into()))
        };
        page = page.push(section("If something is wrong", list(vec![tool_row(TOOL_BACK), tool_row(TOOL_UNDO), tool_row(TOOL_SETTINGS), tool_row(TOOL_SPACE), tool_row(TOOL_RECOVERY)])));

        // The rare fixes, folded.
        let mut more = vec![tool_row(TOOL_SLEEP), tool_row(TOOL_STORE), tool_row(TOOL_BOOT), tool_row(TOOL_RESET)];
        if let Some(on) = self.settings.scheduler {
            more.push(list_row(
                "Responsive scheduler",
                "Keeps the desktop smooth when the computer is busy. Turn it off only to see whether it is behind a game that stutters, and back on here.",
                Some(toggler(on).size(24).style(style::switch_showing(on)).on_toggle_maybe(free.then_some(|v| Msg::Set(Switch::Scheduler, v))).into()),
            ));
        }
        page = page.push(self.fold("More fixes", "Rarely needed".into(), self.more_fixes, 0, list(more)));

        // Every check, problems first, folded.
        let mut rows: Vec<Element<'_, Msg>> = Vec::new();
        let mut count = 0;
        if let Some(r) = &self.report {
            let mut sorted: Vec<_> = r.checks.iter().collect();
            count = sorted.len();
            sorted.sort_by_key(|c| match c.level {
                Level::Problem => 0,
                Level::Note => 1,
                Level::Good => 2,
            });
            for c in sorted {
                let mut line = Column::new().spacing(6).push(
                    row![container(Space::new(9, 9)).style(style::tile(level_color(c.level), 4.5)), text(c.title.clone()).size(14.5).color(TEXT).width(Length::Fill)]
                        .spacing(10)
                        .align_y(Alignment::Center),
                );
                if c.level != Level::Good && !c.detail.is_empty() {
                    line = line.push(row![Space::with_width(19), small(c.detail.clone())]);
                }
                rows.push(line.into());
            }
        }
        let when = self.report.as_ref().map(|r| format!("{count} checks \u{00b7} {}", ago(r.when))).unwrap_or_else(|| "Not checked yet".into());
        let body = column![
            row![iced::widget::horizontal_space(), btn_q(if self.checking { "Checking\u{2026}" } else { "Check again" }, (!self.checking).then_some(Msg::CheckAgain))].align_y(Alignment::Center),
            list(rows)
        ]
        .spacing(10);
        page = page.push(self.fold("Every check", when, self.all_checks, 1, body.into()));
        page.into()
    }

    // ---------------------------------------------------------------- dev boxes

    fn boxes_page(&self) -> Element<'_, Msg> {
        let mut cards = Vec::new();
        for (name, cmd) in [("ubuntu", "ubuntu"), ("fedora", "fedora"), ("debian", "debian"), ("arch", "aur")] {
            let found = self.boxes.list.iter().find(|b| b.0 == name);
            let (state, color, about) = match found {
                Some((_, days, true)) => (
                    "Ready",
                    GREEN,
                    match days {
                        0 => "Used today".to_string(),
                        1 => "Used yesterday".to_string(),
                        d => format!("Used {d} days ago"),
                    },
                ),
                Some((_, _, false)) => ("Cleared away", MUTED, "Cleared away to save space; made again when needed".to_string()),
                None => ("Not made yet", MUTED, "Made when you first need it".to_string()),
            };
            let mut buttons = Row::new().spacing(10).push(btn_q("Open terminal", Some(Msg::BoxOpen(cmd))));
            if matches!(found, Some((_, _, true))) {
                buttons = buttons.push(button(text("Remove").size(13.5)).padding([10, 10]).style(style::link).on_press(Msg::BoxRemove(name.to_string())));
            }
            cards.push(
                crate::fx::lined(container(
                    column![
                        row![icon(Icon::Box, 20.0, soft()), text(box_title(name)).font(BOLD).size(15).width(Length::Fill), text(state).size(12.5).color(color)].spacing(12).align_y(Alignment::Center),
                        small(about),
                        buttons
                    ]
                    .spacing(10),
                )
                .padding(16)
                .width(Length::Fill)
                .style(card_style), style::R_S),
            );
        }
        let mut page = crate::fx::Rise::new(self.page as u64)
            .spacing(20)
            .push(self.heading("Dev boxes", "Run commands made for other Linux systems without changing this one. Boxes make, update and clear themselves away."))
            .push(grid(cards, self.cols(260.0), 20.0))
            .push(small(
                "Paste an apt or dnf command into the terminal and it offers the right box, or type ubuntu, fedora or debian in front of a command. For an app from the AUR, type aur install and the app's name: it shows up in your apps.",
            ));
        let frac = (self.boxes.bytes as f32 / BOXES_BIG as f32).clamp(0.0, 1.0);
        let big = self.boxes.bytes > BOXES_BIG;
        page = page.push(section(
            "Space used by boxes",
            column![
                iced::widget::progress_bar(0.0..=1.0, frac).height(style::BAR).style(style::meter),
                text(if big {
                    format!("{}: that is a lot. Removing a box you no longer use frees it; its settings folder is kept.", util::human_size(self.boxes.bytes))
                } else {
                    format!("{} used. Above {}, Ground Control suggests a clear-out.", util::human_size(self.boxes.bytes), util::human_size(BOXES_BIG))
                })
                .size(13.5)
                .color(if big { AMBER } else { MUTED })
            ]
            .spacing(8),
        ));
        page.into()
    }

    // ---------------------------------------------------------------- local AI

    /// Apps still downloading in the background, or that could not be set
    /// up (5.42: what is happening now in one plain line, smallest first,
    /// failures grouped by their plain reason with one Try again button).
    fn setup_progress(&self) -> Option<Element<'_, Msg>> {
        let waiting: Vec<&SetupJob> = self.jobs.iter().filter(|j| !j.done && !j.failed).collect();
        let failed: Vec<&SetupJob> = self.jobs.iter().filter(|j| j.failed).collect();
        if waiting.is_empty() && failed.is_empty() {
            return None;
        }
        let done = self.jobs.iter().filter(|j| j.done).count();
        let total = self.jobs.len().max(1);
        let mut col = Column::new().spacing(8);
        if !waiting.is_empty() {
            col = col.push(
                iced::widget::progress_bar(0.0..=1.0, done as f32 / total as f32).height(style::BAR).style(style::meter),
            );
            let now: Vec<&&SetupJob> = waiting.iter().filter(|j| j.now).collect();
            let line = match now.as_slice() {
                [j] if !j.detail.is_empty() => format!("Setting up {} ({}). {done} of {total} ready.", j.name, j.detail),
                [j] => format!("Setting up {}. {done} of {total} ready.", j.name),
                [] => format!("{done} of {total} ready. The rest set themselves up while the computer is online."),
                many => format!("Setting up {} smaller apps together. {done} of {total} ready.", many.len()),
            };
            col = col.push(text(line).size(13.5).color(style::ON_FROST));
            let next: Vec<&str> = waiting.iter().filter(|j| !j.now && !j.deferred).map(|j| j.name.as_str()).collect();
            if !next.is_empty() {
                col = col.push(text(format!("Up next: {}.", name_list(&next, 3))).size(13.5).color(style::ON_FROST));
            }
            let later: Vec<&str> = waiting.iter().filter(|j| j.deferred).map(|j| j.name.as_str()).collect();
            if !later.is_empty() {
                col = col.push(text(format!("Big downloads wait for Wi-Fi that isn't a phone hotspot: {}.", name_list(&later, 3))).size(13.5).color(style::ON_FROST));
            }
        }
        if !failed.is_empty() {
            // One line per plain reason, so a shared cause is said once.
            let mut reasons: Vec<(String, Vec<&str>)> = Vec::new();
            for j in &failed {
                let why = j.error.as_deref().map(discovery_core::setup::plain_error).unwrap_or_else(|| discovery_core::setup::GENERIC_ERROR.into());
                match reasons.iter_mut().find(|(r, _)| *r == why) {
                    Some((_, names)) => names.push(j.name.as_str()),
                    None => reasons.push((why, vec![j.name.as_str()])),
                }
            }
            let mut lines = Column::new().spacing(4);
            for (why, names) in reasons {
                lines = lines.push(text(format!("{} couldn't be set up: {why}.", name_list(&names, 4))).size(13.5).color(AMBER));
            }
            col = col.push(
                row![lines.width(Length::Fill), btn("Try again", self.free().then(|| Msg::Fix("apps".into())))]
                    .spacing(12)
                    .align_y(Alignment::Center),
            );
        }
        Some(home_card(section("Setting up apps", col)))
    }

    /// The chat: a bar (past chats, the model, a small menu, New chat), the
    /// conversation in its own scrolling box, and the question box below it.
    fn chat_card(&self) -> Element<'_, Msg> {
        let c = &self.claude;
        let n = self.narrow();
        let selected = c.models.iter().find(|m| m.key == c.pick).cloned().or_else(|| c.models.first().cloned());
        let picker = column![
            small("Answers from"),
            pick_list(c.models.clone(), selected, Msg::Pick).text_size(14).padding([8, 12]).style(style::select).menu_style(style::dropdown)
        ]
        .spacing(4);
        let icon_btn = |i: Icon, label: &'static str, on: bool, msg: Msg| {
            button(row![icon(i, 16.0, TEXT2), text(label).size(14)].spacing(8).align_y(Alignment::Center)).padding([9, 14]).style(move |t: &Theme, st| if on { style::pick(true)(t, st) } else { btn_q_style(t, st) }).on_press(msg)
        };
        let title = if c.turns.is_empty() { "New chat".to_string() } else { claude::chat_title(&c.turns) };
        let menu_on = c.menu;
        let more = button(icon(Icon::More, 18.0, TEXT2)).padding([9, 10]).style(move |t: &Theme, st| if menu_on { style::pick(true)(t, st) } else { btn_q_style(t, st) }).on_press(Msg::ChatMenu);
        let new_chat = btn_q("New chat", (!c.asking).then_some(Msg::ChatNew));
        let bar: Element<'_, Msg> = if n {
            column![
                row![icon_btn(Icon::Chats, "Chats", c.show_chats, Msg::ChatsToggle), Space::with_width(Length::Fill), more, new_chat].spacing(8).align_y(Alignment::Center),
                picker
            ]
            .spacing(10)
            .into()
        } else {
            row![
                icon_btn(Icon::Chats, "Chats", c.show_chats, Msg::ChatsToggle),
                text(title).font(BOLD).size(14.5).width(Length::Fill),
                picker,
                more,
                new_chat
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into()
        };
        let mut card = Column::new().spacing(12).push(bar);
        if c.menu {
            let copied = c.copied == Some((usize::MAX, 0));
            let mut m = Row::new().spacing(8).align_y(Alignment::Center);
            m = m.push(btn_q(if copied { "Copied" } else { "Copy chat" }, (!c.turns.is_empty()).then_some(Msg::ChatCopy)));
            m = m.push(btn_q("Delete chat", (!c.turns.is_empty() && !c.asking).then_some(Msg::ChatForget)));
            card = card.push(column![m.wrap(), small(format!("Chats are kept on this computer only, for {} days.", claude::CHAT_DAYS))].spacing(6));
        }

        // The conversation.
        let mut talk = Column::new().spacing(14).padding([4, 6]);
        if c.turns.is_empty() && !c.asking {
            talk = talk.push(
                container(column![text("Ask about this computer").font(DISPLAY).size(17).color(TEXT), small("How do I\u{2026}, why is\u{2026}, what does this error mean. Select any text to copy it.")].spacing(6).align_x(Alignment::Center))
                    .width(Length::Fill)
                    .padding([60, 10])
                    .center_x(Length::Fill),
            );
        }
        for (i, t) in c.turns.iter().enumerate() {
            if t.user {
                let bubble = container(text(shown_question(&t.text).to_string()).size(14.5).color(TEXT)).padding([10, 14]).max_width(560.0).style(|_: &Theme| container::Style {
                    background: Some(RAISED.into()),
                    border: bordered(Color::TRANSPARENT, 0.0, 14.0),
                    ..Default::default()
                });
                talk = talk.push(row![Space::with_width(Length::Fill), bubble]);
                continue;
            }
            let mut ans = Column::new().spacing(8);
            for (j, (cmd, content)) in self.answers.get(i).map(|v| v.as_slice()).unwrap_or(&[]).iter().enumerate() {
                let ed = iced::widget::text_editor(content).on_action(move |a| Msg::AnswerAct(i, j, a)).padding(0).style(read_only_style);
                if *cmd {
                    let done = c.copied == Some((i, j));
                    let copy = button(if done { Element::from(text("Copied").size(13)) } else { icon(Icon::Copy, 15.0, TEXT2) }).padding([6, 8]).style(style::ghost).on_press(Msg::CopyCmd(i, j));
                    ans = ans.push(
                        container(row![ed.font(iced::Font::MONOSPACE).size(13.5).style(|t: &Theme, st| iced::widget::text_editor::Style { value: soft(), ..read_only_style(t, st) }), copy].spacing(8).align_y(Alignment::Center))
                            .padding(iced::Padding { top: 3.0, right: 4.0, bottom: 3.0, left: 12.0 })
                            .style(|_: &Theme| container::Style { background: Some(style::SUNKEN.into()), border: bordered(EDGE, 1.0, 12.0), ..Default::default() }),
                    );
                } else {
                    ans = ans.push(ed.size(14.5));
                }
            }
            if let Some(b) = c.bys.get(i).filter(|b| !b.is_empty()) {
                ans = ans.push(small(b.clone()));
            }
            talk = talk.push(ans);
        }
        if c.asking {
            talk = talk.push(small("Thinking\u{2026}"));
        }
        if let Some(e) = &c.error {
            talk = talk.push(text(e.clone()).size(14).color(AMBER));
        }
        let convo = scrollable(talk).height(if n { 380 } else { 440 }).anchor_bottom().style(style::scroll);

        let mut body = Row::new().spacing(12);
        if c.show_chats {
            let mut l = Column::new().spacing(4).push(small("Past chats"));
            if c.chats.is_empty() {
                l = l.push(small("None yet."));
            }
            for ch in &c.chats {
                let on = c.chat_id.as_deref() == Some(ch.id.as_str());
                l = l.push(
                    button(column![text(ch.title.clone()).size(14).color(TEXT), text(ago_words(ch.when)).size(12).color(MUTED)].spacing(2))
                        .width(Length::Fill)
                        .padding([8, 10])
                        .style(style::result_row(on))
                        .on_press_maybe((!c.asking).then(|| Msg::ChatOpen(ch.id.clone()))),
                );
            }
            let list_box = scrollable(l).height(if n { 380 } else { 440 }).style(style::scroll);
            if n {
                card = card.push(list_box);
            } else {
                body = body.push(container(list_box).width(240)).push(container(convo).width(Length::Fill));
                card = card.push(body);
            }
        } else {
            card = card.push(convo);
        }
        if !(n && c.show_chats) {
            let can = !c.asking && !c.ask_input.trim().is_empty();
            card = card.push(
                row![
                    iced::widget::text_input(if c.turns.is_empty() { "Ask about this computer\u{2026}" } else { "Ask a follow-up\u{2026}" }, &c.ask_input).on_input(Msg::AskInput).on_submit(Msg::AskSend).padding(10).size(14.5).style(style::input),
                    btn("Ask", can.then_some(Msg::AskSend))
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
            card = card.push(small("Also: press Super and type ask, then your question."));
        }
        list(vec![card.into()])
    }

    fn ai_page(&self) -> Element<'_, Msg> {
        let c = &self.claude;
        let n = self.narrow();
        let mut page = crate::fx::Rise::new(self.page as u64).spacing(20).push(self.heading("AI helpers", "Claude beside Local AI. Nothing on this computer is changed without your OK."));

        // The two helpers, side by side and always the same height (5.39).
        let local_job = self.jobs.iter().find(|j| j.id == "ai/local");
        let local_row = match (&self.ai, local_job) {
            (Some(_), _) => list_row("Local AI", "Runs on this computer: free, private and slower. Open starts the Local AI app.", Some(btn_q("Open", Some(Msg::AiOpen)).into())),
            (None, Some(j)) if j.failed => list_row("Local AI", format!("Could not be set up{}. Press Set up and add it again to try once more.", j.error.as_deref().map(|e| format!(": {}", discovery_core::setup::plain_error(e))).unwrap_or_default()), Some(btn_q("Set up", Some(Msg::Apps)).into())),
            (None, Some(j)) if !j.done => list_row("Local AI", "Downloading in the background. It is a large download, so it can take a while; an Open button appears here when it is ready.", None),
            _ => list_row("Local AI", "Not set up. It is one of the use cases in Change your apps.", Some(btn_q("Set up", Some(Msg::Apps)).into())),
        };
        let claude_row = if c.has_key {
            list_row("Claude", format!("Set up. {} ({} question{}).", c.spent, c.asked, if c.asked == 1 { "" } else { "s" }), None)
        } else if c.key_open {
            list_row("Claude", "Paste your key below. About 1\u{a2} a question.", None)
        } else {
            list_row("Claude", "Smarter answers, about 1\u{a2} a question. Needs a key from the Claude Console.", Some(btn_q("Add key", Some(Msg::KeyOpen(true))).into()))
        };
        page = page.push(if n {
            Element::from(column![tile_card(local_row), tile_card(claude_row)].spacing(20))
        } else {
            even_row(vec![tile_card(local_row), tile_card(claude_row)], 12.0).into()
        });
        // The key field opens under the tiles, so the tiles never change shape.
        if !c.has_key && c.key_open {
            let input = iced::widget::text_input("sk-ant-\u{2026}", &c.key_input).secure(true).on_input(Msg::KeyInput).on_submit(Msg::KeySave).padding(9).size(14).style(style::input);
            let save = btn("Save key", (!c.key_input.trim().is_empty()).then_some(Msg::KeySave));
            let cancel = btn_q("Cancel", Some(Msg::KeyOpen(false)));
            let field: Element<'_, Msg> = if n {
                column![input, row![save, cancel].spacing(8)].spacing(8).into()
            } else {
                row![input, save, cancel].spacing(8).align_y(Alignment::Center).into()
            };
            page = page.push(list(vec![column![
                text("Your Claude key").font(BOLD).size(14.5),
                small("Make one at console.anthropic.com under API keys. It stays on this computer, readable only by you."),
                field
            ]
            .spacing(8)
            .into()]));
        }

        if c.ready() {
            page = page.push(self.chat_card());
        }
        let mut tools = Vec::new();
        for (part, name, cmd) in ASSISTANTS {
            let Some(j) = self.jobs.iter().find(|j| j.id == part) else { continue };
            tools.push(if j.done {
                list_row(name, format!("Opens in a terminal (or type {cmd} in one)."), Some(btn_q("Open", Some(Msg::AssistantOpen(cmd))).into()))
            } else if cmd == "claude" {
                // Open installs Claude Code itself when it isn't there yet.
                list_row(name, "Not downloaded yet: Open sets it up first, in a minute or two.".to_string(), Some(btn_q("Open", Some(Msg::AssistantOpen(cmd))).into()))
            } else if j.failed {
                list_row(name, format!("Could not be set up{}.", j.error.as_deref().map(|e| format!(": {}", discovery_core::setup::plain_error(e))).unwrap_or_default()), None)
            } else {
                list_row(name, "Downloading in the background; an Open button appears here when it is ready.".to_string(), None)
            });
        }
        if !tools.is_empty() {
            page = page.push(section("Assistant tools", list(tools)));
        }
        if let Some(l) = self.status_line(Page::Ai) {
            page = page.push(l);
        }
        // Settings are folded away: the page is for asking, most days (5.15).
        // Without a key there is only Local AI, and nothing to choose (5.149).
        if c.has_key {
            let chip = |w: claude::Who| button(text(w.words()).font(style::pick_font(c.who == Some(w))).size(14)).padding([7, 13]).style(style::pick(c.who == Some(w))).on_press(Msg::Who(w));
            let mut set = Column::new().spacing(16);
            let who = column![
                text("Who answers").font(BOLD).size(14.5).color(TEXT),
                row![chip(claude::Who::Claude), chip(claude::Who::Local)].spacing(8).wrap(),
                chip(claude::Who::Battery),
                small("Local AI answers whenever Claude can't, such as when this month's limit is reached.")
            ]
            .spacing(8);
            set = set.push(who);
            if c.has_key {
                set = set.push(
                    column![
                        text("Monthly limit").font(BOLD).size(14.5).color(TEXT),
                        row![
                            text("$").size(15).color(TEXT2),
                            iced::widget::text_input("10", &c.limit_input).on_input(Msg::LimitInput).on_submit(Msg::LimitSave).padding(9).size(14).width(110).style(style::input),
                            btn_q("Save", Some(Msg::LimitSave))
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        small("Claude stops answering at this amount each month and says so. Empty or 0 means no limit.")
                    ]
                    .spacing(8),
                );
                set = set.push(
                    column![
                        text("Your key").font(BOLD).size(14.5).color(TEXT),
                        row![small("Kept on this computer, readable only by you, and sent only to Anthropic.").width(Length::Fill), btn_q("Remove key", Some(Msg::KeyRemove))].spacing(12).align_y(Alignment::Center)
                    ]
                    .spacing(8),
                );
            }
            let about = match c.who {
                Some(w) => w.words().to_string(),
                None => String::new(),
            };
            page = page.push(self.fold("Who answers and limits", about, self.claude_settings, 3, set.into()));
        }
        let Some(a) = &self.ai else {
            return page.into();
        };
        let free = self.free();
        let chip = |label: String, on: bool, msg: Msg| button(text(label).font(style::pick_font(on)).size(14)).padding([7, 13]).style(style::pick(on)).on_press(msg);
        let remove = |label: String, msg: Msg| {
            container(row![text(label).size(13.5), button(text("\u{00d7}").size(15)).padding([0, 6]).style(style::ghost).on_press(msg)].spacing(2).align_y(Alignment::Center))
                .padding(iced::Padding { top: 3.0, right: 4.0, bottom: 3.0, left: 11.0 })
                .style(style::chip)
        };

        // One row per shared folder, each with its own choice: only read,
        // or read and edit (5.69; before, one choice for all of them).
        let narrow = self.narrow();
        let mut folders = Column::new().spacing(12).push(column![
            text("Folders it may look in").font(BOLD).size(14.5).color(TEXT),
            small("For each folder: only read, or read and edit. When it changes a file, the earlier copy is kept.")
        ]
        .spacing(4));
        if a.folders.is_empty() {
            folders = folders.push(small("No folders shared yet. Add one below."));
        } else {
            let mut rows: Vec<Element<'_, Msg>> = Vec::new();
            for f in &a.folders {
                let edit = a.can_edit(f);
                let choice = row![chip("Only read".into(), !edit, Msg::AiEdit(f.clone(), false)), chip("Read and edit".into(), edit, Msg::AiEdit(f.clone(), true))].spacing(6);
                let stop = button(text("Stop sharing").size(13.5).color(MUTED)).padding([6, 8]).style(style::ghost).on_press(Msg::AiFolder(f.clone(), false));
                let name = text(f.clone()).font(BOLD).size(14.5).color(TEXT);
                rows.push(if narrow {
                    column![name, row![choice, Space::with_width(Length::Fill), stop].align_y(Alignment::Center)].spacing(8).into()
                } else {
                    row![name.width(Length::Fill), choice, stop].spacing(12).align_y(Alignment::Center).into()
                });
            }
            folders = folders.push(list(rows));
        }
        let missing: Vec<&str> = AI_FOLDERS.iter().copied().filter(|f| !a.folders.iter().any(|x| x == f)).collect();
        let mut add = Row::new().spacing(8).align_y(Alignment::Center);
        for f in missing {
            add = add.push(button(text(format!("+ {f}")).size(14)).padding([7, 13]).style(style::pick(false)).on_press(Msg::AiFolder(f.to_string(), true)));
        }
        // The desktop's file chooser, instead of typing a path (5.15).
        add = add.push(btn_q("Add another folder", Some(Msg::AiPick(false)))).push(btn_q("Never look in a folder", Some(Msg::AiPick(true))));
        folders = folders.push(add.wrap());
        if !a.never.is_empty() {
            let mut chips = Row::new().spacing(6).push(text("Never looks in:").size(13.5).color(MUTED));
            for f in &a.never {
                chips = chips.push(remove(f.clone(), Msg::AiNever(f.clone())));
            }
            folders = folders.push(chips.align_y(Alignment::Center).wrap());
        }
        let models = column![
            text("Where models are kept").font(BOLD).size(14.5).color(TEXT),
            row![
                small("Models are large (4 to 40 GB each). A folder on another drive keeps them through a reinstall.").width(Length::Fill),
                btn_q("Choose a folder", free.then_some(Msg::ModelsPick))
            ]
            .spacing(12)
            .align_y(Alignment::Center)
        ]
        .spacing(8);
        let shared = ai_shared_words(a);
        page = page.push(self.fold("Local AI: folders and models", shared, self.local_settings, 4, column![folders, models].spacing(18).into()));
        page.into()
    }

    // ---------------------------------------------------------------- apps, backup, help, guide

    fn apps_page(&self) -> Element<'_, Msg> {
        column![
            self.heading("Change your apps", "The same app and use case lists as when installing, with what you already have ticked."),
            list(vec![
                list_row(
                    "Apps and use cases",
                    "Games, AI assistants, developer tools, creative and office apps, and more. New picks download in the background.",
                    Some(btn("Change apps and use cases", Some(Msg::Apps)).into())
                ),
                // Right under Change apps and use cases (5.69).
                list_row("Anything else", "The COSMIC Store has thousands more apps from Flathub.", Some(btn_q("Open the COSMIC Store", Some(Msg::LaunchOpen("com.system76.CosmicStore".into()))).into())),
            ])
        ]
        .spacing(24)
        .into()
    }

    fn backup_page(&self) -> Element<'_, Msg> {
        let on: Element<'_, Msg> = text(if self.file_history { "On" } else { "Off" }).size(13.5).color(if self.file_history { GREEN } else { AMBER }).into();
        let mut page = column![self.heading("Back up your files", "What is kept for you, and what to add.")].spacing(24);
        if let Some(l) = self.status_line(Page::Backup) {
            page = page.push(l);
        }
        page.push(
            list(vec![
                list_row(
                    if self.file_history { "Hourly file history is on" } else { "File history is off" },
                    if self.file_history {
                        "An earlier copy of your files every hour, kept for a week, on this drive."
                    } else {
                        "Earlier copies of your files are not being kept right now."
                    },
                    Some(on)
                ),
                list_row(
                    "Bring a file back",
                    "Pick it, then choose which earlier copy you want. The copy is put beside the file, never over it. For a file that is gone, pick the folder it was in.",
                    Some(row![btn_q("Choose a file", Some(Msg::RestorePick(false))), btn_q("A folder", Some(Msg::RestorePick(true)))].spacing(8).into())
                ),
            ])
        )
        .push(section("A copy on another drive", list(self.backup_rows())))
        .push(section("What goes on the drive", self.backup_folders()))
        .into()
    }

    /// The copy on a USB or second drive (`discovery backup`). Each button
    /// opens a panel that shows what happens.
    fn backup_rows(&self) -> Vec<Element<'_, Msg>> {
        use discovery_core::backup;
        let free = self.free();
        let now = util::now_unix();
        let bring_back = |about: String, main: bool| {
            let go = free.then_some(Msg::Tool(TOOL_BRING_BACK));
            let b = if main { btn("Bring it back", go) } else { btn_q("Bring it back", go) };
            list_row("Bring everything back", about, Some(b.into()))
        };
        const HOW: &str = "Files that are already here stay as they are, and the drive is only read.";
        match backup::load(&Layout::from_env()) {
            None if self.old_copies.is_some() => {
                let name = self.old_copies.clone().unwrap_or_default();
                vec![
                    bring_back(format!("\u{201c}{name}\u{201d} holds copies of your files from before. {HOW}"), true),
                    list_row("Back up to a USB or second drive", "Pick a drive once, this one or another: from then on the folders you choose below are copied there about once a day whenever it is plugged in.", Some(btn_q("Choose a drive", free.then_some(Msg::Tool(TOOL_BACKUP_CHOOSE))).into())),
                ]
            }
            None => vec![list_row(
                "Back up to a USB or second drive",
                "File history lives on this drive, so it is lost together with it. Plug in another drive and pick it once: from then on the folders you choose below are copied there about once a day whenever it is plugged in. A drive with a password works too: it unlocks, backs up and locks again by itself.",
                Some(btn_q("Choose a drive", free.then_some(Msg::Tool(TOOL_BACKUP_CHOOSE))).into()),
            ), bring_back(format!("From a drive that DiscoveryOS backed up to before, on this computer or an old one. {HOW}"), false)],
            Some(c) => {
                let l = Layout::from_env();
                let plugged = backup::plugged_in(&c);
                let locked = !c.luks_uuid.is_empty();
                let remembered = locked && backup::has_key(&l, &c.luks_uuid);
                let (title, color) = if c.last_ok == 0 {
                    (format!("No backup on {} yet", c.name()), AMBER)
                } else if now - c.last_ok > 14 * 86_400 {
                    (format!("Last backup to {}: {}", c.name(), backup::ago(c.last_ok, now)), AMBER)
                } else {
                    (format!("Backed up to {} {}", c.name(), backup::ago(c.last_ok, now)), GREEN)
                };
                let mut about = match (plugged, locked, remembered) {
                    (true, true, false) if !backup::present(&c.uuid) => "The drive is plugged in and locked. Back up now asks for its password, and can remember it so backups run by themselves.".to_string(),
                    (true, true, true) => "The drive is plugged in. About once a day it unlocks, backs up and locks again by itself.".to_string(),
                    (false, true, true) => "Plug the drive in and it unlocks, backs up and locks again by itself, about once a day. Unplug it when the \u{201c}Backup finished\u{201d} note shows.".to_string(),
                    (false, true, false) => "Plug the drive in and press Back up now to type its password.".to_string(),
                    (true, _, _) => "The drive is plugged in. A backup runs by itself about once a day.".to_string(),
                    (false, _, _) => "Plug the drive in and a backup runs by itself, about once a day.".to_string(),
                };
                if !c.last_error.is_empty() && c.last_try > c.last_ok {
                    about = format!("The last try did not work: {}. {about}", c.last_error);
                } else if !c.last_note.is_empty() {
                    about = format!("{} {about}", c.last_note);
                }
                let state: Element<'_, Msg> = text(if color == GREEN { "On" } else { "Due" }).size(13.5).color(color).into();
                vec![
                    list_row(title, about, Some(state)),
                    list_row(
                        "Back up now",
                        format!("Copies your files to the drive now. To get one file back, open the drive in Files and look in \u{201c}{}\u{201d}.", backup::FOLDER),
                        Some(btn_q("Back up now", (plugged && free).then_some(Msg::Tool(TOOL_BACKUP_NOW))).into()),
                    ),
                    bring_back(format!("Every file on the drive that is no longer here, or all of them after a new install. {HOW}"), false),
                    list_row(
                        "Another drive, or none",
                        "Pick a different drive, or stop backing up. Copies already on a drive stay there.",
                        Some(row![btn_q("Change", free.then_some(Msg::Tool(TOOL_BACKUP_CHOOSE))), btn_q("Stop", free.then_some(Msg::Tool(TOOL_BACKUP_OFF)))].spacing(8).into()),
                    ),
                ]
            }
        }
    }

    /// Which of this account's folders the backup drive gets (5.67). Kept
    /// in the account's own settings, so ticking needs no password.
    fn backup_folders(&self) -> Element<'_, Msg> {
        use discovery_core::backup::QUICK_FOLDERS;
        let p = &self.backup_pick;
        let mut col = Column::new().spacing(12);
        let mut quick = Row::new().spacing(16);
        for f in QUICK_FOLDERS {
            let on = !p.everything && p.folders.iter().any(|x| x == f);
            let mut b = checkbox(*f, on || p.everything).size(18).spacing(8).text_size(14.5).style(style::tick);
            if !p.everything {
                b = b.on_toggle(move |v| Msg::BackupFolder(f.to_string(), v));
            }
            quick = quick.push(b);
        }
        col = col.push(quick.wrap());
        let added: Vec<&String> = p.folders.iter().filter(|f| !QUICK_FOLDERS.contains(&f.as_str())).collect();
        if !added.is_empty() && !p.everything {
            let mut chips = Row::new().spacing(6);
            for f in added {
                chips = chips.push(
                    container(row![text(f.clone()).size(13.5), button(text("\u{00d7}").size(15)).padding([0, 6]).style(style::ghost).on_press(Msg::BackupFolder(f.clone(), false))].spacing(2).align_y(Alignment::Center))
                        .padding(iced::Padding { top: 3.0, right: 4.0, bottom: 3.0, left: 11.0 })
                        .style(style::chip),
                );
            }
            col = col.push(chips.wrap());
        }
        col = col.push(
            row![
                btn_q("Add a folder", (!p.everything).then_some(Msg::BackupPick)),
                checkbox("Everything in my home folder", p.everything).on_toggle(Msg::BackupEverything).size(18).spacing(8).text_size(14.5).style(style::tick),
            ]
            .spacing(16)
            .align_y(Alignment::Center)
            .wrap(),
        );
        col = col.push(small(if p.everything {
            "Your whole home folder, apart from caches, the wastebasket and games that download again. Other drives are never copied, even when you see one in your home folder."
        } else if p.folders.is_empty() {
            "Nothing of yours is copied right now. Tick a folder to start."
        } else {
            "Only these folders are copied. Other drives are never copied, even when you see one in your home folder."
        }));
        crate::fx::lined(container(col).padding(20).width(Length::Fill).style(card_style), style::R_S).into()
    }

    fn help_page(&self) -> Element<'_, Msg> {
        let mut about = "Shows an ID and a one-time password to read to them. Nothing is shared until you do.".to_string();
        if !self.help_note.is_empty() {
            about = self.help_note.clone();
        }
        let page = column![
            self.heading("Get help from someone", "Let a person you trust see and steer this computer while you watch, with RustDesk."),
            list(vec![list_row(
                "Remote help",
                about,
                Some(btn(if self.help_installed { "Open remote help" } else { "Set up remote help" }, (!self.help_busy).then_some(Msg::Help)).into())
            )])
        ]
        .spacing(24);
        page.push(self.bug_section()).into()
    }

    /// Report a bug: one sentence in, a cleaned and written-up report in Downloads.
    fn bug_section(&self) -> Element<'_, Msg> {
        let b = &self.bug;
        let mut col = Column::new().spacing(10);
        // Without an AI the cleaned logs are still worth having (5.149).
        let ai = b.ai && !b.no_ai;
        col = col.push(small(format!(
            "Say what went wrong in one sentence. DiscoveryOS gathers the logs that match and removes your name, computer name, Wi-Fi names, addresses and serial numbers here on this computer{}. It is saved in Downloads, in the folder discovery-reports, ready to send to whoever helps you.",
            if ai { ", then the AI writes a short report" } else { "" }
        )));
        let can = !b.busy && !b.input.trim().is_empty();
        col = col.push(
            iced::widget::text_input("The Wi-Fi drops after the laptop wakes up\u{2026}", &b.input).on_input(Msg::BugInput).on_submit(Msg::BugSend).padding(10).size(14.5).style(style::input),
        );
        col = col.push(
            row![
                btn(if b.busy { "Writing the report\u{2026}" } else { "Make the report" }, can.then_some(Msg::BugSend)),
            ]
            .push_maybe(b.ai.then(|| iced::widget::checkbox("Have the AI write it up", !b.no_ai).on_toggle(Msg::BugAi).size(16).spacing(8).text_size(13.5).style(style::tick)))
            .spacing(14)
            .align_y(Alignment::Center)
            .wrap(),
        );
        match &b.made {
            Some(Ok((path, summary, by))) => {
                let mut done = Column::new().spacing(8).push(text(format!("Saved: {path}")).font(BOLD).size(14).color(GREEN));
                if !summary.is_empty() {
                    done = done.push(answer_text(summary));
                }
                done = done.push(small(by.clone())).push(btn_q("Show the file", Some(Msg::BugOpen)));
                col = col.push(crate::fx::lined(container(done).padding(20).width(Length::Fill).style(card_style), style::R_S));
            }
            Some(Err(e)) => col = col.push(text(e.clone()).size(14).color(AMBER)),
            None => {}
        }
        if !b.list.is_empty() {
            let mut rows: Vec<Element<'_, Msg>> = Vec::new();
            for (n, title, when, fixed) in b.list.iter().take(8) {
                let state = match fixed {
                    Some(v) => text(format!("Fixed in {v}")).size(12.5).color(GREEN),
                    None => text("Open").size(12.5).color(MUTED),
                };
                rows.push(row![text(format!("{n:02}")).size(13.5).color(MUTED), column![text(title.clone()).size(14), small(when.clone())].spacing(2).width(Length::Fill), state].spacing(12).align_y(Alignment::Center).into());
            }
            col = col.push(text("Your reports").font(BOLD).size(14)).push(list(rows));
        }
        section("Report a bug", col)
    }

    fn guide_page(&self) -> Element<'_, Msg> {
        let mut rows: Vec<Element<'_, Msg>> = Vec::new();
        let mut now = Column::new().spacing(8).push(text(format!("Build {} (this one)", self.release.version)).font(BOLD).size(14.5));
        for c in self.release.changes() {
            now = now.push(row![style::bullet(13.5 * 1.3, soft()), small(c.clone())]);
        }
        rows.push(now.into());
        for (i, b) in self.release.earlier().enumerate() {
            let open = self.build_open == Some(i);
            let when = if b.date.is_empty() { String::new() } else { format!("  \u{00b7}  {}", b.date) };
            let mut col = Column::new().spacing(8).push(
                button(row![text(format!("Build {}{}", b.version, when)).font(BOLD).size(14.5).width(Length::Fill), text(if open { "\u{2212}" } else { "+" }).font(style::SYMBOL).size(16).color(soft())])
                    .padding(0)
                    .width(Length::Fill)
                    .style(style::ghost)
                    .on_press(Msg::Build(i)),
            );
            if open {
                for c in &b.changes {
                    col = col.push(row![style::bullet(13.5 * 1.3, soft()), small(c.clone())]);
                }
            }
            rows.push(col.into());
        }
        column![
            self.heading("Guide and what's new", "The owner's guide is on this computer, so it opens without the internet."),
            row![btn("Open the guide", Path::new(GUIDE).exists().then_some(Msg::Guide)), btn_q("Take the tour again", Some(Msg::TourAgain))].spacing(10).wrap(),
            section("What's changed", list(rows)),
        ]
        .spacing(24)
        .into()
    }

    // ---------------------------------------------------------------- tour

    fn tour_view(&self, i: usize) -> Element<'_, Msg> {
        let n = self.narrow();
        let (head, body) = TOUR[i];
        let last = i + 1 == TOUR.len();
        // The picture fills the window's width and whatever height the words
        // leave (it covers its box, so a wider window shows a wider sky).
        let w = self.size.width;
        let big = w >= 1200.0 && self.size.height >= 800.0;
        // Slim windows need more: the words wrap, and the buttons stack.
        let words_h = if big { 330.0 } else if w < 500.0 { 380.0 } else if n { 340.0 } else { 280.0 };
        let h = (self.size.height - words_h).max(160.0).min(if n { w * 2.0 / 3.0 } else { w * 0.6 });
        let since = self.tour_since;
        let mut art = iced::widget::Stack::new().width(Length::Fill).height(h);
        for layer in gc_art::tour_layers(i) {
            art = art.push(Canvas::new(TourArt { screen: i, since, layer: *layer }).width(Length::Fill).height(h));
        }

        let mut dots = Row::new().spacing(4).align_y(Alignment::Center);
        for j in 0..TOUR.len() {
            let on = j == i;
            let dot = container(Space::new(if on { 24 } else { 8 }, 8)).style(style::tile(if on { soft() } else { style::DIVIDER }, 4.0));
            dots = dots.push(button(container(dot).center_x(28).center_y(32)).padding(0).style(style::ghost).on_press(Msg::TourTo(j)));
        }
        let back = btn_q("Back", (i > 0).then_some(Msg::TourBack));
        let next = btn(if last { "Done" } else { "Next" }, Some(if last { Msg::TourEnd } else { Msg::TourNext }));
        let skip = button(text(if last { "" } else { "Skip the tour" }).size(14.5).color(MUTED)).padding([10, 12]).style(style::link).on_press_maybe((!last).then_some(Msg::TourEnd));
        let pad = if n { 18.0 } else if big { 64.0 } else { 40.0 };
        let nav: Element<'_, Msg> = if n {
            column![container(dots).center_x(Length::Fill), row![container(back).center_x(Length::Fill), container(next).center_x(Length::Fill)].spacing(8), container(skip).center_x(Length::Fill)].spacing(8).into()
        } else {
            row![dots, iced::widget::horizontal_space(), skip, back, next].spacing(10).align_y(Alignment::Center).into()
        };
        let words = column![
            text(format!("{} of {}", i + 1, TOUR.len())).size(13).color(soft()),
            text(head).font(DISPLAY).size(if n { 24.0 } else if big { 40.0 } else { 30.0 }).color(TEXT),
            text(body).size(if big { 19.0 } else { 16.0 }).color(TEXT2),
        ]
        .spacing(if big { 10 } else { 6 })
        .max_width(if big { 900 } else { 640 });
        let inner = column![
            column![crate::fx::within(container(art).width(Length::Fill).height(h)), container(Space::new(Length::Fill, 1)).style(edge_line)],
            container(words).padding(iced::Padding { top: 24.0, right: pad, bottom: 10.0, left: pad }).width(Length::Fill).height(Length::Fill),
            container(nav).padding(iced::Padding { top: 14.0, right: pad, bottom: 22.0, left: pad }),
        ]
        .width(Length::Fill)
        .height(Length::Fill);
        iced::widget::stack![crate::fx::backdrop(), container(inner).center_x(Length::Fill).height(Length::Fill).style(style::clear)].into()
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

pub fn run(first: bool, page: Option<String>) -> iced::Result {
    crate::art::prepare();
    iced::application("Ground Control", Welcome::update, Welcome::view)
        .subscription(Welcome::subscription)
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
        .font(crate::textimg::FONTS[9])
        .default_font(style::BODY)
        .antialiasing(true)
        .exit_on_close_request(false)
        .window(window::Settings {
            size: Size::new(980.0, 720.0),
            min_size: Some(Size::new(380.0, 480.0)),
            exit_on_close_request: false,
            platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.to_string(), ..Default::default() },
            ..Default::default()
        })
        .run_with(move || {
            let mut w = Welcome::new(first);
            // "Open full answer" in the launcher opens the AI helpers page.
            let open = match page.as_deref() {
                Some("ai") => Some(Page::Ai),
                Some("updates") => Some(Page::Updates),
                Some("settings") => Some(Page::Settings),
                Some("tools") | Some("fix") => Some(Page::Tools),
                Some("personalization") | Some("personal") => Some(Page::Personal),
                Some("help") | Some("bug") => Some(Page::Help),
                Some("android") => Some(Page::Android),
                Some("backup") => Some(Page::Backup),
                Some("apps") => Some(Page::Apps),
                _ => None,
            };
            if let Some(p) = open {
                w.page = p;
                w.tour = None;
                if p == Page::Android {
                    w.android = AndroidUi::read();
                }
            }
            let t = w.first_task();
            (w, t)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn blank() -> Welcome {
        let now = Instant::now();
        Welcome {
            answers: Vec::new(),
            tour: Some(0),
            page: Page::Home,
            top_more: (false, false),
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
            started: now,
            tour_since: now,
            focused: true,
            read_at: Instant::now(),
            size: Size::new(980.0, 720.0),
            icons: String::new(),
            icon_sets: Vec::new(),
            icon_downloads: Vec::new(),
            claude: ClaudeUi::default(),
            bug: BugUi::default(),
            upgrade: None,
            online: None,
            more_fixes: false,
            mouse: MouseUi::default(),
            all_checks: false,
            old_versions: false,
            claude_settings: false,
            android_open: false,
            perm_open: false,
            perm_folders: None,
            perms: Vec::new(),
            mic: MicUi::default(),
            android: AndroidUi::default(),
            android_reset_ask: false,
            local_settings: false,
            backup_pick: Default::default(),
            old_copies: None,
            close_after: false,
        }
    }

    #[test]
    fn no_fingerprint_switch_without_a_reader() {
        assert!(no_finger_reader("No devices available\n"));
        assert!(!no_finger_reader("found 1 devices\nDevice at /net/reactivated/Fprint/Device/0\nUser sam has no fingers enrolled for Goodix."));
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
            assert!(!gc_art::tour_layers(i).is_empty());
        }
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
        let _ = w.update(Msg::UpdRestarted(false));
        assert!(matches!(&w.note, Some((Page::Updates, t, false)) if t.contains("could not restart")));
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
    fn new_chat_clears_and_answers_stay_read_only() {
        let mut w = blank();
        w.claude.turns = vec![claude::Turn { user: true, text: "q".into() }, claude::Turn { user: false, text: "a\n\n  discovery doctor".into() }];
        w.claude.bys = vec![String::new(), "Claude Haiku 5.5".into()];
        w.sync_answers();
        assert_eq!(w.answers[1].len(), 2);
        let _ = w.update(Msg::AnswerAct(1, 1, iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Insert('x'))));
        assert_eq!(w.answers[1][1].1.text().trim_end(), "discovery doctor", "typing never changes an answer");
        assert!(w.claude.chat_text().contains("Claude Haiku 5.5:\na"));
        let _ = w.update(Msg::ChatNew);
        assert!(w.claude.turns.is_empty() && w.answers.is_empty() && w.claude.chat_id.is_none());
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

/// Every page of Ground Control, on a computer in use (see looks.rs).
#[cfg(test)]
mod looks {
    use super::*;
    use crate::looks;
    use health::Check;

    /// Everything there is to show at once, with names as long as they get.
    fn used(page: Page) -> Welcome {
        let mut w = super::tests::blank();
        w.tour = None;
        w.page = page;
        w.release = Release::load();
        let version = |id: &str, when: &str, running, waiting, failed| Version { id: id.into(), when: when.into(), packages: "23 December".into(), running, waiting, failed };
        w.updates = Updates {
            packages: "23 December".into(),
            waiting: Some("Wednesday 23 December, 14:05".into()),
            waiting_build: Some("5.150".into()),
            versions: vec![
                version("20261223.140500", "Wednesday 23 December, 14:05", false, true, false),
                version("20261220.081200", "Sunday 20 December, 08:12", true, false, false),
                version("20261213.081200", "Sunday 13 December, 08:12", false, false, false),
                version("20261206.081200", "Sunday 6 December, 08:12", false, false, true),
            ],
            next_weekly: "Wednesday".into(),
            held: Some(("The Linux firmware package is split into smaller packages, manual intervention may be required".into(), "https://archlinux.org/news/".into())),
            held_reminder: Some("Updates have been waiting for this for 15 days.".into()),
        };
        w.settings = Settings { sign_in_once: Some(true), hotspot: true, weekly: true, fingerprint: Some(false), pin: Some(false), locked: true, secure_boot: SecureBoot::NotSetUp, scheduler: Some(true), read_only: true, apparmor: true, unlock: "orbit".into(), designs: vec!["orbit"] };
        let mut checks = vec![Check::good("Running the system version from Sunday 20 December"), Check::good("Packages are from 23 December")];
        checks.extend(health::FIXES.iter().map(|(f, what, _)| Check::note(format!("Something to look at: {f}"), what.to_string()).with_fix(f)));
        checks.push(Check::problem("The drive \u{201c}Backups of the whole house\u{201d} is almost full", "2.1 GB of 931 GB is free. Updates need about 6 GB, so the next one can't be prepared until something is removed."));
        w.report = Some(Report { when: util::now_unix() - 7200, checks });
        w.file_history = true;
        w.rollback = Some(deploy::Rollback { failed: "20261213.081200".into(), running: "20261206.081200".into(), answered: false });
        w.boxes = Boxes { list: ["ubuntu", "arch", "fedora"].iter().map(|n| (n.to_string(), 40, true)).collect(), bytes: 34_000_000_000 };
        w.ai = Some(discovery_core::ai::Settings { folders: vec!["Documents".into(), "Pictures".into(), "/mnt/4tDrive/Software/Projects and other things".into()], ..Default::default() });
        let job = |name: &str, done, now, error: Option<&str>| SetupJob { id: name.to_lowercase(), name: name.into(), done, failed: error.is_some(), error: error.map(Into::into), now, deferred: false, detail: if now { "1.4 of 5.2 GB, about 12 minutes left".into() } else { String::new() } };
        w.jobs = vec![job("Collabora Office", true, false, None), job("Local AI's model", false, true, None), job("Steam", false, false, Some("The download stopped because the server did not answer. It is tried again by itself."))];
        w.claude = ClaudeUi {
            has_key: true,
            available: true,
            who: Some(claude::Who::Battery),
            limit_input: "10".into(),
            spent: "About $4.12 of $10 this month".into(),
            asked: 41,
            turns: vec![claude::Turn { user: true, text: "How do I see which program uses the most memory?".into() }, claude::Turn { user: false, text: "Open the System Monitor, or in a terminal:\n\n    ps -eo pid,rss,comm --sort=-rss | head\n\nThe first line uses the most.".into() }],
            bys: vec![String::new(), "Claude Sonnet".into()],
            by: "Claude Sonnet".into(),
            chat_id: Some("a".into()),
            chats: (0..12).map(|n| claude::ChatInfo { id: n.to_string(), title: "How do I see which program uses the most memory?".into(), when: util::now_unix() - n * 90_000 }).collect(),
            models: vec![ModelPick { key: String::new(), label: "Automatic".into() }],
            ..ClaudeUi::default()
        };
        w.sync_answers();
        w.bug = BugUi { ai: true, list: vec![(12, "The sound is gone after waking up from sleep with headphones in".into(), "20 December".into(), Some("5.148".into())), (11, "Wi-Fi drops".into(), "2 December".into(), None)], made: Some(Ok(("/home/sam/Documents/DiscoveryOS bug 13.md".into(), "Sound stops after waking.\n\nSteps: sleep, wake, play a song.".into(), "Written up by Local AI".into()))), ..BugUi::default() };
        w.upgrade = Some((PathBuf::from("/home/sam/Downloads/discovery-upgrade-build5.151.tar.gz"), "5.151".into()));
        w.mouse.found.mice = vec![(MouseModel::Mx3, "MX Master 3S".into()), (MouseModel::Mx4, "MX Master 4".into())];
        w.mouse.sel = Some(MouseModel::Mx3);
        w.mic.state = Some(discovery_core::mic::State {
            default: "webcam".into(),
            mics: [("webcam", "NexiGo N60 FHD Webcam Analog Stereo", 100), ("built-in", "Family 17h/19h HD Audio Controller Analog Stereo", 38)].map(|(n, d, volume)| discovery_core::mic::Mic { name: n.into(), description: d.into(), muted: n == "webcam", volume, unplugged: false }).to_vec(),
        });
        w.mic.tested = vec!["webcam".into(), "built-in".into()];
        w.mic.level = vec![0.0, 0.6];
        w.mic.peak = vec![0.01, 0.8];
        w.mic.heard = vec![(discovery_core::mic::Heard::Silence, 0.0), (discovery_core::mic::Heard::Fine, 0.5)];
        w.android = AndroidUi { running: true, arm: Some("libndk".into()), clipboard: true, autostop: true, own_windows: true, apps: vec![("a".into(), "A Weather App With a Long Name".into(), true), ("b".into(), "Maps".into(), false)] };
        w
    }

    const PAGES: [Page; 12] = [Page::Home, Page::Updates, Page::Settings, Page::Tools, Page::Personal, Page::Boxes, Page::Ai, Page::Apps, Page::Android, Page::Backup, Page::Help, Page::Guide];

    fn look(name: &str, w: &mut Welcome, out: &mut Vec<String>) {
        for (x, y) in looks::sizes(5000.0) {
            w.size = Size::new(x, y);
            w.top_more = (false, w.narrow());
            out.extend(looks::faults(&format!("Ground Control {name}"), w.size, w.view()));
        }
    }

    #[test]
    fn pages_look_right() {
        let mut out = Vec::new();
        for page in PAGES {
            look(&format!("{page:?}"), &mut used(page), &mut out);
        }
        looks::none(out);
    }

    #[test]
    fn opened_parts_look_right() {
        let mut out = Vec::new();
        for page in PAGES {
            let mut w = used(page);
            (w.more_fixes, w.all_checks, w.old_versions, w.claude_settings, w.local_settings) = (true, true, true, true, true);
            (w.android_open, w.perm_open, w.mic.open, w.mouse.open, w.android_reset_ask) = (true, true, true, true, true);
            w.old_copies = Some("The old backup drive".into());
            (w.claude.show_chats, w.claude.menu, w.claude.key_open, w.build_open) = (true, true, true, Some(0));
            w.note = Some((page, "The desktop's colours could not be changed. The settings file is not yours to write.".into(), false));
            look(&format!("{page:?}, opened"), &mut w, &mut out);
        }
        looks::none(out);
    }

    #[test]
    fn a_new_computer_looks_right() {
        let mut out = Vec::new();
        for page in PAGES {
            let mut w = super::tests::blank();
            w.tour = None;
            w.page = page;
            w.release = Release::load();
            look(&format!("{page:?}, new"), &mut w, &mut out);
        }
        for i in 0..TOUR.len() {
            let mut w = super::tests::blank();
            w.tour = Some(i);
            look(&format!("tour {i}"), &mut w, &mut out);
        }
        looks::none(out);
    }

    #[test]
    #[ignore = "run by itself: tests/run-all.sh"]
    fn pressing_everything_in_ground_control() {
        let dir = looks::somewhere_safe("welcome");
        let mut out = Vec::new();
        for seed in 0..looks::rounds(2) {
            for (n, page) in PAGES.iter().enumerate() {
                let mut dice = looks::Dice(seed * 1000 + n as u64);
                let mut w = used(*page);
                let size = [Size::new(1366.0, 700.0), Size::new(910.0, 480.0), Size::new(400.0, 620.0)][dice.roll(3)];
                let _ = w.update(Msg::Resized(size));
                let mut last = std::collections::VecDeque::new();
                let mut drawn = looks::Changes::new("Ground Control pressed", size);
                for turn in 0..40 {
                    for m in looks::press(size, w.view(), &mut dice) {
                        last.push_back(format!("{m:?}").chars().take(80).collect::<String>());
                        if last.len() > 6 {
                            last.pop_front();
                        }
                        looks::doing(&format!("Ground Control, page {n}, seed {seed}: {last:?}"));
                        let _ = w.update(m);
                    }
                    if size.width < 500.0 && turn % 2 == 0 {
                        drawn.show(w.view());
                        out.extend(drawn.faults.drain(..).map(|f| format!("{f} after {last:?}")));
                    }
                    if turn % 10 == 9 {
                        out.extend(looks::faults(&format!("Ground Control after {last:?}"), size, w.view()));
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir);
        looks::none(out);
    }
}
