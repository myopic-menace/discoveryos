//! The Local AI window (build 5.83, voice, pictures and the rest in 5.86): one screen like Claude's. Chats and
//! projects down the side, the model and effort at the top, the chat in the
//! middle and a box to write in at the bottom. Settings, a project's
//! instructions and files, search and downloading models open as sheets on
//! top. All the work (models, tools, saving) is in discovery_core::localai.

use crate::gc_art::{Icon, IconArt};
use crate::sel_rich;
use crate::style::{self, alpha, soft, BODY, BOLD, CARD, EDGE, FAINT, GREEN, MUTED, RAISED, RED, TEAL, TEXT, TEXT2, VOID, AMBER, a2, a3, ROSE};
use discovery_core::localai::{self as ai, Chat, ChatInfo, Event, Model, Msg as Turn, Prefs, Project};
use discovery_core::localai_addons as addons;
use discovery_core::localai_extras as extras;
use discovery_core::localai_online as online;
use discovery_core::localai_today as td;
use discovery_core::localai_actions as act;
use discovery_core::localai_schedule as jobs;
use discovery_core::localai_skills as sk;
use discovery_core::localai_computer as pc;
use discovery_core::localai_sound as sound;
use discovery_core::localai_words as words;
use discovery_core::localai_phone as phone;
use discovery_core::localai_voice::{self as voice, Heard};
use iced::widget::{button, column, container, image, markdown, mouse_area, opaque, pick_list, row, scrollable, slider, stack, text, text_editor, text_input, toggler, Canvas, Column, Row, Space};
use iced::{border, keyboard, window, Alignment, Background, Border, Color, Element, Font, Length, Padding, Shadow, Size, Subscription, Task, Theme};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

pub const APP_ID: &str = "org.discoveryos.LocalAI";
const NARROW: f32 = 760.0;
fn dots() -> [Color; 6] {
    [GREEN, soft(), AMBER, a2(), a3(), ROSE]
}
const EFFORTS: [&str; 3] = ["Quick", "Normal", "Think hard"];

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// What Settings › Phone shows.
#[derive(Default)]
struct PhonePage {
    state: phone::State,
    running: bool,
    /// The code on show, drawn once for each invitation.
    code: Option<(String, iced::widget::svg::Handle)>,
    /// When a code was asked for, until it is there.
    asked: i64,
    servers: String,
    error: Option<String>,
}

/// The parts of Settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tab {
    General,
    Models,
    Tools,
    Skills,
    Schedules,
    Checkins,
    Phone,
    Voice,
    Pictures,
    Memory,
    Data,
}

const TABS: [(Tab, &str, Icon); 11] = [
    (Tab::General, "General", Icon::Settings),
    (Tab::Models, "Models", Icon::Box),
    (Tab::Tools, "Tools", Icon::Sliders),
    (Tab::Skills, "Skills", Icon::Edit),
    (Tab::Schedules, "Schedules", Icon::Clock),
    (Tab::Checkins, "Check-ins", Icon::Check),
    (Tab::Phone, "Phone", Icon::Phone),
    (Tab::Voice, "Voice", Icon::Mic),
    (Tab::Pictures, "Pictures", Icon::Image),
    (Tab::Memory, "Memory and taste", Icon::Ai),
    (Tab::Data, "Privacy and data", Icon::Shield),
];

/// The little menus that open over the chat (5.91).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Popup {
    None,
    Model,
    ConfirmOnline,
    /// "Ask another model": the online models to try the last question on.
    AskOther,
    Effort,
    Tools,
}

/// Which part of a chat's ⋯ menu shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MenuPart {
    Main,
    Move,
    Delete,
}

/// Each tool's icon, in Settings and the chat's Tools menu.
fn tool_icon(k: &str) -> Icon {
    match k {
        "search" => Icon::Globe,
        "library" => Icon::Guide,
        "files" => Icon::Folder,
        "code" => Icon::Tools,
        "pictures" => Icon::Image,
        "weather" => Icon::Sun,
        "memory" => Icon::Ai,
        "time" => Icon::Clock,
        "skills" => Icon::Edit,
        "notes" => Icon::File,
        "computer" => Icon::Apps,
        "terminal" => Icon::Sliders,
        _ => Icon::Updates,
    }
}

/// The model filters in Settings › Models: (kind, words).
const KINDS: [(&str, &str); 7] = [("", "All"), ("everyday", "Everyday"), ("code", "Code"), ("sees", "Sees pictures"), ("thinking", "Thinking"), ("small", "Small and quick"), ("uncensored", "Uncensored")];

/// A choice in the voice list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoicePick(&'static str, &'static str);
impl std::fmt::Display for VoicePick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

/// Talking with it: the microphone button (one question into the box) or
/// voice mode (hands-free: it listens, answers out loud, listens again).
pub struct Voice {
    pub live: bool,
    stop: Arc<AtomicBool>,
    /// An answer is being said right now (talking over it stops it).
    speaking: Arc<AtomicBool>,
    pub phase: Phase,
    /// What it was doing when someone started talking (to go back to it
    /// when that was only a cough or its own voice).
    before: Option<Phase>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Listening,
    Hearing,
    Thinking,
    Speaking,
}

/// Says sentences one after another, making the next while one plays.
/// `speaking` stays on from the first sentence handed over until the last
/// one has been said (not just while a sentence plays), so the gap while the
/// next sentence is made doesn't let the microphone take its voice for a person.
struct Speaker {
    tx: Option<std::sync::mpsc::Sender<String>>,
    stop: Arc<AtomicBool>,
    /// Held still: someone may be talking over it.
    paused: Arc<AtomicBool>,
    /// Sentences handed over and not yet said.
    pending: Arc<AtomicUsize>,
    speaking: Arc<AtomicBool>,
}

/// One sentence said (or dropped): speaking ends with the last one.
fn sentence_done(pending: &AtomicUsize, speaking: &AtomicBool, stop: &AtomicBool) {
    let left = pending.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| Some(n.saturating_sub(1))).unwrap_or(1).saturating_sub(1);
    if left == 0 && !stop.load(Ordering::Relaxed) {
        speaking.store(false, Ordering::Relaxed);
    }
}

impl Speaker {
    fn new(home: PathBuf, voice_key: String, speed: f32, speaking: Arc<AtomicBool>) -> (Speaker, iced::futures::channel::mpsc::UnboundedReceiver<Option<String>>) {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let (wav_tx, wav_rx) = std::sync::mpsc::sync_channel::<PathBuf>(2);
        let (done_tx, done_rx) = iced::futures::channel::mpsc::unbounded::<Option<String>>();
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let pending = Arc::new(AtomicUsize::new(0));
        let s1 = stop.clone();
        let (p1, sp1) = (pending.clone(), speaking.clone());
        let fail_tx = done_tx.clone();
        std::thread::spawn(move || {
            let mut told = false;
            while let Ok(t) = rx.recv() {
                if s1.load(Ordering::Relaxed) {
                    break;
                }
                match voice::say_to_file(&home, &t, &voice_key, speed) {
                    Ok(w) => {
                        if wav_tx.send(w).is_err() {
                            break;
                        }
                    }
                    // Say once what went wrong, rather than staying silent.
                    Err(e) => {
                        sentence_done(&p1, &sp1, &s1);
                        if !told {
                            told = true;
                            let _ = fail_tx.unbounded_send(Some(e));
                        }
                    }
                }
            }
        });
        let (s2, pa2, p2, sp2) = (stop.clone(), paused.clone(), pending.clone(), speaking.clone());
        std::thread::spawn(move || {
            while let Ok(w) = wav_rx.recv() {
                if s2.load(Ordering::Relaxed) {
                    let _ = std::fs::remove_file(&w);
                    continue;
                }
                let r = voice::play(&w, &s2, &pa2);
                sentence_done(&p2, &sp2, &s2);
                if let Err(e) = r {
                    let _ = done_tx.unbounded_send(Some(e));
                }
            }
            let _ = done_tx.unbounded_send(None);
        });
        (Speaker { tx: Some(tx), stop, paused, pending, speaking }, done_rx)
    }
    fn say(&self, t: &str) {
        let t = voice::speakable(t);
        if !t.is_empty() {
            if let Some(tx) = &self.tx {
                self.pending.fetch_add(1, Ordering::Relaxed);
                if !self.paused.load(Ordering::Relaxed) {
                    self.speaking.store(true, Ordering::Relaxed);
                }
                if tx.send(t).is_err() {
                    sentence_done(&self.pending, &self.speaking, &self.stop);
                }
            }
        }
    }
    /// Still has something to say.
    fn busy(&self) -> bool {
        self.pending.load(Ordering::Relaxed) > 0 && !self.stop.load(Ordering::Relaxed)
    }
    /// Hold still while someone may be talking over it.
    fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
        self.speaking.store(false, Ordering::Relaxed);
    }
    /// Carry on: it was only a cough, or its own voice.
    fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
        if self.busy() {
            self.speaking.store(true, Ordering::Relaxed);
        }
    }
    /// Nothing more to say after what is queued.
    fn finish(&mut self) {
        self.tx = None;
    }
    fn hush(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.paused.store(false, Ordering::Relaxed);
        self.speaking.store(false, Ordering::Relaxed);
        self.tx = None;
    }
}

#[derive(Debug, Clone)]
pub enum AddonEvent {
    Progress(u64, u64),
    Done(Option<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Sheet {
    None,
    Search,
    Settings,
    Project(String),
    Models,
    /// The Today list (5.128).
    Today,
}

/// A choice in the model list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    id: String,
    label: String,
}
impl std::fmt::Display for Pick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// The window's close button (or Alt + F4).
    CloseRequested,
    Loaded(Vec<Model>),
    Resized(Size),
    ToggleSide,
    NewChat,
    TempChat,
    OpenChat(String),
    OpenProject(String),
    NewProject,
    Exported(Result<Option<String>, String>),
    ProjectExported(Result<Option<String>, String>),
    PickModel(Pick),
    ConfirmOnline(String, String),
    PickEffort(&'static str),
    Draft(text_editor::Action),
    EnterKey,
    ShiftInsert,
    PasteField(Option<iced::advanced::widget::Id>, Option<String>),
    Send,
    Stop,
    Engine(Event),
    /// Show words that came in since the answer was last drawn (see `REDRAW_EVERY`).
    ShowNewText,
    ChatScrolled(f32, f32),
    JumpLatest,
    Retry,
    Continue,
    EditStart(usize),
    EditText(String),
    EditSend,
    EditCancel,
    CopyTurn(usize),
    CopyBlock(usize, usize),
    Copied,
    ThinkToggle(usize),
    Link(markdown::Url),
    OpenFile(String),
    SaveFileAs(String),
    Saved(Option<String>),
    Attach,
    Attached(u64, Vec<PathBuf>),
    CopiedFiles(u64, Vec<ai::Attachment>, Vec<String>),
    Dropped(PathBuf),
    Unattach(usize),
    Sheet(Sheet),
    SearchText(String),
    SearchReady(u64),
    SearchDone(u64, Vec<(ChatInfo, String)>),
    // Settings
    PrefAbout(String),
    PrefDefault(Pick),
    PrefKeep(u32),
    PrefOffline(bool),
    Forget(usize),
    ToolUrl(String),
    ToolName(String),
    /// MCP tool servers (5.126): fill in, add (its tools are asked for), refresh.
    McpName(String),
    McpTarget(String),
    McpToken(String),
    McpReady(usize),
    McpAdd,
    McpAdded(ai::ExtraTool, Result<usize, String>),
    McpRefresh(usize),
    McpHelper(&'static str),
    /// A big download: Get it (true) or Not now (false).
    PullAnswer(bool),
    PullNow(String),
    AddServer,
    AddToolFile,
    ToolFile(Option<PathBuf>),
    RemoveTool(usize),
    ExportAll,
    // Projects
    ProjName(String),
    ProjText(text_editor::Action),
    ProjSave,
    ProjAddFile,
    ProjFiles(String, Vec<PathBuf>),
    ProjectFilesDone(Vec<String>),
    ProjRemoveFile(String),
    ProjDelete,
    ProjExport,
    // Models
    PullName(String),
    Pull(String),
    Pulled(PullEvent),
    PullStop,
    RemoveModel(String),
    Removed(Result<(), String>),
    TextSize(f32),
    /// The shortcut or the dock was used while the window was open.
    Raise,
    TimersChanged,
    JobsChanged,
    // Voice
    Mic,
    /// The ready-made ask under a file.
    SendThis(&'static str),
    Record,
    RecordTick,
    RecordTrouble(Option<String>),
    RecordDrop,
    RecordKeep,
    RecordFinish,
    Recorded(Box<Chat>, Result<ai::Attachment, String>),
    RecordingFound(Option<Box<Chat>>),
    TodosToToday(usize),
    VoiceMode,
    Heard(Heard),
    HeardText(Result<String, String>),
    SpeechDone,
    SpeechFailed(String),
    PrefVoice(VoicePick),
    PrefSpeed(f32),
    HearVoice,
    // Pictures and screenshots
    Snap,
    /// The Research switch by the question box (5.130).
    Research,
    /// A plan waiting for the person's one OK (5.131): Do it, its results, Not now.
    PlanDo,
    PlanDone(String, Vec<(String, bool, String)>),
    PlanSkip,
    /// What a job started from the card is doing, and "turn it on" and
    /// "can it see the screen?" for using the computer.
    /// The window it closed to step aside is gone from the screen.
    WindowGone,
    ComputerSays(String),
    ComputerOn,
    SeeScreen,
    /// The person's answer on the computer card: go ahead, or stop.
    Computer(bool),
    ComputerDone(String, String),
    CheckEveryStep(bool),
    ComputerListens(bool),
    PasteImage,
    // Answers
    Rate(usize, Option<bool>),
    Focus(bool),
    Tick,
    /// The meaning search: its state looked up, Get (or Read now), Forget, scans.
    IndexStatus(discovery_core::localai_index::Status),
    IndexStart,
    IndexForget,
    IndexScans,
    /// Online services: pick a kind, type the key (and address), connect,
    /// pick the models to offer, save; or change or remove one.
    OnPreset(&'static str),
    OnKey(String),
    OnUrl(String),
    OnName(String),
    OnFind(String),
    OnConnect,
    OnChange(String),
    OnOffered(String, Result<Vec<String>, String>),
    OnToggle(String),
    OnSave,
    OnCancel,
    OnRemove(String),
    AskWith(String),
    // Add-ons
    AddonGet(&'static str),
    AddonEvent(AddonEvent),
    AddonStop,
    AddonRemove(&'static str),
    // Messages from the person's phone.
    PrefPhone(bool),
    PhoneLink,
    PhoneCopy,
    PhoneUnlink,
    PhoneRemove(i64),
    PhoneServers(String),
    PhoneServersSave,
    PhoneServersUsual,
    // Brief, place, timers, jobs, taste
    PrefBrief(bool),
    /// The window for words highlighted in any app, opened from Settings.
    TryWords,
    // The helper that checks in (5.128).
    TodayCheck,
    TodayChecked(td::Found),
    TodayNew(String),
    TodayAdd,
    TodayDone(String, bool),
    TodaySend(String),
    TodaySent(Result<(), String>),
    TodayEdit(String),
    TodayEditAct(text_editor::Action),
    TodayEditSave,
    TodayEditCancel,
    MailPreset(&'static str),
    MailAddress(String),
    MailPassword(String),
    MailImap(String),
    MailSmtp(String),
    MailName(String),
    MailSave,
    MailSaved(Result<td::Account, String>),
    MailForget,
    GetBridge,
    OpenBridge,
    CalText(String),
    CalAdd,
    CalRemove(usize),
    PrefCheckins(bool),
    SkillOn(String, bool),
    SkillNew,
    SkillEdit(String),
    SkillName(String),
    SkillWhen(String),
    SkillSteps(text_editor::Action),
    SkillSave,
    SkillCancel,
    SkillRemove(String),
    SkillAdd,
    SkillPicked(Option<PathBuf>),
    SkillFolder,
    SkillOffers(bool),
    /// The offer after a hard job (5.151): write it down, look at what was
    /// written, or not now.
    SkillWrite,
    SkillWritten(String, Result<sk::Draft, String>),
    SkillLook,
    SkillNotNow,
    /// Settings › Schedules (5.151).
    PlanNew,
    PlanEdit(String),
    PlanName(String),
    PlanTask(text_editor::Action),
    PlanKind(Repeat),
    PlanDays(Vec<u8>),
    PlanDay(u8),
    PlanMonthDay(String),
    PlanDate(String),
    PlanTime(String),
    PlanSave,
    PlanCancel,
    PlanOn(String, bool),
    PlanRemove(String),
    PlanRun(String),
    PlaceText(String),
    PlaceFind,
    PlaceFound(Option<extras::Place>),
    BriefLoaded(extras::Brief),
    BriefClose,
    SettingsTab(Tab),
    CancelTimer(String),
    CancelJob(String),
    RunJobsNow,
    ForgetTaste,
    /// A few words for the notice line.
    Note(String),
    /// Esc: close what's open, else leave an edit, else stop the answer.
    Escape,
    // The chat list's ⋯ menu (5.91)
    HoverChat(Option<String>),
    OpenSettingsAt(Tab),
    ChatMenu(Option<String>),
    MenuPart(MenuPart),
    RenameStart(String),
    RenameText(String),
    RenameDone,
    PinChatId(String),
    MoveChat(String, String),
    ExportChatId(String),
    DeleteChatId(String),
    // Menus over the chat, and tools
    Popup(Popup),
    ChatTool(&'static str, bool),
    PrefTool(&'static str, bool),
    ToolPage(Option<&'static str>),
    BooksLoaded(Vec<discovery_core::library::Book>),
    BookOn(String, bool),
    SearchResults(u8),
    SafeSearch(bool),
    CodeSeconds(u32),
    CodeNet(bool),
    PicFull(bool),
    Units(bool),
    FolderEdit(String, bool),
    FolderShare(String, bool),
    FolderPick,
    FolderPicked(Option<PathBuf>),
    ModelFilter(&'static str),
    // Made files
    DownloadFile(String),
    /// Small apps (5.126): add a made page to the app menu, or take one away.
    AddApp(String),
    /// A page into an Android app (5.137), then the app's file for that chat.
    MakeAndroid(String),
    AndroidMade(String, String, Result<String, String>),
    RemoveApp(String),
    FileSaved(String, Option<String>),
    ShowFile(String),
    // Picture models
    PicQuery(String),
    PicLook,
    PicFound(Result<Vec<(String, u64)>, String>),
    PicAdd(String),
    PicAdded(Result<addons::OwnPicture, String>),
    PicGet(String),
    PicUse(String),
    PicRemove(String),
}

#[derive(Debug, Clone)]
pub enum PullEvent {
    Progress(u64, u64),
    Done(Option<String>),
}

/// Settings › Skills: the skill being written or changed.
struct SkillForm {
    /// The name it had (a change), or None (a new one).
    was: Option<String>,
    name: String,
    when: String,
    steps: text_editor::Content,
    error: Option<String>,
    /// Written down from this chat's job (5.151): Save and Cancel lead back there.
    from: Option<String>,
}

/// How often a job runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Repeat {
    Week,
    Month,
    Once,
}

/// Settings › Schedules: the job being set or changed.
struct PlanForm {
    /// Its id ("" for a new one).
    id: String,
    name: String,
    task: text_editor::Content,
    kind: Repeat,
    days: Vec<u8>,
    month_day: String,
    date: String,
    time: String,
    error: Option<String>,
}

impl PlanForm {
    fn new() -> PlanForm {
        PlanForm { id: String::new(), name: String::new(), task: text_editor::Content::new(), kind: Repeat::Week, days: Vec::new(), month_day: "1".into(), date: String::new(), time: String::new(), error: None }
    }

    /// When it would run, or what is still missing.
    fn when(&self) -> Result<jobs::When, String> {
        let time = if self.time.trim().is_empty() { Err("Say at what time.".to_string()) } else { jobs::read_time(&self.time) };
        let w = match self.kind {
            Repeat::Week if self.days.is_empty() => return Err("Pick one or more days.".into()),
            Repeat::Week => jobs::When { time: time?, days: self.days.clone(), ..Default::default() },
            Repeat::Month => {
                let d = self.month_day.trim().parse::<u8>().ok().filter(|d| (1..=31).contains(d)).ok_or("Say which day of the month, from 1 to 31.")?;
                jobs::When { time: time?, month_day: d, ..Default::default() }
            }
            Repeat::Once if self.date.trim().is_empty() => return Err("Say on which date, like 2027-01-15.".into()),
            Repeat::Once => jobs::When { time: time?, date: self.date.trim().into(), ..Default::default() },
        };
        w.check().map(|_| w)
    }
}

/// Settings › Check-ins: the mail account being connected.
#[derive(Default)]
struct MailForm {
    preset: &'static str,
    address: String,
    password: String,
    imap: String,
    smtp: String,
    name: String,
    cal: String,
    busy: bool,
    error: Option<String>,
}

/// Settings › Tools › Tool servers: the one being added.
#[derive(Default)]
struct McpForm {
    name: String,
    target: String,
    token: String,
    busy: bool,
    error: Option<String>,
}

/// Settings › Models › Online models: the service being added or changed.
#[derive(Default)]
struct OnlineForm {
    /// The kind picked (a preset id), or "" with nothing open.
    preset: &'static str,
    key: String,
    url: String,
    name: String,
    busy: bool,
    error: Option<String>,
    /// After connecting: the service, what it offers and what is ticked.
    offer: Option<(String, Vec<String>, Vec<String>)>,
    find: String,
}

pub struct App {
    home: PathBuf,
    prefs: Prefs,
    models: Vec<Model>,
    online_choice: Option<Pick>,
    loaded: bool,
    room: u64,
    run_room: u64,
    chats: Vec<ChatInfo>,
    projects: Vec<Project>,
    chat: Chat,
    images: Arc<ai::ImageCache>,
    /// The project whose page shows while its new chat is empty.
    in_project: Option<String>,
    draft: text_editor::Content,
    drafts: std::collections::HashMap<String, text_editor::Content>,
    pending: Vec<ai::Attachment>,
    attachment_epoch: u64,
    copying: Option<u64>,
    copy_queue: Vec<PathBuf>,
    copying_project: bool,
    /// Recording a meeting or a call (5.150): going on, about to be thrown
    /// away, being put together, and ready but waiting for an answer to end.
    recording: Option<sound::Recorder>,
    recording_sure: bool,
    recording_kept: bool,
    recorded: Option<Box<Chat>>,
    /// Why the microphone can't be heard while recording.
    recording_trouble: Option<String>,
    /// Notes whose to-dos went on the Today list: (chat, message).
    todos_added: HashSet<(String, usize)>,
    busy: Option<Arc<AtomicBool>>,
    cut_short: bool,
    /// Ticks spent waiting for Local AI's models to show up after opening.
    model_looks: u32,
    scanning: bool,
    scan_again: bool,
    md: Vec<Vec<markdown::Item>>,
    think_open: HashSet<usize>,
    editing: Option<(usize, String)>,
    sheet: Sheet,
    search: String,
    search_generation: u64,
    search_cancel: Option<Arc<AtomicBool>>,
    found: Vec<(ChatInfo, String)>,
    side_open: bool,
    width: f32,
    window_height: f32,
    row_heights: std::cell::RefCell<Vec<f32>>,
    copied: Option<usize>,
    notice: Option<String>,
    proj_name: String,
    proj_text: text_editor::Content,
    skill_form: Option<SkillForm>,
    /// The chat whose job is being written down as a skill, and what came of it.
    skill_writing: Option<String>,
    skill_draft: Option<(String, sk::Draft)>,
    plan_form: Option<PlanForm>,
    plan_note: Option<String>,
    skill_note: Option<String>,
    tool_url: String,
    tool_name: String,
    mcp: McpForm,
    /// A big download waiting for the person's OK (id, GB).
    pull_ask: Option<(String, f64)>,
    pull_name: String,
    pulling: Option<(String, u64, u64, Arc<AtomicBool>)>,
    /// A few words on long work ("Drawing… step 2 of 4").
    status: String,
    focused: bool,
    asked_at: Option<std::time::Instant>,
    pub voice: Option<Voice>,
    speaker: Option<Speaker>,
    /// How much of the answer being written has been handed to the speaker.
    spoken_upto: usize,
    level: f32,
    /// An add-on on its way: (key, done, total, stop).
    addon: Option<(&'static str, u64, u64, Arc<AtomicBool>)>,
    brief: Option<extras::Brief>,
    /// The Today list as last read, the to-do being typed, a reply being
    /// changed, the reply going out and whether a check is going (5.128).
    today: td::Today,
    /// The plan in this chat waiting for Do it (5.131), and whether it is being carried out.
    plan: Option<act::Plan>,
    plan_running: bool,
    /// A computer job waiting for an OK in this chat, and whether one is running.
    computer: Option<pc::Session>,
    computer_running: bool,
    /// Local AI's window was moved out of the way while it uses the computer.
    stepped_aside: bool,
    /// Asked for something in an app while using the computer is off: offer to turn it on.
    offer_computer: bool,
    /// The window's size, for bringing it back as it was.
    size: Option<Size>,
    /// The window was closed while an answer or a download was going: it is
    /// finished without one, then Local AI ends (5.148).
    away: bool,
    /// Held while there is long work, so the computer doesn't fall asleep on it.
    awake: Option<discovery_core::util::KeepAwake>,
    /// What `awake` was decided for: (an answer, a download), and when.
    awake_for: (bool, bool),
    awake_at: std::time::Instant,
    /// When the answer being written last showed any sign of life.
    heard_at: std::time::Instant,
    today_new: String,
    today_edit: Option<(String, text_editor::Content)>,
    today_sending: Option<String>,
    checking: bool,
    account: td::Account,
    phone: PhonePage,
    mail: MailForm,
    tab: Tab,
    place_text: String,
    /// Timers already announced.
    rung: HashSet<String>,
    now: i64,
    timers: Vec<extras::Timer>,
    /// Words heard while the last answer was still stopping.
    queued: Option<String>,
    /// When the chat was last written down while its answer was still coming.
    kept_at: Option<std::time::Instant>,
    checkpoint_dirty: bool,
    /// When this chat's file was last written by this window.
    chat_stamp: Option<std::time::SystemTime>,
    /// When the answer coming in was last read for drawing, and whether
    /// words have come since (shown at most every `REDRAW_EVERY`).
    drawn_at: Option<std::time::Instant>,
    undrawn: bool,
    follow_reply: bool,
    chat_offset: f32,
    // 5.91
    hover_chat: Option<String>,
    chat_menu: Option<(String, MenuPart)>,
    renaming: Option<(String, String)>,
    popup: Popup,
    tool_page: Option<&'static str>,
    books: Vec<discovery_core::library::Book>,
    model_filter: &'static str,
    /// Made files saved somewhere: file -> where.
    saved: std::collections::HashMap<String, String>,
    /// The page being made into an Android app right now.
    android_making: Option<String>,
    /// The notice and when it first showed: it goes by itself after a while.
    notice_seen: Option<(String, std::time::Instant)>,
    pic_query: String,
    pic_found: Vec<(String, u64)>,
    pic_looking: bool,
    /// The picture model on its way, while `addon` is "pictures".
    addon_model: Option<String>,
    /// The folders shared with Local AI (the same file Ground Control › AI helpers keeps).
    folders: discovery_core::ai::Settings,
    /// The meaning search over those folders (5.122), as last looked at.
    index: Option<discovery_core::localai_index::Status>,
    /// Online services (5.124): what's connected and the one being added.
    online: online::Online,
    on: OnlineForm,
    /// What was last read ahead for a question being typed, when, and its stop.
    ready: Option<(String, std::time::Instant, Arc<AtomicBool>)>,
    /// The model for one question only ("Ask another model").
    once: Option<String>,
    index_looking: bool,
    /// This chat's helper threads (5.127), looked at again while any is unfinished.
    helpers: Vec<extras::Job>,
}

impl App {
    fn new() -> (App, Task<Msg>) {
        let h = home();
        let prefs = ai::load_prefs(&h);
        ai::tidy_old(&h, prefs.keep_days);
        let mut a = App {
            chats: ai::list_chats(&h),
            projects: ai::list_projects(&h),
            chat: Chat::new("", "", prefs.default_effort),
            images: Arc::default(),
            timers: extras::timers(&h),
            home: h,
            prefs,
            models: Vec::new(),
            online_choice: None,
            loaded: false,
            room: 0,
            run_room: 0,
            in_project: None,
            draft: text_editor::Content::new(),
            drafts: std::collections::HashMap::new(),
            pending: Vec::new(),
            attachment_epoch: 0,
            copying: None,
            copy_queue: vec![],
            copying_project: false,
            recording: None,
            recording_sure: false,
            recording_kept: false,
            recorded: None,
            recording_trouble: None,
            todos_added: HashSet::new(),
            busy: None,
            cut_short: false,
            model_looks: 0,
            scanning: false,
            scan_again: false,
            md: Vec::new(),
            think_open: HashSet::new(),
            editing: None,
            sheet: Sheet::None,
            search: String::new(),
            search_generation: 0,
            search_cancel: None,
            found: Vec::new(),
            side_open: true,
            width: 1100.0,
            window_height: 900.0,
            row_heights: Default::default(),
            copied: None,
            notice: None,
            proj_name: String::new(),
            proj_text: text_editor::Content::new(),
            skill_form: None,
            skill_writing: None,
            skill_draft: None,
            plan_form: None,
            plan_note: None,
            skill_note: None,
            tool_url: String::new(),
            tool_name: String::new(),
            mcp: McpForm::default(),
            pull_ask: None,
            pull_name: String::new(),
            pulling: None,
            status: String::new(),
            focused: true,
            asked_at: None,
            voice: None,
            speaker: None,
            spoken_upto: 0,
            level: 0.0,
            addon: None,
            brief: None,
            today: td::Today::default(),
            plan: None,
            plan_running: false,
            computer: None,
            computer_running: false,
            stepped_aside: false,
            offer_computer: false,
            size: None,
            away: false,
            awake: None,
            awake_for: (false, false),
            awake_at: std::time::Instant::now(),
            heard_at: std::time::Instant::now(),
            today_new: String::new(),
            today_edit: None,
            today_sending: None,
            checking: false,
            account: td::Account::default(),
            phone: PhonePage::default(),
            mail: MailForm::default(),
            tab: Tab::General,
            place_text: String::new(),
            rung: HashSet::new(),
            now: discovery_core::util::now_unix(),
            queued: None,
            kept_at: None,
            checkpoint_dirty: false,
            chat_stamp: None,
            drawn_at: None,
            undrawn: false,
            follow_reply: true,
            chat_offset: 0.0,
            hover_chat: None,
            chat_menu: None,
            renaming: None,
            popup: Popup::None,
            tool_page: None,
            books: Vec::new(),
            model_filter: "",
            saved: std::collections::HashMap::new(),
            android_making: None,
            notice_seen: None,
            pic_query: String::new(),
            pic_found: Vec::new(),
            pic_looking: false,
            addon_model: None,
            folders: discovery_core::ai::Settings::default(),
            index: None,
            index_looking: false,
            helpers: Vec::new(),
            online: online::Online::default(),
            on: OnlineForm::default(),
            once: None,
            ready: None,
        };
        a.online = online::load(&a.home);
        a.folders = discovery_core::ai::Settings::for_user(&a.home);
        a.place_text = a.prefs.place.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        a.chat.temporary = false;
        // Super + Shift + A opens Local AI from anywhere: added once, the first time it opens.
        if !a.prefs.shortcut_added && !cfg!(test) && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() {
            if discovery_core::setup::add_shortcut(&a.home, &["Super", "Shift"], "a", "local-ai").is_ok() {
                a.prefs.shortcut_added = true;
                if let Err(e) = ai::save_prefs(&a.home, &a.prefs) {
                    a.prefs.shortcut_added = false;
                    a.notice = Some(format!("Shortcut settings couldn't be saved ({e})."));
                }
            }
        }
        // Super + Shift + E helps with words highlighted in any app: added
        // once too, unless the person already uses those keys.
        if !a.prefs.words_shortcut_added && !cfg!(test) && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() {
            let mods = ["Super", "Shift"];
            let taken = discovery_core::setup::shortcut_taken(&a.home, &mods, "e");
            if taken || discovery_core::setup::add_shortcut(&a.home, &mods, "e", words::COMMAND).is_ok() {
                a.prefs.words_shortcut_added = true;
                if ai::save_prefs(&a.home, &a.prefs).is_ok() && !taken {
                    a.notice = Some(format!("New: highlight words in any app and press {} to fix, shorten or explain them.", words::SHORTCUT));
                }
            }
        }
        // Echo cancelling left by a window that was stopped from outside goes.
        if !cfg!(test) && voice::ready(&a.home) {
            std::thread::spawn(voice::tidy_echo_cancel);
        }
        // The offline library's small server, so it is ready by the first question.
        let _ = std::process::Command::new("systemctl").args(["--user", "--no-block", "start", "discovery-ai-library.service"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
        // The meaning search over the shared folders catches up on changed
        // files now and then (5.122), in a quiet process of its own.
        if !cfg!(test) && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() {
            let h = a.home.clone();
            std::thread::spawn(move || discovery_core::localai_index::maybe_start(&h));
        }
        // DISCOVERY_DEMO_* open a chat or a sheet straight away, to look at it.
        let mut t = a.load_models();
        // Looked for now, before a new one can be started.
        let left = if cfg!(test) { Vec::new() } else { sound::cut_short(&a.home) };
        if !left.is_empty() {
            let (home, model) = (a.home.clone(), a.recording_model());
            let found = async move { std::thread::spawn(move || left.into_iter().filter_map(|(dir, began)| recording_left(&home, &model, &dir, began)).last()).join().ok().flatten() };
            t = Task::batch([t, Task::perform(found, |c| Msg::RecordingFound(c.map(Box::new)))]);
        }
        // A voice got with an older build whose engine changed: fetch the new engine (small) by itself.
        if addons::needs_update(&a.home, "voice") && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() {
            t = Task::batch([t, Task::done(Msg::AddonGet("voice"))]);
        } else if addons::picture_engine_outdated(&a.home) && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() {
            // Pictures got with an older build: the newer picture maker (small) by itself (5.104).
            t = Task::batch([t, Task::done(Msg::PicGet(addons::picture_model(&a.home).key))]);
        }
        a.today = td::load(&a.home);
        a.account = td::account(&a.home);
        // The morning brief, on the first opening of the day (the weather takes a moment).
        if extras::brief_due(&a.prefs) {
            let (h, p) = (a.home.clone(), a.prefs.clone());
            t = Task::batch([t, Task::perform(async move { std::thread::spawn(move || extras::brief(&h, &p)).join().unwrap_or_default() }, Msg::BriefLoaded)]);
        }
        {
            if let Ok(id) = std::env::var("DISCOVERY_DEMO_CHAT") {
                t = Task::batch([t, Task::done(Msg::OpenChat(id))]);
            }
            match std::env::var("DISCOVERY_DEMO_SHEET").as_deref() {
                Ok("settings") => t = Task::batch([t, Task::done(Msg::Sheet(Sheet::Settings))]),
                Ok("models") => t = Task::batch([t, Task::done(Msg::Sheet(Sheet::Models))]),
                Ok("tools") => t = Task::batch([t, Task::done(Msg::Popup(Popup::Tools))]),
                Ok("model-menu") => t = Task::batch([t, Task::done(Msg::Popup(Popup::Model))]),
                Ok("ask-other") => t = Task::batch([t, Task::done(Msg::Popup(Popup::AskOther))]),
                Ok("today") => t = Task::batch([t, Task::done(Msg::Sheet(Sheet::Today))]),
                Ok("research") => t = Task::batch([t, Task::done(Msg::Research)]),
                Ok("chat-menu") => {
                    if let Some(c) = a.chats.first() {
                        t = Task::batch([t, Task::done(Msg::ChatMenu(Some(c.id.clone())))]);
                    }
                }
                Ok(tool) if tool.starts_with("settings-tool-") => {
                    let k = discovery_core::localai_tools::SWITCHES.iter().map(|x| x.0).find(|k| *k == &tool["settings-tool-".len()..]);
                    t = Task::batch([t, Task::done(Msg::Sheet(Sheet::Settings)), Task::done(Msg::SettingsTab(Tab::Tools)), Task::done(Msg::ToolPage(k))]);
                }
                Ok(tab) if tab.starts_with("settings-") => {
                    let which = match tab {
                        "settings-voice" => Tab::Voice,
                        "settings-pictures" => Tab::Pictures,
                        "settings-memory" => Tab::Memory,
                        "settings-tools" | "settings-later" => Tab::Tools,
                        "settings-models" => Tab::Models,
                        "settings-checkins" => Tab::Checkins,
                        "settings-phone" => Tab::Phone,
                        "settings-skills" => Tab::Skills,
                        "settings-schedules" => Tab::Schedules,
                        "settings-data" => Tab::Data,
                        _ => Tab::General,
                    };
                    t = Task::batch([t, Task::done(Msg::Sheet(Sheet::Settings)), Task::done(Msg::SettingsTab(which))]);
                }
                Ok("voice") => {
                    a.voice = Some(Voice { live: true, stop: Arc::new(AtomicBool::new(true)), speaking: Arc::new(AtomicBool::new(false)), phase: Phase::Listening, before: None });
                    a.level = 0.45;
                }
                _ => {}
            }
        }
        (a, t)
    }

    fn load_models(&mut self) -> Task<Msg> {
        if self.scanning {
            // Coalesce explicit changes (download, removal, offline mode).
            self.scan_again = true;
            return Task::none();
        }
        self.scanning = true;
        let home = self.home.clone();
        let prefs = self.prefs.clone();
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || { let _ = tx.send(ai::models(&home, &prefs)); });
        Task::perform(rx, |result| Msg::Loaded(result.unwrap_or_default()))
    }

    /// No model of this computer's yet, while Ollama may still be starting
    /// (looked for about two minutes, then left to Settings › Models).
    fn waiting_for_models(&self) -> bool {
        self.loaded && self.pulling.is_none() && self.model_looks < 120 && !self.models.iter().any(|m| !m.online)
    }

    fn model(&self) -> Option<&Model> {
        self.models.iter().find(|m| m.id == self.chat.model)
    }

    fn auto(&self) -> bool {
        self.chat.model == "auto"
    }

    /// What a new chat starts with: Auto when there are two or more models
    /// on this computer to choose between, unless the person picked one.
    fn new_chat_model(&self) -> String {
        if self.prefs.default_model.is_empty() && self.models.iter().filter(|m| !m.online).count() >= 2 {
            return "auto".into();
        }
        ai::default_model(&self.models, &self.prefs, self.room).map(|m| m.id).unwrap_or_default()
    }

    /// What a recording's notes are written with. What was said in a room goes
    /// to an online model only when the person made it theirs for new chats
    /// (the recording says so), never because the models here aren't up yet.
    fn recording_model(&self) -> String {
        let id = self.new_chat_model();
        let online = self.models.iter().any(|m| m.id == id && m.online);
        if online && id != self.prefs.default_model { String::new() } else { id }
    }

    pub fn scale(&self) -> f64 {
        self.prefs.text_scale as f64
    }

    fn start_copies(&mut self) -> Task<Msg> {
        if self.copying.is_some() || self.copy_queue.is_empty() { return Task::none(); }
        let epoch = self.attachment_epoch;
        self.copying = Some(epoch);
        let files = std::mem::take(&mut self.copy_queue);
        let (home, chat) = (self.home.clone(), self.chat.id.clone());
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let (mut added, mut errors) = (Vec::new(), Vec::new());
            for file in files {
                if tx.is_canceled() { break; }
                match ai::attach(&home, &chat, &file) {
                    Ok(a) => added.push(a),
                    Err(e) => errors.push(e.0),
                }
            }
            if let Err((unused, _)) = tx.send((added, errors)) {
                for a in unused { let _ = std::fs::remove_file(a.path); }
            }
        });
        Task::perform(rx, move |r| {
            let (files, errors) = r.unwrap_or_else(|_| (vec![], vec!["Adding files stopped.".into()]));
            Msg::CopiedFiles(epoch, files, errors)
        })
    }

    /// Leaving a chat: discard unsent attachment copies. For private chats,
    /// also remove the files that were used or made during the conversation.
    fn leave_chat(&mut self) {
        self.images = Arc::default();
        self.attachment_epoch = self.attachment_epoch.wrapping_add(1);
        self.copy_queue.clear();
        self.online_choice = None;
        self.popup = Popup::None;
        self.follow_reply = true;
        self.chat_offset = 0.0;
        let draft = std::mem::replace(&mut self.draft, text_editor::Content::new());
        // Only saved conversations can be reopened. Private text stays out of the cache.
        if !self.chat.temporary && !self.chat.msgs.is_empty() && !draft.text().trim().is_empty() {
            self.drafts.insert(self.chat.id.clone(), draft);
        }
        for a in self.pending.drain(..) {
            sound::forget(Path::new(&a.path));
            let _ = std::fs::remove_file(a.path);
        }
        if self.chat.temporary {
            let _ = std::fs::remove_dir_all(ai::attachments_dir(&self.home, &self.chat.id));
            let _ = std::fs::remove_dir_all(ai::outputs_dir(&self.home, &self.chat.id));
            if !self.plan_running {
                ai::forget_waiting(&self.home, &self.chat.id);
            }
        }
        self.chat_stamp = None;
    }

    /// The shared folders, written where Ground Control › AI helpers keeps them.
    fn save_folders(&mut self) {
        let f = self.home.join(".config/discovery/ai.json");
        let ok = f.parent().map(|d| std::fs::create_dir_all(d).is_ok()).unwrap_or(false) && self.folders.save(&f).is_ok();
        if !ok {
            self.folders = discovery_core::ai::Settings::for_user(&self.home);
            self.notice = Some("That couldn't be saved.".into());
        }
    }

    fn commit_prefs(&mut self, next: Prefs) -> bool {
        if let Err(e) = ai::save_prefs(&self.home, &next) {
            self.place_text = self.prefs.place.as_ref().map(|p| p.name.clone()).unwrap_or_default();
            self.notice = Some(format!("Settings couldn't be saved ({e}). Your previous settings are still active."));
            return false;
        }
        if self.prefs.text_scale != next.text_scale { self.row_heights.get_mut().clear(); }
        self.prefs = next;
        true
    }

    fn narrow(&self) -> bool {
        self.width < NARROW
    }

    fn reparse(&mut self) {
        self.row_heights.get_mut().clear();
        self.md = self.chat.msgs.iter().map(|m| md_parse(m)).collect();
    }

    fn reparse_last(&mut self) {
        let n = self.chat.msgs.len();
        if self.md.len() != n {
            return self.reparse();
        }
        if let Some(m) = self.chat.msgs.last() {
            self.md[n - 1] = md_parse(m);
        }
    }

    /// Read the answer coming in again for drawing, and keep it in view.
    fn draw_new_text(&mut self) -> Task<Msg> {
        self.reparse_last();
        (self.drawn_at, self.undrawn) = (Some(std::time::Instant::now()), false);
        self.follow_end()
    }

    fn follow_end(&self) -> Task<Msg> {
        if self.follow_reply {
            scrollable::snap_to(scrollable::Id::new("chat"), scrollable::RelativeOffset::END)
        } else {
            Task::none()
        }
    }

    fn refresh_lists(&mut self) {
        self.chats = ai::list_chats(&self.home);
        self.projects = ai::list_projects(&self.home);
    }

    fn start_chat(&mut self, project: &str) {
        self.leave_chat();
        self.offer_computer = false;
        let model = self.new_chat_model();
        self.chat = Chat::new(project, &model, self.prefs.default_effort);
        self.in_project = (!project.is_empty()).then(|| project.to_string());
        self.md.clear();
        self.row_heights.get_mut().clear();
        self.think_open.clear();
        self.editing = None;
        self.cut_short = false;
    }

    // Check before consuming a draft, removing a reply or shortening history.
    fn can_ask(&mut self) -> bool {
        let available = if self.auto() {
            self.models.iter().any(|m| !m.online)
        } else {
            self.model().is_some_and(|m| !m.online || !self.prefs.offline)
        };
        if !available {
            self.notice = Some(if self.prefs.offline || self.auto() {
                "Choose a model on this computer in Settings › Models before sending.".into()
            } else {
                "Choose an available model at the top of this chat or open Settings › Models.".into()
            });
        }
        available
    }

    /// A finished recording has a chat of its own, saved already: open it and
    /// write its notes. Not over something typed here or a private chat,
    /// which would be gone; and without a model, Try again is there for later.
    fn sum_up_recording(&mut self, chat: Chat) -> Task<Msg> {
        let private = self.chat.temporary && !self.chat.msgs.is_empty();
        let adding = self.copying.is_some() || !self.copy_queue.is_empty() || !self.pending.is_empty();
        if !self.away && (private || adding || !self.draft.text().trim().is_empty()) {
            self.notice = Some(format!("{} is in your chats. Open it and press Try again to have its notes written.", chat.title));
            return Task::none();
        }
        self.start_chat("");
        self.chat = chat;
        self.chat_stamp = ai::chat_stamp(&self.home, &self.chat.id);
        self.reparse();
        self.update(Msg::Retry)
    }

    /// Send the chat to the model; the answer streams into a new message.
    fn ask(&mut self, carry_on: bool) -> Task<Msg> {
        // The question itself comes first now: reading ahead for it stops.
        if let Some(r) = self.ready.take() {
            r.2.store(true, Ordering::Relaxed);
        }
        let once = self.once.take();
        let picked = if let Some(id) = &once {
            self.models.iter().find(|m| &m.id == id).cloned()
        } else {
            self.model_for(&self.chat)
        };
        let Some(model) = picked else {
            self.notice = Some("There's no model yet. Open Settings \u{203a} Models to download one.".into());
            return Task::none();
        };
        if !self.auto() && once.is_none() {
            self.chat.model = model.id.clone();
        }
        if self.chat.title.is_empty() {
            if let Some(q) = self.chat.msgs.iter().find(|m| m.user) {
                self.chat.title = ai::title_for(&q.text);
            }
        }
        if !carry_on {
            let by = if self.auto() && once.is_none() { format!("Auto \u{00b7} {}", model.label()) } else { model.label() };
            self.chat.msgs.push(Turn { user: false, by, ..Default::default() });
        }
        self.cut_short = false;
        self.offer_computer = false;
        self.notice = None;
        self.status.clear();
        self.follow_reply = true;
        self.asked_at = Some(std::time::Instant::now());
        // Editing can replace a question and discard its entire suffix.
        let unchanged = self.chat.msgs.len().saturating_sub(if carry_on { 1 } else { 2 });
        self.md.truncate(unchanged);
        self.row_heights.get_mut().truncate(unchanged);
        let start = self.md.len();
        self.md.extend(self.chat.msgs[start..].iter().map(md_parse));
        let stop = Arc::new(AtomicBool::new(false));
        self.busy = Some(stop.clone());
        self.heard_at = std::time::Instant::now();
        let live = self.voice.as_ref().map(|v| v.live).unwrap_or(false);
        self.chat.spoken = live;
        // The question is kept from the moment it is sent.
        self.keep_unfinished();
        let mut speech = Task::none();
        if live {
            self.spoken_upto = if carry_on { self.chat.msgs.last().map(|m| m.text.len()).unwrap_or(0) } else { 0 };
            if let Some(sp) = &mut self.speaker {
                sp.hush();
            }
            let speaking = self.voice.as_ref().map(|v| v.speaking.clone()).unwrap_or_default();
            let (sp, done) = Speaker::new(self.home.clone(), self.voice_key(), self.prefs.speed, speaking);
            self.speaker = Some(sp);
            speech = Task::run(done, speaker_msg);
            if let Some(v) = &mut self.voice {
                v.phase = Phase::Thinking;
            }
        }
        let mut chat = self.chat.clone();
        // The engine sees the chat up to the question (and the partial answer when carrying on).
        if !carry_on {
            chat.msgs.pop();
        }
        self.keep_offline(&mut chat);
        let req = ai::Request { home: self.home.clone(), chat, model, carry_on };
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        let images = self.images.clone();
        std::thread::spawn(move || {
            ai::run_with_images(&req, &stop, images, &mut |e| {
                let _ = tx.unbounded_send(e);
            });
        });
        Task::batch([Task::run(rx, Msg::Engine), speech])
    }

    /// The model that answers this chat's last question: the one picked, or
    /// Auto's choice for it.
    fn model_for(&self, chat: &Chat) -> Option<Model> {
        if !self.auto() {
            return self.model().cloned();
        }
        ai::auto_for(&self.models, chat, self.run_room, self.room)
    }

    /// Keep web restrictions in the request even if prefs.json becomes unreadable.
    fn keep_offline(&self, chat: &mut Chat) {
        if (self.prefs.offline || !self.prefs.tool_on("search")) && !chat.tools_off.iter().any(|x| x == "search") {
            chat.tools_off.push("search".into());
        }
    }

    /// While a question is being typed (or voice mode starts), the model that
    /// will answer it is loaded and reads everything but the question, so the
    /// answer starts at once (5.143). Again only when the words so far call
    /// for another model or other tools, or after a few quiet minutes.
    fn get_ready(&mut self, typed: &str, spoken: bool) {
        if self.busy.is_some() || self.computer_running || self.chat.research {
            return;
        }
        // Auto can't tell a quick question from a hard one by its first words,
        // and loading the wrong model first would only slow things down.
        if self.auto() && !spoken && typed.split_whitespace().count() < 5 && !ai::looks_hard(typed, self.chat.effort) {
            return;
        }
        let mut chat = self.chat.clone();
        chat.spoken = spoken;
        chat.msgs.push(Turn { attachments: self.pending.clone(), ..Turn::ask(typed) });
        self.keep_offline(&mut chat);
        let Some(model) = self.model_for(&chat).filter(|m| !m.online) else { return };
        let key = ai::warm_key(&self.home, &chat, &model);
        if let Some((k, at, stop)) = &self.ready {
            if *k == key && at.elapsed().as_secs() < 240 {
                return;
            }
            stop.store(true, Ordering::Relaxed);
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.ready = Some((key, std::time::Instant::now(), stop.clone()));
        if !cfg!(test) {
            let home = self.home.clone();
            std::thread::spawn(move || ai::warm(&home, &chat, &model, &stop));
        }
    }

    /// What started wasn't someone talking over it: go back to what it was doing.
    fn carry_on_speaking(&mut self) {
        let Some(v) = &mut self.voice else { return };
        match v.before.take() {
            Some(before) => {
                let still = self.speaker.as_ref().map(|sp| sp.busy()).unwrap_or(false);
                if let Some(sp) = &self.speaker {
                    sp.resume();
                }
                v.phase = if before == Phase::Speaking && !still && self.busy.is_none() { Phase::Listening } else { before };
            }
            None => v.phase = Phase::Listening,
        }
    }

    fn voice_key(&self) -> String {
        if self.prefs.voice.is_empty() { voice::DEFAULT_VOICE.to_string() } else { self.prefs.voice.clone() }
    }

    /// Start listening: `live` for voice mode, else one question for the box.
    fn listen(&mut self, live: bool) -> Task<Msg> {
        let stop = Arc::new(AtomicBool::new(false));
        let speaking = Arc::new(AtomicBool::new(false));
        self.voice = Some(Voice { live, stop: stop.clone(), speaking: speaking.clone(), phase: Phase::Listening, before: None });
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            voice::listen(&stop, &speaking, !live, if live { 700 } else { 1500 }, &mut |h| {
                let _ = tx.unbounded_send(h);
            });
        });
        Task::run(rx, Msg::Heard)
    }

    fn window_view(&self, _: window::Id) -> Element<'_, Msg> {
        self.view()
    }

    /// Every message goes through here: `update`, then what must hold after
    /// any of them (keep the computer awake for long work; end a Local AI
    /// without a window once its work is done).
    fn step(&mut self, msg: Msg) -> Task<Msg> {
        if matches!(msg, Msg::Engine(_)) {
            self.heard_at = std::time::Instant::now();
        }
        let task = self.update(msg);
        self.mind_awake();
        if !self.away {
            return task;
        }
        // Nobody sees a line in a closed window.
        if let Some(words) = self.notice.take() {
            self.tell("Local AI", &words);
        }
        if self.at_work() {
            return task;
        }
        if self.busy.is_some() && !self.chat.temporary {
            self.tell("Your answer didn't finish", &self.chat.title);
        }
        self.wind_down();
        iced::exit()
    }

    /// An answer is asked for but nothing has come for so long that nothing
    /// will (a hung engine or graphics driver). It must not keep the computer
    /// awake for good, nor a Local AI without a window.
    fn gone_quiet(&self) -> bool {
        self.heard_at.elapsed() >= GONE_QUIET
    }

    fn tell(&self, title: &str, body: &str) {
        if !cfg!(test) {
            extras::notify(title, body);
        }
    }

    fn mind_awake(&mut self) {
        let now = ((self.busy.is_some() && !self.gone_quiet()) || self.recording.is_some() || self.computer_running, self.pulling.is_some() || self.addon.is_some());
        // Looked at again now and then: the charger may have been pulled out.
        if now == self.awake_for && self.awake_at.elapsed() < AWAKE_AGAIN {
            return;
        }
        (self.awake_for, self.awake_at) = (now, std::time::Instant::now());
        // A download carries on by itself after sleep, so it isn't worth a battery.
        let want = now.0 || (now.1 && !on_battery());
        if !want {
            self.awake = None;
        } else if self.awake.is_none() {
            self.awake = Some(discovery_core::util::KeepAwake::new("Local AI", "Working on an answer, a recording or a download"));
        }
    }

    /// Is there work that is worth finishing without the window? Not a
    /// private chat's answer (it is kept nowhere), nor work on the screen
    /// itself (closing the window is how that is stopped).
    fn at_work(&self) -> bool {
        (self.busy.is_some() && !self.stepped_aside && !self.chat.temporary && !self.gone_quiet()) || self.pulling.is_some() || self.addon.is_some() || self.plan_running || self.today_sending.is_some() || self.android_making.is_some() || self.recording_kept || (self.recorded.is_some() && !self.gone_quiet())
    }

    /// Close the window and carry on without it.
    fn go_away(&mut self) -> Task<Msg> {
        self.end_voice();
        self.queued = None;
        self.notice = None;
        if !cfg!(test) {
            voice::unload_echo_cancel();
            if self.computer_running {
                pc::stop_now();
            }
        }
        let answering = self.busy.is_some() && !self.chat.temporary && !self.stepped_aside;
        if answering {
            self.keep_unfinished();
        } else if let Some(stop) = &self.busy {
            // It says so itself with Done, a moment from now.
            stop.store(true, Ordering::Relaxed);
        } else if self.chat.temporary {
            self.start_chat("");
        }
        self.away = true;
        self.focused = false;
        self.stepped_aside = false;
        self.tell(
            "Local AI is still working",
            if answering { "The window is closed, but your answer is still being written. You get a notice when it's ready." } else { "The window is closed, but it finishes what it was doing. You get a notice when it's done." },
        );
        window::get_oldest().and_then(window::close)
    }

    /// The window is closing. An answer still being written is kept as far
    /// as it got, downloads and helpers started for it are told to stop,
    /// voice mode gives the microphone and speakers back, and a private
    /// chat's files go.
    fn wind_down(&mut self) {
        // What was heard so far stays on the drive, and is offered at the next opening.
        self.recording = None;
        if let Some(r) = self.ready.take() {
            r.2.store(true, Ordering::Relaxed);
        }
        let working = self.busy.is_some() || self.pulling.is_some() || self.addon.is_some();
        if let Some(stop) = self.busy.take() {
            stop.store(true, Ordering::Relaxed);
            self.keep_unfinished();
        }
        if let Some(p) = &self.pulling {
            p.3.store(true, Ordering::Relaxed);
        }
        if let Some(a) = &self.addon {
            a.3.store(true, Ordering::Relaxed);
        }
        self.end_voice();
        if !cfg!(test) {
            voice::unload_echo_cancel();
            if working {
                // A moment for the programs behind them to be stopped, so none is left running alone.
                std::thread::sleep(std::time::Duration::from_millis(350));
            }
        }
        self.leave_chat();
    }

    fn end_voice(&mut self) {
        if let Some(v) = self.voice.take() {
            v.stop.store(true, Ordering::Relaxed);
        }
        if let Some(mut sp) = self.speaker.take() {
            sp.hush();
        }
        self.level = 0.0;
    }

    /// Hand finished sentences of the answer to the speaker.
    fn speak_new(&mut self, all: bool) {
        let Some(sp) = &self.speaker else { return };
        let Some(m) = self.chat.msgs.last() else { return };
        if m.user || self.spoken_upto > m.text.len() || !m.text.is_char_boundary(self.spoken_upto) {
            return;
        }
        let rest = &m.text[self.spoken_upto..];
        let (done, tail) = voice::sentences(rest);
        for d in &done {
            sp.say(d);
        }
        self.spoken_upto = m.text.len() - tail.len();
        if all && !tail.trim().is_empty() {
            sp.say(&tail);
            self.spoken_upto = m.text.len();
        }
    }

    /// Say a few words now (a timer ringing in voice mode, a voice sample).
    fn say_now(&mut self, words: &str) -> Task<Msg> {
        if !voice::ready(&self.home) {
            return Task::none();
        }
        let speaking = self.voice.as_ref().map(|v| v.speaking.clone()).unwrap_or_default();
        if let Some(sp) = &mut self.speaker {
            sp.hush();
        }
        let (mut sp, done) = Speaker::new(self.home.clone(), self.voice_key(), self.prefs.speed, speaking);
        sp.say(words);
        sp.finish();
        self.speaker = Some(sp);
        Task::run(done, speaker_msg)
    }

    /// A model bigger than this computer can hold at full speed (an estimate).
    fn too_big(&self, m: &Model) -> bool {
        !m.online && self.run_room > 0 && m.bytes > self.run_room
    }

    /// Write the chat down while its answer is still coming, so that closing
    /// the window, a crash or a power cut loses only the last few words. On
    /// the drive the unfinished answer reads as stopped (Continue carries on).
    fn keep_unfinished(&mut self) {
        self.kept_at = Some(std::time::Instant::now());
        if self.chat.temporary {
            return;
        }
        self.take_in_jobs();
        self.chat.updated = discovery_core::util::now_unix();
        // Only the on-disk tail is stopped. Restore it before handling either result.
        let tail = self.chat.msgs.last_mut().filter(|m| !m.user).map(|m| {
            let whitespace = m.text.split_off(m.text.trim_end().len());
            (whitespace, std::mem::replace(&mut m.stopped, true))
        });
        let result = ai::save_chat(&self.home, &self.chat);
        self.chat_stamp = ai::chat_stamp(&self.home, &self.chat.id);
        if let (Some((suffix, stopped)), Some(m)) = (tail, self.chat.msgs.last_mut()) {
            m.text.push_str(&suffix);
            m.stopped = stopped;
        }
        self.checkpoint_dirty = result.is_err();
        if let Err(e) = result {
            self.notice = Some(format!("This unfinished answer couldn't be saved ({e}). Keep this window open."));
        } else {
            self.refresh_current();
        }
    }

    /// An overnight job or the helpers' wrap-up may have written its answer
    /// into this chat while it was open here: take it in, so that saving
    /// from this window doesn't wipe it out.
    fn take_in_jobs(&mut self) {
        if self.chat.temporary || self.chat.msgs.is_empty() || self.chat_stamp.is_some() && ai::chat_stamp(&self.home, &self.chat.id) == self.chat_stamp {
            return;
        }
        if let Some(saved) = ai::load_chat(&self.home, &self.chat.id) {
            if ai::take_in_jobs(&mut self.chat, &saved) {
                self.reparse();
            }
        }
        self.chat_stamp = ai::chat_stamp(&self.home, &self.chat.id);
    }

    /// Something that was done after an OK reports back into its chat. When
    /// an answer is being written there, the report goes before its question:
    /// the words still coming belong to the last message.
    /// The last message answers a question, so it can be asked again. A report
    /// of what was done, or a wrap-up, has no question before it (5.147).
    fn can_retry(&self) -> bool {
        matches!(self.chat.msgs.as_slice(), [.., q, a] if q.user && !a.user)
    }

    fn add_report(chat: &mut Chat, writing: bool, text: String, by: &str) {
        let at = if writing { chat.msgs.iter().rposition(|m| m.user).unwrap_or(chat.msgs.len()) } else { chat.msgs.len() };
        chat.msgs.insert(at, Turn { user: false, text, by: by.into(), ..Default::default() });
        chat.updated = discovery_core::util::now_unix();
    }

    fn save(&mut self) {
        self.take_in_jobs();
        self.chat.updated = discovery_core::util::now_unix();
        let saved = ai::save_chat(&self.home, &self.chat);
        self.chat_stamp = ai::chat_stamp(&self.home, &self.chat.id);
        if let Err(e) = saved {
            self.notice = Some(format!("This chat couldn't be saved ({e}). Keep this window open, make room on the drive, or export the chat."));
            return;
        }
        self.refresh_current();
    }

    fn refresh_current(&mut self) {
        let c = &self.chat;
        if c.temporary || c.msgs.is_empty() { return; }
        let row = ChatInfo {
            id: c.id.clone(), title: c.title.clone(), project: c.project.clone(),
            updated: c.updated, pinned: c.pinned,
        };
        self.chats.retain(|old| old.id != row.id);
        let at = self.chats.partition_point(|old| {
            (old.pinned, old.updated, &old.id) > (row.pinned, row.updated, &row.id)
        });
        self.chats.insert(at, row);
    }

    /// A settings page, or a sheet, starts at its top. A scroll area takes
    /// over how far the one before it in the same place had been scrolled:
    /// after a chat (which stays at its end) every part of Settings opened
    /// at its bottom, and stayed there from one part to the next.
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let was = (self.sheet.clone(), self.tab, self.tool_page);
        let task = self.update_app(msg);
        if self.sheet == Sheet::None || (&self.sheet, self.tab, self.tool_page) == (&was.0, was.1, was.2) {
            return task;
        }
        let top = |id: &'static str| scrollable::snap_to(scrollable::Id::new(id), scrollable::RelativeOffset::START);
        Task::batch([task, top("settings"), top("sheet")])
    }

    fn update_app(&mut self, msg: Msg) -> Task<Msg> {
        // The running answer has a snapshot of the old permissions. Stop it
        // before saving so it cannot start another lookup with that snapshot.
        if matches!(&msg, Msg::ChatTool("search", false) | Msg::PrefTool("search", false) | Msg::PrefOffline(true)) {
            if let Some(stop) = &self.busy {
                stop.store(true, Ordering::Relaxed);
            }
        }
        match msg {
            Msg::Loaded(mut m) => {
                self.scanning = false;
                if std::mem::take(&mut self.scan_again) { return self.load_models(); }
                if self.prefs.offline { m.retain(|model| !model.online); }
                self.models = m;
                self.loaded = true;
                self.room = ai::model_room();
                self.run_room = ai::run_room();
                if self.chat.msgs.is_empty() && self.chat.model.is_empty() {
                    self.chat.model = self.new_chat_model();
                }
            }
            Msg::Resized(s) => {
                let was = self.narrow();
                if self.width != s.width { self.row_heights.get_mut().clear(); }
                self.width = s.width;
                self.window_height = s.height;
                self.size = Some(s);
                if self.narrow() != was {
                    self.side_open = !self.narrow();
                }
                // Tiled smaller, or just opened: the end stays in view, with
                // the card that waits there.
                return self.follow_end();
            }
            Msg::ToggleSide => {
                self.side_open = !self.side_open;
                self.row_heights.get_mut().clear();
            }
            Msg::NewChat | Msg::TempChat | Msg::NewProject | Msg::OpenChat(_) | Msg::OpenProject(_) if self.busy.is_some() => {
                // A click that seems to do nothing feels broken: say why.
                self.notice = Some(WAIT_FIRST.into());
            }
            Msg::NewChat => {
                if self.busy.is_none() {
                    self.start_chat("");
                    if self.narrow() {
                        self.side_open = false;
                    }
                    return text_editor_focus();
                }
            }
            Msg::TempChat => {
                if self.busy.is_none() {
                    self.start_chat("");
                    self.chat.temporary = true;
                }
            }
            Msg::OpenChat(id) => {
                if self.busy.is_some() {
                    return Task::none();
                }
                if let Some(c) = ai::load_chat(&self.home, &id) {
                    if self.chat.id != c.id {
                        self.leave_chat();
                        if let Some(draft) = self.drafts.remove(&c.id) {
                            self.draft = draft;
                        }
                    }
                    self.cancel_search();
                    self.chat = c;
                    self.chat_stamp = ai::chat_stamp(&self.home, &self.chat.id);
                    self.look_at_helpers();
                    self.in_project = None;
                    self.editing = None;
                    self.cut_short = false;
                    self.think_open.clear();
                    self.reparse();
                    self.sheet = Sheet::None;
                    if self.narrow() {
                        self.side_open = false;
                    }
                    return self.update(Msg::JumpLatest);
                }
            }
            Msg::OpenProject(id) => {
                if self.busy.is_none() {
                    self.start_chat(&id);
                    if self.narrow() {
                        self.side_open = false;
                    }
                }
            }
            Msg::NewProject => {
                if let Ok(p) = ai::new_project(&self.home, "New project") {
                    self.refresh_lists();
                    self.start_chat(&p.id);
                    return self.update(Msg::Sheet(Sheet::Project(p.id)));
                }
            }
            Msg::ProjectExported(r) => match r {
                Ok(Some(p)) => self.notice = Some(format!("Saved to {p}")),
                Ok(None) => {}
                Err(e) => self.notice = Some(format!("The project couldn't be fully exported: {e}")),
            },
            Msg::Exported(Err(e)) => self.notice = Some(format!("Export incomplete. {e}")),
            Msg::Exported(Ok(r)) | Msg::Saved(r) => {
                if let Some(p) = r {
                    self.notice = Some(format!("Saved to {p}"));
                }
            }
            Msg::PickModel(p) => {
                if self.models.iter().any(|m| m.id == p.id && m.online) && !self.model().is_some_and(|m| m.online) {
                    self.online_choice = Some(p);
                    self.popup = Popup::ConfirmOnline;
                    return Task::none();
                }
                self.popup = Popup::None;
                self.chat.model = p.id;
                if !self.chat.msgs.is_empty() {
                    self.save();
                }
            }
            Msg::ConfirmOnline(chat, id) => {
                if self.popup != Popup::ConfirmOnline || self.chat.id != chat || self.prefs.offline
                    || !self.online_choice.as_ref().is_some_and(|p| p.id == id)
                    || !self.models.iter().any(|m| m.id == id && m.online) {
                    self.popup = Popup::None;
                    return Task::none();
                }
                self.popup = Popup::None;
                self.online_choice = None;
                self.chat.model = id;
                if !self.chat.msgs.is_empty() { self.save(); }
            }
            Msg::PickEffort(e) => {
                self.popup = Popup::None;
                self.chat.effort = EFFORTS.iter().position(|x| *x == e).unwrap_or(1) as u8;
                if !self.chat.msgs.is_empty() && !self.chat.temporary {
                    let _ = ai::save_chat(&self.home, &self.chat);
                }
            }
            Msg::Draft(a) => {
                let typed_space = matches!(a, text_editor::Action::Edit(text_editor::Edit::Insert(' ')));
                let pasted = matches!(a, text_editor::Action::Edit(text_editor::Edit::Paste(_)));
                self.draft.perform(a);
                if typed_space || pasted {
                    let typed = ai::from_box(self.draft.text().trim());
                    if !typed.is_empty() {
                        self.get_ready(&typed, false);
                    }
                }
                if typed_space {
                    // "- " or "* " at the start of a line becomes a bullet.
                    let (line, col) = self.draft.cursor_position();
                    let before = self.draft.line(line).map(|l| l.chars().take(col).collect::<String>()).unwrap_or_default();
                    let t = before.trim_start();
                    if (t == "- " || t == "* ") && before.len() == col {
                        self.draft.perform(text_editor::Action::Edit(text_editor::Edit::Backspace));
                        self.draft.perform(text_editor::Action::Edit(text_editor::Edit::Backspace));
                        self.draft.perform(text_editor::Action::Edit(text_editor::Edit::Paste(std::sync::Arc::new("\u{2022} ".to_string()))));
                    }
                }
            }
            Msg::ShiftInsert => {
                return iced::clipboard::read().then(|t| iced::advanced::widget::operate(FocusedField(None)).map(move |id| Msg::PasteField(id, t.clone())));
            }
            Msg::PasteField(Some(id), Some(t)) => {
                let Some(name) = ["edit", "search", "about", "place", "tool-name", "tool-url", "proj-name", "pull-name"].into_iter().find(|n| id == iced::advanced::widget::Id::new(*n)) else { return Task::none() };
                let is = |n: &'static str| name == n;
                let add = |cur: &str| format!("{}{}", cur, t.trim_end_matches('\n'));
                let m = if is("edit") {
                    self.editing.as_ref().map(|(_, c)| Msg::EditText(add(c)))
                } else if is("search") {
                    Some(Msg::SearchText(add(&self.search)))
                } else if is("about") {
                    Some(Msg::PrefAbout(add(&self.prefs.about)))
                } else if is("place") {
                    Some(Msg::PlaceText(add(&self.place_text)))
                } else if is("tool-name") {
                    Some(Msg::ToolName(add(&self.tool_name)))
                } else if is("tool-url") {
                    Some(Msg::ToolUrl(add(&self.tool_url)))
                } else if is("proj-name") {
                    Some(Msg::ProjName(add(&self.proj_name)))
                } else if is("pull-name") {
                    Some(Msg::PullName(add(&self.pull_name)))
                } else {
                    None
                };
                if let Some(m) = m {
                    let t = self.update(m);
                    return Task::batch([t, text_input::move_cursor_to_end(text_input::Id::new(name))]);
                }
            }
            Msg::PasteField(..) => {}
            Msg::EnterKey => {
                // In a list, Return starts the next item; on an empty item it ends the list.
                let (line, _) = self.draft.cursor_position();
                let here = self.draft.line(line).map(|l| l.to_string()).unwrap_or_default();
                if let Some((indent, marker, rest)) = ai::list_line(&here) {
                    if rest.trim().is_empty() {
                        self.draft.perform(text_editor::Action::Move(text_editor::Motion::Home));
                        self.draft.perform(text_editor::Action::Select(text_editor::Motion::End));
                        self.draft.perform(text_editor::Action::Edit(text_editor::Edit::Backspace));
                    } else {
                        let next = format!("{indent}{}", ai::next_marker(marker));
                        self.draft.perform(text_editor::Action::Edit(text_editor::Edit::Enter));
                        self.draft.perform(text_editor::Action::Edit(text_editor::Edit::Paste(std::sync::Arc::new(next))));
                    }
                    return Task::none();
                }
                return self.update(Msg::Send);
            }
            Msg::Send if self.copying == Some(self.attachment_epoch) || !self.copy_queue.is_empty() || self.copying_project => {
                self.notice = Some("Files are still being added. Send when they finish.".into());
            }
            Msg::Send => {
                let q = ai::from_box(self.draft.text().trim());
                // "Go ahead" typed or said instead of pressed.
                if let Some(yes) = self.computer.as_ref().filter(|_| self.pending.is_empty() && self.busy.is_none() && !self.computer_running).and_then(|_| pc::yes_or_no(&q)) {
                    self.draft = text_editor::Content::new();
                    return self.update(Msg::Computer(yes));
                }
                if (q.is_empty() && self.pending.is_empty()) || self.busy.is_some() || !self.can_ask() {
                    return Task::none();
                }
                self.draft = text_editor::Content::new();
                if self.brief.take().is_some() {
                    extras::brief_seen(&self.home, &mut self.prefs);
                }
                let attachments = std::mem::take(&mut self.pending);
                self.chat.msgs.push(Turn { attachments, ..Turn::ask(q) });
                self.in_project = None;
                let t = self.ask(false);
                return Task::batch([t, scrollable::snap_to(scrollable::Id::new("chat"), scrollable::RelativeOffset::END)]);
            }
            Msg::Stop => {
                if let Some(s) = &self.busy {
                    s.store(true, Ordering::Relaxed);
                }
            }
            Msg::CloseRequested if self.recording.is_some() => {
                // Nothing records behind a closed window: it ends here, and
                // the notes are written as if Finish had been pressed.
                let kept = self.update(Msg::RecordFinish);
                return Task::batch([kept, self.go_away()]);
            }
            Msg::CloseRequested => {
                if self.at_work() {
                    return self.go_away();
                }
                self.wind_down();
                return iced::exit();
            }
            Msg::Engine(e) => {
                let last = self.chat.msgs.len().saturating_sub(1);
                if self.checkpoint_dirty && !matches!(e, Event::Done(_)) && self.busy.is_some() && self.kept_at.map(|t| t.elapsed().as_secs() >= KEEP_EVERY).unwrap_or(true) {
                    self.keep_unfinished();
                }
                if matches!(&e, Event::Text(_) | Event::TakeBack(_) | Event::Thinking(_) | Event::File(_) | Event::FileInstead(..) | Event::Source(_) | Event::Tool(_) | Event::Summary(..)) {
                    self.checkpoint_dirty = true;
                }
                match e {
                    Event::Text(t) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.text.push_str(&t);
                        }
                        self.status.clear();
                        self.speak_new(false);
                        // Words come faster than anyone reads: the growing
                        // answer is read again and drawn at most every
                        // REDRAW_EVERY, not for every word (slow computers).
                        if self.drawn_at.is_some_and(|t| t.elapsed() < REDRAW_EVERY) {
                            let first = !self.undrawn;
                            self.undrawn = true;
                            // One reminder to show what came, in case nothing else does.
                            return if first { show_new_text_later() } else { Task::none() };
                        }
                        return self.draw_new_text();
                    }
                    Event::TakeBack(t) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.take_back(&t);
                            self.spoken_upto = self.spoken_upto.min(m.text.len());
                        }
                        return self.draw_new_text();
                    }
                    Event::Thinking(t) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.thinking.push_str(&t);
                        }
                        // Words have started: "Loading the model" is over.
                        self.status.clear();
                    }
                    Event::Tool(n) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.tools.push(n);
                        }
                        self.status.clear();
                    }
                    Event::File(f) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.add_file(f, None);
                        }
                    }
                    Event::FileInstead(old, f) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.add_file(f, Some(&old));
                        }
                    }
                    Event::Source(src) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            if !m.sources.iter().any(|x| x.path == src.path) {
                                m.sources.push(src);
                            }
                        }
                    }
                    Event::CutShort => self.cut_short = true,
                    Event::Status(w) => {
                        // Out of the way while it works on the screen, back when it's done.
                        let aside = w == pc::STARTING && !self.stepped_aside;
                        if aside && self.away {
                            // The person closed the window: nothing works on their screen now.
                            return self.update(Msg::Stop);
                        }
                        self.status = w;
                        if aside {
                            return self.step_aside(true);
                        }
                    }
                    Event::Summary(s, upto) => {
                        self.chat.summary = s;
                        self.chat.summary_upto = upto;
                    }
                    Event::Done(err) => {
                        // It may have handed work to helpers.
                        self.look_at_helpers();
                        let stopped = self.busy.as_ref().map(|s| s.load(Ordering::Relaxed)).unwrap_or(false);
                        self.busy = None;
                        (self.drawn_at, self.undrawn) = (None, false);
                        if let Some(m) = self.chat.msgs.get_mut(last) {
                            m.text = m.text.trim_end().to_string();
                            m.stopped = stopped;
                            if let Some(e) = err {
                                m.error = e;
                            }
                        }
                        // Nothing is written down yet: a card asks first.
                        self.chat.skill_offer = sk::worth_saving(&self.chat, &self.prefs);
                        if self.skill_draft.as_ref().is_some_and(|d| d.0 == self.chat.id) {
                            // More was done since: what was written is out of date.
                            self.skill_draft = None;
                        }
                        self.reparse_last();
                        self.save();
                        self.status.clear();
                        // Say the rest; when it has all been said, voice mode listens again.
                        self.speak_new(true);
                        if let Some(sp) = &mut self.speaker {
                            sp.finish();
                        }
                        if let Some(v) = &mut self.voice {
                            if v.live && v.phase == Phase::Thinking {
                                v.phase = Phase::Speaking;
                            }
                        }
                        // A notice when it took a while and the window is behind something else.
                        let slow = self.asked_at.map(|t| t.elapsed().as_secs() >= 12).unwrap_or(false);
                        let picture = self.chat.msgs.get(last).map(|m| m.files.iter().any(|f| ai::is_image(Path::new(f)))).unwrap_or(false);
                        let failed = self.chat.msgs.get(last).is_some_and(|m| !m.error.is_empty());
                        if self.away && self.chat.temporary {
                            self.start_chat("");
                        } else if self.away && (failed || stopped) {
                            self.tell("Your answer didn't finish", &self.chat.title);
                        } else if self.away || (!self.focused && (slow || picture) && !stopped) {
                            self.tell(if picture { "Your picture is ready" } else { "Your answer is ready" }, &self.chat.title);
                        }
                        let aside = self.stepped_aside;
                        let back = self.step_aside(false);
                        if aside {
                            self.tell_card();
                        }
                        let asked = self.chat.msgs.iter().rev().find(|m| m.user).map(|m| m.text.clone()).unwrap_or_default();
                        self.offer_computer = !self.prefs.computer && !stopped && !self.chat.temporary && discovery_core::localai_apps::wants(&self.home, &asked);
                        if let Some(chat) = self.recorded.take() {
                            return Task::batch([back, self.sum_up_recording(*chat)]);
                        }
                        // Something said while it was stopping goes next.
                        if let Some(q) = self.queued.take() {
                            return Task::batch([back, self.update(Msg::HeardText(Ok(q)))]);
                        }
                        return Task::batch([back, self.follow_end()]);
                    }
                }
            }
            Msg::ChatScrolled(y, remaining) => {
                if remaining <= 12.0 {
                    self.follow_reply = true;
                } else if y < self.chat_offset {
                    self.follow_reply = false;
                }
                self.chat_offset = y;
            }
            Msg::JumpLatest => {
                self.follow_reply = true;
                return self.follow_end();
            }
            Msg::ShowNewText => {
                if self.undrawn && self.busy.is_some() {
                    return self.draw_new_text();
                }
            }
            Msg::Retry => {
                if self.busy.is_none() && self.can_retry() {
                    // A recording kept before the models were there has none yet.
                    if self.chat.model.is_empty() {
                        self.chat.model = self.recording_model();
                    }
                    if !self.can_ask() { return Task::none(); }
                    self.chat.msgs.pop();
                    if let Some(q) = self.chat.msgs.last_mut() {
                        q.at = discovery_core::util::now_unix();
                    }
                    return self.ask(false);
                }
            }
            Msg::Continue => {
                if self.busy.is_none() && self.can_ask() {
                    if let Some(m) = self.chat.msgs.last_mut() {
                        m.text.push(' ');
                    }
                    return self.ask(true);
                }
            }
            Msg::EditStart(i) => {
                if self.busy.is_none() {
                    if let Some(m) = self.chat.msgs.get(i) {
                        self.editing = Some((i, m.text.clone()));
                    }
                }
            }
            Msg::EditText(t) => {
                if let Some(e) = &mut self.editing {
                    e.1 = t;
                }
            }
            Msg::EditCancel => self.editing = None,
            Msg::EditSend => {
                if self.busy.is_some() || !self.can_ask() { return Task::none(); }
                if let Some((i, t)) = self.editing.take() {
                    if self.busy.is_none() && i < self.chat.msgs.len() && !t.trim().is_empty() {
                        self.chat.msgs.truncate(i + 1);
                        self.chat.msgs[i].text = t.trim().to_string();
                        self.chat.msgs[i].at = discovery_core::util::now_unix();
                        if self.chat.summary_upto > i {
                            self.chat.summary.clear();
                            self.chat.summary_upto = 0;
                        }
                        return self.ask(false);
                    }
                }
            }
            Msg::CopyTurn(i) | Msg::CopyBlock(i, _) => {
                let (t, i) = if let Msg::CopyBlock(_, key) = msg {
                    let Some(raw) = self.md.get(i).and_then(|items| code_text(items, i, key)) else { return Task::none() };
                    (raw, key)
                } else {
                    let Some(turn) = self.chat.msgs.get(i) else { return Task::none() };
                    (turn.text.clone(), i)
                };
                self.copied = Some(i);
                return Task::batch([iced::clipboard::write(t), Task::perform(async { std::thread::sleep(std::time::Duration::from_millis(1500)) }, |_| Msg::Copied)]);
            }
            Msg::Copied => self.copied = None,
            Msg::ThinkToggle(i) => {
                if !self.think_open.remove(&i) {
                    self.think_open.insert(i);
                }
            }
            // A link in an answer can come from a web page or an email the
            // model read: it opens pages, mail and notes, never a file or a
            // program on this computer.
            Msg::Link(u) if link_opens(u.as_str()) => open(u.as_str()),
            Msg::Link(u) => self.notice = Some(format!("That link isn't a web page, so it wasn't opened: {}", u.as_str().chars().take(80).collect::<String>())),
            Msg::OpenFile(f) => open(&f),
            Msg::SaveFileAs(f) => return Task::perform(save_copy(PathBuf::from(f.clone())), move |r| Msg::FileSaved(f.clone(), r)),
            Msg::Attach => {
                let epoch = self.attachment_epoch;
                return Task::perform(pick_files(), move |files| Msg::Attached(epoch, files));
            }
            Msg::Attached(epoch, files) => {
                if epoch == self.attachment_epoch {
                    self.copy_queue.extend(files);
                    return self.start_copies();
                }
            }
            Msg::CopiedFiles(epoch, files, errors) => {
                self.copying = None;
                if epoch == self.attachment_epoch {
                    self.pending.extend(files);
                    if !errors.is_empty() { self.notice = Some(errors.join("\n")); }
                } else {
                    for f in files { let _ = std::fs::remove_file(f.path); }
                }
                return self.start_copies();
            }
            Msg::Dropped(f) => return self.update(Msg::Attached(self.attachment_epoch, vec![f])),
            Msg::Unattach(i) => {
                if i < self.pending.len() {
                    let a = self.pending.remove(i);
                    sound::forget(Path::new(&a.path));
                    let _ = std::fs::remove_file(a.path);
                }
            }
            Msg::Sheet(Sheet::Models) => {
                // Models live in Settings now (5.91).
                self.sheet = Sheet::Settings;
                self.tab = Tab::Models;
                self.popup = Popup::None;
            }
            Msg::Sheet(Sheet::None) if self.popup != Popup::None || self.chat_menu.is_some() || self.renaming.is_some() => {
                // Esc closes a little menu first.
                self.popup = Popup::None;
                self.chat_menu = None;
                self.renaming = None;
            }
            Msg::Sheet(Sheet::None) if self.sheet == Sheet::Settings && self.tool_page.is_some() => self.tool_page = None,
            Msg::Sheet(s) => {
                self.popup = Popup::None;
                if let Sheet::Project(id) = &s {
                    if let Some(p) = self.projects.iter().find(|p| &p.id == id) {
                        self.proj_name = p.name.clone();
                        self.proj_text = text_editor::Content::with_text(&p.instructions);
                    }
                }
                self.cancel_search();
                if s == Sheet::None {
                    self.notice = None;
                    if self.sheet == Sheet::None && self.voice.is_some() {
                        // Esc on the chat itself leaves voice mode (or stops the mic).
                        self.end_voice();
                    }
                }
                self.sheet = s;
                if self.sheet == Sheet::Today || self.sheet == Sheet::Settings {
                    self.today = td::load(&self.home);
                    self.account = td::account(&self.home);
                }
                if self.narrow() {
                    self.side_open = false;
                }
                if self.sheet == Sheet::Search {
                    return Task::batch([text_input::focus(text_input::Id::new("search")), self.begin_search()]);
                }
            }
            Msg::SearchText(t) => {
                self.search = t;
                return self.begin_search();
            }
            Msg::SearchReady(generation) => {
                if self.sheet != Sheet::Search || generation != self.search_generation { return Task::none(); }
                let Some(cancel) = self.search_cancel.clone() else { return Task::none() };
                let (home, query, chats) = (self.home.clone(), self.search.clone(), self.chats.clone());
                let (tx, rx) = iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(ai::search_list(&home, &query, chats, 60, &cancel));
                });
                return Task::perform(rx, move |result| Msg::SearchDone(generation, result.unwrap_or_default()));
            }
            Msg::SearchDone(generation, matches) => {
                if generation == self.search_generation && self.sheet == Sheet::Search {
                    self.search_cancel = None;
                    self.found = matches;
                }
            }
            Msg::PrefAbout(t) => {
                let mut next = self.prefs.clone();
                next.about = t;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::PrefDefault(p) => {
                let mut next = self.prefs.clone();
                next.default_model = p.id;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::PrefKeep(d) => {
                let mut next = self.prefs.clone();
                next.keep_days = d;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::PrefOffline(on) => {
                let mut next = self.prefs.clone();
                next.offline = on;
                if !self.commit_prefs(next) { return Task::none(); }
                if self.prefs.phone && !cfg!(test) {
                    std::thread::spawn(move || phone::set_on(!on));
                }
                return self.load_models();
            }
            Msg::Forget(i) => {
                let mut m = ai::memory(&self.home);
                if i < m.len() {
                    m.remove(i);
                    if let Err(e) = ai::save_memory(&self.home, &m) {
                        self.notice = Some(format!("That memory couldn't be removed ({e})."));
                    }
                }
            }
            Msg::ToolUrl(t) => self.tool_url = t,
            Msg::ToolName(t) => self.tool_name = t,
            Msg::AddServer => {
                let url = self.tool_url.trim().to_string();
                if url.starts_with("http://") || url.starts_with("https://") {
                    let name = if self.tool_name.trim().is_empty() { url.split("://").nth(1).unwrap_or("tool").split(['/', ':']).next().unwrap_or("tool").to_string() } else { self.tool_name.trim().to_string() };
                    let mut next = self.prefs.clone();
                    match next.extra_tools.iter_mut().find(|x| x.kind == "server" && x.url == url) {
                        Some(x) => x.name = name,
                        None => next.extra_tools.push(ai::ExtraTool { name, kind: "server".into(), url, token: String::new() }),
                    }
                    if !self.commit_prefs(next) { return Task::none(); }
                    self.tool_url.clear();
                    self.tool_name.clear();
                } else {
                    self.notice = Some("A tool's address starts with http:// or https://".into());
                }
            }
            Msg::McpHelper(pkg) => {
                let _ = std::process::Command::new("pkexec").args(["/usr/bin/discovery", "ai", "tool-helper", pkg]).spawn();
                self.notice = Some(format!("Enter your password to add {pkg}; then press Add again."));
            }
            Msg::McpName(t) => self.mcp.name = t,
            Msg::McpTarget(t) => self.mcp.target = t,
            Msg::McpToken(t) => self.mcp.token = t,
            Msg::McpReady(i) => {
                if let Some((name, _, cmd, _)) = discovery_core::localai_mcp::READY.get(i) {
                    self.mcp = McpForm { name: name.to_string(), target: cmd.to_string(), ..Default::default() };
                }
            }
            Msg::McpAdd => {
                let target = self.mcp.target.trim().to_string();
                if self.mcp.busy || target.is_empty() {
                    return Task::none();
                }
                if target.starts_with("http://") && !discovery_core::localai_mcp::is_web(&target) {
                    self.mcp.error = Some("A server on the internet needs an https:// address.".into());
                    return Task::none();
                }
                let base = if self.mcp.name.trim().is_empty() { target.split(['/', ' ']).filter(|w| !w.is_empty() && !w.starts_with('-') && !w.contains(':')).last().unwrap_or("tools").to_string() } else { self.mcp.name.trim().to_string() };
                // A name of its own, since tools are told apart by it.
                let taken = |n: &str| self.prefs.extra_tools.iter().any(|x| discovery_core::localai_tools::slug(&x.name) == discovery_core::localai_tools::slug(n));
                let name = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base} {n}") }).find(|n| !taken(n)).unwrap_or(base);
                let x = ai::ExtraTool { name, kind: "mcp".into(), url: target, token: self.mcp.token.trim().to_string() };
                self.mcp.busy = true;
                self.mcp.error = None;
                let h = self.home.clone();
                let x2 = x.clone();
                return Task::perform(async move { std::thread::spawn(move || discovery_core::localai_mcp::refresh(&h, &discovery_core::localai_tools::slug(&x2.name), &x2.url, &x2.token)).join().unwrap_or_else(|_| Err("Something went wrong.".into())) }, move |r| Msg::McpAdded(x.clone(), r));
            }
            Msg::McpAdded(x, r) => {
                self.mcp.busy = false;
                match r {
                    Ok(n) => {
                        if !self.prefs.extra_tools.iter().any(|t| t.name == x.name) {
                            let mut next = self.prefs.clone();
                            next.extra_tools.push(x.clone());
                            if !self.commit_prefs(next) { return Task::none(); }
                        }
                        self.mcp = McpForm::default();
                        self.notice = Some(format!("{} added, with {n} tool{}.", x.name, if n == 1 { "" } else { "s" }));
                    }
                    Err(e) => self.mcp.error = Some(e),
                }
            }
            Msg::McpRefresh(i) => {
                if let Some(x) = self.prefs.extra_tools.get(i).cloned() {
                    self.mcp.busy = true;
                    let h = self.home.clone();
                    let x2 = x.clone();
                    return Task::perform(async move { std::thread::spawn(move || discovery_core::localai_mcp::refresh(&h, &discovery_core::localai_tools::slug(&x2.name), &x2.url, &x2.token)).join().unwrap_or_else(|_| Err("Something went wrong.".into())) }, move |r| Msg::McpAdded(x.clone(), r));
                }
            }
            Msg::AddToolFile => return Task::perform(pick_one(), Msg::ToolFile),
            Msg::ToolFile(Some(p)) => {
                let dir = ai::data_dir(&self.home).join("tools");
                let _ = std::fs::create_dir_all(&dir);
                let dst = dir.join(p.file_name().unwrap_or_default());
                // One already in that folder stays as it is: copied onto itself it would be emptied.
                let there = p.canonicalize().is_ok_and(|a| dst.canonicalize().is_ok_and(|b| a == b));
                if there || std::fs::copy(&p, &dst).is_ok() {
                    let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "tool".into());
                    let mut next = self.prefs.clone();
                    let url = dst.display().to_string();
                    // Added again (a newer copy, say): still one tool.
                    if !next.extra_tools.iter().any(|x| x.kind == "file" && x.url == url) {
                        next.extra_tools.push(ai::ExtraTool { name, kind: "file".into(), url, token: String::new() });
                    }
                    if !self.commit_prefs(next) { return Task::none(); }
                }
            }
            Msg::ToolFile(None) => {}
            Msg::RemoveTool(i) => {
                if i < self.prefs.extra_tools.len() {
                    let mut next = self.prefs.clone();
                    next.extra_tools.remove(i);
                    if !self.commit_prefs(next) { return Task::none(); }
                }
            }
            Msg::ExportAll => return Task::perform(export_all(self.home.clone()), Msg::Exported),
            Msg::ProjName(t) => self.proj_name = t,
            Msg::ProjText(a) => self.proj_text.perform(a),
            Msg::ProjSave => {
                if let Sheet::Project(id) = self.sheet.clone() {
                    if let Some(mut p) = self.projects.iter().find(|p| p.id == id).cloned() {
                        p.name = if self.proj_name.trim().is_empty() { "Project".into() } else { self.proj_name.trim().to_string() };
                        p.instructions = self.proj_text.text().trim().to_string();
                        if let Err(e) = ai::save_project(&self.home, &p) {
                            self.notice = Some(format!("Project couldn't be saved ({e}). Your edits are still here."));
                            return Task::none();
                        }
                        self.refresh_lists();
                    }
                }
                self.sheet = Sheet::None;
            }
            Msg::ProjAddFile => {
                if let Sheet::Project(id) = self.sheet.clone() {
                    if self.copying_project {
                        self.notice = Some("Project files are still being added.".into());
                    } else {
                        return Task::perform(pick_files(), move |files| Msg::ProjFiles(id.clone(), files));
                    }
                }
            }
            Msg::ProjFiles(id, files) => {
                if self.sheet != Sheet::Project(id.clone()) || files.is_empty() || self.copying_project { return Task::none(); }
                self.copying_project = true;
                let home = self.home.clone();
                let (tx, rx) = iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || {
                    let errors: Vec<_> = files.into_iter().filter_map(|f| ai::add_project_file(&home, &id, &f).err().map(|e| e.0)).collect();
                    let _ = tx.send(errors);
                });
                return Task::perform(rx, |r| Msg::ProjectFilesDone(r.unwrap_or_else(|_| vec!["Adding project files stopped.".into()])));
            }
            Msg::ProjectFilesDone(errors) => {
                self.copying_project = false;
                if !errors.is_empty() { self.notice = Some(errors.join("\n")); }
            }
            Msg::ProjDelete | Msg::ProjRemoveFile(_) | Msg::ProjExport if self.copying_project => {
                self.notice = Some("Please wait for the project files to finish copying.".into());
            }
            Msg::ProjRemoveFile(n) => {
                if self.busy.is_some() {
                    self.notice = Some("Stop the current answer before removing project files.".into());
                    return Task::none();
                }
                if let Sheet::Project(id) = &self.sheet {
                    ai::remove_project_file(&self.home, id, &n);
                }
            }
            Msg::ProjDelete => {
                if self.busy.is_some() {
                    self.notice = Some("Stop the current answer before deleting a project.".into());
                    return Task::none();
                }
                if let Sheet::Project(id) = self.sheet.clone() {
                    ai::delete_project(&self.home, &id);
                    self.refresh_lists();
                    self.sheet = Sheet::None;
                    self.start_chat("");
                }
            }
            Msg::ProjExport => {
                if let Sheet::Project(id) = self.sheet.clone() {
                    if let Some(p) = self.projects.iter().find(|p| p.id == id).cloned() {
                        return Task::perform(export_project(self.home.clone(), p), Msg::ProjectExported);
                    }
                }
            }
            Msg::PullName(t) => self.pull_name = t,
            Msg::PullAnswer(go) => {
                if let Some((id, _)) = self.pull_ask.take() {
                    if go {
                        return self.update(Msg::PullNow(id));
                    }
                }
            }
            Msg::Pull(id) => {
                // Over 30 GB: say the size first and wait for Get it (5.126).
                let id = id.trim().to_string();
                if let Some(o) = ai::offers().into_iter().find(|o| o.id == id).filter(|o| o.gb >= 30.0) {
                    if self.pulling.is_none() {
                        self.pull_ask = Some((id, o.gb));
                    }
                    return Task::none();
                }
                return self.update(Msg::PullNow(id));
            }
            Msg::PullNow(id) => {
                if self.pulling.is_some() {
                    return Task::none();
                }
                let id = id.trim().to_string();
                // Known size: make sure it fits before starting.
                if let Some(o) = ai::offers().into_iter().find(|o| o.id == id) {
                    if let Err(e) = ai::room_to_download((o.gb * 1e9) as u64, &ai::models_folder()) {
                        self.notice = Some(e);
                        return Task::none();
                    }
                }
                let stop = Arc::new(AtomicBool::new(false));
                self.pulling = Some((id.clone(), 0, 0, stop.clone()));
                let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                std::thread::spawn(move || {
                    let tx2 = tx.clone();
                    let r = ai::pull(&id, &stop, &mut |c, t| {
                        let _ = tx2.unbounded_send(PullEvent::Progress(c, t));
                    });
                    let _ = tx.unbounded_send(PullEvent::Done(r.err()));
                });
                return Task::run(rx, Msg::Pulled);
            }
            Msg::Pulled(PullEvent::Progress(c, t)) => {
                if let Some(p) = &mut self.pulling {
                    p.1 = c;
                    p.2 = t;
                }
            }
            Msg::Pulled(PullEvent::Done(err)) => {
                let stopped = self.pulling.as_ref().map(|p| p.3.load(Ordering::Relaxed)).unwrap_or(false);
                let id = self.pulling.take().map(|p| p.0).unwrap_or_default();
                self.pull_name.clear();
                if self.away && err.is_none() && !stopped {
                    self.tell("Your model is ready", &id);
                }
                match (err, stopped) {
                    (Some(e), false) => self.notice = Some(e),
                    // Ollama keeps what came: Get again picks it up.
                    (_, true) => self.notice = Some("Download stopped. Press Get again to carry on where it left off.".into()),
                    _ => {}
                }
                return self.load_models();
            }
            Msg::PullStop => {
                if let Some(p) = &self.pulling {
                    p.3.store(true, Ordering::Relaxed);
                }
            }
            Msg::RemoveModel(id) => {
                return Task::perform(
                    async move {
                        let o = std::process::Command::new("curl").args(["-sS", "-X", "DELETE", "--max-time", "30", "-H", "content-type: application/json", "-d", &serde_json::json!({ "model": id }).to_string(), &format!("{}/api/delete", ai::OLLAMA)]).output();
                        match o {
                            Ok(o) if o.status.success() => Ok(()),
                            _ => Err("The model couldn't be removed.".to_string()),
                        }
                    },
                    Msg::Removed,
                )
            }
            Msg::Removed(r) => {
                if let Err(e) = r {
                    self.notice = Some(e);
                }
                return self.load_models();
            }
            // Called up while it works on the screen: it pauses, with its card.
            Msg::Raise if self.stepped_aside => {
                pc::pause_now();
                return self.step_aside(false);
            }
            Msg::Raise => {
                let files = take_raised();
                let was_away = std::mem::take(&mut self.away);
                // A private chat is kept nowhere: it stays until it is closed on purpose (5.147).
                // Neither does one go whose window was only closed for a while.
                // Nor one where a card waits for an answer: calling the window up is how
                // people went looking for it, and got an empty chat instead (5.156).
                let card = self.computer.is_some() || self.computer_running || self.plan.is_some();
                if self.busy.is_none() && !self.chat.msgs.is_empty() && !self.chat.temporary && (!was_away && !card || !files.is_empty()) {
                    self.start_chat("");
                }
                let front = if was_away {
                    self.focused = true;
                    open_window(self.size)
                } else {
                    window::get_oldest().and_then(window::gain_focus)
                };
                if files.is_empty() {
                    return front;
                }
                // Opened with Local AI: they go with the next question, like dropped files.
                self.sheet = Sheet::None;
                return Task::batch([front, self.update(Msg::Attached(self.attachment_epoch, files))]);
            }
            Msg::Note(n) => self.notice = (!n.is_empty()).then_some(n),
            Msg::Escape => {
                if self.sheet == Sheet::None && self.popup == Popup::None && self.voice.is_none() {
                    if self.editing.is_some() {
                        self.editing = None;
                        return Task::none();
                    }
                    if self.busy.is_some() {
                        return self.update(Msg::Stop);
                    }
                }
                // A page or menu closes; on the chat itself voice mode ends.
                return self.update(Msg::Sheet(Sheet::None));
            }
            Msg::OpenSettingsAt(t) => {
                self.popup = Popup::None;
                self.sheet = Sheet::Settings;
                return self.update(Msg::SettingsTab(t));
            }
            Msg::SendThis(ask) => {
                self.draft = text_editor::Content::with_text(ask);
                return self.update(Msg::Send);
            }
            Msg::Record => {
                if self.recording.is_some() || self.recording_kept || self.recorded.is_some() {
                    return Task::none();
                }
                if !voice::ready(&self.home) {
                    let t = self.update(Msg::Mic);
                    self.notice = Some("To write down what is said, get the voice first (about 0.8 GB, all on this computer).".into());
                    return t;
                }
                self.end_voice();
                self.recording_sure = false;
                self.recording_trouble = None;
                match sound::Recorder::start(&self.home) {
                    Ok(r) => self.recording = Some(r),
                    Err(e) => self.notice = Some(e),
                }
            }
            Msg::RecordTick => {
                let Some(r) = &self.recording else { return Task::none() };
                if r.must_end() {
                    self.notice = Some("The recording ended here: it was four hours long, or the drive is full.".into());
                    return self.update(Msg::RecordFinish);
                }
                // Said while there is still time to put it right.
                if r.heard().0 {
                    self.recording_trouble = None;
                } else if r.secs() >= 6 && self.recording_trouble.is_none() {
                    self.recording_trouble = Some("Nothing is coming from your microphone yet.".into());
                    return Task::perform(
                        async { std::thread::spawn(|| discovery_core::mic::state().and_then(|st| st.problem()).map(|p| p.what())).join().ok().flatten() },
                        Msg::RecordTrouble,
                    );
                }
            }
            Msg::RecordTrouble(t) => {
                if let Some(t) = t.filter(|_| self.recording_trouble.is_some()) {
                    self.recording_trouble = Some(t);
                }
            }
            Msg::RecordDrop => {
                // Asked once more: an hour of talking can't be had again.
                if self.recording_sure {
                    self.recording_sure = false;
                    if let Some(r) = self.recording.take() {
                        // Its threads may be waiting for the sound server.
                        std::thread::spawn(move || r.discard());
                    }
                } else {
                    self.recording_sure = true;
                }
            }
            Msg::RecordKeep => self.recording_sure = false,
            Msg::RecordFinish => {
                let Some(r) = self.recording.take() else { return Task::none() };
                self.recording_sure = false;
                self.recording_kept = true;
                let mut chat = Chat::new("", &self.recording_model(), self.prefs.default_effort);
                let (home, id) = (self.home.clone(), chat.id.clone());
                chat.title = r.name();
                let chat = Box::new(chat);
                return Task::perform(async move { std::thread::spawn(move || r.finish(&home, &id)).join().unwrap_or_else(|_| Err("The recording couldn't be kept.".into())) }, move |a| Msg::Recorded(chat.clone(), a));
            }
            Msg::Recorded(chat, kept) => {
                self.recording_kept = false;
                match kept {
                    Err(e) => self.notice = Some(e),
                    Ok(a) => {
                        // A chat on the drive from the start: whatever happens
                        // to its notes, the recording is there to find.
                        let (mut chat, file) = (chat, a.path.clone());
                        notes_to_come(&mut chat, a);
                        if let Err(e) = ai::save_chat(&self.home, &chat) {
                            self.notice = Some(format!("The chat with the recording couldn't be saved ({e}). The recording is {file}."));
                        }
                        self.refresh_lists();
                        if self.busy.is_some() {
                            self.recorded = Some(chat);
                        } else {
                            return self.sum_up_recording(*chat);
                        }
                    }
                }
            }
            Msg::RecordingFound(None) => {}
            Msg::RecordingFound(Some(chat)) => {
                // The computer went off in the middle of it. It is a chat of its own now.
                let name = chat.title.clone();
                if self.busy.is_none() && self.chat.msgs.is_empty() && self.pending.is_empty() && self.draft.text().trim().is_empty() {
                    let open = self.update(Msg::OpenChat(chat.id.clone()));
                    self.notice = Some(format!("{name} was cut short, but what was heard until then is here. Press Try again to have it written down."));
                    return open;
                }
                self.notice = Some(format!("{name} was cut short, but what was heard until then is in your chats. Open it and press Try again to have it written down."));
            }
            Msg::TodosToToday(i) => {
                let Some(m) = self.chat.msgs.get(i) else { return Task::none() };
                let mut added = 0;
                for t in sound::to_dos(&m.text) {
                    if self.today.items.iter().any(|x| x.done == 0 && x.title == t) {
                        continue;
                    }
                    if let Err(e) = td::add_todo(&self.home, &t) {
                        self.notice = Some(format!("Couldn't add that: {e}"));
                        return Task::none();
                    }
                    added += 1;
                }
                self.today = td::load(&self.home);
                self.todos_added.insert((self.chat.id.clone(), i));
                self.notice = Some(match added {
                    0 => "They were already on your Today list.".into(),
                    1 => "It's on your Today list.".into(),
                    n => format!("All {n} are on your Today list."),
                });
            }
            Msg::Mic => {
                if !voice::ready(&self.home) {
                    self.tab = Tab::Voice;
                    self.sheet = Sheet::Settings;
                    self.notice = Some("To talk to Local AI, get the voice first (about 0.8 GB, all on this computer).".into());
                    return Task::none();
                }
                if self.voice.as_ref().map(|v| !v.live).unwrap_or(false) {
                    self.end_voice();
                    return Task::none();
                }
                self.end_voice();
                return self.listen(false);
            }
            Msg::VoiceMode if self.recording.is_some() => self.notice = Some("Finish the recording first, or its answers would be recorded too.".into()),
            Msg::VoiceMode => {
                if self.voice.as_ref().map(|v| v.live).unwrap_or(false) {
                    self.end_voice();
                    return Task::none();
                }
                if !voice::ready(&self.home) {
                    return self.update(Msg::Mic);
                }
                self.end_voice();
                self.get_ready("", true);
                return self.listen(true);
            }
            Msg::Heard(h) => match h {
                Heard::Level(l) => self.level = self.level * 0.5 + l * 0.5,
                Heard::Started => {
                    // Maybe talking over it: hold the voice still and listen.
                    // The answer is stopped only once real words come back
                    // (HeardText), so a cough or its own voice can't cut it short.
                    if let Some(v) = &mut self.voice {
                        if v.live && matches!(v.phase, Phase::Speaking | Phase::Thinking) {
                            v.before = Some(v.phase);
                            if let Some(sp) = &self.speaker {
                                sp.pause();
                            }
                        }
                        v.phase = Phase::Listening;
                    }
                }
                Heard::Nothing => self.carry_on_speaking(),
                Heard::Done(wav) => {
                    if let Some(v) = &mut self.voice {
                        v.phase = Phase::Hearing;
                    }
                    let h = self.home.clone();
                    return Task::perform(
                        async move {
                            std::thread::spawn(move || {
                                let r = voice::hear(&h, &wav);
                                let _ = std::fs::remove_file(&wav);
                                r
                            })
                            .join()
                            .unwrap_or_else(|_| Err("Couldn't make out the words.".into()))
                        },
                        Msg::HeardText,
                    );
                }
                Heard::Failed(e) => {
                    self.end_voice();
                    self.notice = Some(e);
                }
            },
            // The window was closed while the last words were written out.
            Msg::HeardText(_) if self.away => {}
            Msg::HeardText(r) => {
                let live = self.voice.as_ref().map(|v| v.live).unwrap_or(false);
                match r {
                    Err(e) => {
                        self.notice = Some(e);
                        if !live {
                            self.end_voice();
                        } else if let Some(v) = &mut self.voice {
                            v.phase = Phase::Listening;
                        }
                    }
                    Ok(t) if !live => {
                        self.end_voice();
                        if t.is_empty() {
                            // Say so, rather than the microphone just going quiet.
                            self.notice = Some("I heard you, but couldn't make out any words. Try again, a little closer to the microphone.".into());
                        } else {
                            let now = self.draft.text();
                            let joined = if now.trim().is_empty() { t } else { format!("{} {t}", now.trim_end()) };
                            self.draft = text_editor::Content::with_text(&joined);
                            self.draft.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                            return text_editor_focus();
                        }
                    }
                    Ok(t) => {
                        // Nothing, or its own answer coming back from the speakers.
                        let over_voice = self.voice.as_ref().map(|v| v.before.is_some()).unwrap_or(false);
                        let said = self.chat.msgs.last().filter(|m| !m.user).map(|m| m.text.clone()).unwrap_or_default();
                        if t.trim().is_empty() || (over_voice && voice::is_echo(&t, &said)) {
                            self.carry_on_speaking();
                            return Task::none();
                        }
                        // While it works on the screen, that job listens for itself
                        // ("stop", "wait", or what to change), so voice mode stays out of it.
                        if self.stepped_aside {
                            return Task::none();
                        }
                        // Real words over it: stop saying the answer, and stop writing it.
                        if let Some(v) = &mut self.voice {
                            v.before = None;
                        }
                        if let Some(mut sp) = self.speaker.take() {
                            sp.hush();
                        }
                        if let Some(b) = &self.busy {
                            b.store(true, Ordering::Relaxed);
                            self.queued = Some(t);
                            return Task::none();
                        }
                        if !self.can_ask() {
                            self.end_voice();
                            return Task::none();
                        }
                        self.chat.msgs.push(Turn::ask(t));
                        self.in_project = None;
                        let a = self.ask(false);
                        return Task::batch([a, scrollable::snap_to(scrollable::Id::new("chat"), scrollable::RelativeOffset::END)]);
                    }
                }
            }
            Msg::SpeechFailed(e) => self.notice = Some(e),
            Msg::SpeechDone => {
                if let Some(v) = &mut self.voice {
                    if v.before == Some(Phase::Speaking) {
                        v.before = Some(Phase::Listening);
                    }
                    if v.phase == Phase::Speaking || (v.phase == Phase::Thinking && self.busy.is_none()) {
                        v.phase = Phase::Listening;
                    }
                }
            }
            Msg::PrefVoice(v) => {
                let mut next = self.prefs.clone();
                next.voice = v.0.to_string();
                if !self.commit_prefs(next) { return Task::none(); }
                return self.update(Msg::HearVoice);
            }
            Msg::PrefSpeed(x) => {
                let mut next = self.prefs.clone();
                next.speed = (x * 20.0).round() / 20.0;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::HearVoice => {
                let name = voice::VOICES[voice::voice_id(&self.voice_key())].1.split(' ').next().unwrap_or("").to_string();
                return self.say_now(&format!("Hi, I'm {name}. This is how I'll sound when we talk."));
            }
            Msg::PlanDo => {
                if self.plan.is_some() && !self.plan_running && self.busy.is_none() {
                    self.plan_running = true;
                    let (h, id) = (self.home.clone(), self.chat.id.clone());
                    return Task::perform(async move { std::thread::spawn(move || { let r = act::carry_out(&h, &id); (id, r) }).join().unwrap_or_default() }, |(id, r)| Msg::PlanDone(id, r));
                }
            }
            Msg::PlanDone(id, results) => {
                self.plan_running = false;
                // Another chat may be open by now, with a plan of its own.
                self.plan = act::pending(&self.home, &self.chat.id);
                let words = if results.is_empty() { "The plan was already gone, so nothing was done.".to_string() } else { act::report(&results) };
                // The results go into the chat the plan came from, even if another is open now.
                let mine = self.chat.id == id;
                let mut chat = if mine { self.chat.clone() } else { match ai::load_chat(&self.home, &id) { Some(c) => c, None => return Task::none() } };
                Self::add_report(&mut chat, mine && self.busy.is_some(), words, "Done after your OK");
                if mine {
                    self.chat = chat;
                    self.reparse();
                    self.save();
                    self.today = td::load(&self.home);
                    return self.follow_end();
                } else if !chat.temporary {
                    let _ = ai::save_chat(&self.home, &chat);
                }
            }
            Msg::Computer(go) => {
                if self.computer.is_some() && !self.computer_running && self.busy.is_none() {
                    let (h, id) = (self.home.clone(), self.chat.id.clone());
                    if !go {
                        let words = pc::answer(&h, &id, false, &AtomicBool::new(false), &mut |_| {});
                        self.computer = None;
                        self.notice = Some(words);
                        return Task::none();
                    }
                    self.computer_running = true;
                    let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                    std::thread::spawn(move || {
                        let words = pc::answer(&h, &id, true, &AtomicBool::new(false), &mut |w| {
                            let _ = tx.unbounded_send(Msg::ComputerSays(w.to_string()));
                        });
                        let _ = tx.unbounded_send(Msg::ComputerDone(id, words));
                    });
                    return Task::run(rx, |m| m);
                }
            }
            Msg::WindowGone => {
                if self.stepped_aside {
                    pc::window_is(false);
                }
            }
            Msg::ComputerSays(w) => {
                if w == pc::STARTING {
                    self.notice = None;
                    if self.away {
                        pc::stop_now();
                    } else {
                        return self.step_aside(true);
                    }
                } else if !self.stepped_aside {
                    self.notice = Some(w);
                }
            }
            Msg::ComputerOn => {
                self.offer_computer = false;
                let on = self.update(Msg::PrefTool("computer", true));
                if !self.prefs.computer {
                    return on;
                }
                if pc::missing(&self.home).is_empty() {
                    // The job itself looks at the screen, and asks first if it must.
                    return self.update(Msg::Retry);
                }
                self.sheet = Sheet::Settings;
                return Task::batch([self.update(Msg::SettingsTab(Tab::Tools)), self.update(Msg::ToolPage(Some("computer")))]);
            }
            Msg::SeeScreen => {
                self.notice = Some("Looking at the screen. If COSMIC asks whether apps may take screenshots, press Allow.".into());
                return see_screen(true);
            }
            Msg::ComputerDone(id, words) => {
                self.computer_running = false;
                self.notice = None;
                let aside = self.stepped_aside;
                let back = self.step_aside(false);
                self.computer = pc::waiting(&self.home, &self.chat.id);
                if aside {
                    self.tell_card();
                }
                let mine = self.chat.id == id;
                let mut chat = if mine { self.chat.clone() } else { match ai::load_chat(&self.home, &id) { Some(c) => c, None => return back } };
                if !words.is_empty() {
                    Self::add_report(&mut chat, mine && self.busy.is_some(), words, "On your computer");
                }
                if mine {
                    self.chat = chat;
                    self.reparse();
                    self.save();
                    return Task::batch([back, self.follow_end()]);
                } else if !chat.temporary {
                    let _ = ai::save_chat(&self.home, &chat);
                }
                return back;
            }
            Msg::ComputerListens(on) => {
                let mut next = self.prefs.clone();
                next.computer_deaf = !on;
                if ai::save_prefs(&self.home, &next).is_ok() {
                    self.prefs = next;
                }
            }
            Msg::CheckEveryStep(on) => {
                let mut next = self.prefs.clone();
                next.check_every_step = on;
                if ai::save_prefs(&self.home, &next).is_ok() {
                    self.prefs = next;
                }
            }
            Msg::PlanSkip => {
                act::drop_plan(&self.home, &self.chat.id);
                self.plan = None;
                self.notice = Some("Nothing was done. Ask again any time.".into());
            }
            Msg::Research => {
                self.chat.research = !self.chat.research;
                if !self.chat.msgs.is_empty() && !self.chat.temporary {
                    let _ = ai::save_chat(&self.home, &self.chat);
                }
                if self.chat.research {
                    self.notice = Some("Research is on for this chat: each question gets a plan, several searches and pages read, then a report with numbered sources. It takes a few minutes.".into());
                }
            }
            Msg::Snap => {
                let dir = runtime_dir();
                let epoch = self.attachment_epoch;
                return Task::perform(snap(dir), move |r| match r {
                    Ok(Some(p)) => Msg::Attached(epoch, vec![p]),
                    Ok(None) => Msg::Saved(None),
                    Err(e) => Msg::Note(e),
                });
            }
            Msg::PasteImage => {
                if self.sheet == Sheet::None {
                    let epoch = self.attachment_epoch;
                    return Task::perform(paste_image(runtime_dir()), move |r| match r {
                        Some(p) => Msg::Attached(epoch, vec![p]),
                        None => Msg::Saved(None),
                    });
                }
            }
            Msg::Rate(i, liked) => {
                if let Some(m) = self.chat.msgs.get_mut(i) {
                    let liked = if m.liked == liked { None } else { liked };
                    m.liked = liked;
                    let text = m.text.clone();
                    if !self.chat.temporary {
                        extras::rate(&self.home, &self.chat.id, i, &text, liked);
                        let _ = ai::save_chat(&self.home, &self.chat);
                    }
                }
            }
            Msg::Focus(f) => {
                self.focused = f;
                if f && self.busy.is_none() {
                    self.take_in_jobs();
                }
            }
            // A job began or ended in the background (5.151): its chat turns
            // up in the list, and its answer in the chat when that is open.
            Msg::JobsChanged => {
                self.chats = ai::list_chats(&self.home);
                if self.busy.is_none() {
                    self.take_in_jobs();
                    self.look_at_helpers();
                }
            }
            Msg::TimersChanged => {
                self.timers = extras::timers(&self.home);
                self.now = discovery_core::util::now_unix();
            }
            Msg::Tick => {
                self.now = discovery_core::util::now_unix();
                let now = self.now;
                self.timers.retain(|t| t.id == "stopwatch" || t.ends > now.saturating_sub(60));
                // A notice goes by itself after eight seconds.
                match (&self.notice, &self.notice_seen) {
                    (Some(n), Some((seen, at))) if n == seen => {
                        if at.elapsed().as_secs() >= 8 {
                            self.notice = None;
                            self.notice_seen = None;
                        }
                    }
                    (Some(n), _) => self.notice_seen = Some((n.clone(), std::time::Instant::now())),
                    (None, _) => self.notice_seen = None,
                }
                let live = self.voice.as_ref().map(|v| v.live).unwrap_or(false);
                let mut say = Vec::new();
                for t in &self.timers {
                    if t.ends > 0 && t.ends <= self.now && self.now - t.ends < 30 && self.rung.insert(t.id.clone()) {
                        say.push(format!("Your {} is done.", t.label.trim_end_matches(" timer")));
                    }
                }
                if live && !say.is_empty() {
                    return self.say_now(&say.join(" "));
                }
                // Helpers at work: look again every few seconds; when the
                // wrap-up has been written into this chat, read the chat again.
                if self.helpers.iter().any(|j| !j.done) && self.now % 4 == 0 {
                    let waiting_wrap = self.helpers_wrap_waiting();
                    self.look_at_helpers();
                    if waiting_wrap && !self.helpers_wrap_waiting() && self.busy.is_none() {
                        return self.update(Msg::OpenChat(self.chat.id.clone()));
                    }
                }
                if self.on_phone_page() {
                    self.look_at_phone();
                }
                // The files being read: how far along, every few seconds.
                if self.tool_page == Some("files") && self.index.as_ref().is_some_and(|s| s.running) && self.now % 3 == 0 && !self.index_looking {
                    return self.look_at_index();
                }
                // Local AI was still starting when the window opened: look
                // again every few seconds, so the models appear by themselves.
                if self.waiting_for_models() {
                    self.model_looks += 1;
                    if self.model_looks % 4 == 0 && !self.scanning {
                        return self.load_models();
                    }
                }
            }
            Msg::AddonGet(key) => {
                if self.addon.is_some() {
                    return Task::none();
                }
                let a = if key == "voice" { addons::voice() } else if key == "phone" { addons::phone() } else { addons::pictures_for(&addons::picture_model(&self.home)) };
                let stop = Arc::new(AtomicBool::new(false));
                self.addon = Some((key, 0, a.bytes(), stop.clone()));
                self.notice = None;
                let h = self.home.clone();
                let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                std::thread::spawn(move || {
                    let tx2 = tx.clone();
                    let r = addons::install(&h, &a, &stop, &mut |d, t| {
                        let _ = tx2.unbounded_send(AddonEvent::Progress(d, t));
                    });
                    let _ = tx.unbounded_send(AddonEvent::Done(r.err()));
                });
                return Task::run(rx, Msg::AddonEvent);
            }
            Msg::AddonEvent(AddonEvent::Progress(d, t)) => {
                if let Some(a) = &mut self.addon {
                    a.1 = d;
                    a.2 = t;
                }
            }
            Msg::AddonEvent(AddonEvent::Done(err)) => {
                let stopped = self.addon.as_ref().map(|a| a.3.load(Ordering::Relaxed)).unwrap_or(false);
                let key = self.addon.take().map(|a| a.0).unwrap_or("");
                let model = self.addon_model.take();
                if key == "pictures" && err.is_none() {
                    // The model just got is the one used from now on.
                    if let Some(m) = model {
                        let mut next = self.prefs.clone();
                        next.picture_model = m;
                        if !self.commit_prefs(next) { return Task::none(); }
                        self.notice = Some("Ready. Ask for a picture in any chat.".into());
                    }
                }
                match err {
                    Some(e) if !stopped => self.notice = Some(e),
                    None if self.away && !stopped => {
                        if self.notice.is_none() {
                            self.tell("Your download is ready", if key == "voice" { "Local AI can listen and speak now." } else if key == "phone" { "Now link your phone in Settings \u{203a} Phone." } else { "Ask for a picture in any chat." });
                        }
                    }
                    None if key == "voice" => return self.update(Msg::HearVoice),
                    _ => {}
                }
            }
            Msg::AddonStop => {
                if let Some(a) = &self.addon {
                    a.3.store(true, Ordering::Relaxed);
                }
            }
            Msg::AddonRemove(key) => {
                if key == "voice" {
                    self.end_voice();
                }
                if key == "phone" && self.prefs.phone {
                    let _ = self.update(Msg::PrefPhone(false));
                }
                addons::remove(&self.home, key);
            }
            Msg::TodayCheck => {
                if !self.checking && self.account.set_up() {
                    self.checking = true;
                    let h = self.home.clone();
                    return Task::perform(async move { std::thread::spawn(move || td::check_in(&h, true)).join().unwrap_or_default() }, Msg::TodayChecked);
                }
            }
            Msg::TodayChecked(f) => {
                self.checking = false;
                self.today = td::load(&self.home);
                self.notice = Some(if !f.errors.is_empty() && f.new_mail == 0 && f.events == 0 {
                    f.errors.join(" ")
                } else if f.new_items.is_empty() {
                    format!("Checked. {} new email{}, nothing new that needs you.", f.new_mail, if f.new_mail == 1 { "" } else { "s" })
                } else {
                    format!("Checked. {} new thing{} for you.", f.new_items.len(), if f.new_items.len() == 1 { "" } else { "s" })
                });
            }
            Msg::TodayNew(t) => self.today_new = t,
            Msg::TodayAdd => {
                let t = self.today_new.trim().to_string();
                if !t.is_empty() {
                    if let Err(e) = td::add_todo(&self.home, &t) {
                        self.notice = Some(format!("Couldn't add that: {e}"));
                        return Task::none();
                    }
                    self.today_new.clear();
                    self.today = td::load(&self.home);
                }
            }
            Msg::TodayDone(id, done) => {
                let skipped = self.today.items.iter().any(|i| i.id == id && i.draft.is_some());
                if let Err(e) = td::set_done(&self.home, &id, done, if skipped && done { "Skipped" } else { "" }) {
                    self.notice = Some(format!("Couldn't update the Today list: {e}"));
                    return Task::none();
                }
                self.today = td::load(&self.home);
            }
            Msg::TodaySend(id) => {
                if self.today_sending.is_none() {
                    self.today_sending = Some(id.clone());
                    let h = self.home.clone();
                    return Task::perform(async move { std::thread::spawn(move || { let r = td::send_item(&h, &id); (id, r) }).join().unwrap_or_else(|_| (String::new(), Err("It stopped unexpectedly.".into()))) }, |(_, r)| Msg::TodaySent(r));
                }
            }
            Msg::TodaySent(r) => {
                self.today_sending = None;
                self.today = td::load(&self.home);
                self.notice = Some(match r {
                    Ok(()) => "Sent.".into(),
                    Err(e) => e,
                });
            }
            Msg::TodayEdit(id) => {
                if !self.can_edit_reply(&id) {
                    return Task::none();
                }
                if let Some(d) = self.today.open().find(|i| i.id == id).and_then(|i| i.draft.as_ref()) {
                    self.today_edit = Some((id, text_editor::Content::with_text(&d.body)));
                }
            }
            Msg::TodayEditAct(a) => {
                if let Some((_, c)) = self.today_edit.as_mut() {
                    c.perform(a);
                }
            }
            Msg::TodayEditSave => {
                if let Some((id, c)) = &self.today_edit {
                    if let Err(e) = td::set_draft(&self.home, id, c.text().trim_end()) {
                        self.notice = Some(format!("Couldn't save the draft: {e}"));
                        return Task::none();
                    }
                    self.today_edit = None;
                    self.today = td::load(&self.home);
                }
            }
            Msg::TodayEditCancel => self.today_edit = None,
            Msg::MailPreset(p) => {
                let pr = td::preset(p);
                self.mail.preset = p;
                self.mail.imap = pr.imap.into();
                self.mail.smtp = pr.smtp.into();
                self.mail.error = None;
            }
            Msg::MailAddress(t) => self.mail.address = t,
            Msg::MailPassword(t) => self.mail.password = t,
            Msg::MailImap(t) => self.mail.imap = t,
            Msg::MailSmtp(t) => self.mail.smtp = t,
            Msg::MailName(t) => self.mail.name = t,
            Msg::MailSave => {
                if self.mail.busy {
                    return Task::none();
                }
                let f = &self.mail;
                // Gmail shows app passwords in groups of four with spaces.
                let password: String = if f.preset == "other" { f.password.trim().to_string() } else { f.password.chars().filter(|c| !c.is_whitespace()).collect() };
                let acc = td::Account { preset: f.preset.into(), address: f.address.trim().into(), password, imap: f.imap.trim().into(), smtp: f.smtp.trim().into(), name: f.name.trim().into(), calendars: self.account.calendars.clone() };
                if !acc.address.contains('@') || acc.password.is_empty() || acc.imap.is_empty() {
                    self.mail.error = Some("Fill in the address and the app password.".into());
                    return Task::none();
                }
                self.mail.busy = true;
                self.mail.error = None;
                return Task::perform(async move { std::thread::spawn(move || td::test_mail(&acc).map(|_| acc)).join().unwrap_or_else(|_| Err("It stopped unexpectedly.".into())) }, Msg::MailSaved);
            }
            Msg::MailSaved(r) => {
                self.mail.busy = false;
                // Calendar edits can finish while the mail sign-in is being checked.
                let r = r.map(|mut acc| {
                    acc.calendars = self.account.calendars.clone();
                    acc
                });
                match r {
                    Ok(acc) => match td::save_account(&self.home, &acc) {
                        Ok(()) => {
                            self.account = acc;
                            self.mail = MailForm::default();
                            self.notice = Some("Your mail is connected. Local AI reads it, and sends only when you press Send.".into());
                        }
                        Err(e) => self.mail.error = Some(format!("Couldn't keep the sign-in: {e}")),
                    },
                    Err(e) => self.mail.error = Some(e),
                }
            }
            Msg::GetBridge => {
                let _ = std::process::Command::new("pkexec").args(["/usr/bin/discovery", "ai", "tool-helper", "bridge"]).spawn();
                self.mail.error = Some("Enter your computer's password to add Proton Mail Bridge. Then press Open Bridge and sign in there with your Proton account.".into());
            }
            Msg::OpenBridge => {
                let prog = ["protonmail-bridge", "proton-mail-bridge", "protonmail-bridge-core"].into_iter().find(|p| discovery_core::util::have(p)).unwrap_or("protonmail-bridge");
                let _ = std::process::Command::new(prog).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
            }
            Msg::MailForget => {
                let _ = td::forget_mail(&self.home);
                self.account = td::account(&self.home);
                if !self.account.set_up() && self.prefs.checkins {
                    return self.update(Msg::PrefCheckins(false));
                }
            }
            Msg::CalText(t) => self.mail.cal = t,
            Msg::CalAdd => {
                match td::calendar_url(&self.mail.cal) {
                    Some(u) => {
                        let mut acc = td::account(&self.home);
                        if !acc.calendars.contains(&u) {
                            acc.calendars.push(u);
                        }
                        match td::save_account(&self.home, &acc) {
                            Ok(()) => {
                                self.account = acc;
                                self.mail.cal.clear();
                                self.mail.error = None;
                            }
                            Err(e) => self.mail.error = Some(format!("Couldn't keep it: {e}")),
                        }
                    }
                    None => self.mail.error = Some("That isn't a calendar address. It starts with https:// or webcal:// and usually ends in .ics.".into()),
                }
            }
            Msg::CalRemove(i) => {
                let mut acc = td::account(&self.home);
                if i >= acc.calendars.len() || acc.calendars.get(i) != self.account.calendars.get(i) {
                    self.account = acc;
                    return Task::none();
                }
                acc.calendars.remove(i);
                // forget_mail reloads the old calendars from disk, including the one just removed.
                if let Err(e) = td::save_account(&self.home, &acc) {
                    self.notice = Some(format!("Couldn't remove the calendar: {e}"));
                    return Task::none();
                }
                self.account = acc;
                if !self.account.set_up() && self.prefs.checkins {
                    return self.update(Msg::PrefCheckins(false));
                }
            }
            Msg::SkillOn(name, on) => {
                let mut next = self.prefs.clone();
                next.skills_off.retain(|x| x != &name);
                if !on {
                    next.skills_off.push(name);
                }
                self.commit_prefs(next);
            }
            Msg::SkillNew => {
                self.skill_note = None;
                self.skill_form = Some(SkillForm { was: None, name: String::new(), when: String::new(), steps: text_editor::Content::new(), error: None, from: None });
            }
            Msg::SkillEdit(name) => {
                self.skill_note = None;
                if let Some(k) = sk::find(&self.home, &name) {
                    self.skill_form = Some(SkillForm { was: Some(k.name.clone()), name: sk::title(&k.name), when: k.description.clone(), steps: text_editor::Content::with_text(&k.body), error: None, from: None });
                }
            }
            Msg::SkillName(v) => if let Some(f) = self.skill_form.as_mut() { f.name = v },
            Msg::SkillWhen(v) => if let Some(f) = self.skill_form.as_mut() { f.when = v },
            Msg::SkillSteps(a) => if let Some(f) = self.skill_form.as_mut() { f.steps.perform(a) },
            Msg::SkillCancel => {
                // Back to the chat it came from, where the card still waits.
                if self.skill_form.take().is_some_and(|f| f.from.is_some()) {
                    self.sheet = Sheet::None;
                }
            }
            Msg::SkillSave => {
                if let Some(f) = self.skill_form.as_mut() {
                    let new_name = sk::tidy_name(&f.name);
                    // A new skill must not quietly replace one that's there.
                    let clash = f.was.as_deref() != Some(new_name.as_str()) && sk::own_dir(&self.home).join(&new_name).exists();
                    if clash {
                        f.error = Some(format!("You already have a skill called {}.", sk::title(&new_name)));
                        return Task::none();
                    }
                    match sk::save(&self.home, &f.name, &f.when, &f.steps.text()) {
                        Ok(k) => {
                            // Renamed: the old folder goes (their copy only; a built-in one stays).
                            if let Some(old) = f.was.clone().filter(|o| *o != k.name) {
                                let _ = sk::remove(&self.home, &old);
                            }
                            let said = format!("Saved \u{201c}{}\u{201d}. Chats use it from now on.", sk::title(&k.name));
                            let from = f.from.clone();
                            self.skill_form = None;
                            if let Some(chat) = from {
                                self.skill_answered(&chat);
                                self.sheet = Sheet::None;
                                self.notice = Some(said);
                            } else {
                                self.skill_note = Some(said);
                            }
                        }
                        Err(e) => f.error = Some(e),
                    }
                }
            }
            Msg::SkillRemove(name) => {
                self.skill_note = Some(match sk::remove(&self.home, &name) {
                    Ok(()) if sk::has_original(&name) => format!("Your changes to \u{201c}{}\u{201d} were removed; the one that came with DiscoveryOS is back.", sk::title(&name)),
                    Ok(()) => format!("Removed \u{201c}{}\u{201d}.", sk::title(&name)),
                    Err(e) => e,
                });
            }
            Msg::SkillAdd => return Task::perform(pick_skill_folder(), Msg::SkillPicked),
            Msg::SkillPicked(None) => {}
            Msg::SkillPicked(Some(dir)) => {
                self.skill_note = Some(match sk::add_folder(&self.home, &dir) {
                    Ok(k) => format!("Added \u{201c}{}\u{201d}.", sk::title(&k.name)),
                    Err(e) => e,
                });
            }
            Msg::SkillFolder => {
                let d = sk::own_dir(&self.home);
                let _ = std::fs::create_dir_all(&d);
                open(&d.display().to_string());
            }
            Msg::SkillOffers(on) => {
                let mut next = self.prefs.clone();
                next.skill_offers_off = !on;
                self.commit_prefs(next);
            }
            Msg::SkillWrite => {
                if self.skill_writing.is_some() || self.busy.is_some() {
                    return Task::none();
                }
                let Some(model) = self.model_for(&self.chat) else {
                    self.notice = Some("There's no model yet. Open Settings \u{203a} Models to download one.".into());
                    return Task::none();
                };
                let (home, chat) = (self.home.clone(), self.chat.clone());
                let id = chat.id.clone();
                self.skill_writing = Some(id.clone());
                let work = async move { std::thread::spawn(move || sk::draft(&home, &model, &chat, &AtomicBool::new(false))).join().unwrap_or_else(|_| Err("It couldn't be written down. Try again.".into())) };
                return Task::perform(work, move |d| Msg::SkillWritten(id.clone(), d));
            }
            Msg::SkillWritten(chat, draft) => {
                self.skill_writing = None;
                match draft {
                    Ok(d) => {
                        self.skill_draft = Some((chat.clone(), d));
                        // Straight to it, unless the person has gone on to something else.
                        if self.chat.id == chat && self.chat.skill_offer && self.busy.is_none() && self.sheet == Sheet::None && self.popup == Popup::None && self.voice.is_none() {
                            return self.update(Msg::SkillLook);
                        }
                    }
                    Err(e) => self.notice = Some(e),
                }
            }
            Msg::SkillLook => {
                let Some((chat, d)) = self.skill_draft.clone().filter(|d| d.0 == self.chat.id) else { return Task::none() };
                let open = self.update(Msg::OpenSettingsAt(Tab::Skills));
                self.skill_form = Some(SkillForm { was: None, name: d.name, when: d.when, steps: text_editor::Content::with_text(&d.steps), error: None, from: Some(chat) });
                return open;
            }
            Msg::SkillNotNow => {
                let id = self.chat.id.clone();
                self.skill_answered(&id);
            }
            Msg::PlanNew => {
                self.plan_note = None;
                self.plan_form = Some(PlanForm::new());
            }
            Msg::PlanEdit(id) => {
                self.plan_note = None;
                if let Some(s) = jobs::all(&self.home).into_iter().find(|s| s.id == id) {
                    let kind = if !s.when.date.is_empty() { Repeat::Once } else if s.when.month_day > 0 { Repeat::Month } else { Repeat::Week };
                    self.plan_form = Some(PlanForm { id: s.id, name: s.title, task: text_editor::Content::with_text(&s.task), kind, days: s.when.days, month_day: s.when.month_day.max(1).to_string(), date: s.when.date, time: jobs::clock(s.when.time), error: None });
                }
            }
            Msg::PlanName(v) => if let Some(f) = self.plan_form.as_mut() { f.name = v },
            Msg::PlanTask(a) => if let Some(f) = self.plan_form.as_mut() { f.task.perform(a) },
            Msg::PlanKind(k) => if let Some(f) = self.plan_form.as_mut() { (f.kind, f.error) = (k, None) },
            Msg::PlanDays(d) => if let Some(f) = self.plan_form.as_mut() { (f.days, f.error) = (d, None) },
            Msg::PlanDay(d) => {
                if let Some(f) = self.plan_form.as_mut() {
                    f.error = None;
                    if f.days.contains(&d) { f.days.retain(|x| *x != d) } else { f.days.push(d) }
                    f.days.sort();
                }
            }
            Msg::PlanMonthDay(v) => if let Some(f) = self.plan_form.as_mut() { (f.month_day, f.error) = (v, None) },
            Msg::PlanDate(v) => if let Some(f) = self.plan_form.as_mut() { (f.date, f.error) = (v, None) },
            Msg::PlanTime(v) => if let Some(f) = self.plan_form.as_mut() { (f.time, f.error) = (v, None) },
            Msg::PlanCancel => self.plan_form = None,
            Msg::PlanSave => {
                if let Some(f) = self.plan_form.as_mut() {
                    let task = f.task.text();
                    let name = if f.name.trim().is_empty() { ai::title_for(&task) } else { f.name.trim().to_string() };
                    // A new job must not quietly replace one that's there.
                    if jobs::all(&self.home).iter().any(|s| s.id != f.id && s.title.to_lowercase() == name.to_lowercase()) {
                        f.error = Some(format!("You already have a job called {name}."));
                        return Task::none();
                    }
                    match f.when().and_then(|w| jobs::save(&self.home, &f.id, &f.name, &task, w, "")) {
                        Ok((s, _)) => {
                            let now = discovery_core::util::now_unix();
                            self.plan_note = Some(format!("Saved \u{201c}{}\u{201d}. {}.", s.title, jobs::state(&s, now)));
                            self.plan_form = None;
                        }
                        Err(e) => f.error = Some(e),
                    }
                }
            }
            Msg::PlanOn(id, on) => self.plan_note = jobs::switch(&self.home, &id, on).err(),
            Msg::PlanRemove(id) => self.plan_note = Some(jobs::remove(&self.home, &id).map(|_| "Removed. Its chat is still there.".to_string()).unwrap_or_else(|e| e)),
            Msg::PlanRun(id) => self.plan_note = Some(jobs::run_now(&self.home, &id).map(|_| "Working on it now. The answer goes into its chat, with a notice; you can close Local AI.".to_string()).unwrap_or_else(|e| e)),
            Msg::PrefCheckins(on) => {
                let mut next = self.prefs.clone();
                next.checkins = on && self.account.set_up();
                if !self.commit_prefs(next) { return Task::none(); }
                if !cfg!(test) {
                    td::set_checkins(self.prefs.checkins);
                }
                if self.prefs.checkins {
                    return self.update(Msg::TodayCheck);
                }
            }
            Msg::PrefPhone(on) => {
                let mut next = self.prefs.clone();
                next.phone = on;
                if !self.commit_prefs(next) { return Task::none(); }
                self.phone.error = None;
                if !cfg!(test) {
                    std::thread::spawn(move || phone::set_on(on));
                }
                self.look_at_phone();
                if on && self.phone.state.phones.is_empty() {
                    return self.update(Msg::PhoneLink);
                }
            }
            Msg::PhoneLink => {
                self.phone.error = phone::new_link(&self.home).err().map(|e| e.0);
                self.phone.asked = discovery_core::util::now_unix();
            }
            Msg::PhoneCopy => {
                if let Some(l) = &self.phone.state.link {
                    return iced::clipboard::write(l.address.clone());
                }
            }
            Msg::PhoneUnlink => {
                let _ = phone::drop_link(&self.home);
                (self.phone.state.link, self.phone.code) = (None, None);
            }
            Msg::PhoneRemove(id) => {
                self.phone.error = phone::remove(&self.home, id).err().map(|e| e.0);
                self.phone.state.phones.retain(|p| p.id != id);
            }
            Msg::PhoneServers(t) => self.phone.servers = t,
            Msg::PhoneServersUsual => {
                self.phone.servers.clear();
                return self.update(Msg::PhoneServersSave);
            }
            Msg::PhoneServersSave => match phone::set_servers(&self.home, &self.phone.servers) {
                Ok(l) => {
                    self.phone.error = None;
                    self.phone.servers.clear();
                    self.phone.state.servers = l.clone();
                    self.notice = Some(if l.is_empty() { "SimpleX's own servers are used for phones you link from now on.".into() } else { "Your servers are used for phones you link from now on. A phone that is linked already moves over when you remove it and link it again.".into() });
                }
                Err(e) => self.phone.error = Some(e),
            },
            Msg::TryWords => {
                let me = std::env::current_exe().unwrap_or_else(|_| "local-ai".into());
                match std::process::Command::new(me).args(["--local-ai", "--words"]).spawn() {
                    // Waited for, so it doesn't linger after it closes.
                    Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
                    Err(_) => self.notice = Some("The window couldn't be opened.".into()),
                }
            }
            Msg::PrefBrief(on) => {
                let mut next = self.prefs.clone();
                next.morning_brief = on;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::PlaceText(t) => self.place_text = t,
            Msg::PlaceFind => {
                let name = self.place_text.trim().to_string();
                if name.is_empty() {
                    let mut next = self.prefs.clone();
                    next.place = None;
                    if !self.commit_prefs(next) { return Task::none(); }
                    return Task::none();
                }
                return Task::perform(async move { std::thread::spawn(move || extras::find_place(&name)).join().ok().flatten() }, Msg::PlaceFound);
            }
            Msg::PlaceFound(p) => match p {
                Some(p) => {
                    self.place_text = p.name.clone();
                    let mut next = self.prefs.clone();
                    next.place = Some(p);
                    if !self.commit_prefs(next) { return Task::none(); }
                    self.notice = None;
                }
                None => self.notice = Some("That town wasn't found (or there's no internet). Try its name and country, like \u{201c}Denver, US\u{201d}.".into()),
            },
            Msg::BriefLoaded(b) => {
                if extras::brief_due(&self.prefs) {
                    self.brief = Some(b);
                }
            }
            Msg::BriefClose => {
                self.brief = None;
                extras::brief_seen(&self.home, &mut self.prefs);
            }
            Msg::SettingsTab(t) => {
                self.tab = t;
                self.tool_page = None;
                self.notice = None;
                self.skill_form = None;
                self.skill_note = None;
                if t == Tab::Phone {
                    self.phone.error = None;
                    self.look_at_phone();
                }
                self.plan_form = None;
                self.plan_note = None;
                if t == Tab::Tools {
                    self.folders = discovery_core::ai::Settings::for_user(&self.home);
                    return Task::perform(async { std::thread::spawn(discovery_core::library::books).join().unwrap_or_default() }, Msg::BooksLoaded);
                }
            }
            Msg::CancelTimer(id) => {
                extras::cancel_timer(&self.home, &id);
                return self.update(Msg::TimersChanged);
            }
            Msg::CancelJob(id) => extras::cancel_job(&self.home, &id),
            Msg::RunJobsNow => {
                // In the background, one at a time, so it carries on with Local AI closed (5.127).
                extras::start_jobs();
                self.notice = Some("Working on them now, one at a time. Each answer goes into its chat, with a notice; you can close Local AI.".into());
                self.look_at_helpers();
            }
            Msg::ForgetTaste => extras::forget_taste(&self.home),

            // ------------------------------------------------ the chat list's ⋯ menu
            Msg::HoverChat(id) => self.hover_chat = id,
            Msg::ChatMenu(id) => {
                self.renaming = None;
                self.popup = Popup::None;
                self.chat_menu = match id {
                    Some(id) if self.chat_menu.as_ref().map(|m| m.0 != id).unwrap_or(true) => Some((id, MenuPart::Main)),
                    _ => None,
                };
            }
            Msg::MenuPart(part) => {
                if let Some(m) = &mut self.chat_menu {
                    m.1 = part;
                }
            }
            Msg::RenameStart(id) => {
                let title = self.chats.iter().find(|c| c.id == id).map(|c| c.title.clone()).unwrap_or_default();
                self.chat_menu = None;
                self.renaming = Some((id, title));
                return text_input::focus(text_input::Id::new("rename"));
            }
            Msg::RenameText(t) => {
                if let Some(r) = &mut self.renaming {
                    r.1 = t;
                }
            }
            Msg::RenameDone => {
                if let Some((id, t)) = self.renaming.take() {
                    if let Some(c) = ai::change_chat(&self.home, &id, Some(&t), None, None) {
                        if c.id == self.chat.id {
                            self.chat.title = c.title;
                        }
                    }
                    self.refresh_lists();
                }
            }
            Msg::PinChatId(id) => {
                self.chat_menu = None;
                let pin = !self.chats.iter().find(|c| c.id == id).map(|c| c.pinned).unwrap_or(false);
                if id == self.chat.id {
                    self.chat.pinned = pin;
                }
                ai::change_chat(&self.home, &id, None, None, Some(pin));
                self.refresh_lists();
            }
            Msg::MoveChat(id, project) => {
                self.chat_menu = None;
                if id == self.chat.id {
                    self.chat.project = project.clone();
                }
                ai::change_chat(&self.home, &id, None, Some(&project), None);
                self.refresh_lists();
                let to = self.projects.iter().find(|p| p.id == project).map(|p| p.name.clone());
                self.notice = Some(match to {
                    Some(n) => format!("Moved to {n}. It follows that project's instructions from now on."),
                    None => "Taken out of its project.".into(),
                });
            }
            Msg::ExportChatId(id) => {
                self.chat_menu = None;
                let c = if id == self.chat.id { Some(self.chat.clone()) } else { ai::load_chat(&self.home, &id) };
                if let Some(c) = c {
                    let md = ai::chat_markdown(&c);
                    let name = format!("{}.md", discovery_core::localai_tools::safe_name(&format!("{}.x", if c.title.is_empty() { "Chat" } else { &c.title })).trim_end_matches(".x"));
                    return Task::perform(save_text(name, md), Msg::Exported);
                }
            }
            Msg::DeleteChatId(id) => {
                self.chat_menu = None;
                if id == self.chat.id {
                    if self.busy.is_some() {
                        return Task::none();
                    }
                    ai::delete_chat(&self.home, &id);
                    let p = self.chat.project.clone();
                    self.refresh_lists();
                    self.start_chat(&p);
                } else {
                    ai::delete_chat(&self.home, &id);
                    self.refresh_lists();
                }
                self.drafts.remove(&id);
            }
            // ------------------------------------------------ menus and tools
            Msg::Popup(p) => {
                self.chat_menu = None;
                self.popup = if self.popup == p { Popup::None } else { p };
            }
            Msg::ChatTool(k, on) => {
                self.chat.tools_off.retain(|x| x != k && !(k == "search" && x == "web"));
                if !on {
                    self.chat.tools_off.push(k.to_string());
                }
                // A switch changes no sidebar metadata. Avoid re-reading every
                // chat and project on the UI thread or reordering the sidebar.
                if ai::save_chat(&self.home, &self.chat).is_err() {
                    self.notice = Some("This tool change only applies until you close the chat. Check free space and try again.".into());
                }
            }
            Msg::PrefTool(k, on) => {
                let mut next = self.prefs.clone();
                next.set_tool(k, on);
                if ai::save_prefs(&self.home, &next).is_ok() {
                    self.prefs = next;
                    self.notice = None;
                    if on && matches!(k, "computer" | "terminal") {
                        // The stop key works for both; the pointer setting makes clicks land.
                        let _ = discovery_core::setup::add_shortcut(&self.home, &["Super"], "Escape", "discovery ai stop");
                        if k == "computer" {
                            let _ = pc::steady_pointer(&self.home);
                            if !cfg!(test) && self.sheet == Sheet::Settings {
                                // COSMIC's question comes now, while the person
                                // is setting it up, not in the middle of a job.
                                return see_screen(false);
                            }
                        }
                    }
                } else {
                    self.notice = Some("Couldn’t save the tool setting. It hasn’t changed. Check free space and try again.".into());
                }
            }
            Msg::ToolPage(k) => {
                self.tool_page = k;
                self.notice = None;
                if k == Some("files") {
                    self.folders = discovery_core::ai::Settings::for_user(&self.home);
                    return self.look_at_index();
                }
            }
            Msg::BooksLoaded(b) => self.books = b,
            Msg::IndexStatus(st) => {
                self.index_looking = false;
                self.index = Some(st);
            }
            Msg::IndexStart => {
                let get = !self.index.as_ref().map(|s| s.model).unwrap_or(false);
                if !discovery_core::localai_index::start(&self.home, get) {
                    self.notice = Some("The search couldn't be started. Is Local AI's engine running?".into());
                }
                if let Some(st) = self.index.as_mut() {
                    st.running = true;
                }
            }
            Msg::OnPreset(p) => {
                self.on = OnlineForm { preset: p, ..Default::default() };
                if let Some(x) = online::PRESETS.iter().find(|x| x.0 == p) {
                    self.on.url = x.2.to_string();
                    self.on.name = if p == "other" { String::new() } else { x.1.to_string() };
                }
            }
            Msg::OnKey(k) => self.on.key = k,
            Msg::OnUrl(u) => self.on.url = u,
            Msg::OnName(n) => self.on.name = n,
            Msg::OnFind(f) => self.on.find = f,
            Msg::OnConnect => {
                if self.on.busy || self.on.preset.is_empty() {
                    return Task::none();
                }
                let name = if self.on.name.trim().is_empty() { "That service".to_string() } else { self.on.name.trim().to_string() };
                let id = online::new_id(&self.home, self.on.preset);
                let (h, url, key) = (self.home.clone(), self.on.url.clone(), self.on.key.clone());
                self.on.busy = true;
                self.on.error = None;
                let id2 = id.clone();
                return Task::perform(async move { std::thread::spawn(move || online::connect(&h, &id2, &name, &url, &key)).join().unwrap_or_else(|_| Err("Something went wrong.".into())) }, move |r| Msg::OnOffered(id.clone(), r));
            }
            Msg::OnChange(id) => {
                self.on = OnlineForm { busy: true, ..Default::default() };
                let h = self.home.clone();
                let id2 = id.clone();
                return Task::perform(async move { std::thread::spawn(move || online::offered(&h, &id2)).join().unwrap_or_else(|_| Err("Something went wrong.".into())) }, move |r| Msg::OnOffered(id.clone(), r));
            }
            Msg::OnOffered(id, r) => {
                self.on.busy = false;
                self.online = online::load(&self.home);
                match r {
                    Ok(list) => {
                        let mut ticked: Vec<String> = self.online.services.iter().find(|s| s.id == id).map(|s| s.models.clone()).unwrap_or_default();
                        if ticked.is_empty() {
                            ticked = online::suggested(&id, &list);
                        }
                        self.on.key.clear();
                        self.on.offer = Some((id, list, ticked));
                    }
                    Err(e) => self.on.error = Some(e),
                }
            }
            Msg::OnToggle(m) => {
                if let Some((_, _, t)) = &mut self.on.offer {
                    if let Some(i) = t.iter().position(|x| *x == m) {
                        t.remove(i);
                    } else {
                        t.push(m);
                    }
                }
            }
            Msg::OnSave => {
                if let Some((id, _, t)) = self.on.offer.take() {
                    if let Err(e) = online::set_models(&self.home, &id, t) {
                        self.notice = Some(format!("Couldn't save that: {e}"));
                    }
                    self.on = OnlineForm::default();
                    self.online = online::load(&self.home);
                    return self.load_models();
                }
            }
            Msg::OnCancel => self.on = OnlineForm::default(),
            Msg::OnRemove(id) => {
                let _ = online::remove(&self.home, &id);
                self.online = online::load(&self.home);
                if online::split(&self.chat.model).is_some_and(|x| x.0 == id) {
                    self.chat.model.clear();
                }
                return self.load_models();
            }
            Msg::AskWith(id) => {
                self.popup = Popup::None;
                if self.busy.is_none() && !self.prefs.offline && self.models.iter().any(|m| m.id == id && m.online) && self.can_retry() {
                    if !self.can_ask() { return Task::none(); }
                    self.chat.msgs.pop();
                    self.once = Some(id);
                    return self.ask(false);
                }
            }
            Msg::IndexForget => {
                discovery_core::localai_index::forget(&self.home);
                return self.look_at_index();
            }
            Msg::IndexScans => {
                let _ = std::process::Command::new("pkexec").args(["/usr/bin/discovery", "ai", "scans"]).spawn();
                self.notice = Some("Enter your password to add the reader for scans; it is read at the next update.".into());
            }
            Msg::BookOn(name, on) => {
                let mut next = self.prefs.clone();
                next.books_off.retain(|x| x != &name);
                if !on {
                    next.books_off.push(name);
                }
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::SearchResults(n) => {
                let mut next = self.prefs.clone();
                next.search_results = n;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::SafeSearch(on) => {
                let mut next = self.prefs.clone();
                next.safe_search = on;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::CodeSeconds(n) => {
                let mut next = self.prefs.clone();
                next.code_seconds = n;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::CodeNet(on) => {
                let mut next = self.prefs.clone();
                next.code_net = on;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::Units(f) => {
                let mut next = self.prefs.clone();
                if let Some(p) = &mut next.place {
                    p.fahrenheit = f;
                    if !self.commit_prefs(next) { return Task::none(); }
                }
            }
            Msg::FolderEdit(f, on) => {
                self.folders.set_edit(&f, on);
                self.save_folders();
            }
            Msg::FolderShare(f, on) => {
                self.folders.folders.retain(|x| x != &f);
                if on {
                    self.folders.folders.push(f);
                    self.folders.files = true;
                }
                self.save_folders();
            }
            Msg::FolderPick => return Task::perform(pick_folder(), Msg::FolderPicked),
            Msg::FolderPicked(None) => {}
            Msg::FolderPicked(Some(path)) => {
                // Folders in the home folder are kept by name (Documents/Notes), others in full, as Ground Control does.
                let f = match path.strip_prefix(&self.home).ok().map(|r| r.to_string_lossy().to_string()) {
                    Some(rel) if !rel.is_empty() => rel,
                    Some(_) => {
                        self.notice = Some("Pick a folder inside your home folder, not the whole home folder.".into());
                        return Task::none();
                    }
                    None => path.to_string_lossy().trim_end_matches('/').to_string(),
                };
                if !f.is_empty() && !f.contains("..") {
                    return self.update(Msg::FolderShare(f, true));
                }
            }
            Msg::ModelFilter(k) => self.model_filter = k,
            // ------------------------------------------------ made files
            Msg::AddApp(f) => {
                match extras::add_app(&self.home, Path::new(&f)) {
                    Ok(name) => self.notice = Some(format!("{name} is in your app menu now. Settings \u{203a} General lists your apps.")),
                    Err(e) => self.notice = Some(e),
                }
            }
            Msg::MakeAndroid(f) => {
                if self.android_making.is_none() && self.busy.is_none() {
                    self.android_making = Some(f.clone());
                    let (h, id, page) = (self.home.clone(), self.chat.id.clone(), f.clone());
                    return Task::perform(async move { std::thread::spawn(move || discovery_core::localai_make::app_of(&h, Path::new(&page))).join().unwrap_or_else(|_| Err("The app couldn't be made.".into())) }, move |r| Msg::AndroidMade(id.clone(), f.clone(), r.map(|p| p.display().to_string())));
                }
            }
            Msg::AndroidMade(id, page, made) => {
                self.android_making = None;
                let app = match made {
                    Ok(a) => a,
                    Err(e) => {
                        self.notice = Some(e);
                        return Task::none();
                    }
                };
                let add = |c: &mut Chat| c.msgs.iter_mut().rev().find(|m| m.files.contains(&page)).map(|m| m.add_file(app.clone(), None)).is_some();
                if self.chat.id == id {
                    if add(&mut self.chat) {
                        self.save();
                    }
                } else if let Some(mut c) = ai::load_chat(&self.home, &id) {
                    if add(&mut c) && !c.temporary {
                        let _ = ai::save_chat(&self.home, &c);
                    }
                }
            }
            Msg::RemoveApp(name) => {
                extras::remove_app(&self.home, &name);
                self.notice = Some(format!("{name} was taken out of the app menu."));
            }
            Msg::DownloadFile(f) => {
                let src = PathBuf::from(&f);
                let dir = downloads_dir(&self.home);
                let _ = std::fs::create_dir_all(&dir);
                let name = src.file_name().map(|n| n.to_os_string()).unwrap_or_default();
                let to = discovery_core::localai_tools::unique(&dir.join(name));
                match std::fs::copy(&src, &to) {
                    Ok(_) => {
                        self.saved.insert(f, to.display().to_string());
                    }
                    Err(e) => self.notice = Some(format!("Couldn't put it in Downloads: {e}")),
                }
            }
            Msg::FileSaved(f, Some(to)) => {
                self.saved.insert(f, to);
            }
            Msg::FileSaved(_, None) => {}
            Msg::ShowFile(p) => show_in_folder(&p),
            // ------------------------------------------------ picture models
            Msg::PicQuery(q) => {
                self.pic_query = q;
                self.pic_found.clear();
            }
            Msg::PicLook => {
                let q = self.pic_query.trim().to_string();
                if q.is_empty() {
                    return Task::none();
                }
                if q.contains('/') || q.contains("huggingface") {
                    return self.update(Msg::PicAdd(q));
                }
                self.pic_looking = true;
                return Task::perform(async move { std::thread::spawn(move || addons::search_pictures(&q)).join().unwrap_or_else(|_| Err("The search stopped.".into())) }, Msg::PicFound);
            }
            Msg::PicFound(r) => {
                self.pic_looking = false;
                match r {
                    Ok(v) if v.is_empty() => self.notice = Some("Nothing on Hugging Face by that name. Try other words, or paste a link to the model.".into()),
                    Ok(v) => self.pic_found = v,
                    Err(e) => self.notice = Some(e),
                }
            }
            Msg::PicAdd(link) => {
                self.pic_looking = true;
                return Task::perform(async move { std::thread::spawn(move || addons::look_up_picture(&link)).join().unwrap_or_else(|_| Err("The look-up stopped.".into())) }, Msg::PicAdded);
            }
            Msg::PicAdded(r) => {
                self.pic_looking = false;
                match r {
                    Ok(o) => {
                        self.pic_found.clear();
                        self.pic_query.clear();
                        let had = self.prefs.own_pictures.iter().find(|x| x.key == o.key || x.sha256 == o.sha256).map(|x| x.key.clone());
                        let key = had.clone().unwrap_or_else(|| o.key.clone());
                        if had.is_none() {
                            let mut next = self.prefs.clone();
                            next.own_pictures.push(o);
                            if !self.commit_prefs(next) { return Task::none(); }
                        }
                        return self.update(Msg::PicGet(key));
                    }
                    Err(e) => self.notice = Some(e),
                }
            }
            Msg::PicGet(key) => {
                if self.addon.is_some() {
                    return Task::none();
                }
                let Some(m) = addons::all_picture_models(&self.home).into_iter().find(|m| m.key == key) else { return Task::none() };
                self.addon_model = Some(key);
                let a = addons::pictures_for(&m);
                let stop = Arc::new(AtomicBool::new(false));
                self.addon = Some(("pictures", 0, a.bytes(), stop.clone()));
                self.notice = None;
                let h = self.home.clone();
                let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                std::thread::spawn(move || {
                    let tx2 = tx.clone();
                    let r = addons::install(&h, &a, &stop, &mut |d, t| {
                        let _ = tx2.unbounded_send(AddonEvent::Progress(d, t));
                    });
                    let _ = tx.unbounded_send(AddonEvent::Done(r.err()));
                });
                return Task::run(rx, Msg::AddonEvent);
            }
            Msg::PicFull(on) => {
                let mut next = self.prefs.clone();
                next.picture_full_size = on;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::PicUse(key) => {
                let mut next = self.prefs.clone();
                next.picture_model = key;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::PicRemove(key) => {
                addons::remove_picture_model(&self.home, &key);
                // That wrote prefs itself (the model in use, models added).
                self.prefs = ai::load_prefs(&self.home);
            }
            Msg::TextSize(z) => {
                // NAN: a step bigger; -1: a step smaller (from the keys); else that size.
                let z = if z.is_nan() { self.prefs.text_scale + 0.1 } else if z < 0.0 { self.prefs.text_scale - 0.1 } else { z };
                let mut next = self.prefs.clone();
                next.text_scale = (z.clamp(0.8, 1.6) * 10.0).round() / 10.0;
                if !self.commit_prefs(next) { return Task::none(); }
            }
        }
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        let win = iced::event::listen_with(|e, _, _| match e {
            iced::Event::Window(window::Event::Resized(s)) => Some(Msg::Resized(s)),
            iced::Event::Window(window::Event::FileDropped(p)) => Some(Msg::Dropped(p)),
            iced::Event::Window(window::Event::Focused) => Some(Msg::Focus(true)),
            iced::Event::Window(window::Event::Unfocused) => Some(Msg::Focus(false)),
            iced::Event::Window(window::Event::CloseRequested) => Some(Msg::CloseRequested),
            // Dictation pastes with Shift + Insert, which iced's one-line boxes take but ignore.
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Insert), modifiers, .. }) if modifiers.shift() && !modifiers.command() => Some(Msg::ShiftInsert),
            _ => None,
        });
        let keys = keyboard::on_key_press(|k, m| match k.as_ref() {
            keyboard::Key::Character("n") if m.command() && m.shift() => Some(Msg::TempChat),
            keyboard::Key::Character("n") if m.command() => Some(Msg::NewChat),
            keyboard::Key::Character("k") if m.command() => Some(Msg::Sheet(Sheet::Search)),
            keyboard::Key::Character(",") if m.command() => Some(Msg::Sheet(Sheet::Settings)),
            keyboard::Key::Character("b") if m.command() => Some(Msg::ToggleSide),
            keyboard::Key::Character("=") | keyboard::Key::Character("+") if m.command() => Some(Msg::TextSize(f32::NAN)),
            keyboard::Key::Character("-") if m.command() => Some(Msg::TextSize(-1.0)),
            keyboard::Key::Character("0") if m.command() => Some(Msg::TextSize(1.0)),
            keyboard::Key::Character("v") if m.command() && !m.shift() => Some(Msg::PasteImage),
            keyboard::Key::Named(keyboard::key::Named::Escape) => Some(Msg::Escape),
            _ => None,
        });
        // A second start of Local AI only leaves this file and quits; this window answers it.
        let timer_file = ai::data_dir(&self.home).join("timers.json");
        let jobs_file = ai::data_dir(&self.home).join("jobs.json");
        let raise = Subscription::run_with_id(
            "raise",
            iced::stream::channel(1, move |mut out| async move {
                use iced::futures::{SinkExt, StreamExt};
                let (mut tx, mut rx) = iced::futures::channel::mpsc::channel::<Msg>(2);
                let timer_file = timer_file.clone();
                let jobs_file = jobs_file.clone();
                std::thread::spawn(move || {
                    use std::os::unix::fs::MetadataExt;
                    let (mut seen, mut jobs_seen) = (None, None);
                    loop {
                        std::thread::sleep(std::time::Duration::from_millis(600));
                        if tx.is_closed() { break; }
                        if raise_file().exists() { let _ = tx.try_send(Msg::Raise); }
                        let stamp_of = |f: &Path| std::fs::metadata(f).ok().map(|m| (m.ino(), m.mtime(), m.mtime_nsec()));
                        let jobs_now = stamp_of(&jobs_file);
                        if jobs_seen != Some(jobs_now) && (jobs_seen.is_none() || tx.try_send(Msg::JobsChanged).is_ok()) {
                            jobs_seen = Some(jobs_now);
                        }
                        let stamp = stamp_of(&timer_file);
                        if seen != Some(stamp) && tx.try_send(Msg::TimersChanged).is_ok() {
                            seen = Some(stamp);
                        }
                    }
                });
                while let Some(msg) = rx.next().await {
                    if out.send(msg).await.is_err() { break; }
                }
            }),
        );
        // A second hand for timers, the stopwatch and voice mode.
        let busy_clock = extras::clock_needed(&self.timers, discovery_core::util::now_unix()) || self.voice.is_some() || self.notice.is_some() || self.busy.is_some() || self.waiting_for_models() || self.on_phone_page() || (self.tool_page == Some("files") && self.index.as_ref().is_some_and(|s| s.running)) || self.helpers.iter().any(|j| !j.done);
        let tick = if busy_clock {
            Subscription::run_with_id(
                "tick",
                iced::stream::channel(1, move |mut out| async move {
                    use iced::futures::{SinkExt, StreamExt};
                    let (mut tx, mut rx) = iced::futures::channel::mpsc::channel::<()>(1);
                    std::thread::spawn(move || loop {
                        std::thread::sleep(std::time::Duration::from_millis(1000));
                        match tx.try_send(()) {
                            Err(e) if e.is_disconnected() => break,
                            _ => {}
                        }
                    });
                    while rx.next().await.is_some() {
                        let _ = out.send(Msg::Tick).await;
                    }
                }),
            )
        } else {
            Subscription::none()
        };
        // The time and the sound of a recording, a few times a second.
        let recording = if self.recording.is_some() {
            Subscription::run_with_id(
                "recording",
                iced::stream::channel(1, move |mut out| async move {
                    use iced::futures::{SinkExt, StreamExt};
                    let (mut tx, mut rx) = iced::futures::channel::mpsc::channel::<()>(1);
                    std::thread::spawn(move || loop {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        if tx.try_send(()).is_err_and(|e| e.is_disconnected()) {
                            break;
                        }
                    });
                    while rx.next().await.is_some() {
                        let _ = out.send(Msg::RecordTick).await;
                    }
                }),
            )
        } else {
            Subscription::none()
        };
        Subscription::batch([win, keys, raise, tick, recording])
    }

    // ------------------------------------------------------------ the window

    pub fn view(&self) -> Element<'_, Msg> {
        if self.sheet == Sheet::Settings {
            return self.settings_page();
        }
        let main = self.main_view();
        let body: Element<Msg> = if self.side_open && !self.narrow() {
            row![self.side_view(), main].into()
        } else {
            main
        };
        let mut layers = stack![crate::fx::backdrop(), container(body).width(Length::Fill).height(Length::Fill)];
        if self.side_open && self.narrow() {
            layers = layers.push(opaque(mouse_area(container(Space::new(Length::Fill, Length::Fill)).style(|_: &Theme| container::Style { background: Some(alpha(VOID, 0.6).into()), ..Default::default() })).on_press(Msg::ToggleSide)));
            layers = layers.push(row![self.side_view(), Space::with_width(Length::Fill)]);
        }
        if self.popup != Popup::None && self.sheet == Sheet::None {
            let shade = if self.narrow() { alpha(VOID, 0.55) } else { Color::TRANSPARENT };
            layers = layers.push(opaque(mouse_area(container(Space::new(Length::Fill, Length::Fill)).style(move |_: &Theme| container::Style { background: Some(shade.into()), ..Default::default() })).on_press(Msg::Popup(Popup::None))));
            layers = layers.push(self.popup_view());
        }
        if self.sheet != Sheet::None {
            layers = layers.push(opaque(
                mouse_area(container(Space::new(Length::Fill, Length::Fill)).style(|_: &Theme| container::Style { background: Some(alpha(VOID, 0.65).into()), ..Default::default() })).on_press(Msg::Sheet(Sheet::None)),
            ));
            layers = layers.push(container(opaque(self.sheet_view())).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill).padding(16));
        }
        layers.into()
    }

    fn side_view(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(2).padding(12).width(272);
        // The panel button hides the list again (5.91: was an X, which read as "close").
        c = c.push(row![icon_btn(Icon::Sidebar, Msg::ToggleSide, false), text("Local AI").font(BOLD).size(17), Space::with_width(Length::Fill), icon_btn(Icon::Edit, Msg::NewChat, false)].spacing(8).align_y(Alignment::Center).padding([2, 0]));
        c = c.push(Space::with_height(6));
        c = c.push(side_btn(Icon::Plus, "New chat", false, Msg::NewChat));
        c = c.push(side_btn(Icon::Shield, "Private chat", self.chat.temporary, Msg::TempChat));
        c = c.push(side_btn(Icon::Search, "Search chats", false, Msg::Sheet(Sheet::Search)));
        let waiting = self.today.waiting();
        let today_words = if waiting > 0 { format!("Today \u{00b7} {waiting}") } else { "Today".to_string() };
        c = c.push(side_btn(Icon::Sun, &today_words, self.sheet == Sheet::Today, Msg::Sheet(Sheet::Today)));
        let header = c;
        let mut c = Column::new().spacing(2);
        c = c.push(label("Projects"));
        for p in &self.projects {
            let on = self.in_project.as_deref() == Some(p.id.as_str()) || (self.chat.project == p.id && !self.chat.msgs.is_empty());
            let dot = container(Space::new(10, 10)).style(tile(dots()[p.color as usize % 6], 3.0));
            c = c.push(button(row![dot, text(p.name.clone()).size(14.5)].spacing(12).align_y(Alignment::Center)).width(Length::Fill).padding([10, 10]).style(side_style(on)).on_press(Msg::OpenProject(p.id.clone())));
        }
        c = c.push(side_btn(Icon::Folder, "New project", false, Msg::NewProject));
        // Keep the Chats label outside the projects viewport.
        let mut list = Column::new().spacing(2);
        for ch in self.chats.iter().take(200) {
            list = list.push(self.chat_row(ch));
        }
        if self.chats.is_empty() {
            list = list.push(text("Your chats will be here.").size(13.5).color(MUTED));
        }
        let projects = scrollable(c).height(Length::Fill).style(style::scroll);
        let c = column![header, container(projects).padding([0, 12]).height(Length::FillPortion(2)), container(label("Chats")).padding([0, 12])];
        let lower = column![scrollable(list).height(Length::Fill).style(style::scroll), side_btn(Icon::Settings, "Settings", false, Msg::Sheet(Sheet::Settings))].spacing(4);
        container(c.push(container(lower).padding([0, 12]).height(Length::FillPortion(3))).height(Length::Fill))
            .width(272)
            .height(Length::Fill)
            .style(|_: &Theme| container::Style { background: Some(style::SIDEBAR.into()), border: Border { color: EDGE, width: 1.0, radius: 0.0.into() }, ..Default::default() })
            .into()
    }

    /// One chat in the list: its name, a ⋯ button on the one pointed at
    /// (always on a narrow window), and the menu under it when open.
    fn chat_row<'a>(&'a self, ch: &'a ChatInfo) -> Element<'a, Msg> {
        let on = ch.id == self.chat.id;
        let menu = self.chat_menu.as_ref().filter(|m| m.0 == ch.id).map(|m| m.1);
        if let Some((id, t)) = &self.renaming {
            if *id == ch.id {
                return text_input("Chat name", t).id(text_input::Id::new("rename")).on_input(Msg::RenameText).on_submit(Msg::RenameDone).padding([8, 10]).size(14).style(style::input).into();
            }
        }
        let mut r = Row::new().spacing(8).align_y(Alignment::Center);
        if ch.pinned {
            r = r.push(ic(Icon::Pin, 13.0, MUTED));
        }
        if let Some(p) = self.projects.iter().find(|p| p.id == ch.project) {
            r = r.push(container(Space::new(8, 8)).style(tile(dots()[p.color as usize % 6], 2.5)));
        }
        r = r.push(text(if ch.title.is_empty() { "Chat".to_string() } else { ch.title.clone() }).size(14).color(if on { TEXT } else { TEXT2 }).wrapping(text::Wrapping::None));
        let show_more = on || menu.is_some() || self.narrow() || self.hover_chat.as_deref() == Some(ch.id.as_str());
        let more: Element<Msg> = if show_more {
            button(ic(Icon::More, 16.0, if menu.is_some() { TEXT } else { MUTED })).padding([6, 6]).style(move |_: &Theme, s| button::Style { background: Some(if menu.is_some() || matches!(s, button::Status::Hovered) { RAISED.into() } else { Color::TRANSPARENT.into() }), text_color: TEXT, border: border::rounded(999), shadow: Shadow::default() }).on_press(Msg::ChatMenu(Some(ch.id.clone()))).into()
        } else {
            Space::new(28, 28).into()
        };
        let hovered = self.hover_chat.as_deref() == Some(ch.id.as_str());
        let line = container(row![button(r).width(Length::Fill).padding([9, 10]).style(bare).on_press(Msg::OpenChat(ch.id.clone())), more].spacing(0).align_y(Alignment::Center).padding(Padding { top: 0.0, bottom: 0.0, left: 0.0, right: 4.0 }))
            .style(move |_: &Theme| container::Style { background: Some(if on || menu.is_some() { CARD.into() } else if hovered { alpha(CARD, 0.7).into() } else { Color::TRANSPARENT.into() }), border: border::rounded(style::R_BTN), ..Default::default() });
        let line = mouse_area(line).on_enter(Msg::HoverChat(Some(ch.id.clone()))).on_exit(Msg::HoverChat(None));
        let Some(part) = menu else { return line.into() };
        let item = |i: Icon, t: &str, color: Color, m: Msg| -> Element<'a, Msg> { button(row![ic(i, 15.0, color), text(t.to_string()).size(14).color(color)].spacing(10).align_y(Alignment::Center)).width(Length::Fill).padding([8, 10]).style(side_style(false)).on_press(m).into() };
        let id = ch.id.clone();
        let mut m = Column::new().spacing(1);
        match part {
            MenuPart::Main => {
                m = m.push(item(Icon::Edit, "Rename", TEXT2, Msg::RenameStart(id.clone())));
                m = m.push(item(Icon::Pin, if ch.pinned { "Unpin" } else { "Pin" }, TEXT2, Msg::PinChatId(id.clone())));
                m = m.push(button(row![ic(Icon::Folder, 15.0, TEXT2), text("Move to project").size(14).color(TEXT2), Space::with_width(Length::Fill), ic(Icon::ChevronRight, 14.0, MUTED)].spacing(10).align_y(Alignment::Center)).width(Length::Fill).padding([8, 10]).style(side_style(false)).on_press(Msg::MenuPart(MenuPart::Move)));
                m = m.push(item(Icon::Download, "Export as Markdown", TEXT2, Msg::ExportChatId(id.clone())));
                m = m.push(divider());
                m = m.push(item(Icon::Trash, "Delete", RED, Msg::MenuPart(MenuPart::Delete)));
            }
            MenuPart::Move => {
                m = m.push(button(row![text("\u{2039}").size(18).color(MUTED), text("Move to project").size(14).color(TEXT2)].spacing(10).align_y(Alignment::Center)).width(Length::Fill).padding([6, 10]).style(side_style(false)).on_press(Msg::MenuPart(MenuPart::Main)));
                for p in &self.projects {
                    let here = p.id == ch.project;
                    let dot = container(Space::new(10, 10)).style(tile(dots()[p.color as usize % 6], 3.0));
                    let mut r = row![dot, text(p.name.clone()).size(14).color(TEXT2)].spacing(10).align_y(Alignment::Center);
                    if here {
                        r = r.push(Space::with_width(Length::Fill)).push(ic(Icon::Check, 14.0, soft()));
                    }
                    m = m.push(button(r).width(Length::Fill).padding([8, 10]).style(side_style(false)).on_press(Msg::MoveChat(id.clone(), p.id.clone())));
                }
                if self.projects.is_empty() {
                    m = m.push(container(text("No projects yet. Make one with New project.").size(13).color(MUTED)).padding([6, 10]));
                }
                if !ch.project.is_empty() {
                    m = m.push(item(Icon::Close, "Out of its project", TEXT2, Msg::MoveChat(id.clone(), String::new())));
                }
            }
            MenuPart::Delete => {
                m = m.push(container(text("Delete this chat? It can't be brought back.").size(13.5).color(TEXT2)).padding([6, 10]));
                m = m.push(row![
                    button(text("Delete").size(13.5).font(BOLD).color(VOID)).padding([7, 14]).style(|_: &Theme, s| button::Style { background: Some(if matches!(s, button::Status::Hovered) { alpha(RED, 0.85).into() } else { RED.into() }), text_color: VOID, border: border::rounded(9), shadow: Shadow::default() }).on_press(Msg::DeleteChatId(id.clone())),
                    button(text("Keep it").size(13.5)).padding([7, 12]).style(style::plain).on_press(Msg::ChatMenu(None)),
                ]
                .spacing(6)
                .padding([2, 10]));
            }
        }
        let card = container(m).padding(5).width(Length::Fill).style(|_: &Theme| container::Style { background: Some(style::LIFT.into()), border: Border { color: Color::TRANSPARENT, width: 0.0, radius: style::R_S.into() }, shadow: style::SHADOW_FLOAT, ..Default::default() });
        column![line, container(card).padding(Padding { top: 2.0, bottom: 6.0, left: 8.0, right: 0.0 })].into()
    }

    fn top_bar(&self) -> Element<'_, Msg> {
        let mut r = Row::new().spacing(6).align_y(Alignment::Center).padding([8, 12]);
        if !self.side_open || self.narrow() {
            r = r.push(icon_btn(Icon::Sidebar, Msg::ToggleSide, false));
        }
        if self.models.is_empty() {
            r = r.push(text(if self.loaded { "No models yet" } else { "Looking for models\u{2026}" }).size(14.5).color(MUTED));
        } else {
            // Just a mark and the name (5.91): what each model is for is in the menu.
            let (mark, color, name) = if self.auto() {
                (Icon::Ai, soft(), "Auto".to_string())
            } else {
                match self.model() {
                    Some(m) if m.online => (Icon::Globe, AMBER, m.label()),
                    Some(m) => (Icon::Box, soft(), m.label()),
                    None => (Icon::Box, soft(), "Choose model".into()),
                }
            };
            let tag = container(ic(mark, 13.0, color)).width(24).height(24).center_x(24).center_y(24).style(tile(alpha(color, 0.14), 7.0));
            r = r.push(button(row![tag, text(name).font(BOLD).size(15).wrapping(text::Wrapping::None), ic(Icon::ChevronDown, 14.0, MUTED)].spacing(8).align_y(Alignment::Center)).padding([7, 10]).style(pop_btn(self.popup == Popup::Model)).on_press(Msg::Popup(Popup::Model)));
            if self.auto() || self.model().map(|m| m.think).unwrap_or(false) {
                r = r.push(button(row![text(EFFORTS[self.chat.effort.min(2) as usize]).size(14.5).color(TEXT2), ic(Icon::ChevronDown, 14.0, MUTED)].spacing(6).align_y(Alignment::Center)).padding([9, 10]).style(pop_btn(self.popup == Popup::Effort)).on_press(Msg::Popup(Popup::Effort)));
            }
        }
        r = r.push(Space::with_width(Length::Fill));
        // Online or not, at a glance.
        let online = !self.auto() && self.model().map(|m| m.online).unwrap_or(false);
        let (words, color) = if online { ("Online", AMBER) } else if !self.auto() && self.model().is_none() { ("No selection", MUTED) } else { ("On this computer", GREEN) };
        let dot = container(Space::new(8, 8)).style(tile(color, 4.0));
        if self.narrow() {
            r = r.push(container(dot).padding([5, 4]));
        } else {
            r = r.push(container(row![dot, text(words).size(13).color(TEXT2)].spacing(7).align_y(Alignment::Center)).padding([5, 10]).style(|_: &Theme| container::Style { background: Some(FAINT.into()), border: border::rounded(style::R_BTN), ..Default::default() }));
        }
        if self.chat.temporary {
            r = r.push(text("Private").size(13).color(AMBER));
        }
        let n = self.tools_on();
        let count = container(text(n.to_string()).size(12).font(BOLD).color(VOID)).padding([0, 7]).style(tile(soft(), style::R_BTN));
        let mut tb = Row::new().spacing(7).align_y(Alignment::Center).push(ic(Icon::Sliders, 16.0, TEXT2));
        if !self.narrow() {
            tb = tb.push(text("Tools").size(14).color(TEXT2));
        }
        r = r.push(button(tb.push(count)).padding([8, 11]).style(pop_btn(self.popup == Popup::Tools)).on_press(Msg::Popup(Popup::Tools)));
        r.into()
    }

    /// How many tools this chat can use right now.
    fn tools_on(&self) -> usize {
        discovery_core::localai_tools::SWITCHES.iter().filter(|(k, _, _)| self.tool_state(k).0).count()
    }

    /// A tool in this chat: (on, why it can't be switched on here).
    fn tool_state(&self, k: &str) -> (bool, Option<&'static str>) {
        if !self.prefs.tool_on(k) {
            return (false, Some("Off in Settings"));
        }
        if self.prefs.offline && matches!(k, "search" | "weather") {
            return (false, Some("Paused while Offline only is on"));
        }
        if k == "notes" && discovery_core::localai_obsidian::shared(&self.home).is_empty() {
            return (false, Some("Share your Obsidian vault in Settings \u{203a} Tools \u{203a} Obsidian notes"));
        }
        if k == "pictures" && !addons::ready(&self.home, "pictures") {
            return (false, Some("Get a picture model in Settings \u{203a} Pictures"));
        }
        (!self.chat.tools_off.iter().any(|x| x == k || (k == "search" && x == "web")), None)
    }

    /// The menus that open from the top bar: models, effort and tools.
    fn popup_view(&self) -> Element<'_, Msg> {
        let row_btn = |sel: bool, name: Element<'static, Msg>, what: String, m: Msg| -> Element<'static, Msg> {
            let check: Element<Msg> = if sel { ic(Icon::Check, 15.0, soft()) } else { Space::new(15, 15).into() };
            button(row![container(check).padding(Padding { top: 3.0, ..Padding::ZERO }), column![name, text(what).size(12.5).color(MUTED)].spacing(2).width(Length::Fill)].spacing(10))
                .width(Length::Fill)
                .padding([8, 10])
                .style(move |_: &Theme, s| button::Style { background: Some(if sel { alpha(soft(), 0.08).into() } else if matches!(s, button::Status::Hovered) { CARD.into() } else { Color::TRANSPARENT.into() }), text_color: TEXT, border: border::rounded(style::R_BTN), shadow: Shadow::default() })
                .on_press(m)
                .into()
        };
        let head = |t: &str| -> Element<'static, Msg> { container(text(t.to_uppercase()).size(11.5).color(MUTED)).padding(Padding { top: 10.0, bottom: 4.0, left: 10.0, right: 10.0 }).into() };
        let tag = |t: &str, c: Color| -> Element<'static, Msg> { container(text(t.to_string()).size(11).font(BOLD).color(c)).padding([1, 7]).style(tile(alpha(c, 0.14), style::R_BTN)).into() };
        let mut c = Column::new().spacing(1);
        let width = match self.popup {
            Popup::Model => {
                let locals: Vec<&Model> = self.models.iter().filter(|m| !m.online).collect();
                if locals.len() >= 2 {
                    c = c.push(head("Let Local AI choose"));
                    c = c.push(row_btn(self.auto(), text("Auto").font(BOLD).size(14.5).into(), "Quick questions go to the quick model, hard ones to the most capable".into(), Msg::PickModel(Pick { id: "auto".into(), label: "Auto".into() })));
                }
                let cur = if self.auto() { String::new() } else { self.model().map(|m| m.id.clone()).unwrap_or_default() };
                let line = |m: &Model| -> Element<'static, Msg> {
                    let mut n = Row::new().spacing(6).align_y(Alignment::Center).push(text(m.label()).font(BOLD).size(14.5));
                    if m.online {
                        n = n.push(tag("Online", AMBER));
                    }
                    if m.think {
                        n = n.push(tag("Thinks", a2()));
                    }
                    if m.vision {
                        n = n.push(tag("Sees pictures", TEAL));
                    }
                    n.wrap().into()
                };
                if !locals.is_empty() {
                    c = c.push(head("On this computer"));
                    for m in &locals {
                        let mut what = if m.bytes > 0 { format!("{} \u{00b7} {}", m.about(), gb(m.bytes)) } else { m.about() };
                        if self.too_big(m) {
                            what.push_str(" \u{00b7} May not fit in this computer's memory");
                        } else if m.bytes >= ai::BIG_BRAIN {
                            what.push_str(" \u{00b7} Big brain: slow, for hard questions");
                        }
                        c = c.push(row_btn(cur == m.id, line(m), what, Msg::PickModel(Pick { id: m.id.clone(), label: m.label() })));
                    }
                }
                let online: Vec<&Model> = self.models.iter().filter(|m| m.online).collect();
                if !online.is_empty() {
                    c = c.push(head("Online \u{00b7} uses your own keys"));
                    for m in online {
                        c = c.push(row_btn(cur == m.id, line(m), m.about(), Msg::PickModel(Pick { id: m.id.clone(), label: m.label() })));
                    }
                }
                c = c.push(divider());
                c = c.push(button(text("Get or remove models\u{2026}").size(14).color(soft())).width(Length::Fill).padding([9, 10]).style(side_style(false)).on_press(Msg::Sheet(Sheet::Models)));
                380.0
            }
            Popup::Effort => {
                const WHAT: [&str; 3] = ["Answers straight away, without thinking first", "Thinks briefly when it helps. Right for most things", "Works it through before answering. Slower, more careful"];
                for (i, e) in EFFORTS.iter().enumerate() {
                    c = c.push(row_btn(self.chat.effort.min(2) as usize == i, text(*e).font(BOLD).size(14.5).into(), WHAT[i].into(), Msg::PickEffort(e)));
                }
                310.0
            }
            Popup::Tools => {
                c = c.push(column![text("TOOLS FOR THIS CHAT").size(11.5).color(MUTED), text("All on unless you switch one off here").size(12.5).color(MUTED)].spacing(2).padding(Padding { top: 10.0, bottom: 4.0, left: 10.0, right: 10.0 }));
                for (k, name, what) in discovery_core::localai_tools::SWITCHES {
                    let (on, why) = self.tool_state(k);
                    let tg = toggler(on).style(style::switch);
                    let tg = if why.is_none() { tg.on_toggle(move |v| Msg::ChatTool(k, v)) } else { tg };
                    let tile_ = container(ic(tool_icon(k), 15.0, soft())).width(30).height(30).center_x(30).center_y(30).style(tile(RAISED, 8.0));
                    c = c.push(container(row![tile_, column![text(name).size(14.5).color(if why.is_some() { MUTED } else { TEXT }), text(why.unwrap_or(what)).size(12.5).color(MUTED)].spacing(1).width(Length::Fill), tg].spacing(12).align_y(Alignment::Center)).padding([4, 10]));
                }
                c = c.push(divider());
                let tile_ = container(ic(Icon::Shield, 15.0, AMBER)).width(30).height(30).center_x(30).center_y(30).style(tile(RAISED, 8.0));
                c = c.push(container(row![tile_, column![text("Offline only").size(14.5), text("Nothing leaves this computer: web search, weather and online models pause").size(12.5).color(MUTED)].spacing(1).width(Length::Fill), toggler(self.prefs.offline).on_toggle(Msg::PrefOffline).style(style::switch)].spacing(12).align_y(Alignment::Center)).padding([6, 10]));
                c = c.push(button(text("Choose library books, folders and more\u{2026}").size(14).color(soft())).width(Length::Fill).padding([9, 10]).style(side_style(false)).on_press(Msg::OpenSettingsAt(Tab::Tools)));
                360.0
            }
            Popup::AskOther => {
                c = c.push(column![text("ASK ANOTHER MODEL").size(11.5).color(MUTED), text("Asks your last question again. This chat goes over the internet to the one you pick.").size(12.5).color(MUTED)].spacing(2).padding(Padding { top: 10.0, bottom: 4.0, left: 10.0, right: 10.0 }));
                for m in self.models.iter().filter(|m| m.online) {
                    c = c.push(row_btn(false, text(m.label()).font(BOLD).size(14.5).into(), m.about(), Msg::AskWith(m.id.clone())));
                }
                c = c.push(divider());
                c = c.push(button(text("Add ChatGPT, DeepSeek and others\u{2026}").size(14).color(soft())).width(Length::Fill).padding([9, 10]).style(side_style(false)).on_press(Msg::OpenSettingsAt(Tab::Models)));
                360.0
            }
            Popup::ConfirmOnline => {
                if let Some(p) = &self.online_choice {
                    c = c.push(heading("Switch to an online model?"))
                        .push(text(format!("Sending a message to {} can share this conversation and attachments over the internet.", p.label)).size(14))
                        .push(row![small_btn("Cancel", Msg::Popup(Popup::None)), small_btn("Use online model", Msg::ConfirmOnline(self.chat.id.clone(), p.id.clone()))].spacing(8)).spacing(12).padding(12);
                }
                380.0
            }
            Popup::None => 0.0,
        };
        let panel = container(scrollable(c).height(Length::Shrink).style(style::scroll)).padding(6).max_height(if self.narrow() { 560.0 } else { 600.0 }).style(|_: &Theme| container::Style { background: Some(style::LIFT.into()), border: Border { color: Color::TRANSPARENT, width: 0.0, radius: style::R_S.into() }, shadow: style::SHADOW_FLOAT, ..Default::default() });
        if self.narrow() {
            // A sheet from the bottom on a narrow window.
            return container(opaque(panel.width(Length::Fill))).width(Length::Fill).height(Length::Fill).align_bottom(Length::Fill).padding(8).into();
        }
        let side = if self.side_open { 272.0 } else { 0.0 };
        let left = match self.popup {
            Popup::Model | Popup::ConfirmOnline | Popup::AskOther => side + 12.0,
            Popup::Effort => side + 12.0 + 74.0 + self.model_name_len() as f32 * 8.6,
            _ => 0.0,
        };
        let panel = opaque(panel.width(width));
        if self.popup == Popup::Tools {
            container(panel).width(Length::Fill).align_right(Length::Fill).padding(Padding { top: 56.0, right: 12.0, bottom: 12.0, left: 0.0 }).into()
        } else {
            container(panel).width(Length::Fill).padding(Padding { top: 56.0, left, bottom: 12.0, right: 0.0 }).into()
        }
    }

    fn model_name_len(&self) -> usize {
        if self.auto() {
            4
        } else {
            self.model().map(|m| m.label().chars().count()).unwrap_or(4)
        }
    }

    fn main_view(&self) -> Element<'_, Msg> {
        let mut c = Column::new().width(Length::Fill).height(Length::Fill);
        c = c.push(self.top_bar());
        c = c.push(container(Space::new(Length::Fill, 1)).style(|_: &Theme| container::Style { background: Some(FAINT.into()), ..Default::default() }));
        let body: Element<Msg> = if self.chat.msgs.is_empty() { self.empty_view() } else { self.messages_view() };
        c = c.push(container(body).height(Length::Fill));
        if !self.follow_reply && !self.chat.msgs.is_empty() {
            c = c.push(container(small_btn("Jump to latest", Msg::JumpLatest)).center_x(Length::Fill));
        }
        if let Some(n) = &self.notice {
            // A small note that goes by itself (5.91: was an orange line).
            let toast = container(row![text(n.clone()).size(14).color(TEXT), button(ic(Icon::Close, 14.0, MUTED)).padding(4).style(bare).on_press(Msg::Note(String::new()))].spacing(10).align_y(Alignment::Center))
                .padding([8, 12])
                .max_width(640)
                .style(|_: &Theme| container::Style { background: Some(style::LIFT.into()), border: Border { color: Color::TRANSPARENT, width: 0.0, radius: style::R_S.into() }, shadow: style::SHADOW_FLOAT, ..Default::default() });
            c = c.push(container(toast).width(Length::Fill).center_x(Length::Fill).padding([4, 14]));
        }
        if let Some(t) = self.timers_row() {
            c = c.push(container(t).width(Length::Fill).center_x(Length::Fill));
        }
        if let Some(b) = self.recording_bar() {
            c = c.push(b);
        }
        c = c.push(self.composer());
        c.into()
    }

    fn empty_view(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(10).align_x(Alignment::Center).max_width(560);
        if let Some(p) = self.in_project.as_ref().and_then(|id| self.projects.iter().find(|p| &p.id == id)) {
            c = c.push(container(Space::new(16, 16)).style(tile(dots()[p.color as usize % 6], 4.0)));
            c = c.push(text(p.name.clone()).font(style::DISPLAY).size(30));
            let n = ai::project_files(&self.home, &p.id).len();
            c = c.push(text(format!("Chats here follow this project's instructions{}.", if n > 0 { format!(" and can read its {n} file{}", if n == 1 { "" } else { "s" }) } else { String::new() })).size(15).color(TEXT2).center().width(Length::Fill));
            let mut chips = Row::new().spacing(8).push(chip("Instructions and files", Msg::Sheet(Sheet::Project(p.id.clone()))));
            for ch in self.chats.iter().filter(|c| c.project == p.id).take(4) {
                chips = chips.push(chip(&ch.title, Msg::OpenChat(ch.id.clone())));
            }
            c = c.push(chips.wrap());
        } else if self.loaded && self.models.is_empty() {
            c = c.push(text("No models yet").font(style::DISPLAY).size(30));
            c = c.push(text(if ai::ollama_up() { "Download one to start chatting. It stays on this computer." } else { "Local AI is still starting up. If this stays, restart the computer." }).size(15).color(TEXT2).center().width(Length::Fill));
            c = c.push(button(text("Get a model").font(BOLD)).padding([11, 20]).style(style::primary).on_press(Msg::Sheet(Sheet::Models)));
        } else {
            if !self.chat.temporary {
                if let Some(b) = self.brief_card() {
                    c = c.push(b).push(Space::with_height(10));
                }
            }
            c = c.push(text(if self.chat.temporary { "A private chat" } else { "What can I help with?" }).font(style::DISPLAY).size(30));
            let words = if self.chat.temporary {
                "Nothing here is saved or remembered, and it's gone when you leave it.".to_string()
            } else if self.auto() {
                "Auto picks the quick model for quick questions and the most capable one for hard ones, all on this computer.".to_string()
            } else {
                match self.model() {
                    Some(m) if m.online => format!("Answers come from {} over the internet.", m.label()),
                    Some(m) => format!("Answers come from {} on this computer.", m.label()),
                    None => String::new(),
                }
            };
            c = c.push(text(words).size(15).color(TEXT2).center().width(Length::Fill));
        }
        container(c).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill).padding(20).into()
    }

    fn messages_view(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(18).padding(Padding { top: 16.0, bottom: 20.0, left: 18.0, right: 18.0 }).max_width(820);
        let n = self.chat.msgs.len();
        // Measure wrapped rows once. Keep exact space for distant messages so
        // scrolling and text selection near the viewport remain stable.
        let mut top = 16.0;
        let mut heights = self.row_heights.borrow_mut();
        heights.resize(n, 0.0);
        let total = heights.iter().sum::<f32>() + n.saturating_sub(1) as f32 * 18.0 + 36.0;
        let bottom = if self.follow_reply { total } else { self.chat_offset + self.window_height };
        for (i, m) in self.chat.msgs.iter().enumerate() {
            let h = heights[i];
            let editing = self.editing.as_ref().is_some_and(|(index, _)| *index == i);
            if n > 24 && !editing && i + 2 < n && outside_chat(top, h, bottom, self.window_height) {
                c = c.push(Space::new(Length::Fill, h));
            } else {
                let row = if m.user { self.user_view(i, m) } else { self.answer_view(i, m, i + 1 == n) };
                if n > 24 {
                    let marker: Element<'_, Msg> = Element::new(RowMeasure(i, &self.row_heights));
                    c = c.push(stack![row, marker]);
                } else {
                    c = c.push(row);
                }
            }
            top += h + 18.0;
        }
        drop(heights);
        if let Some(h) = self.helpers_card() {
            c = c.push(h);
        }
        if let Some(p) = self.plan_card() {
            c = c.push(p);
        }
        if let Some(p) = self.computer_card() {
            c = c.push(p);
        }
        if let Some(p) = self.offer_card() {
            c = c.push(p);
        }
        if let Some(p) = self.skill_card() {
            c = c.push(p);
        }
        scrollable(container(c).width(Length::Fill).center_x(Length::Fill)).id(scrollable::Id::new("chat")).height(Length::Fill).style(style::scroll)
            .on_scroll(|v| {
                let y = v.absolute_offset().y;
                Msg::ChatScrolled(y, v.content_bounds().height - v.bounds().height - y)
            }).into()
    }

    fn user_view<'a>(&'a self, i: usize, m: &'a Turn) -> Element<'a, Msg> {
        if let Some((e, t)) = &self.editing {
            if *e == i {
                return column![
                    text_input("Your message", t).id(text_input::Id::new("edit")).on_input(Msg::EditText).on_submit(Msg::EditSend).padding(12).size(15.5).style(style::input),
                    row![Space::with_width(Length::Fill), small_btn("Cancel", Msg::EditCancel), button(text("Send").font(BOLD).size(14)).padding([8, 16]).style(style::primary).on_press(Msg::EditSend)].spacing(8)
                ]
                .spacing(8)
                .into();
            }
        }
        let mut b = Column::new().spacing(8);
        for a in &m.attachments {
            if sound::is_sound(Path::new(&a.path)) {
                // To listen back to it.
                b = b.push(button(row![ic(Icon::Speaker, 16.0, soft()), text(a.name.clone()).size(13.5).color(TEXT2)].spacing(8).align_y(Alignment::Center)).padding(0).style(bare).on_press(Msg::OpenFile(a.path.clone())));
                continue;
            }
            b = b.push(row![ic(if a.image { Icon::Palette } else { Icon::File }, 16.0, soft()), text(a.name.clone()).size(13.5).color(TEXT2)].spacing(8).align_y(Alignment::Center));
        }
        if !m.text.is_empty() {
            match self.md.get(i) {
                Some(items) if !items.is_empty() => b = b.push(md_view(items, i, self.copied)),
                _ => b = b.push(sel_rich::rich::<markdown::Url, Msg>(vec![iced::advanced::text::Span::new(m.text.clone())]).size(15.5)),
            }
        }
        let bubble = container(b).padding([10, 14]).max_width(560).style(|_: &Theme| container::Style { background: Some(CARD.into()), border: Border { radius: border::Radius { top_left: 16.0, top_right: 16.0, bottom_right: 4.0, bottom_left: 16.0 }, ..Default::default() }, ..Default::default() });
        let acts = row![Space::with_width(Length::Fill), tiny_btn(if self.copied == Some(i) { "Copied" } else { "Copy" }, Some(Msg::CopyTurn(i))), tiny_btn("Edit", self.busy.is_none().then_some(Msg::EditStart(i)))].spacing(2);
        column![row![Space::with_width(Length::Fill), bubble], acts].spacing(2).into()
    }

    fn answer_view<'a>(&'a self, i: usize, m: &'a Turn, last: bool) -> Element<'a, Msg> {
        let mut c = Column::new().spacing(8);
        let busy_here = last && self.busy.is_some();
        if !m.thinking.is_empty() {
            let open = self.think_open.contains(&i);
            let head = button(row![ic(Icon::Ai, 14.0, a3()), text(if busy_here && m.text.is_empty() { "Thinking\u{2026}" } else if open { "Hide thinking" } else { "Show thinking" }).size(13.5).color(a3())].spacing(6).align_y(Alignment::Center)).padding([4, 0]).style(bare).on_press(Msg::ThinkToggle(i));
            c = c.push(head);
            if open {
                c = c.push(container(text(m.thinking.trim().to_string()).size(13.5).color(MUTED)).padding([6, 12]).style(|_: &Theme| container::Style { border: Border { color: alpha(a3(), 0.4), width: 1.0, radius: 8.0.into() }, ..Default::default() }));
            }
        }
        // What it used, as one quiet line each; a made file shows as its card below instead.
        for t in m.tools.iter().filter(|t| !(matches!(t.name.as_str(), "save_file" | "edit_file") && !m.files.is_empty())) {
            c = c.push(row![ic(Icon::Check, 13.0, TEAL), text(t.words.clone()).size(13).color(MUTED)].spacing(7).align_y(Alignment::Center));
        }
        if let Some(items) = self.md.get(i) {
            if !items.is_empty() {
                c = c.push(md_view(items, i, self.copied));
            }
        }
        if busy_here && !self.status.is_empty() {
            let drawing = ["draw", "picture"].iter().any(|w| self.status.to_lowercase().contains(w));
            c = c.push(row![ic(if drawing { Icon::Image } else { Icon::Ai }, 15.0, a2()), text(self.status.clone()).size(14).color(a2())].spacing(8).align_y(Alignment::Center));
        } else if busy_here && m.text.is_empty() && m.thinking.is_empty() {
            c = c.push(text(if m.tools.is_empty() { "\u{2026}" } else { "Working\u{2026}" }).size(15).color(MUTED));
        }
        for f in &m.files {
            c = c.push(self.file_card(f));
        }
        if !m.sources.is_empty() {
            let mut cards = Row::new().spacing(6);
            for src in &m.sources {
                cards = cards.push(self.source_card(src));
            }
            c = c.push(column![text("From your files").size(12.5).color(MUTED), cards.wrap()].spacing(5));
        }
        if !m.error.is_empty() {
            c = c.push(text(m.error.clone()).size(14).color(RED));
        }
        if m.stopped {
            c = c.push(text("Stopped.").size(13).color(MUTED));
        }
        // Notes on a recording: what was promised can go on the Today list.
        let recording = !busy_here && i > 0 && self.chat.msgs[i - 1].attachments.iter().any(|a| sound::is_sound(Path::new(&a.path)));
        let todos = if recording { sound::to_dos(&m.text).len() } else { 0 };
        if todos > 0 {
            c = c.push(if self.todos_added.contains(&(self.chat.id.clone(), i)) {
                Element::from(row![ic(Icon::Check, 14.0, GREEN), text("On your Today list").size(13).color(GREEN)].spacing(6).align_y(Alignment::Center))
            } else {
                small_btn(&if todos == 1 { "Add the to-do to Today".to_string() } else { format!("Add {todos} to-dos to Today") }, Msg::TodosToToday(i)).into()
            });
        }
        if !busy_here {
            let mut acts = Row::new().spacing(2);
            if !m.text.trim().is_empty() {
                acts = acts.push(tiny_btn(if self.copied == Some(i) { "Copied" } else { "Copy" }, Some(Msg::CopyTurn(i))));
            }
            if last {
                if self.can_retry() {
                    acts = acts.push(tiny_btn("Try again", Some(Msg::Retry)));
                }
                if self.can_retry() && !self.prefs.offline && self.models.iter().any(|m| m.online) {
                    acts = acts.push(tiny_btn("Ask another model", Some(Msg::Popup(Popup::AskOther))));
                }
                if self.cut_short || m.stopped {
                    acts = acts.push(tiny_btn("Continue", Some(Msg::Continue)));
                }
            }
            if !m.text.is_empty() && !self.chat.temporary {
                acts = acts.push(thumb(Icon::ThumbUp, m.liked == Some(true), Msg::Rate(i, Some(true))));
                acts = acts.push(thumb(Icon::ThumbDown, m.liked == Some(false), Msg::Rate(i, Some(false))));
            }
            if !m.by.is_empty() {
                acts = acts.push(Space::with_width(Length::Fill)).push(text(m.by.clone()).size(12.5).color(alpha(MUTED, 0.8)));
            }
            c = c.push(acts.align_y(Alignment::Center));
        }
        c.into()
    }

    /// This chat's helpers and wrap-up, from the jobs list (a small file).
    fn look_at_helpers(&mut self) {
        let id = self.chat.id.clone();
        self.helpers = if id.is_empty() { Vec::new() } else { extras::jobs(&self.home).into_iter().filter(|j| j.parent == id).collect() };
        if !self.plan_running {
            self.plan = act::pending(&self.home, &id);
        }
        if !self.computer_running {
            self.computer = pc::waiting(&self.home, &id);
        }
    }

    fn helpers_wrap_waiting(&self) -> bool {
        self.helpers.iter().any(|j| !j.done) || (self.helpers.iter().any(|j| !j.wrap) && !self.helpers.iter().any(|j| j.wrap))
    }

    /// The offer to keep a skill was answered in this chat.
    fn skill_answered(&mut self, chat: &str) {
        self.skill_draft.take_if(|d| d.0 == chat);
        if self.chat.id == chat {
            sk::offer_answered(&mut self.chat);
            self.save();
        } else if let Some(mut c) = ai::load_chat(&self.home, chat) {
            sk::offer_answered(&mut c);
            let _ = ai::save_chat(&self.home, &c);
        }
    }

    /// After a hard job (5.151): keep how it was done as a skill? Nothing is
    /// written until the person asks, and nothing saved until they press Save.
    fn skill_card(&self) -> Option<Element<'_, Msg>> {
        if !self.chat.skill_offer || self.prefs.skill_offers_off || self.busy.is_some() || self.plan.is_some() || self.computer.is_some() {
            return None;
        }
        let writing = self.skill_writing.as_deref() == Some(self.chat.id.as_str());
        let ready = self.skill_draft.as_ref().is_some_and(|d| d.0 == self.chat.id);
        let mut col = Column::new().spacing(8);
        col = col.push(text("Remember how this was done?").font(BOLD).size(15));
        col = col.push(text(if ready { "The steps are written down. Look them over; they're kept only when you press Save." } else { "Local AI writes the steps down as a skill, so next time goes quicker. You see them first, and nothing is saved without your OK." }).size(13).color(MUTED));
        let go = if ready {
            button(text("Look it over").font(BOLD).size(14)).padding([8, 18]).style(style::primary).on_press(Msg::SkillLook)
        } else {
            button(text(if writing { "Writing it down\u{2026}" } else { "Write it down" }).font(BOLD).size(14)).padding([8, 18]).style(style::primary).on_press_maybe((self.skill_writing.is_none()).then_some(Msg::SkillWrite))
        };
        col = col.push(row![Space::with_width(Length::Fill), tiny_btn("Not now", (!writing).then_some(Msg::SkillNotNow)), go].spacing(8).align_y(Alignment::Center));
        Some(container(col).padding([14, 18]).max_width(620).style(|_: &Theme| container::Style { background: Some(style::card_glass()), border: Border { color: style::ice_edge(0.35), width: 1.0, radius: style::R_S.into() }, shadow: style::SHADOW_CARD, ..Default::default() }).into())
    }

    /// The helper threads this chat handed out: name, where each stands, Open.
    /// A plan waiting for one OK (5.131): its steps in plain words, Do it and Not now.
    fn plan_card(&self) -> Option<Element<'_, Msg>> {
        let p = self.plan.as_ref()?;
        if self.busy.is_some() {
            return None;
        }
        let mut col = Column::new().spacing(8);
        col = col.push(text(if p.summary.is_empty() { "The plan".to_string() } else { p.summary.clone() }).font(BOLD).size(15));
        col = col.push(text(format!("{} step{}, done only when you press Do it:", p.steps.len(), if p.steps.len() == 1 { "" } else { "s" })).size(13).color(MUTED));
        for (i, s) in p.steps.iter().enumerate() {
            col = col.push(row![text(format!("{}.", i + 1)).size(14).color(MUTED).width(22), text(act::words(s)).size(14).width(Length::Fill)].spacing(6));
            if s.action == "send_email" {
                col = col.push(container(text(s.text.clone()).size(13).color(TEXT2)).padding([6, 10]).width(Length::Fill).style(|_: &Theme| container::Style { background: Some(alpha(VOID, 0.25).into()), border: border::rounded(8), ..Default::default() }));
            }
        }
        let go = button(text(if self.plan_running { "Doing it\u{2026}" } else { "Do it" }).font(BOLD).size(14)).padding([8, 18]).style(style::primary).on_press_maybe((!self.plan_running).then_some(Msg::PlanDo));
        col = col.push(row![Space::with_width(Length::Fill), tiny_btn("Not now", (!self.plan_running).then_some(Msg::PlanSkip)), go].spacing(8).align_y(Alignment::Center));
        Some(container(col).padding([14, 18]).max_width(620).style(|_: &Theme| container::Style { background: Some(style::card_glass()), border: Border { color: style::ice_edge(0.35), width: 1.0, radius: style::R_S.into() }, shadow: style::SHADOW_CARD, ..Default::default() }).into())
    }

    /// A computer job waiting for the person: to start (outside text was
    /// read in this chat) or before a step that can't be undone.
    fn computer_card(&self) -> Option<Element<'_, Msg>> {
        let s = self.computer.as_ref()?;
        if self.busy.is_some() {
            return None;
        }
        let mut col = Column::new().spacing(8);
        col = col.push(text(s.task.clone()).font(BOLD).size(15));
        if s.paused {
            col = col.push(text("Paused, because you took the mouse or called this window up. Go ahead carries on from where things are now.").size(13).color(MUTED));
        } else if s.to_start {
            col = col.push(text("Local AI wants to use your computer for this. Something from a web page, mail or file was read in this chat, so it waits for you to start it.").size(13).color(MUTED));
        } else if let Some(st) = &s.waiting {
            if !s.done.is_empty() {
                col = col.push(text(format!("Done so far: {}", s.done.join(" \u{00b7} "))).size(13).color(MUTED));
            }
            col = col.push(text(if self.prefs.check_every_step { "Next:" } else { "Next, and it may not be possible to undo:" }).size(13).color(MUTED));
            col = col.push(container(text(pc::words(st)).size(14)).padding([6, 10]).width(Length::Fill).style(|_: &Theme| container::Style { background: Some(alpha(VOID, 0.25).into()), border: border::rounded(8), ..Default::default() }));
        }
        let busy = self.computer_running;
        let go = button(text(if busy { "Working\u{2026}" } else { "Go ahead" }).font(BOLD).size(14)).padding([8, 18]).style(style::primary).on_press_maybe((!busy).then_some(Msg::Computer(true)));
        let hint = text("Super + Escape stops it any time").size(12.5).color(MUTED);
        col = col.push(row![hint, Space::with_width(Length::Fill), tiny_btn("Stop", (!busy).then_some(Msg::Computer(false))), go].spacing(8).align_y(Alignment::Center));
        Some(container(col).padding([14, 18]).max_width(620).style(|_: &Theme| container::Style { background: Some(style::card_glass()), border: Border { color: style::ice_edge(0.35), width: 1.0, radius: style::R_S.into() }, shadow: style::SHADOW_CARD, ..Default::default() }).into())
    }

    /// Take the window away while Local AI works on the screen (so it sees the
    /// person's apps, not itself), and bring it back afterwards. It is closed
    /// and opened, not minimized: under Wayland no window can un-minimize
    /// itself, so the card that waits for an OK stayed out of sight (5.156).
    fn step_aside(&mut self, away: bool) -> Task<Msg> {
        if away == self.stepped_aside {
            return Task::none();
        }
        self.stepped_aside = away;
        if away {
            self.focused = false;
            // The core takes its first look once the window has really gone.
            window::get_oldest().and_then(window::close).chain(Task::done(Msg::WindowGone))
        } else {
            self.focused = true;
            self.follow_reply = true;
            // The new window starts at the top, which isn't scrolling up.
            self.chat_offset = 0.0;
            Task::batch([open_window(self.size), self.follow_end()])
        }
    }

    /// A card waits after a job on the screen: a notice as well, in case
    /// something full screen covers the window.
    fn tell_card(&self) {
        if let Some(s) = &self.computer {
            self.tell(if s.paused { "Local AI paused" } else { "Local AI needs your OK" }, &s.waiting.as_ref().filter(|_| !s.paused).map(pc::words).unwrap_or_else(|| s.task.clone()));
        }
    }

    /// Asked for something in an app while using the computer is off.
    fn offer_card(&self) -> Option<Element<'_, Msg>> {
        if !self.offer_computer || self.busy.is_some() || self.prefs.computer {
            return None;
        }
        let on = button(text("Turn it on").font(BOLD).size(14)).padding([8, 18]).style(style::primary).on_press(Msg::ComputerOn);
        let col = column![
            text("Let Local AI use the computer?").font(BOLD).size(15),
            text("It looks at your screen and clicks and types in your apps when you ask. It checks with you before anything that can't be undone.").size(13).color(MUTED),
            row![Space::with_width(Length::Fill), on],
        ].spacing(8);
        Some(container(col).padding([14, 18]).max_width(620).style(|_: &Theme| container::Style { background: Some(style::card_glass()), border: Border { color: style::ice_edge(0.35), width: 1.0, radius: style::R_S.into() }, shadow: style::SHADOW_CARD, ..Default::default() }).into())
    }

    fn helpers_card(&self) -> Option<Element<'_, Msg>> {
        let mine: Vec<&extras::Job> = self.helpers.iter().filter(|j| !j.wrap).collect();
        if mine.is_empty() {
            return None;
        }
        let mut col = Column::new().spacing(6);
        let left = mine.iter().filter(|j| !j.done).count();
        let head = if left == 0 { "Helpers \u{00b7} all done".to_string() } else { format!("Helpers \u{00b7} {left} still to do, one at a time") };
        let mut top = row![text(head).size(13).color(MUTED), Space::with_width(Length::Fill)].align_y(Alignment::Center);
        if mine.iter().any(|j| !j.done && j.started == 0) && !mine.iter().any(|j| !j.done && j.started > 0) {
            top = top.push(small_btn("Start now", Msg::RunJobsNow));
        }
        col = col.push(top);
        for j in mine {
            let state = extras::job_state(j);
            let color = match state { "Done" => GREEN, "Working" => a2(), "Didn't finish" => AMBER, _ => MUTED };
            let dot = container(Space::new(8, 8)).style(tile(color, 4.0));
            let open = button(text("Open").size(13).color(soft())).padding([3, 8]).style(bare).on_press(Msg::OpenChat(j.chat.clone()));
            col = col.push(row![dot, text(j.title.clone()).size(14).width(Length::Fill), text(state).size(12.5).color(color), open].spacing(10).align_y(Alignment::Center));
        }
        Some(container(col).padding([10, 14]).max_width(540).style(|_: &Theme| container::Style { background: Some(style::card_glass()), border: border::rounded(style::R_S), shadow: style::SHADOW_CARD, ..Default::default() }).into())
    }

    /// Look up the meaning search's state off the window's thread (it asks the engine).
    fn look_at_index(&mut self) -> Task<Msg> {
        self.index_looking = true;
        let h = self.home.clone();
        Task::perform(async move { std::thread::spawn(move || discovery_core::localai_index::status(&h)).join().unwrap_or_default() }, Msg::IndexStatus)
    }

    /// The person's own files an answer came from (5.122): name, page, Open.
    fn source_card<'a>(&'a self, src: &'a ai::Source) -> Element<'a, Msg> {
        let path = Path::new(&src.path);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let place = path.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let under = if src.page > 0 { format!("Page {} \u{00b7} {place}", src.page) } else { place };
        let body = column![text(name).font(BOLD).size(13.5), text(under).size(12.5).color(MUTED)].spacing(1);
        button(row![ic(Icon::Folder, 15.0, soft()), body].spacing(9).align_y(Alignment::Center))
            .padding([7, 12])
            .style(style::plain)
            .on_press(Msg::OpenFile(src.path.clone()))
            .into()
    }

    /// A file it made, like Claude's (5.91): what it is, Open first, then
    /// Download (straight into Downloads) or Save as, and where it went.
    fn file_card<'a>(&'a self, f: &'a str) -> Element<'a, Msg> {
        let path = Path::new(f);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let kind = match ext.as_str() {
            "html" | "htm" => "App or web page",
            "md" => "Markdown",
            "csv" => "Spreadsheet (CSV)",
            "xlsx" | "ods" => "Spreadsheet",
            "docx" | "odt" => "Document",
            "pptx" | "odp" => "Slide deck",
            "apk" => "Android app",
            "pdf" => "PDF",
            "txt" => "Text",
            "svg" => "Drawing",
            "json" => "Data",
            "png" | "jpg" | "jpeg" | "webp" => "Picture",
            "mp3" | "ogg" | "m4a" | "wav" | "flac" => "Sound",
            "py" | "rs" | "js" | "sh" | "css" => "Code",
            _ => "File",
        };
        let size = std::fs::metadata(path).map(|m| m.len()).map(|n| if n < 1_000_000 { format!("{} KB", (n + 999) / 1000) } else { format!("{:.1} MB", n as f64 / 1e6) }).unwrap_or_default();
        let saved = self.saved.get(f);
        let open_btn = button(row![ic(Icon::External, 15.0, VOID), text("Open").size(14).font(BOLD).color(VOID)].spacing(7).align_y(Alignment::Center)).padding([8, 14]).style(style::primary).on_press(Msg::OpenFile(f.to_string()));
        let dl = button(row![ic(if saved.is_some() { Icon::Check } else { Icon::Download }, 15.0, TEXT), text(if saved.is_some() { "Downloaded" } else { "Download" }).size(14)].spacing(7).align_y(Alignment::Center)).padding([8, 14]).style(style::plain).on_press(Msg::DownloadFile(f.to_string()));
        let save_as = button(text("Save as\u{2026}").size(14).color(TEXT2)).padding([8, 12]).style(bare).on_press(Msg::SaveFileAs(f.to_string()));
        let mut col = Column::new().spacing(10);
        if ai::is_image(path) {
            col = col.push(container(image(f.to_string()).content_fit(iced::ContentFit::Contain)).max_width(520).max_height(520));
        } else {
            let badge = container(text(ext.to_uppercase().chars().take(4).collect::<String>()).size(11.5).font(BOLD).color(soft())).width(46).height(46).center_x(46).center_y(46).style(tile(alpha(soft(), 0.12), 10.0));
            col = col.push(row![badge, column![text(name).font(BOLD).size(15), text(format!("{kind} \u{00b7} {size}")).size(13).color(MUTED)].spacing(2)].spacing(12).align_y(Alignment::Center));
        }
        let mut buttons = row![open_btn, dl, save_as].spacing(6).align_y(Alignment::Center);
        if ext == "html" || ext == "htm" {
            buttons = buttons.push(if extras::is_app(&self.home, path) {
                Element::from(row![ic(Icon::Check, 14.0, GREEN), text("In your apps").size(13).color(GREEN)].spacing(6).align_y(Alignment::Center))
            } else {
                button(text("Add to apps").size(14).color(TEXT2)).padding([8, 12]).style(bare).on_press(Msg::AddApp(f.to_string())).into()
            });
            // An app already made from this very page is right below it.
            let when = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
            if self.android_making.as_deref() == Some(f) {
                buttons = buttons.push(container(text("Making the app\u{2026}").size(14).color(MUTED)).padding([8, 12]));
            } else if when(&path.with_extension("apk")).is_none_or(|a| when(path).is_some_and(|p| p > a)) {
                buttons = buttons.push(button(text("Make Android app").size(14).color(TEXT2)).padding([8, 12]).style(bare).on_press_maybe(self.busy.is_none().then(|| Msg::MakeAndroid(f.to_string()))));
            }
        }
        col = col.push(buttons.wrap());
        if let Some(to) = saved {
            let place = Path::new(to).parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            col = col.push(row![ic(Icon::Check, 14.0, GREEN), text(format!("In {place}")).size(13).color(GREEN), button(text("Show in folder").size(13).color(soft())).padding([2, 4]).style(bare).on_press(Msg::ShowFile(to.clone()))].spacing(6).align_y(Alignment::Center));
        }
        container(col).padding([12, 14]).max_width(640).style(|_: &Theme| container::Style { background: Some(style::card_glass()), border: border::rounded(style::R_S), shadow: style::SHADOW_CARD, ..Default::default() }).into()
    }

    /// Voice mode: a disc that grows with the sound (no glow, Duskfall 2.0), what it is doing, and End.
    fn voice_panel(&self) -> Element<'_, Msg> {
        let phase = self.voice.as_ref().map(|v| v.phase).unwrap_or(Phase::Listening);
        let (words, color) = match phase {
            Phase::Listening => ("Listening", soft()),
            Phase::Hearing => ("Got it\u{2026}", a2()),
            Phase::Thinking => ("Thinking\u{2026}", a3()),
            Phase::Speaking => ("Speaking \u{00b7} talk any time to cut in", TEAL),
        };
        let grow = if phase == Phase::Listening { self.level } else { 0.25 };
        let size = 46.0 + 30.0 * grow.clamp(0.0, 1.0);
        let orb = container(container(ic(Icon::Waves, 22.0, VOID)).width(size).height(size).center_x(size).center_y(size).style(move |_: &Theme| container::Style { background: Some(color.into()), border: border::rounded(999), ..Default::default() }))
            .width(84)
            .height(84)
            .center_x(84)
            .center_y(84);
        let end = button(text("End").font(BOLD).size(14)).padding([9, 18]).style(style::plain).on_press(Msg::VoiceMode);
        let body = row![orb, column![text(words).size(16).font(BOLD), text("Voice mode: just talk. It answers when you stop.").size(13).color(MUTED)].spacing(3).width(Length::Fill), end].spacing(16).align_y(Alignment::Center);
        container(container(body).padding([10, 16]).max_width(820).style(|_: &Theme| container::Style { background: Some(style::card_glass()), border: border::rounded(style::R_S), shadow: style::SHADOW_CARD, ..Default::default() }))
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding(Padding { top: 4.0, bottom: 14.0, left: 14.0, right: 14.0 })
            .into()
    }

    /// Running timers and the stopwatch, as little chips over the box.
    fn timers_row(&self) -> Option<Element<'_, Msg>> {
        let ts = &self.timers;
        let mut r = Row::new().spacing(6);
        let mut any = false;
        for t in ts {
            let words = if t.id == "stopwatch" {
                format!("Stopwatch {}", extras::mmss(t.banked + if t.started > 0 { self.now - t.started } else { 0 }))
            } else if t.ends > self.now {
                format!("{} {}", t.label, extras::mmss(t.ends - self.now))
            } else {
                format!("{}: done", t.label)
            };
            any = true;
            r = r.push(button(row![ic(Icon::Clock, 14.0, AMBER), text(words).size(13), ic(Icon::Close, 11.0, MUTED)].spacing(6).align_y(Alignment::Center)).padding([5, 10]).style(chip_style).on_press(Msg::CancelTimer(t.id.clone())));
        }
        any.then(|| container(r.wrap()).width(Length::Fill).max_width(820).padding([0, 18]).into())
    }

    /// The morning brief: the day, the weather, what finished overnight.
    fn brief_card(&self) -> Option<Element<'_, Msg>> {
        let b = self.brief.as_ref()?;
        let mut c = Column::new().spacing(6);
        c = c.push(row![ic(Icon::Sun, 20.0, AMBER), text(format!("{}. It's {}.", b.hello, b.day)).font(BOLD).size(16).width(Length::Fill), icon_btn(Icon::Close, Msg::BriefClose, false)].spacing(10).align_y(Alignment::Center));
        if let Some(w) = &b.weather {
            c = c.push(text(format!("{}: {} now.", w.place, w.now)).size(14.5).color(TEXT2));
            for d in &w.days {
                c = c.push(text(d.clone()).size(13.5).color(MUTED));
            }
        } else if self.prefs.place.is_none() {
            c = c.push(text("Set your town in Settings \u{203a} General to see the weather here.").size(13.5).color(MUTED));
        }
        for (task, chat) in &b.done {
            c = c.push(button(row![ic(Icon::Clock, 14.0, TEAL), text(format!("Done overnight: {task}")).size(13.5).color(TEAL)].spacing(6).align_y(Alignment::Center)).padding([4, 0]).style(bare).on_press(Msg::OpenChat(chat.clone())));
        }
        for (title, chat) in &b.ready {
            c = c.push(button(row![ic(Icon::Clock, 14.0, TEAL), text(format!("Ready: {title}")).size(13.5).color(TEAL)].spacing(6).align_y(Alignment::Center)).padding([4, 0]).style(bare).on_press(Msg::OpenChat(chat.clone())));
        }
        for t in &b.timers {
            c = c.push(text(format!("Timer running: {t}")).size(13.5).color(MUTED));
        }
        for e in &b.events {
            c = c.push(text(e.clone()).size(13.5).color(TEXT2));
        }
        if b.today > 0 {
            c = c.push(button(row![ic(Icon::Check, 14.0, soft()), text(format!("{} thing{} on your Today list", b.today, if b.today == 1 { "" } else { "s" })).size(13.5).color(soft())].spacing(6).align_y(Alignment::Center)).padding([4, 0]).style(bare).on_press(Msg::Sheet(Sheet::Today)));
        }
        Some(container(c).padding([14, 20]).max_width(560).style(|_: &Theme| container::Style { background: Some(CARD.into()), border: Border { color: alpha(AMBER, 0.35), width: 1.0, radius: style::R_S.into() }, ..Default::default() }).into())
    }

    /// What is being recorded, for how long, and that it is heard.
    fn recording_bar(&self) -> Option<Element<'_, Msg>> {
        let body: Element<Msg> = if let Some(r) = &self.recording {
            let dot = container(Space::new(10, 10)).style(tile(RED, 5.0));
            // Its notes are a chat of their own, whatever answers this one.
            let notes_by = self.recording_model();
            let loud = (r.level() * 2.0).clamp(0.04, 1.0);
            let bar = container(container(Space::new(56.0 * loud, 6)).style(tile(soft(), 3.0))).width(56).style(tile(FAINT, 3.0));
            let head = row![dot, text(format!("Recording {}", sound::clock(r.secs()))).font(BOLD).size(15), bar].spacing(10).align_y(Alignment::Center);
            let (words, color) = match (&self.recording_trouble, sound::leaves(self.models.iter().find(|m| m.id == notes_by))) {
                (Some(t), _) => (t.clone(), AMBER),
                (None, Some(w)) => (w, MUTED),
                (None, None) => ("Your microphone and what this computer plays. It all stays on this computer.".to_string(), MUTED),
            };
            let acts = if self.recording_sure {
                row![text("Throw it away?").size(13.5).color(TEXT2), small_btn("Keep recording", Msg::RecordKeep), small_btn("Throw away", Msg::RecordDrop)]
            } else {
                row![tiny_btn("Discard", Some(Msg::RecordDrop)), button(text("Finish").font(BOLD).size(14)).padding([8, 18]).style(style::primary).on_press(Msg::RecordFinish)]
            };
            let said = column![head, text(words).size(13).color(color)].spacing(3);
            let acts = acts.spacing(8).align_y(Alignment::Center);
            if self.width < 640.0 {
                column![said, acts].spacing(8).into()
            } else {
                row![said.width(Length::Fill), acts].spacing(14).align_y(Alignment::Center).into()
            }
        } else if self.recording_kept || self.recorded.is_some() {
            text(if self.recording_kept { "Putting the recording together\u{2026}" } else { "The recording is kept. Its notes come after this answer." }).size(14).color(TEXT2).into()
        } else {
            return None;
        };
        let card = container(body).padding([10, 16]).width(Length::Fill).max_width(820).style(|_: &Theme| container::Style { background: Some(style::card_glass()), border: border::rounded(style::R_S), shadow: style::SHADOW_CARD, ..Default::default() });
        Some(container(card).width(Length::Fill).center_x(Length::Fill).padding(Padding { top: 4.0, bottom: 4.0, left: 14.0, right: 14.0 }).into())
    }

    fn composer(&self) -> Element<'_, Msg> {
        if self.voice.as_ref().map(|v| v.live).unwrap_or(false) {
            return self.voice_panel();
        }
        let mut c = Column::new().spacing(6);
        let copying = self.copying == Some(self.attachment_epoch) || !self.copy_queue.is_empty();
        if copying || self.copying_project { c = c.push(text("Adding files…").size(13).color(MUTED)); }
        if !self.pending.is_empty() {
            let mut r = Row::new().spacing(6);
            for (i, a) in self.pending.iter().enumerate() {
                r = r.push(button(row![ic(if a.image { Icon::Palette } else { Icon::File }, 14.0, soft()), text(a.name.clone()).size(13), ic(Icon::Close, 12.0, MUTED)].spacing(6).align_y(Alignment::Center)).padding([5, 10]).style(chip_style).on_press(Msg::Unattach(i)));
            }
            c = c.push(r.wrap());
            // What can be done with it, until something is typed.
            if self.draft.text().trim().is_empty() && self.busy.is_none() && !copying && self.pending.iter().any(|a| !a.image) {
                let heard = self.pending.iter().any(|a| sound::is_sound(Path::new(&a.path)));
                let (words, ask) = if heard { ("Write notes", sound::SUM_UP) } else { ("Sum it up", "Sum this up") };
                c = c.push(button(text(words).size(13)).padding([5, 10]).style(chip_style).on_press(Msg::SendThis(ask)));
            }
        }
        let editor = text_editor(&self.draft)
            .placeholder(if self.pending.iter().any(|a| sound::is_sound(Path::new(&a.path))) {
                "Ask about it, or send it as it is for notes"
            } else if self.chat.msgs.is_empty() {
                "Ask anything"
            } else {
                "Reply"
            })
            .on_action(Msg::Draft)
            .size(16)
            .padding(6)
            .height(Length::Shrink)
            .key_binding(composer_keys)
            .style(|_: &Theme, _| text_editor::Style { background: Background::Color(Color::TRANSPARENT), border: Border::default(), icon: TEXT2, placeholder: style::FAINT_TEXT, value: TEXT, selection: alpha(soft(), 0.35) });
        // Typed right away, also when the window comes back with a card (5.156).
        // A sheet or a menu has the keyboard while it is open; it comes back here after.
        let typing = self.sheet == Sheet::None && self.popup == Popup::None && self.chat_menu.is_none() && self.renaming.is_none() && self.editing.is_none();
        c = c.push(container(crate::fx::keyboard(editor, typing.then_some(1))).max_height(200));
        let mut r = Row::new().spacing(4).align_y(Alignment::Center);
        r = r.push(icon_btn(Icon::Attach, Msg::Attach, false));
        r = r.push(icon_btn(Icon::Camera, Msg::Snap, false));
        if !self.prefs.offline && self.prefs.tool_on("search") {
            let on = self.chat.research;
            r = r.push(button(row![ic(Icon::Globe, 15.0, if on { VOID } else { TEXT2 }), text("Research").font(style::pick_font(on)).size(13.5)].spacing(6).align_y(Alignment::Center)).padding([6, 11]).style(style::pick(on)).on_press(Msg::Research));
        }
        let on = self.recording.is_some();
        r = r.push(if self.width < 640.0 {
            icon_btn(Icon::Record, Msg::Record, on)
        } else {
            button(row![ic(Icon::Record, 15.0, if on { VOID } else { TEXT2 }), text("Record").font(style::pick_font(on)).size(13.5)].spacing(6).align_y(Alignment::Center)).padding([6, 11]).style(style::pick(on)).on_press(Msg::Record).into()
        });
        r = r.push(Space::with_width(Length::Fill));
        let listening = self.voice.as_ref().map(|v| !v.live).unwrap_or(false);
        if listening {
            r = r.push(text(match self.voice.as_ref().map(|v| v.phase) {
                Some(Phase::Hearing) => "Writing it down\u{2026}",
                _ => "Listening\u{2026} stop talking when you're done",
            }).size(13).color(soft()));
        }
        r = r.push(icon_btn(Icon::Mic, Msg::Mic, listening));
        r = r.push(icon_btn(Icon::Waves, Msg::VoiceMode, false));
        if self.busy.is_some() {
            r = r.push(button(ic(Icon::Stop, 18.0, VOID)).padding(10).style(round_primary).on_press(Msg::Stop));
        } else {
            let ready = !copying && !self.copying_project && (!self.draft.text().trim().is_empty() || !self.pending.is_empty());
            r = r.push(button(ic(Icon::Send, 18.0, VOID)).padding(10).style(round_primary).on_press_maybe(ready.then_some(Msg::Send)));
        }
        c = c.push(r);
        container(container(c).padding([8, 10]).max_width(820).style(|_: &Theme| container::Style { background: Some(style::card_glass()), border: border::rounded(style::R_S), shadow: style::SHADOW_CARD, ..Default::default() }))
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding(Padding { top: 4.0, bottom: 14.0, left: 14.0, right: 14.0 })
            .into()
    }

    // ------------------------------------------------------------ sheets

    fn sheet_view(&self) -> Element<'_, Msg> {
        let inner: Element<Msg> = match &self.sheet {
            Sheet::None => Space::new(0, 0).into(),
            Sheet::Search => self.search_sheet(),
            Sheet::Settings => Space::new(0, 0).into(),
            Sheet::Project(id) => self.project_sheet(id),
            Sheet::Models => Space::new(0, 0).into(),
            Sheet::Today => self.today_sheet(),
        };
        let inner = match (&self.sheet, &self.notice) {
            (Sheet::Project(_), Some(message)) => column![text(message.clone()).color(RED), inner].spacing(10).into(),
            _ => inner,
        };
        container(scrollable(container(inner).padding(20)).id(scrollable::Id::new("sheet")).style(style::scroll))
            .max_width(560)
            .max_height(680)
            .style(|_: &Theme| container::Style { background: Some(style::frost()), border: Border { color: Color::TRANSPARENT, width: 0.0, radius: style::R_S.into() }, shadow: style::SHADOW_FLOAT, ..Default::default() })
            .into()
    }

    fn cancel_search(&mut self) {
        self.search_generation = self.search_generation.wrapping_add(1);
        if let Some(cancel) = self.search_cancel.take() { cancel.store(true, Ordering::Relaxed); }
    }

    fn begin_search(&mut self) -> Task<Msg> {
        self.cancel_search();
        self.found.clear();
        if self.search.trim().is_empty() {
            self.found.extend(self.chats.iter().take(60).cloned().map(|info| (info, String::new())));
            return Task::none();
        }
        self.search_cancel = Some(Arc::new(AtomicBool::new(false)));
        let generation = self.search_generation;
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            let _ = tx.send(());
        });
        Task::perform(rx, move |_| Msg::SearchReady(generation))
    }

    /// The Today list (5.128): what needs you from your mail, replies ready
    /// for Send, Edit or Skip, your own to-dos, and the calendar.
    fn today_sheet(&self) -> Element<'_, Msg> {
        let t = &self.today;
        let mut top = row![heading("Today"), Space::with_width(Length::Fill)].spacing(10).align_y(Alignment::Center);
        if self.account.set_up() {
            top = top.push(button(text(if self.checking { "Checking\u{2026}" } else { "Check now" }).size(14)).padding([8, 14]).style(style::plain).on_press_maybe((!self.checking).then_some(Msg::TodayCheck)));
        }
        top = top.push(icon_btn(Icon::Close, Msg::Sheet(Sheet::None), false));
        let mut c = column![top].spacing(12);
        let mut status = util_day(self.now);
        if t.checked > 0 {
            status.push_str(&format!(" \u{00b7} mail and calendar looked at {}", discovery_core::util::fmt_time(t.checked, "%-I:%M %p", true)));
        }
        c = c.push(text(status).size(13.5).color(MUTED));
        if let Some(n) = &self.notice {
            c = c.push(text(n.clone()).size(13.5).color(AMBER));
        }
        if !t.error.is_empty() {
            c = c.push(text(t.error.clone()).size(13.5).color(AMBER));
        }
        if !self.account.set_up() {
            c = c.push(card(vec![srow("Let Local AI look at your mail and calendar", "Every three hours it reads new mail and your calendar, lists what needs you here and writes replies for you to send. Nothing is sent without you.", Some(small_btn("Set up\u{2026}", Msg::SettingsTab(Tab::Checkins)).into()))]));
        }
        // What needs you, from mail.
        let mail: Vec<&td::Item> = t.open().filter(|i| i.kind == "mail").collect();
        if !mail.is_empty() {
            c = c.push(label("Needs you"));
            for i in mail {
                c = c.push(self.today_item(i));
            }
        } else if self.account.has_mail() && t.checked > 0 {
            c = c.push(text("Nothing in your mail needs you right now.").size(14).color(TEXT2));
        }
        if !t.quiet.is_empty() {
            c = c.push(text(t.quiet.clone()).size(13).color(MUTED));
        }
        // Your own list.
        c = c.push(label("Your list"));
        let mut l = Column::new().spacing(2);
        for i in t.open().filter(|i| i.kind == "todo") {
            l = l.push(button(row![container(Space::new(16, 16)).style(|_: &Theme| container::Style { border: Border { color: TEXT2, width: 1.5, radius: 5.0.into() }, ..Default::default() }), text(i.title.clone()).size(14.5)].spacing(12).align_y(Alignment::Center)).width(Length::Fill).padding([8, 6]).style(side_style(false)).on_press(Msg::TodayDone(i.id.clone(), true)));
        }
        l = l.push(row![
            text_input("Add something to do", &self.today_new).id(text_input::Id::new("today-new")).on_input(Msg::TodayNew).on_submit(Msg::TodayAdd).padding(9).size(14).style(style::input),
            small_btn("Add", Msg::TodayAdd),
        ].spacing(8).align_y(Alignment::Center));
        c = c.push(l);
        // The calendar.
        let coming: Vec<&td::CalEvent> = t.events.iter().filter(|e| e.all_day || e.end.max(e.start) > self.now).collect();
        if !coming.is_empty() {
            c = c.push(label("Coming up"));
            for e in coming {
                let mut words = Column::new().spacing(2).width(Length::Fill).push(text(e.title.clone()).size(14.5));
                let mut when = td::when_words(e, self.now);
                if !e.place.is_empty() {
                    when.push_str(&format!(" \u{00b7} {}", e.place));
                }
                words = words.push(text(when).size(13).color(MUTED));
                c = c.push(row![ic(Icon::Clock, 15.0, TEAL), words].spacing(12).align_y(Alignment::Center).padding([4, 6]));
            }
        }
        // Done today, so a tick can be taken back.
        let done: Vec<&td::Item> = t.items.iter().filter(|i| i.done > 0).collect();
        if !done.is_empty() {
            c = c.push(label("Done today"));
            for i in done {
                let what = if i.outcome.is_empty() { i.title.clone() } else { format!("{} \u{00b7} {}", i.title, i.outcome) };
                let mut r = row![ic(Icon::Check, 14.0, GREEN), text(what).size(13.5).color(MUTED).width(Length::Fill)].spacing(10).align_y(Alignment::Center);
                if i.outcome != "Sent" {
                    r = r.push(tiny_btn("Undo", Some(Msg::TodayDone(i.id.clone(), false))));
                }
                c = c.push(container(r).padding([2, 6]));
            }
        }
        // Helpers and overnight work that finished.
        for h in self.helpers.iter().filter(|j| j.done) {
            c = c.push(text(format!("Finished: {}", if h.title.is_empty() { &h.task } else { &h.title })).size(13).color(TEAL));
        }
        c.into()
    }

    // One editor holds the unsaved reply. Keep or cancel it before
    // opening another. A draft that disappeared must not block the rest.
    fn can_edit_reply(&self, id: &str) -> bool {
        self.today_sending.as_deref() != Some(id)
            && !self.today_edit.as_ref().is_some_and(|(open, _)| {
                self.today.open().any(|i| &i.id == open && i.draft.is_some())
            })
    }

    fn today_item<'a>(&'a self, i: &'a td::Item) -> Element<'a, Msg> {
        let mut col = Column::new().spacing(6);
        col = col.push(text(i.title.clone()).font(BOLD).size(15));
        let mut who = i.from.clone();
        if !i.why.is_empty() {
            if !who.is_empty() {
                who.push_str(" \u{00b7} ");
            }
            who.push_str(&i.why);
        }
        if !who.is_empty() {
            col = col.push(text(who).size(13).color(MUTED));
        }
        let sending = self.today_sending.as_deref() == Some(i.id.as_str());
        match (&i.draft, &self.today_edit) {
            (Some(_), Some((id, content))) if id == &i.id => {
                col = col.push(container(text_editor(content).on_action(Msg::TodayEditAct).size(14).padding(8).height(Length::Shrink).style(|_: &Theme, _| text_editor::Style { background: Background::Color(alpha(VOID, 0.35)), border: Border { color: style::ice_edge(0.3), width: 1.0, radius: 10.0.into() }, icon: TEXT2, placeholder: style::FAINT_TEXT, value: TEXT, selection: alpha(soft(), 0.35) })).max_height(260));
                col = col.push(row![Space::with_width(Length::Fill), small_btn("Cancel", Msg::TodayEditCancel), button(text("Keep").font(BOLD).size(14)).padding([8, 16]).style(style::primary).on_press(Msg::TodayEditSave)].spacing(8));
            }
            (Some(d), _) => {
                col = col.push(text(format!("Draft to {}", td::name_of(&d.to))).size(12.5).color(MUTED));
                col = col.push(container(text(d.body.clone()).size(14).color(TEXT2)).padding([8, 12]).width(Length::Fill).style(|_: &Theme| container::Style { background: Some(alpha(VOID, 0.25).into()), border: border::rounded(10), ..Default::default() }));
                col = col.push(row![
                    Space::with_width(Length::Fill),
                    tiny_btn("Skip", (!sending).then(|| Msg::TodayDone(i.id.clone(), true))),
                    button(text("Edit").size(14)).padding([8, 14]).style(style::plain)
                        .on_press_maybe(self.can_edit_reply(&i.id).then(|| Msg::TodayEdit(i.id.clone()))),
                    button(text(if sending { "Sending\u{2026}" } else { "Send" }).font(BOLD).size(14)).padding([8, 16]).style(style::primary).on_press_maybe((!sending && self.today_sending.is_none()).then(|| Msg::TodaySend(i.id.clone()))),
                ].spacing(8).align_y(Alignment::Center));
            }
            (None, _) => {
                col = col.push(row![Space::with_width(Length::Fill), small_btn("Done", Msg::TodayDone(i.id.clone(), true))]);
            }
        }
        crate::fx::lined(container(col).padding(20).width(Length::Fill).style(style::card), style::R_S)
    }

    /// Settings › Check-ins: mail, calendars and the every-three-hours check.
    /// Settings › Skills (5.132).
    fn skills_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(14);
        if let Some(f) = &self.skill_form {
            let field = |label: &str, hint: &str, v: &str, m: fn(String) -> Msg| -> Element<'_, Msg> {
                column![text(label.to_string()).size(14), text_input(hint, v).on_input(m).padding(10).size(15).style(style::input)].spacing(6).into()
            };
            let mut form = Column::new().spacing(14);
            form = form.push(style::kicker(if f.was.is_some() { "Change the skill" } else { "A new skill" }, false));
            if f.from.is_some() {
                form = form.push(sub("Written down from your chat. Change anything you like; it's kept only when you press Save."));
            }
            form = form.push(field("Name", "For example: Plain letter", &f.name, Msg::SkillName));
            form = form.push(field("When to use it", "For example: When I share a letter from the bank or the council", &f.when, Msg::SkillWhen));
            form = form.push(column![
                text("The steps").size(14),
                text_editor(&f.steps).on_action(Msg::SkillSteps).placeholder("1. Say who it's from in one sentence.\n2. List what I need to do, with dates.\n3. Explain the hard words.").height(220).padding(10).size(15).style(style::editor),
            ].spacing(6));
            if let Some(e) = &f.error {
                form = form.push(text(e.clone()).size(13.5).color(AMBER));
            }
            form = form.push(row![Space::with_width(Length::Fill), button(text("Cancel").size(14)).padding([8, 14]).style(style::plain).on_press(Msg::SkillCancel), button(text("Save").size(14)).padding([8, 16]).style(style::primary).on_press(Msg::SkillSave)].spacing(8).align_y(Alignment::Center));
            c = c.push(card(vec![form.padding([12, 0]).into()]));
            return c.into();
        }
        c = c.push(sub("A skill is your own way of doing a kind of job, like how you want a letter explained or what goes in your weekly review. When a request fits one, Local AI follows its steps. You can also say \u{201c}save this as a skill\u{201d} in a chat."));
        if let Some(n) = &self.skill_note {
            c = c.push(text(n.clone()).size(13.5).color(soft()));
        }
        let skills = sk::all(&self.home);
        let mut rows: Vec<Element<Msg>> = Vec::new();
        if skills.is_empty() {
            rows.push(srow("No skills yet", "Make one below, or add a skill folder you got from somewhere else.", None));
        }
        for k in &skills {
            let on = !self.prefs.skills_off.contains(&k.name);
            let name = k.name.clone();
            let mut btns = Row::new().spacing(4).align_y(Alignment::Center);
            btns = btns.push(icon_btn(Icon::Edit, Msg::SkillEdit(k.name.clone()), false));
            if !k.builtin {
                btns = btns.push(icon_btn(Icon::Trash, Msg::SkillRemove(k.name.clone()), false));
            }
            btns = btns.push(toggler(on).on_toggle(move |v| Msg::SkillOn(name.clone(), v)).style(style::switch));
            let who = if k.builtin { "Came with DiscoveryOS. " } else { "" };
            rows.push(srow(&sk::title(&k.name), &format!("{who}{}", k.description), Some(btns.into())));
        }
        c = c.push(card(rows));
        c = c.push(row![small_btn("New skill", Msg::SkillNew), small_btn("Add a skill folder\u{2026}", Msg::SkillAdd), button(text("Open the skills folder").size(13).color(MUTED)).padding([6, 8]).style(bare).on_press(Msg::SkillFolder)].spacing(8).align_y(Alignment::Center).wrap());
        c = c.push(card(vec![srow("Offer to save a skill", "After a job that took many steps, a card asks whether to write down how it was done", Some(toggler(!self.prefs.skill_offers_off).on_toggle(Msg::SkillOffers).style(style::switch).into()))]));
        if !self.prefs.tool_on("skills") {
            c = c.push(text("Skills are switched off in Settings \u{203a} Tools, so chats don't use them.").size(13).color(AMBER));
        }
        c = c.push(sub("Skill folders from Claude and other assistants work too: a folder with a SKILL.md. Nothing in a skill is ever run; Local AI only reads it."));
        c.into()
    }

    /// Settings › Schedules: the jobs that run at set times (5.151).
    fn schedules_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(14);
        let now = discovery_core::util::now_unix();
        if let Some(f) = &self.plan_form {
            let pick = |name: &str, on: bool, m: Msg| button(text(name.to_string()).font(style::pick_font(on)).size(13.5)).padding([7, 12]).style(style::pick(on)).on_press(m);
            let boxed = |hint: &str, v: &str, m: fn(String) -> Msg| text_input(hint, v).on_input(m).on_submit(Msg::PlanSave).padding(10).size(15).style(style::input);
            let mut form = Column::new().spacing(14);
            form = form.push(style::kicker(if f.id.is_empty() { "A new job" } else { "Change the job" }, false));
            form = form.push(column![text("Name").size(14), boxed("For example: Weekly review", &f.name, Msg::PlanName)].spacing(6));
            form = form.push(column![
                text("What to do").size(14),
                text_editor(&f.task).on_action(Msg::PlanTask).placeholder("For example: Go through my Today list and calendar, and write a short review of my week.").height(120).padding(10).size(15).style(style::editor),
            ].spacing(6));
            form = form.push(column![text("When").size(14), row![pick("Every week", f.kind == Repeat::Week, Msg::PlanKind(Repeat::Week)), pick("Every month", f.kind == Repeat::Month, Msg::PlanKind(Repeat::Month)), pick("Once", f.kind == Repeat::Once, Msg::PlanKind(Repeat::Once))].spacing(6).wrap()].spacing(6));
            match f.kind {
                Repeat::Week => {
                    let mut days = Row::new().spacing(6);
                    for (d, name) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate() {
                        days = days.push(pick(name, f.days.contains(&(d as u8)), Msg::PlanDay(d as u8)));
                    }
                    form = form.push(column![days.wrap(), row![tiny_btn("Every day", Some(Msg::PlanDays((0..7).collect()))), tiny_btn("Weekdays", Some(Msg::PlanDays((0..5).collect())))].spacing(2)].spacing(6));
                }
                Repeat::Month => form = form.push(column![text("Day of the month (31 is the last day)").size(14), boxed("1", &f.month_day, Msg::PlanMonthDay).width(120)].spacing(6)),
                Repeat::Once => form = form.push(column![text("Date").size(14), boxed("Like 2027-01-15", &f.date, Msg::PlanDate).width(200)].spacing(6)),
            }
            form = form.push(column![text("Time").size(14), boxed("Like 5 PM", &f.time, Msg::PlanTime).width(200)].spacing(6));
            // What it comes to, while it is being written.
            let come = f.when().ok().map(|w| match w.next(now) {
                Some(t) => format!("{}. Next: {}.", w.words(), jobs::moment(t, now)),
                None => "That time has already passed.".into(),
            });
            if let Some(e) = &f.error {
                form = form.push(text(e.clone()).size(13.5).color(AMBER));
            } else if let Some(w) = come {
                form = form.push(text(w).size(13.5).color(soft()));
            }
            form = form.push(row![Space::with_width(Length::Fill), button(text("Cancel").size(14)).padding([8, 14]).style(style::plain).on_press(Msg::PlanCancel), button(text("Save").size(14)).padding([8, 16]).style(style::primary).on_press(Msg::PlanSave)].spacing(8).align_y(Alignment::Center));
            return c.push(card(vec![form.padding([12, 0]).into()])).into();
        }
        c = c.push(sub("Local AI does these by itself at the times you set, open or closed, with the most capable model on this computer. Each answer goes into the job's own chat, with a notice. You can also just ask in a chat: \u{201c}every Friday at 5 PM, write my weekly review\u{201d}."));
        if let Some(n) = &self.plan_note {
            c = c.push(text(n.clone()).size(13.5).color(soft()));
        }
        let list = jobs::all(&self.home);
        let at_work = extras::jobs(&self.home);
        let mut rows: Vec<Element<Msg>> = Vec::new();
        if list.is_empty() {
            rows.push(srow("No jobs yet", "Set one below, or ask for it in a chat.", None));
        }
        for s in &list {
            let waiting = at_work.iter().find(|j| !j.done && j.schedule == s.id);
            let state = match waiting {
                Some(j) if j.started > 0 => "Working on it now".into(),
                Some(_) => "Waiting for its turn".into(),
                None => jobs::state(s, now),
            };
            let mut what = format!("{} \u{00b7} {state}", s.when.words());
            if !s.error.is_empty() && waiting.is_none() {
                what.push_str(&format!("\nLast time it didn't finish: {}", s.error));
            }
            let id = s.id.clone();
            let mut btns = Row::new().spacing(4).align_y(Alignment::Center);
            btns = btns.push(icon_btn(Icon::Edit, Msg::PlanEdit(s.id.clone()), false));
            btns = btns.push(icon_btn(Icon::Trash, Msg::PlanRemove(s.id.clone()), false));
            btns = btns.push(toggler(s.on).on_toggle(move |v| Msg::PlanOn(id.clone(), v)).style(style::switch));
            let quiet = |t: &str, m: Msg| button(text(t.to_string()).size(13).color(soft())).padding([4, 0]).style(bare).on_press(m);
            let mut acts = Row::new().spacing(18);
            if waiting.is_none() {
                acts = acts.push(quiet("Do it now", Msg::PlanRun(s.id.clone())));
            }
            if !s.chat.is_empty() {
                acts = acts.push(quiet("Open its chat", Msg::OpenChat(s.chat.clone())));
            }
            rows.push(column![srow(&s.title, &what, Some(btns.into())), container(acts).padding(Padding { top: 0.0, bottom: 8.0, left: 0.0, right: 0.0 })].into());
        }
        c = c.push(card(rows));
        c = c.push(small_btn("New job", Msg::PlanNew));
        c = c.push(sub("A time that passes while the computer is off or asleep is made up for once, when it's back on. A job can look things up, read what you've shared and make files, but anything it wants to change or send waits in its chat for your OK."));
        c.into()
    }

    fn checkins_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(16);
        let a = &self.account;
        c = c.push(sub("Every three hours while the computer is on, Local AI reads new mail and your calendar on this computer and fills your Today list: what needs you, replies written for you to Send, Edit or Skip, and what's coming up. It only reads: nothing is marked as read, moved or deleted, and nothing is sent until you press Send."));
        let mut rows = vec![srow("Check every three hours", if a.set_up() { "A notice tells you when something new needs you" } else { "Connect your mail or a calendar below first" }, Some(toggler(self.prefs.checkins && a.set_up()).on_toggle_maybe(a.set_up().then_some(Msg::PrefCheckins)).style(style::switch).into()))];
        if a.set_up() {
            let when = if self.today.checked > 0 { format!("Last looked {}", discovery_core::util::fmt_time(self.today.checked, "%-I:%M %p, %A", true)) } else { "Not looked yet".into() };
            rows.push(srow("Check now", &when, Some(button(text(if self.checking { "Checking\u{2026}" } else { "Check now" }).size(14)).padding([8, 14]).style(style::plain).on_press_maybe((!self.checking).then_some(Msg::TodayCheck)).into())));
        }
        c = c.push(card(rows));
        // Mail.
        c = c.push(label("Mail"));
        if a.has_mail() {
            c = c.push(card(vec![srow(&a.address, &format!("{} \u{00b7} read-only, replies only when you press Send", td::preset(&a.preset).name), Some(small_btn("Remove", Msg::MailForget).into()))]));
        } else {
            let f = &self.mail;
            let mut chips = Row::new().spacing(6);
            for p in td::PRESETS.iter() {
                chips = chips.push(button(text(p.name).font(style::pick_font(f.preset == p.id)).size(13.5)).padding([7, 12]).style(style::pick(f.preset == p.id)).on_press(Msg::MailPreset(p.id)));
            }
            let mut col = column![text("Your mail service").size(15), chips.wrap()].spacing(10);
            if !f.preset.is_empty() {
                let p = td::preset(f.preset);
                col = col.push(text(p.password_at).size(13).color(MUTED));
                col = col.push(text_input("Your email address", &f.address).id(text_input::Id::new("mail-address")).on_input(Msg::MailAddress).padding(9).size(14).style(style::input));
                col = col.push(text_input(if f.preset == "proton" { "Bridge password (from Bridge, not your Proton password)" } else { "App password" }, &f.password).id(text_input::Id::new("mail-password")).secure(true).on_input(Msg::MailPassword).on_submit(Msg::MailSave).padding(9).size(14).style(style::input));
                if f.preset == "proton" {
                    col = col.push(if td::bridge_installed() {
                        row![text("Proton Mail Bridge is on this computer.").size(13).color(TEXT2).width(Length::Fill), small_btn("Open Bridge", Msg::OpenBridge)].spacing(8).align_y(Alignment::Center)
                    } else {
                        row![text("Proton Mail Bridge isn't on this computer yet.").size(13).color(TEXT2).width(Length::Fill), small_btn("Get Proton Mail Bridge", Msg::GetBridge)].spacing(8).align_y(Alignment::Center)
                    });
                }
                if f.preset == "other" || f.preset == "proton" {
                    col = col.push(row![
                        text_input("Incoming (IMAP) server, e.g. imap.example.com:993", &f.imap).on_input(Msg::MailImap).padding(9).size(14).style(style::input),
                        text_input("Outgoing (SMTP) server, e.g. smtp.example.com:465", &f.smtp).on_input(Msg::MailSmtp).padding(9).size(14).style(style::input),
                    ].spacing(8));
                }
                col = col.push(text_input("Your name, for replies (optional)", &f.name).on_input(Msg::MailName).padding(9).size(14).style(style::input));
                if let Some(e) = &f.error {
                    col = col.push(text(e.clone()).size(13).color(AMBER));
                }
                col = col.push(row![Space::with_width(Length::Fill), button(text(if f.busy { "Checking the sign-in\u{2026}" } else { "Connect" }).font(BOLD).size(14)).padding([8, 16]).style(style::primary).on_press_maybe((!f.busy).then_some(Msg::MailSave))]);
            }
            c = c.push(crate::fx::lined(container(col).padding([16, 20]).width(Length::Fill).style(style::card), style::R_S));
        }
        // Calendars.
        c = c.push(label("Calendars"));
        let mut rows: Vec<Element<Msg>> = Vec::new();
        for (n, u) in a.calendars.iter().enumerate() {
            let host = u.trim_start_matches("https://").split('/').next().unwrap_or("").to_string();
            rows.push(srow(&format!("Calendar {}", n + 1), &format!("From {host} \u{00b7} read-only"), Some(small_btn("Remove", Msg::CalRemove(n)).into())));
        }
        let help = td::preset(if a.preset.is_empty() { if self.mail.preset.is_empty() { "gmail" } else { self.mail.preset } } else { &a.preset }).calendar_at;
        let mut add = column![
            text("Add a calendar by its private address").size(15),
            text(format!("{help} The address is kept on this computer only.")).size(13).color(MUTED),
            row![text_input("https://\u{2026}.ics", &self.mail.cal).id(text_input::Id::new("cal-url")).on_input(Msg::CalText).on_submit(Msg::CalAdd).padding(9).size(14).style(style::input), small_btn("Add", Msg::CalAdd)].spacing(8).align_y(Alignment::Center),
        ].spacing(8);
        if a.has_mail() {
            if let Some(e) = &self.mail.error {
                add = add.push(text(e.clone()).size(13).color(AMBER));
            }
        }
        rows.push(container(add).padding([12, 0]).into());
        c = c.push(card(rows));
        c = c.push(sub("The sign-in is kept in your home folder, readable only by you. Mail is sorted by the most capable model on this computer, never an online one, and only when new mail has come; a check waits its turn behind a long job. You can also ask in any chat: \u{201c}what's on my calendar this week?\u{201d} or \u{201c}find the email about the lease\u{201d}."));
        c.into()
    }

    fn on_phone_page(&self) -> bool {
        self.sheet == Sheet::Settings && self.tab == Tab::Phone && self.prefs.phone
    }

    /// What the service wrote down last: a code, a new phone, what went wrong.
    fn look_at_phone(&mut self) {
        let p = &mut self.phone;
        p.state = phone::state(&self.home);
        p.running = phone::running(&self.home);
        match &p.state.link {
            Some(l) => {
                p.asked = 0;
                if p.code.as_ref().is_none_or(|c| c.0 != l.address) {
                    p.code = discovery_core::qr::encode(&l.address).map(|q| (l.address.clone(), iced::widget::svg::Handle::from_memory(q.svg().into_bytes())));
                }
            }
            None => p.code = None,
        }
        if !p.state.error.is_empty() || discovery_core::util::now_unix() - p.asked > 60 {
            p.asked = 0;
        }
    }

    fn phone_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(16);
        let p = &self.phone;
        c = c.push(sub("Message Local AI from your phone, wherever you are, and the models on this computer answer. Questions, photos, files and voice messages all work. It uses SimpleX Chat, a free app without accounts or phone numbers."));
        let ready = addons::ready(&self.home, "phone");
        if !ready || !self.prefs.phone {
            c = c.push(self.addon_card("phone", "SimpleX for this computer", "The part that sends and receives the messages. It is kept in your home folder, and nothing is installed on the system.", addons::phone().bytes()));
        }
        if ready {
            let what = if self.prefs.offline {
                "Offline only is on (Privacy and data), so nothing is sent or received"
            } else if !self.prefs.phone {
                "Off: nothing is connected"
            } else if p.running {
                "On, also while this window is closed"
            } else {
                "Starting\u{2026}"
            };
            c = c.push(card(vec![srow("Answer messages from my phone", what, Some(toggler(self.prefs.phone && !self.prefs.offline).on_toggle_maybe((!self.prefs.offline).then_some(Msg::PrefPhone)).style(style::switch).into()))]));
        }
        for e in [&p.error.clone().unwrap_or_default(), &p.state.error] {
            if ready && self.prefs.phone && !e.is_empty() {
                c = c.push(text(e.clone()).size(13.5).color(AMBER));
            }
        }
        if ready && self.prefs.phone && !self.prefs.offline {
            c = c.push(label("Your phones"));
            let mut rows: Vec<Element<Msg>> = Vec::new();
            for f in &p.state.phones {
                rows.push(srow(&f.name, &format!("Linked {}", discovery_core::util::fmt_time(f.since, "%-d %B %Y", true)), Some(small_btn("Remove", Msg::PhoneRemove(f.id)).into())));
            }
            if let Some((_, code)) = &p.code {
                let step = |n: &str, t: &str| row![text(n.to_string()).font(BOLD).size(14).color(a2()), text(t.to_string()).size(14).width(Length::Fill)].spacing(10);
                let steps = column![
                    step("1", "On your phone, get SimpleX Chat from F-Droid, Google Play, the App Store or simplex.chat, and choose a name in it."),
                    step("2", "Tap the pencil (new chat), then choose to scan a link."),
                    step("3", "Scan this code. Local AI says hello a moment later."),
                    text("The code works once, for 15 minutes, and only the phone that scans it can write to Local AI.").size(13).color(MUTED),
                    row![small_btn("Copy as a link", Msg::PhoneCopy), button(text("Cancel").size(13)).padding([8, 8]).style(bare).on_press(Msg::PhoneUnlink)].spacing(6).align_y(Alignment::Center),
                ].spacing(10);
                let code = iced::widget::svg(code.clone()).width(220).height(220);
                rows.push(container(if self.narrow() { Element::from(column![code, steps].spacing(16)) } else { row![code, steps].spacing(20).align_y(Alignment::Center).into() }).padding([14, 0]).into());
            } else {
                let title = if p.state.phones.is_empty() { "Link your phone" } else { "Link another phone" };
                let right = button(text(if p.asked > 0 { "Making a code\u{2026}" } else { "Show a code" }).size(14)).padding([8, 14]).style(if p.state.phones.is_empty() { style::primary } else { style::plain });
                rows.push(srow(title, "Shows a code to scan with SimpleX Chat", Some(right.on_press_maybe((p.asked == 0).then_some(Msg::PhoneLink)).into())));
            }
            c = c.push(card(rows));
            c = c.push(label("Servers"));
            let own = !p.state.servers.is_empty();
            let mut col = Column::new().spacing(8);
            if own {
                let named = |kind: &str| {
                    let l: Vec<&str> = p.state.servers.iter().filter(|s| s.starts_with(kind)).filter_map(|s| s.split_once('@')).map(|s| s.1).collect();
                    l.join(", ")
                };
                let files = named("xftp://");
                let what = format!("{} for messages{}", named("smp://"), if files.is_empty() { String::new() } else { format!(", {files} for files") });
                col = col.push(srow("Your own servers", &what, Some(small_btn("Use SimpleX's", Msg::PhoneServersUsual).into())));
            } else {
                col = col.push(text("SimpleX's servers").size(15));
                col = col.push(text("Messages are scrambled from your phone to this computer, so the servers in between can't read them. To use servers you run yourself, put their addresses here: smp:// for messages and xftp:// for files. Set the same ones in the app on your phone.").size(13).color(MUTED));
                col = col.push(row![text_input("smp://\u{2026}@my.server xftp://\u{2026}@my.server", &p.servers).id(text_input::Id::new("phone-servers")).on_input(Msg::PhoneServers).on_submit(Msg::PhoneServersSave).padding(9).size(14).style(style::input), small_btn("Save", Msg::PhoneServersSave)].spacing(8).align_y(Alignment::Center));
            }
            if own && !p.state.servers.iter().any(|s| s.starts_with("xftp://")) {
                col = col.push(text("Photos and files still go through SimpleX's servers until you add an xftp:// one.").size(13).color(AMBER));
            }
            c = c.push(card(vec![container(col).padding([if own { 0 } else { 12 }, 0]).into()]));
        }
        c = c.push(sub("This computer has to be on, awake and online to answer. Otherwise your messages wait for it, up to three weeks (photos and files two days). From your phone, Local AI never uses your apps or runs commands, whatever is switched on in Tools, and an online model never answers. Each conversation is also a chat here in Local AI, and the results of your schedules are sent to your phone too."));
        c.into()
    }

    fn search_sheet(&self) -> Element<'_, Msg> {
        let mut c = column![heading("Search chats"), text_input("Type a word", &self.search).id(text_input::Id::new("search")).on_input(Msg::SearchText).padding(12).size(16).style(style::input)].spacing(12);
        let mut l = Column::new().spacing(2);
        for (info, snip) in self.found.iter().take(60) {
            l = l.push(button(column![text(info.title.clone()).size(14.5), text(snip.clone()).size(13).color(MUTED)].spacing(2)).width(Length::Fill).padding([8, 10]).style(side_style(false)).on_press(Msg::OpenChat(info.id.clone())));
        }
        if self.search_cancel.is_some() {
            l = l.push(text("Searching…").size(14).color(MUTED));
        } else if self.found.is_empty() {
            l = l.push(text("No chats mention that.").size(14).color(MUTED));
        }
        c = c.push(l);
        c.into()
    }

    /// Settings, as a page of its own: the parts down the side (across the
    /// top on a narrow window) and each part as a few calm cards.
    fn settings_page(&self) -> Element<'_, Msg> {
        let back = button(row![text("\u{2039}").size(22).color(TEXT2), text("Back to chats").size(14.5)].spacing(8).align_y(Alignment::Center)).padding([6, 12]).style(side_style(false)).on_press(Msg::Sheet(Sheet::None));
        let top = row![back, Space::with_width(Length::Fill)].padding([10, 14]).align_y(Alignment::Center);
        let content = container(self.settings_part()).max_width(700).padding(Padding { top: 8.0, bottom: 40.0, left: 20.0, right: 20.0 });
        let content = scrollable(container(content).width(Length::Fill).center_x(Length::Fill)).id(scrollable::Id::new("settings")).height(Length::Fill).style(style::scroll);
        let body: Element<Msg> = if self.narrow() {
            let mut pills = Row::new().spacing(6);
            for (t, name, i) in TABS {
                pills = pills.push(button(row![ic(i, 15.0, if self.tab == t { VOID } else { TEXT2 }), text(name).font(style::pick_font(self.tab == t)).size(13.5)].spacing(6).align_y(Alignment::Center)).padding([7, 12]).style(style::pick(self.tab == t)).on_press(Msg::SettingsTab(t)));
            }
            column![container(pills.wrap()).padding([0, 16]), content].spacing(8).into()
        } else {
            let mut nav = Column::new().spacing(2).width(240).padding([8, 12]);
            nav = nav.push(container(style::aurora_title("Settings", 22.0)).padding(Padding { top: 0.0, bottom: 12.0, left: 10.0, right: 0.0 }));
            for (t, name, i) in TABS {
                nav = nav.push(side_btn(i, name, self.tab == t, Msg::SettingsTab(t)));
            }
            // Ten parts are more than a low window holds: the list scrolls.
            let nav = scrollable(nav).height(Length::Fill).style(style::scroll);
            row![nav, container(Space::new(1, Length::Fill)).style(|_: &Theme| container::Style { background: Some(FAINT.into()), ..Default::default() }), content].into()
        };
        iced::widget::stack![crate::fx::backdrop(), container(column![top, body]).width(Length::Fill).height(Length::Fill)].into()
    }

    fn settings_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(20);
        let title = TABS.iter().find(|(t, _, _)| *t == self.tab).map(|x| x.1).unwrap_or("Settings");
        if self.tool_page.is_none() {
            c = c.push(style::aurora_title(title, 22.0));
        }
        if let Some(n) = &self.notice {
            c = c.push(container(text(n.clone()).size(14).color(AMBER)).padding([10, 14]).style(|_: &Theme| container::Style { background: Some(alpha(AMBER, 0.08).into()), border: Border { color: alpha(AMBER, 0.3), width: 1.0, radius: style::R_S.into() }, ..Default::default() }));
        }
        match self.tab {
            Tab::General => {
                let picks: Vec<Pick> = std::iter::once(Pick { id: String::new(), label: "Best for this computer".into() }).chain(self.models.iter().map(|m| Pick { id: m.id.clone(), label: m.label() })).collect();
                let cur = picks.iter().find(|p| p.id == self.prefs.default_model).cloned().or_else(|| picks.first().cloned());
                c = c.push(card(vec![
                    srow("Model for new chats", "Auto picks quick or capable for each question when you have two or more", Some(pick_list(picks, cur, Msg::PrefDefault).padding([8, 12]).text_size(14).style(style::select).menu_style(style::dropdown).into())),
                    srow("Models", &format!("{} on this computer \u{00b7} download more or remove some", self.models.iter().filter(|m| !m.online).count()), Some(small_btn("Models\u{2026}", Msg::SettingsTab(Tab::Models)).into())),
                ]));
                c = c.push(card(vec![column![
                    text("How it answers").size(15),
                    text("A sentence or two about you and how you like answers. Every chat starts with it.").size(13).color(MUTED),
                    text_input("For example: I'm a gardener in Colorado; keep answers short and practical.", &self.prefs.about).id(text_input::Id::new("about")).on_input(Msg::PrefAbout).padding(10).size(14.5).style(style::input),
                ]
                .spacing(6)
                .padding([12, 0])
                .into()]));
                let apps = extras::apps(&self.home);
                if !apps.is_empty() {
                    let mut rows: Vec<Element<Msg>> = Vec::new();
                    for (name, file) in apps {
                        rows.push(srow(&name, "In the app menu \u{00b7} opens in your web browser", Some(row![small_btn("Open", Msg::OpenFile(file.display().to_string())), icon_btn(Icon::Trash, Msg::RemoveApp(name.clone()), false)].spacing(6).align_y(Alignment::Center).into())));
                    }
                    c = c.push(style::kicker("Your apps", false));
                    c = c.push(card(rows));
                }
                c = c.push(card(vec![srow("Morning brief", "The day, the weather and what finished overnight, the first time you open Local AI each day. Your town is set in Tools \u{203a} Weather.", Some(toggler(self.prefs.morning_brief).on_toggle(Msg::PrefBrief).style(style::switch).into()))]));
                c = c.push(card(vec![srow("Help with words in any app", &format!("Highlight words anywhere, then press {}. It fixes, shortens, explains or translates them, and puts the new words in their place.", words::SHORTCUT), Some(small_btn("Try it", Msg::TryWords).into()))]));
                let size = |z: f32, l: &'static str| -> Element<'_, Msg> { button(text(l).font(style::pick_font((self.prefs.text_scale - z).abs() < 0.05)).size(13.5)).padding([6, 10]).style(style::pick((self.prefs.text_scale - z).abs() < 0.05)).on_press(Msg::TextSize(z)).into() };
                c = c.push(card(vec![srow("Text size", "Ctrl + and Ctrl \u{2212} change it too", Some(row![size(0.9, "Smaller"), size(1.0, "Normal"), size(1.2, "Bigger"), size(1.4, "Biggest")].spacing(4).wrap().into()))]));
                c = c.push(card(vec![column![
                    text("Keyboard shortcuts").size(15),
                    text("Super + Shift + A opens Local AI from anywhere \u{00b7} Super + Shift + E helps with highlighted words \u{00b7} Enter sends, Shift + Enter starts a new line \u{00b7} Ctrl + N new chat \u{00b7} Ctrl + Shift + N private chat \u{00b7} Ctrl + K search \u{00b7} Ctrl + V pastes a picture too \u{00b7} Ctrl + B side bar \u{00b7} Ctrl + , settings \u{00b7} Esc goes back").size(13).color(MUTED),
                ]
                .spacing(4)
                .padding([12, 0])
                .into()]));
            }
            Tab::Voice => {
                c = c.push(sub("Talk to Local AI and hear it answer. Everything you say stays on this computer."));
                c = c.push(self.addon_card("voice", "Voice", "Hearing (Parakeet) and eleven speaking voices (Kokoro), made to run on any recent computer.", addons::voice().bytes()));
                if voice::ready(&self.home) {
                    let picks: Vec<VoicePick> = voice::VOICES.iter().map(|(k, n)| VoicePick(k, n)).collect();
                    let key = self.voice_key();
                    let cur = picks.iter().find(|p| p.0 == key).cloned();
                    c = c.push(card(vec![
                        column![
                            text("Voice").size(15),
                            text("How answers sound").size(13).color(MUTED),
                            row![pick_list(picks, cur, Msg::PrefVoice).padding([8, 12]).text_size(14).style(style::select).menu_style(style::dropdown), small_btn("Hear it", Msg::HearVoice)].spacing(6).align_y(Alignment::Center),
                        ]
                        .spacing(6)
                        .padding([12, 0])
                        .into(),
                        srow(&format!("Speed \u{00b7} {:.2}\u{00d7}", self.prefs.speed), "Slower or quicker speech", Some(container(slider(0.7..=1.4, self.prefs.speed, Msg::PrefSpeed).step(0.05_f32).style(style::slide)).width(200).into())),
                    ]));
                }
                c = c.push(card(vec![column![
                    text("Two ways to talk").size(15),
                    row![ic(Icon::Mic, 18.0, soft()), text("The microphone by the question box writes what you say into the box, to check before sending. It stops when you stop talking.").size(13.5).color(TEXT2)].spacing(10),
                    row![ic(Icon::Waves, 18.0, soft()), text("Voice mode is a conversation: it answers out loud as soon as you stop, and listens again. Talk over it any time to cut in. Ask it to set a timer or start the stopwatch, too.").size(13.5).color(TEXT2)].spacing(10),
                    text("With speakers rather than headphones, speak up a little to cut in, so it doesn't hear itself.").size(13).color(MUTED),
                ]
                .spacing(8)
                .padding([12, 0])
                .into()]));
            }
            Tab::Pictures => {
                c = c.push(sub("Ask for a picture in any chat (\u{201c}draw a fox in the snow\u{201d}), then for changes (\u{201c}make the sky darker\u{201d}). Say \u{201c}in the wallpaper style\u{201d} for DiscoveryOS's own look, sized for the desktop."));
                c = c.push(self.pictures_part());
            }
            Tab::Memory => {
                let notes = ai::memory(&self.home);
                let mut rows: Vec<Element<Msg>> = Vec::new();
                if notes.is_empty() {
                    rows.push(srow("Nothing yet", "Say \u{201c}remember that\u{2026}\u{201d} in a chat and it carries it into new chats.", None));
                }
                for (i, n) in notes.iter().enumerate() {
                    rows.push(srow(&n.text, "", Some(icon_btn(Icon::Trash, Msg::Forget(i), false))));
                }
                c = c.push(style::kicker("Things it remembers", false));
                c = c.push(card(rows));
                c = c.push(style::kicker("What it has learned from your thumbs", false));
                let r = extras::ratings(&self.home);
                c = c.push(card(vec![srow(&extras::taste_words(&r), "Thumbs up or down under an answer quietly shape how long its answers are and how they're laid out.", (!r.is_empty()).then(|| small_btn("Start over", Msg::ForgetTaste).into()))]));
            }
            Tab::Tools => match self.tool_page {
                Some(k) => c = c.push(self.tool_page_view(k)),
                None => c = c.push(self.tools_part()),
            },
            Tab::Models => c = c.push(self.models_part()),
            Tab::Checkins => c = c.push(self.checkins_part()),
            Tab::Phone => c = c.push(self.phone_part()),
            Tab::Skills => c = c.push(self.skills_part()),
            Tab::Schedules => c = c.push(self.schedules_part()),
            Tab::Data => {
                let keep = |d: u32, l: &'static str| -> Element<'_, Msg> { button(text(l).font(style::pick_font(self.prefs.keep_days == d)).size(13.5)).padding([6, 10]).style(style::pick(self.prefs.keep_days == d)).on_press(Msg::PrefKeep(d)).into() };
                c = c.push(card(vec![
                    srow("Offline only", "Nothing in Local AI uses the internet: no web search, weather or Claude models", Some(toggler(self.prefs.offline).on_toggle(Msg::PrefOffline).style(style::switch).into())),
                    srow("Delete chats after", "Pinned chats and chats in projects are kept", Some(row![keep(30, "30 days"), keep(365, "1 year"), keep(0, "Never")].spacing(4).into())),
                    srow("Export everything", "All chats as Markdown files, in a folder you pick", Some(small_btn("Export\u{2026}", Msg::ExportAll).into())),
                ]));
                c = c.push(sub("Chats, projects and memory are kept in your home folder, readable only by you, and go into your backups by themselves. Private chats are never written down. The voice and picture add-ons are kept apart and left out of backups, since they can be downloaded again."));
            }
        }
        c.into()
    }

    // ------------------------------------------------------------ settings parts (5.91)

    /// Settings › Models: what is here, and a long list to get more from,
    /// with filters and one box to search it or type any name from ollama.com.
    fn models_part(&self) -> Element<'_, Msg> {
        let room = self.room;
        let mut c = Column::new().spacing(20);
        c = c.push(sub(&format!("Bigger models are cleverer and slower. This computer runs models up to about {} at full speed.", gb(room))));
        let mut here: Vec<Element<Msg>> = Vec::new();
        for m in self.models.iter().filter(|m| !m.online) {
            let about = if self.too_big(m) { format!("{} \u{00b7} Bigger than this computer's memory, so it may not run: try a smaller one.", m.about()) } else { m.about() };
            here.push(srow(&format!("{}  \u{00b7}  {}", m.label(), gb(m.bytes)), &about, Some(button(text("Remove").size(13.5).color(TEXT2)).padding([6, 10]).style(bare).on_press(Msg::RemoveModel(m.id.clone())).into())));
        }
        if here.is_empty() {
            here.push(srow("None yet", "Get one below. It stays on this computer.", None));
        }
        c = c.push(style::kicker("On this computer", false));
        c = c.push(card(here));
        c = c.push(self.online_part());
        if let Some((id, done, total, _)) = &self.pulling {
            let pct = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
            c = c.push(card(vec![column![text(format!("Getting {id}\u{2026} {}", if *total > 0 { format!("{} of {}", gb(*done), gb(*total)) } else { String::new() })).size(14), row![iced::widget::progress_bar(0.0..=1.0, pct).height(6).style(style::meter), small_btn("Stop", Msg::PullStop)].spacing(8).align_y(Alignment::Center)].spacing(6).padding([12, 0]).into()]));
        }
        if let Some((id, gb)) = &self.pull_ask {
            let name = ai::offers().into_iter().find(|o| &o.id == id).map(|o| o.name).unwrap_or_else(|| id.clone());
            let hours = gb * 8.0 / 100.0 / 3.6; // at about 100 Mbit/s
            let hotspot = if discovery_core::localai_index::metered() { " You're on a metered connection (like a phone hotspot), so it would use that much of your data." } else { "" };
            c = c.push(card(vec![column![
                text(format!("Get {name}?")).size(15),
                text(format!("It's a {gb:.0} GB download (about {} on a 100 Mbit/s connection) and needs {gb:.0} GB free on the drive.{hotspot} It keeps downloading in the background, and Stop pauses it.", if hours < 1.0 { "under an hour".to_string() } else { format!("{hours:.0} hour{}", if hours.round() == 1.0 { "" } else { "s" }) })).size(13.5).color(MUTED),
                row![button(text("Get it").font(BOLD).size(14)).padding([8, 16]).style(style::primary).on_press(Msg::PullAnswer(true)), small_btn("Not now", Msg::PullAnswer(false))].spacing(8).align_y(Alignment::Center),
            ].spacing(8).padding([12, 0]).into()]));
        }
        c = c.push(style::kicker("Get more", false));
        let q = self.pull_name.trim().to_lowercase();
        let mut box_ = Column::new().spacing(10).padding([12, 0]);
        box_ = box_.push(row![
            text_input("Search, or type a name from ollama.com like gemma4:12b", &self.pull_name).id(text_input::Id::new("pull-name")).on_input(Msg::PullName).on_submit(Msg::Pull(self.pull_name.trim().to_string())).padding(10).size(14).style(style::input),
            button(text("Get").font(BOLD).size(14)).padding([9, 16]).style(style::primary).on_press_maybe((!q.is_empty() && self.pulling.is_none()).then(|| Msg::Pull(self.pull_name.trim().to_string()))),
        ]
        .spacing(6)
        .align_y(Alignment::Center));
        let mut chips = Row::new().spacing(6);
        for (k, name) in KINDS {
            chips = chips.push(button(text(name).font(style::pick_font(self.model_filter == k)).size(13)).padding([5, 11]).style(style::pick(self.model_filter == k)).on_press(Msg::ModelFilter(k)));
        }
        box_ = box_.push(chips.wrap());
        let have: HashSet<&str> = self.models.iter().map(|m| m.id.as_str()).collect();
        let mut n = 0;
        for o in ai::offers() {
            if !self.model_filter.is_empty() && o.kind != self.model_filter {
                continue;
            }
            if !q.is_empty() && !format!("{} {} {}", o.id, o.name, o.about).to_lowercase().contains(&q) {
                continue;
            }
            n += 1;
            let bytes = (o.gb * 1e9) as u64;
            let most = self.run_room.max(room * 2);
            let (speed, fits) = if room == 0 || bytes <= room {
                ("Quick here", true)
            } else if bytes > most {
                ("Too big for this computer", false)
            } else if bytes >= ai::BIG_BRAIN {
                ("Big brain: runs mostly from memory, a few words a second", true)
            } else {
                ("Runs partly from memory here: slower", true)
            };
            let action: Element<Msg> = if have.contains(o.id.as_str()) || have.contains(format!("{}:latest", o.id).as_str()) {
                text("Installed").size(13).color(GREEN).into()
            } else if !fits {
                Space::new(0, 0).into()
            } else {
                button(text("Get").size(13.5)).padding([6, 14]).style(style::plain).on_press_maybe(self.pulling.is_none().then(|| Msg::Pull(o.id.clone()))).into()
            };
            box_ = box_.push(row![column![text(format!("{}  \u{00b7}  {:.0} GB", o.name, o.gb)).size(14.5).color(if fits { TEXT } else { MUTED }), text(format!("{} \u{00b7} {speed}", o.about)).size(12.5).color(MUTED)].spacing(2).width(Length::Fill), action].spacing(12).align_y(Alignment::Center));
        }
        if n == 0 {
            box_ = box_.push(text(if q.is_empty() { "Nothing in this group.".to_string() } else { format!("Nothing here by that name. Press Get to fetch \u{201c}{}\u{201d} from ollama.com.", self.pull_name.trim()) }).size(13.5).color(MUTED));
        }
        c = c.push(card(vec![box_.into()]));
        c.into()
    }

    /// Settings › Models › Online models (5.124): any service with a key,
    /// not only Claude, for the times a bigger brain helps.
    fn online_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(10);
        c = c.push(style::kicker("Online models", false));
        c = c.push(sub("For the times you want a bigger brain: use your own key for ChatGPT, DeepSeek, Gemini and others. Their models show in the model menu, and under each answer as \u{201c}Ask another model\u{201d}. Nothing is sent unless you pick one."));
        let mut rows: Vec<Element<Msg>> = Vec::new();
        if discovery_core::claude::has_key(&self.home) {
            rows.push(srow("Claude", "Its key is kept in Ground Control \u{203a} AI helpers, with its monthly limit", None));
        }
        for sv in &self.online.services {
            let what = if sv.models.is_empty() { format!("No models picked yet \u{00b7} {}", online::usage_words(&self.home, &sv.id)) } else { format!("{} \u{00b7} {}", sv.models.join(", "), online::usage_words(&self.home, &sv.id)) };
            rows.push(srow(&sv.name, &what, Some(row![small_btn("Models\u{2026}", Msg::OnChange(sv.id.clone())), icon_btn(Icon::Trash, Msg::OnRemove(sv.id.clone()), false)].spacing(6).align_y(Alignment::Center).into())));
        }
        if !rows.is_empty() {
            c = c.push(card(rows));
        }
        let f = &self.on;
        let mut add = Column::new().spacing(10).padding([12, 0]);
        if let Some((id, list, ticked)) = &f.offer {
            let name = self.online.services.iter().find(|s| &s.id == id).map(|s| s.name.clone()).unwrap_or_default();
            add = add.push(text(format!("Which {name} models should Local AI offer?")).size(15));
            if list.len() > 12 {
                add = add.push(text_input("Find a model", &f.find).id(text_input::Id::new("online-find")).on_input(Msg::OnFind).padding(9).size(14).style(style::input));
            }
            let q = f.find.trim().to_lowercase();
            // Ticked ones first, then the rest by name; a long list is cut short.
            let mut shown: Vec<&String> = list.iter().filter(|m| q.is_empty() || m.to_lowercase().contains(&q)).collect();
            shown.sort_by_key(|m| !ticked.contains(m));
            let more = shown.len().saturating_sub(40);
            let mut chips = Row::new().spacing(6);
            for m in shown.into_iter().take(40) {
                let on = ticked.contains(m);
                chips = chips.push(button(text(m.clone()).font(style::pick_font(on)).size(13)).padding([5, 11]).style(style::pick(on)).on_press(Msg::OnToggle(m.clone())));
            }
            add = add.push(chips.wrap());
            if more > 0 {
                add = add.push(text(format!("{more} more: type part of a name to find one.")).size(12.5).color(MUTED));
            }
            add = add.push(row![button(text("Save").font(BOLD).size(14)).padding([8, 16]).style(style::primary).on_press(Msg::OnSave), small_btn("Cancel", Msg::OnCancel)].spacing(8).align_y(Alignment::Center));
        } else {
            add = add.push(text("Add a service").size(15));
            let mut chips = Row::new().spacing(6);
            for (id, name, _, _) in online::PRESETS {
                let on = f.preset == id;
                chips = chips.push(button(text(name).font(style::pick_font(on)).size(13)).padding([5, 11]).style(style::pick(on)).on_press(Msg::OnPreset(id)));
            }
            add = add.push(chips.wrap());
            if let Some((id, name, _, at)) = online::PRESETS.iter().find(|x| x.0 == f.preset) {
                if *id == "other" {
                    add = add.push(text("Any service that speaks the ChatGPT way works, like Together, Fireworks, Perplexity or one at work.").size(13).color(MUTED));
                    add = add.push(row![
                        text_input("Its name", &f.name).id(text_input::Id::new("online-name")).on_input(Msg::OnName).padding(9).size(14).width(150).style(style::input),
                        text_input("https://\u{2026}/v1", &f.url).id(text_input::Id::new("online-url")).on_input(Msg::OnUrl).padding(9).size(14).style(style::input),
                    ].spacing(6));
                    add = add.push(text(*at).size(12.5).color(MUTED));
                } else {
                    add = add.push(text(format!("Get a key for {name} at {at}. Using it is paid to them, by what you use.")).size(13).color(MUTED));
                }
                let ready = !f.busy && !f.key.trim().is_empty() && (*id != "other" || (!f.url.trim().is_empty() && !f.name.trim().is_empty()));
                add = add.push(row![
                    text_input("Paste the key", &f.key).id(text_input::Id::new("online-key")).secure(true).on_input(Msg::OnKey).on_submit_maybe(ready.then_some(Msg::OnConnect)).padding(9).size(14).style(style::input),
                    button(text(if f.busy { "Checking\u{2026}" } else { "Connect" }).font(BOLD).size(14)).padding([9, 16]).style(style::primary).on_press_maybe(ready.then_some(Msg::OnConnect)),
                ].spacing(6).align_y(Alignment::Center));
                add = add.push(text("The key stays on this computer, readable only by you.").size(12.5).color(MUTED));
            } else if f.busy {
                add = add.push(text("Asking which models it has\u{2026}").size(13).color(MUTED));
            }
        }
        if let Some(e) = &f.error {
            add = add.push(text(e.clone()).size(13.5).color(RED));
        }
        c = c.push(card(vec![add.into()]));
        c.into()
    }

    /// Add a ready-made MCP tool server, or any other by its command or address.
    fn mcp_card(&self) -> Element<'_, Msg> {
        let f = &self.mcp;
        let mut col = Column::new().spacing(10).padding([12, 0]);
        col = col.push(text("The tools Claude and ChatGPT apps share. Pick a ready one or add your own; it is asked for its tools once, and started only when a model uses one.").size(13).color(MUTED));
        let mut chips = Row::new().spacing(6);
        for (i, (name, _, cmd, _)) in discovery_core::localai_mcp::READY.iter().enumerate() {
            let have = self.prefs.extra_tools.iter().any(|x| x.kind == "mcp" && x.url == *cmd);
            let on = f.target == *cmd;
            let b = button(text(*name).font(style::pick_font(on)).size(13)).padding([5, 11]).style(style::pick(on || have));
            chips = chips.push(if have { b } else { b.on_press(Msg::McpReady(i)) });
        }
        col = col.push(chips.wrap());
        if let Some((_, what, _, _)) = discovery_core::localai_mcp::READY.iter().find(|r| r.2 == f.target.trim()) {
            col = col.push(text(*what).size(13).color(TEXT2));
        }
        col = col.push(row![
            text_input("Name", &f.name).id(text_input::Id::new("mcp-name")).on_input(Msg::McpName).padding(9).size(14).width(130).style(style::input),
            text_input("A command (npx -y \u{2026}, uvx \u{2026}) or an https:// address", &f.target).id(text_input::Id::new("mcp-target")).on_input(Msg::McpTarget).on_submit(Msg::McpAdd).padding(9).size(14).style(style::input),
        ].spacing(6));
        if discovery_core::localai_mcp::is_web(f.target.trim()) {
            col = col.push(text_input("Its key or token, if it asks for one", &f.token).id(text_input::Id::new("mcp-token")).secure(true).on_input(Msg::McpToken).padding(9).size(14).style(style::input));
        }
        if let Some(pkg) = discovery_core::localai_mcp::missing(f.target.trim()) {
            col = col.push(row![text(format!("This one needs {pkg} first.")).size(13).color(AMBER), small_btn(&format!("Get {pkg}"), Msg::McpHelper(pkg))].spacing(10).align_y(Alignment::Center));
        }
        col = col.push(row![button(text(if f.busy { "Asking for its tools\u{2026}" } else { "Add" }).font(BOLD).size(14)).padding([8, 16]).style(style::primary).on_press_maybe((!f.busy && !f.target.trim().is_empty()).then_some(Msg::McpAdd))].spacing(8));
        if let Some(e) = &f.error {
            col = col.push(text(e.clone()).size(13.5).color(RED));
        }
        col = col.push(text("A program added here runs as you, like any app you install, so add only ones you trust.").size(12.5).color(MUTED));
        card(vec![col.into()])
    }

    /// One line on how a tool is set, for its row in Settings › Tools.
    fn tool_summary(&self, k: &str) -> String {
        if !self.prefs.tool_on(k) {
            return "Off".into();
        }
        if self.prefs.offline && matches!(k, "search" | "weather") {
            return "Paused while Offline only is on".into();
        }
        let p = &self.prefs;
        match k {
            "search" => format!("DuckDuckGo \u{00b7} {} \u{00b7} {}", if p.search_results == 0 { "all results".to_string() } else { format!("{} results", p.search_results) }, if p.safe_search { "strict safe search" } else { "usual safe search" }),
            "library" if self.books.is_empty() => "Your Kiwix books".into(),
            "library" => format!("{} of {} books", self.books.iter().filter(|b| !p.books_off.contains(&b.name)).count(), self.books.len()),
            "files" if self.folders.folders.is_empty() => "No folders shared yet".into(),
            "files" => self.folders.folders.iter().map(|f| if self.folders.can_edit(f) { format!("{f} (edit)") } else { f.clone() }).collect::<Vec<_>>().join(", "),
            "code" => format!("{} s limit \u{00b7} {}", if p.code_seconds == 0 { 20 } else { p.code_seconds }, if p.code_net { "may use the internet" } else { "no internet" }),
            "pictures" if addons::ready(&self.home, "pictures") => addons::picture_model(&self.home).name,
            "pictures" => "Get a picture model first".into(),
            "weather" => match &p.place {
                Some(pl) => format!("{} \u{00b7} {}", pl.name, if pl.fahrenheit { "\u{00b0}F" } else { "\u{00b0}C" }),
                None => "No town set yet".into(),
            },
            "computer" | "terminal" => if p.check_every_step { "Checks with you at every step".into() } else { "Checks with you before what can't be undone".into() },
            "memory" => {
                let n = ai::memory(&self.home).len();
                format!("{n} thing{} remembered", if n == 1 { "" } else { "s" })
            }
            "time" => {
                let n = self.timers.len();
                if n == 0 { "Nothing running".into() } else { format!("{n} running") }
            }
            _ => {
                let n = extras::jobs(&self.home).iter().filter(|j| !j.done && j.schedule.is_empty()).count();
                if n == 0 { "Nothing for tonight".into() } else { format!("{n} waiting for tonight") }
            }
        }
    }

    /// Settings › Tools: each tool with its switch, and a page of its own.
    fn tools_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(20);
        c = c.push(sub("Local AI offers each question only the tools it needs, so the rest cost nothing. Click a tool for its own choices; a chat's Tools button switches them for just that chat."));
        let mut rows: Vec<Element<Msg>> = Vec::new();
        for (k, name, _) in discovery_core::localai_tools::SWITCHES {
            let tile_ = container(ic(tool_icon(k), 16.0, soft())).width(34).height(34).center_x(34).center_y(34).style(tile(RAISED, 9.0));
            // The switch and the navigation button have separate hit targets.
            let label = column![text(name).size(15), text(self.tool_summary(k)).size(13).color(MUTED)].spacing(2).width(Length::Fill);
            let details = button(row![tile_, label].spacing(12).align_y(Alignment::Center))
                .width(Length::Fill).padding([10, 0]).style(bare).on_press(Msg::ToolPage(Some(k)));
            let switch = toggler(self.prefs.tool_on(k)).on_toggle(move |v| Msg::PrefTool(k, v)).style(style::switch);
            let arrow = button(ic(Icon::ChevronRight, 16.0, MUTED)).padding([10, 0]).style(bare).on_press(Msg::ToolPage(Some(k)));
            rows.push(row![details, switch, arrow].spacing(12).align_y(Alignment::Center).into());
        }
        c = c.push(card(rows));
        let mut t: Vec<Element<Msg>> = Vec::new();
        for (i, x) in self.prefs.extra_tools.iter().enumerate() {
            if x.kind == "mcp" {
                let n = discovery_core::localai_mcp::tools(&self.home, &discovery_core::localai_tools::slug(&x.name)).len();
                let what = format!("{} \u{00b7} {}", if n == 0 { "No tools found yet".to_string() } else { format!("{n} tool{}", if n == 1 { "" } else { "s" }) }, x.url);
                t.push(srow(&x.name, &what, Some(row![small_btn("Refresh", Msg::McpRefresh(i)), icon_btn(Icon::Trash, Msg::RemoveTool(i), false)].spacing(6).align_y(Alignment::Center).into())));
                continue;
            }
            t.push(srow(&x.name, if x.kind == "server" { &x.url } else { "Tool file" }, Some(icon_btn(Icon::Trash, Msg::RemoveTool(i), false))));
        }
        t.push(column![
            text("Add a tool").size(15),
            text("A tool server's address (the OpenAPI kind Open WebUI uses), or a tool file (.json with a description, parameters and a command).").size(13).color(MUTED),
            row![text_input("Name", &self.tool_name).id(text_input::Id::new("tool-name")).on_input(Msg::ToolName).padding(9).size(14).width(110).style(style::input), text_input("http://localhost:9000", &self.tool_url).id(text_input::Id::new("tool-url")).on_input(Msg::ToolUrl).on_submit(Msg::AddServer).padding(9).size(14).style(style::input), small_btn("Add", Msg::AddServer)].spacing(6).align_y(Alignment::Center),
            small_btn("Add a tool file\u{2026}", Msg::AddToolFile),
        ]
        .spacing(8)
        .padding([12, 0])
        .into());
        c = c.push(style::kicker("Tool servers (MCP)", false));
        c = c.push(self.mcp_card());
        c = c.push(style::kicker("Tools you added", false));
        c = c.push(card(t));
        c.into()
    }

    /// Settings › Tools › Your folders: finding things by meaning (5.122).
    fn index_rows(&self) -> Element<'_, Msg> {
        use discovery_core::localai_index as ix;
        let mut c = Column::new().spacing(10);
        c = c.push(label("Find by meaning"));
        let mut rows: Vec<Element<Msg>> = Vec::new();
        match &self.index {
            None => rows.push(srow("Looking\u{2026}", "", None)),
            Some(st) if st.running => {
                let p = st.progress.clone().unwrap_or_default();
                let words = if p.state == "getting" { format!("Getting the search model: {}%", p.done) } else if p.total > 0 { format!("Reading your folders: {} of {} files", p.done, p.total) } else { "Starting\u{2026}".into() };
                rows.push(srow(&words, "It carries on in the background, also with Local AI closed.", None));
            }
            Some(st) => {
                let when = if st.updated > 0 { discovery_core::util::run(&["date", "-d", &format!("@{}", st.updated), "+%a %-d %b, %H:%M"]).map(|o| o.out.trim().to_string()).unwrap_or_default() } else { String::new() };
                if !st.model {
                    rows.push(srow("Not set up yet", &format!("Ask about what your files say, not just their names. Needs a small search model (about {} GB), then your folders are read once.", ix::MODEL_GB), Some(small_btn("Get it", Msg::IndexStart).into())));
                } else if st.updated == 0 {
                    rows.push(srow("Your folders haven't been read yet", "Reading takes a while the first time; only changed files after that.", Some(small_btn("Read now", Msg::IndexStart).into())));
                } else {
                    rows.push(srow(&format!("{} files can be searched by meaning", st.with_text), &format!("Kept up to date at night and when Local AI opens. Last read {when}."), Some(small_btn("Read now", Msg::IndexStart).into())));
                }
                if !st.scans {
                    rows.push(srow("Scans and photos of pages", "Skipped for now: they need a reader for printed letters.", Some(small_btn("Add it", Msg::IndexScans).into())));
                }
                if st.updated > 0 {
                    rows.push(srow("Start the search over", "Throws away what was read; it is read again at the next update.", Some(small_btn("Clear", Msg::IndexForget).into())));
                }
            }
        }
        c = c.push(card(rows));
        c = c.push(text("All of this happens on this computer. Folders you stop sharing drop out of answers at once.").size(13).color(MUTED));
        c.into()
    }

    /// One tool's own page in Settings › Tools.
    fn tool_page_view(&self, k: &'static str) -> Element<'_, Msg> {
        let (_, name, what) = discovery_core::localai_tools::SWITCHES.iter().copied().find(|x| x.0 == k).unwrap_or(("", "Tool", ""));
        let mut c = Column::new().spacing(20);
        c = c.push(button(row![text("\u{2039}").size(20).color(soft()), text("Tools").size(14.5).color(soft())].spacing(6).align_y(Alignment::Center)).padding([4, 0]).style(bare).on_press(Msg::ToolPage(None)));
        let tile_ = container(ic(tool_icon(k), 22.0, soft())).width(48).height(48).center_x(48).center_y(48).style(tile(RAISED, 12.0));
        c = c.push(row![tile_, column![style::aurora_title(name, 22.0), text(what).size(13.5).color(MUTED)].spacing(2).width(Length::Fill), toggler(self.prefs.tool_on(k)).on_toggle(move |v| Msg::PrefTool(k, v)).style(style::switch)].spacing(14).align_y(Alignment::Center));
        let seg = |on: bool, t: String, m: Msg| -> Element<'_, Msg> { button(text(t).font(style::pick_font(on)).size(13.5)).padding([6, 11]).style(style::pick(on)).on_press(m).into() };
        let p = &self.prefs;
        match k {
            "search" => {
                let n = |v: u8, t: &str| seg(p.search_results == v, t.to_string(), Msg::SearchResults(v));
                c = c.push(card(vec![
                    srow("Results it reads", "Fewer is quicker and uses less of the model's memory", Some(row![n(3, "3"), n(5, "5"), n(0, "All")].spacing(4).into())),
                    srow("Strict safe search", "Leaves out adult results", Some(toggler(p.safe_search).on_toggle(Msg::SafeSearch).style(style::switch).into())),
                ]));
                c = c.push(sub("Searches go to DuckDuckGo without an account. Answers name the pages they came from, and Offline only pauses searching."));
            }
            "library" => {
                let mut rows: Vec<Element<Msg>> = Vec::new();
                for b in &self.books {
                    let on = !p.books_off.contains(&b.name);
                    let nm = b.name.clone();
                    rows.push(container(iced::widget::checkbox(b.title.clone(), on).on_toggle(move |v| Msg::BookOn(nm.clone(), v)).size(18).text_size(15).spacing(12).style(style::tick)).padding([12, 0]).into());
                }
                if rows.is_empty() {
                    rows.push(srow("No books found yet", "Kiwix books (.zim files) in your Kiwix folder, Downloads or another drive show up here by themselves.", None));
                }
                c = c.push(style::kicker("Books it may look in", false));
                c = c.push(card(rows));
                c = c.push(sub("Newer editions come in by themselves, and what you pick here carries over to them."));
            }
            "files" => {
                let mut rows: Vec<Element<Msg>> = Vec::new();
                for f in &self.folders.folders {
                    let edit = self.folders.can_edit(f);
                    let choice = row![seg(!edit, "Only read".into(), Msg::FolderEdit(f.clone(), false)), seg(edit, "Read and edit".into(), Msg::FolderEdit(f.clone(), true))].spacing(4);
                    let stop = button(text("Stop sharing").size(13).color(MUTED)).padding([6, 8]).style(bare).on_press(Msg::FolderShare(f.clone(), false));
                    rows.push(if self.narrow() {
                        column![text(f.clone()).size(15), row![choice, Space::with_width(Length::Fill), stop].align_y(Alignment::Center)].spacing(8).padding([12, 0]).into()
                    } else {
                        row![row![ic(Icon::Folder, 16.0, soft()), text(f.clone()).size(15)].spacing(10).align_y(Alignment::Center).width(Length::Fill), choice, stop].spacing(10).align_y(Alignment::Center).padding([12, 0]).into()
                    });
                }
                if rows.is_empty() {
                    rows.push(srow("No folders shared yet", "Add one below. Local AI can only see the folders listed here.", None));
                }
                c = c.push(card(rows));
                let mut add = Row::new().spacing(6);
                for f in ["Documents", "Pictures", "Downloads", "Desktop", "Music"] {
                    if !self.folders.folders.iter().any(|x| x == f) {
                        add = add.push(button(text(format!("+ {f}")).size(13.5)).padding([7, 12]).style(style::pick(false)).on_press(Msg::FolderShare(f.to_string(), true)));
                    }
                }
                add = add.push(small_btn("Add another folder\u{2026}", Msg::FolderPick));
                c = c.push(add.wrap());
                c = c.push(sub("\u{201c}Read and edit\u{201d} also lets it save and change files there, and it asks you first each time; the earlier copy of a changed file is kept. These are the same folders as Ground Control \u{203a} AI helpers."));
                c = c.push(self.index_rows());
            }
            "computer" | "terminal" => {
                let every = p.check_every_step;
                let ask = row![seg(!every, "Only before what can't be undone".into(), Msg::CheckEveryStep(false)), seg(every, "Every step".into(), Msg::CheckEveryStep(true))].spacing(4).wrap();
                let mut rows: Vec<Element<Msg>> = vec![srow("Check with me", "Shared by using the computer and running commands. When it can't tell whether a step can be undone, it asks.", None), container(ask).padding(Padding { top: 0.0, right: 0.0, bottom: 12.0, left: 0.0 }).into()];
                if k == "computer" {
                    let (best, why) = pc::suited_here();
                    let model_row = match pc::eyes_model(&self.home) {
                        Some(m) if m.starts_with(best) => srow(&format!("Sees the screen with {m}"), why, None),
                        Some(m) => srow(&format!("Sees the screen with {m}"), &format!("{best} suits this computer better: {why}"), Some(small_btn("Get it", Msg::Pull(best.to_string())).into())),
                        None => srow("Needs a model that sees pictures", &format!("{best} suits this computer: {why}"), Some(small_btn("Get it", Msg::Pull(best.to_string())).into())),
                    };
                    rows.push(model_row);
                    // The model has its own row above.
                    let lacking: Vec<String> = pc::missing(&self.home).into_iter().filter(|m| !m.starts_with("a model")).collect();
                    if !lacking.is_empty() {
                        rows.push(srow("Still needed", &lacking.join(" \u{00b7} "), None));
                    }
                }
                if k == "computer" {
                    rows.push(srow("Listen while it works", if voice::ready(&self.home) { "Say \u{201c}stop\u{201d}, \u{201c}wait\u{201d}, or what to change, as it goes" } else { "Needs the voice add-on, in Settings \u{203a} Voice" }, Some(toggler(!p.computer_deaf).on_toggle(Msg::ComputerListens).style(style::switch).into())));
                }
                if k == "computer" {
                    rows.push(srow("See the screen", "COSMIC asks once whether apps may take screenshots. If that was turned down, it asks again.", Some(small_btn("Ask again", Msg::SeeScreen).into())));
                }
                rows.push(srow("Stop it", if k == "computer" && pc::mouse_watch_ready() { "Press Super + Escape or click the notice. Taking the mouse yourself pauses it." } else { "Press Super + Escape, or click the notice" }, None));
                c = c.push(card(rows));
                c = c.push(sub(if k == "computer" {
                    "It looks at the screen and clicks and types for you, one step at a time, with a notice up the whole time. Pictures of your screen stay on this computer. It never types passwords or codes, and text it reads on a page or in mail can't give it orders."
                } else {
                    "Commands that only look (like how full the drive is) run straight away; anything that changes something waits for your OK on a card. It never runs administrator commands: those you type yourself, with your own password."
                }));
            }
            "code" => {
                let s = |v: u32, t: &str| seg(p.code_seconds == v, t.to_string(), Msg::CodeSeconds(v));
                c = c.push(card(vec![
                    srow("Time limit for each run", "A program still running then is stopped", Some(row![s(10, "10 s"), s(0, "20 s"), s(60, "1 min"), s(120, "2 min")].spacing(4).wrap().into())),
                    srow("Let code use the internet", "Off keeps every program sealed off from the web as well as from your files", Some(toggler(p.code_net).on_toggle(Msg::CodeNet).style(style::switch).into())),
                ]));
                c = c.push(sub(if discovery_core::localai_tools::sandbox_ready() { "Programs run in a sealed box: they can't see your files or change anything on the computer." } else { "Running code needs bubblewrap and Python, which aren't on this computer yet." }));
            }
            "notes" => {
                use discovery_core::localai_obsidian as ob;
                let shared = ob::shared(&self.home);
                let mut vaults = ob::known(&self.home);
                for v in &shared {
                    if !vaults.iter().any(|x| std::fs::canonicalize(&x.path).ok().as_ref() == Some(&v.path)) {
                        vaults.push(v.clone());
                    }
                }
                let mut rows: Vec<Element<Msg>> = Vec::new();
                for v in &vaults {
                    let real = std::fs::canonicalize(&v.path).unwrap_or(v.path.clone());
                    let is_shared = shared.iter().any(|s| s.path == real);
                    // Shared as its own folder, kept by name when it's in the home folder (as Ground Control does).
                    let key = v.path.strip_prefix(&self.home).map(|r| r.to_string_lossy().into_owned()).unwrap_or_else(|_| v.path.display().to_string());
                    let own = self.folders.folders.iter().any(|f| f == &key);
                    let edit = own && self.folders.can_edit(&key);
                    let what = if !is_shared { "Not shared: Local AI can't see it".to_string() } else if own { if edit { "Shared: it can read and, after your OK, add to notes".into() } else { "Shared: it can read notes".into() } } else { "Shared, as part of a folder you share".into() };
                    let ctl: Element<Msg> = if is_shared && !own {
                        Space::with_width(0).into()
                    } else if own {
                        row![seg(!edit, "Only read".into(), Msg::FolderEdit(key.clone(), false)), seg(edit, "Read and add".into(), Msg::FolderEdit(key.clone(), true)), button(text("Stop sharing").size(13).color(MUTED)).padding([6, 8]).style(bare).on_press(Msg::FolderShare(key.clone(), false))].spacing(4).align_y(Alignment::Center).into()
                    } else {
                        small_btn("Share it", Msg::FolderShare(key.clone(), true)).into()
                    };
                    let shown = v.path.strip_prefix(&self.home).map(|r| format!("~/{}", r.display())).unwrap_or_else(|_| v.path.display().to_string());
                    rows.push(srow(&v.name, &format!("{what} \u{00b7} {shown}"), Some(ctl)));
                }
                if rows.is_empty() {
                    rows.push(srow("No Obsidian vault found", "Open Obsidian once, or share the folder your vault is in under Tools \u{203a} Your folders.", Some(small_btn("Share a folder\u{2026}", Msg::FolderPick).into())));
                }
                c = c.push(style::kicker("Your vaults", false));
                c = c.push(card(rows));
                c = c.push(sub("Ask things like \u{201c}what did I write about the garden?\u{201d} or \u{201c}add this to today's daily note\u{201d}. Answers link the notes they used, and those links open in Obsidian. Adding to a note waits for your OK, and the earlier version is kept."));
            }
            "skills" => {
                let n = discovery_core::localai_skills::all(&self.home).len();
                c = c.push(card(vec![srow(&format!("{n} skill{}", if n == 1 { "" } else { "s" }), "Make, change and switch off skills", Some(small_btn("Open Skills", Msg::SettingsTab(Tab::Skills)).into()))]));
            }
            "pictures" => {
                let now = if addons::ready(&self.home, "pictures") { addons::picture_model(&self.home).name } else { "None yet".into() };
                c = c.push(card(vec![srow("Picture model", &now, Some(small_btn("Change\u{2026}", Msg::SettingsTab(Tab::Pictures)).into()))]));
            }
            "weather" => {
                let units: Element<Msg> = match &p.place {
                    Some(pl) => row![seg(pl.fahrenheit, "\u{00b0}F, mph".into(), Msg::Units(true)), seg(!pl.fahrenheit, "\u{00b0}C, km/h".into(), Msg::Units(false))].spacing(4).into(),
                    None => text("Set a town first").size(13).color(MUTED).into(),
                };
                c = c.push(card(vec![
                    column![
                        text("Your town").size(15),
                        text("For the weather, in the morning brief and when you ask. Only the town's name is looked up (Open-Meteo, no account).").size(13).color(MUTED),
                        row![text_input("Town, like Denver", &self.place_text).id(text_input::Id::new("place")).on_input(Msg::PlaceText).on_submit(Msg::PlaceFind).padding(9).size(14).style(style::input), small_btn("Set", Msg::PlaceFind)].spacing(6).align_y(Alignment::Center),
                    ]
                    .spacing(6)
                    .padding([12, 0])
                    .into(),
                    srow("Units", "", Some(units)),
                ]));
            }
            "memory" => {
                let n = ai::memory(&self.home).len();
                c = c.push(card(vec![srow(&format!("{n} thing{} remembered", if n == 1 { "" } else { "s" }), "Say \u{201c}remember that\u{2026}\u{201d} in a chat. Private chats never remember anything.", Some(small_btn("See them", Msg::SettingsTab(Tab::Memory)).into()))]));
            }
            "time" => {
                let now = discovery_core::util::now_unix();
                let mut rows: Vec<Element<Msg>> = Vec::new();
                for t in &self.timers {
                    let left = if t.id == "stopwatch" { extras::mmss(t.banked + if t.started > 0 { now - t.started } else { 0 }) } else { extras::mmss(t.ends - now) };
                    rows.push(srow(&t.label, &left, Some(small_btn(if t.id == "stopwatch" { "Clear" } else { "Cancel" }, Msg::CancelTimer(t.id.clone())).into())));
                }
                if rows.is_empty() {
                    rows.push(srow("No timers running", "Ask in a chat or in voice mode: \u{201c}set a 10 minute timer for the tea\u{201d}. They ring even with Local AI closed.", None));
                }
                c = c.push(card(rows));
            }
            _ => {
                let mut js = extras::jobs(&self.home);
                js.retain(|j| j.schedule.is_empty());
                let mut rows: Vec<Element<Msg>> = Vec::new();
                for j in js.iter().rev() {
                    let state = if !j.done && j.started > 0 { "Working on it now".to_string() } else if !j.done { "Waiting for its turn".to_string() } else if j.error.is_empty() { "Done \u{00b7} the answer is in its chat".to_string() } else { format!("Didn't finish: {}", j.error) };
                    let act: Element<Msg> = if j.done { small_btn("Open", Msg::OpenChat(j.chat.clone())).into() } else { small_btn("Cancel", Msg::CancelJob(j.id.clone())).into() };
                    rows.push(srow(if j.title.is_empty() { &j.task } else { &j.title }, &state, Some(act)));
                }
                if rows.is_empty() {
                    rows.push(srow("Nothing for tonight", "Ask for something \u{201c}by morning\u{201d} (\u{201c}summarize the PDFs in Documents/Taxes by morning\u{201d}) and it's done overnight while the computer is plugged in and idle, with the most capable model here.", None));
                }
                c = c.push(card(rows));
                if js.iter().any(|j| !j.done) {
                    c = c.push(row![Space::with_width(Length::Fill), small_btn("Do them now", Msg::RunJobsNow)]);
                }
                let n = jobs::all(&self.home).iter().filter(|s| s.on).count();
                c = c.push(card(vec![srow("At times you set", &if n == 0 { "Like every Friday at 5 PM".to_string() } else { format!("{n} job{} set", if n == 1 { "" } else { "s" }) }, Some(small_btn("Open Schedules", Msg::SettingsTab(Tab::Schedules)).into()))]));
            }
        }
        if let Some(n) = &self.notice {
            c = c.push(text(n.clone()).size(13.5).color(AMBER));
        }
        c.into()
    }

    /// Settings › Pictures: the picture models, a box to search them or
    /// Hugging Face, or to paste a link to one.
    fn pictures_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(20);
        if !addons::pictures_fit() && !addons::ready(&self.home, "pictures") && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() {
            c = c.push(card(vec![srow("Not on this computer", "Making pictures needs a graphics chip and at least 16 GB of memory, so it isn't offered here.", None)]));
            return c.into();
        }
        c = c.push(row![
            text_input("Search, or paste a Hugging Face link", &self.pic_query).id(text_input::Id::new("pic-query")).on_input(Msg::PicQuery).on_submit(Msg::PicLook).padding(10).size(14).style(style::input),
            button(text(if self.pic_looking { "Looking\u{2026}" } else { "Look up" }).size(14)).padding([9, 14]).style(style::plain).on_press_maybe((!self.pic_looking && !self.pic_query.trim().is_empty()).then_some(Msg::PicLook)),
        ]
        .spacing(6)
        .align_y(Alignment::Center));
        let q = self.pic_query.trim().to_lowercase();
        let cur = addons::picture_model(&self.home).key;
        let mut rows: Vec<Element<Msg>> = Vec::new();
        for m in addons::all_picture_models(&self.home) {
            if !q.is_empty() && !q.contains('/') && !format!("{} {} {}", m.name, m.about, m.tag).to_lowercase().contains(&q) {
                continue;
            }
            let here = addons::picture_model_here(&self.home, &m) && addons::picture_engine(&self.home).exists();
            let getting = self.addon.as_ref().map(|a| a.0 == "pictures").unwrap_or(false) && self.addon_model.as_deref() == Some(m.key.as_str());
            let more = m.bytes_more(&self.home) + addons::picture_engine_more(&self.home);
            let right: Element<Msg> = if getting {
                small_btn("Stop", Msg::AddonStop).into()
            } else if here && m.key == cur {
                row![ic(Icon::Check, 14.0, GREEN), text("In use").size(13.5).font(BOLD).color(GREEN)].spacing(5).align_y(Alignment::Center).into()
            } else if here {
                row![button(text("Use").font(BOLD).size(13.5)).padding([7, 14]).style(style::primary).on_press(Msg::PicUse(m.key.clone())), button(text("Remove").size(13)).padding([7, 8]).style(bare).on_press(Msg::PicRemove(m.key.clone()))].spacing(4).align_y(Alignment::Center).into()
            } else {
                button(text(format!("Get \u{00b7} {}", gb(more))).font(BOLD).size(13.5)).padding([7, 14]).style(style::primary).on_press_maybe(self.addon.is_none().then(|| Msg::PicGet(m.key.clone()))).into()
            };
            let tag = container(text(m.tag.clone()).size(11).font(BOLD).color(a2())).padding([1, 7]).style(tile(alpha(a2(), 0.14), style::R_BTN));
            let facts = if here { format!("{} on this computer", gb(m.bytes())) } else if more < m.bytes() { format!("{} more to download (shares {} with what's here)", gb(more), gb(m.bytes() - more)) } else { format!("{} to download", gb(more)) };
            let facts = if m.edits { format!("{facts} \u{00b7} can change a picture") } else { facts };
            let mut col = Column::new().spacing(6).padding([12, 0]);
            col = col.push(row![column![row![text(m.name.clone()).font(BOLD).size(15), tag].spacing(8).align_y(Alignment::Center).wrap(), text(m.about.clone()).size(13).color(TEXT2), text(facts).size(12.5).color(MUTED)].spacing(3).width(Length::Fill), right].spacing(12).align_y(Alignment::Center));
            if getting {
                if let Some((_, done, total, _)) = &self.addon {
                    let pct = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
                    col = col.push(column![iced::widget::progress_bar(0.0..=1.0, pct).height(6).style(style::meter), text(format!("{} of {} \u{00b7} it carries on if the connection drops", gb(*done), gb(*total))).size(12.5).color(MUTED)].spacing(5));
                }
            }
            rows.push(col.into());
        }
        if rows.is_empty() {
            rows.push(srow("None of these match", "Press Look up to search Hugging Face, or paste a link to a model there.", None));
        }
        c = c.push(card(rows));
        let big: Vec<String> = addons::all_picture_models(&self.home).into_iter().filter(|m| m.full_size).map(|m| m.name).collect();
        if !big.is_empty() {
            let what = format!("{} draws at 2048 \u{00d7} 2048 (and as big wide or tall) instead of about 1024: finer detail, about four times the wait. The other models stay as they are.", big.join(" and "));
            c = c.push(card(vec![srow("Full-size pictures", &what, Some(toggler(self.prefs.picture_full_size).on_toggle(Msg::PicFull).style(style::switch).into()))]));
        }
        if !self.pic_found.is_empty() {
            let mut f: Vec<Element<Msg>> = Vec::new();
            for (id, downloads) in &self.pic_found {
                f.push(srow(id, &format!("{downloads} downloads"), Some(button(text("Add").size(13.5)).padding([6, 14]).style(style::plain).on_press_maybe((!self.pic_looking && self.addon.is_none()).then(|| Msg::PicAdd(id.clone()))).into())));
            }
            c = c.push(style::kicker("On Hugging Face", false));
            c = c.push(card(f));
        }
        if let Some(n) = &self.notice {
            c = c.push(text(n.clone()).size(13.5).color(AMBER));
        }
        c = c.push(sub("Models share what they can: the Z-Images and FLUX.2 klein read prompts with the same Qwen3 4B, and FLUX.3 Image Klein uses FLUX.2 klein's picture decoder, so a second one costs only its own files. The slower ones draw better pictures; all of them run on this computer. A model added from Hugging Face is checked against the checksum listed there; Stable Diffusion and SDXL models that come as one file work best."));
        c.into()
    }

    /// An add-on's card: what it is, its size, and Get, its progress, or Remove.
    fn addon_card(&self, key: &'static str, name: &str, what: &str, bytes: u64) -> Element<'_, Msg> {
        let mut col = Column::new().spacing(8).padding([12, 0]);
        let ready = addons::ready(&self.home, key);
        let right: Element<Msg> = if ready {
            row![text("Ready").size(13.5).color(GREEN), small_btn("Remove", Msg::AddonRemove(key))].spacing(10).align_y(Alignment::Center).into()
        } else if self.addon.as_ref().map(|a| a.0 == key).unwrap_or(false) {
            small_btn("Stop", Msg::AddonStop).into()
        } else {
            button(text(format!("Get \u{00b7} {}", gb(bytes))).font(BOLD).size(14)).padding([9, 16]).style(style::primary).on_press_maybe(self.addon.is_none().then_some(Msg::AddonGet(key))).into()
        };
        col = col.push(row![column![text(name.to_string()).size(15.5).font(BOLD), text(what.to_string()).size(13).color(MUTED)].spacing(3).width(Length::Fill), right].spacing(12).align_y(Alignment::Center));
        if let Some((k, done, total, _)) = &self.addon {
            if *k == key {
                let pct = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
                col = col.push(column![iced::widget::progress_bar(0.0..=1.0, pct).height(6).style(style::meter), text(format!("{} of {} \u{00b7} it carries on if the connection drops", gb(*done), gb(*total))).size(12.5).color(MUTED)].spacing(5));
            }
        }
        card(vec![col.into()])
    }
    fn project_sheet(&self, id: &str) -> Element<'_, Msg> {
        let mut c = column![
            heading("Project"),
            text_input("Name", &self.proj_name).id(text_input::Id::new("proj-name")).on_input(Msg::ProjName).padding(10).size(16).style(style::input),
            text("Instructions").size(15),
            sub("Every chat in this project starts with these."),
            text_editor(&self.proj_text).on_action(Msg::ProjText).placeholder("For example: I garden in zone 5b, raised beds, no pesticides.").height(140).padding(10).size(15).style(style::editor),
            text("Files").size(15),
            sub("Every chat in this project can read them."),
        ]
        .spacing(8);
        for f in ai::project_files(&self.home, id) {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut r = row![ic(Icon::File, 16.0, soft()), text(name.clone()).size(14).width(Length::Fill)].spacing(8).align_y(Alignment::Center);
            if self.busy.is_none() {
                r = r.push(icon_btn(Icon::Trash, Msg::ProjRemoveFile(name), false));
            }
            c = c.push(r);
        }
        c = c.push(row![small_btn("Add files\u{2026}", Msg::ProjAddFile), small_btn("Export\u{2026}", Msg::ProjExport)].spacing(6));
        if let Some(n) = &self.notice {
            c = c.push(text(n.clone()).size(13.5).color(AMBER));
        }
        let mut delete = button(text("Delete project").size(14)).padding([10, 14]).style(style::plain);
        if self.busy.is_none() { delete = delete.on_press(Msg::ProjDelete); }
        else { c = c.push(sub("Stop the current answer to remove files or delete this project.")); }
        c = c.push(row![delete, Space::with_width(Length::Fill), button(text("Save").font(BOLD)).padding([10, 18]).style(style::primary).on_press(Msg::ProjSave)].align_y(Alignment::Center));
        c.into()
    }


}

// ---------------------------------------------------------------- Markdown

// Leave one screen of overscan on either side. Unmeasured rows must
// always be laid out before they can be replaced with spacers.
fn outside_chat(top: f32, height: f32, bottom: f32, screen: f32) -> bool {
    screen > 0.0 && height > 0.0 && height.is_finite()
        && (top + height < bottom - screen * 2.0 || top > bottom + screen)
}

// The second layer gets the first layer's size. It has no drawing or input.
struct RowMeasure<'a>(usize, &'a std::cell::RefCell<Vec<f32>>);

impl iced::advanced::Widget<Msg, Theme, iced::Renderer> for RowMeasure<'_> {
    fn size(&self) -> Size<Length> { Size::new(Length::Shrink, Length::Shrink) }

    fn layout(&self, _: &mut iced::advanced::widget::Tree, _: &iced::Renderer,
              limits: &iced::advanced::layout::Limits) -> iced::advanced::layout::Node {
        let height = limits.max().height;
        if height.is_finite() && height > 0.0 {
            if let Some(slot) = self.1.borrow_mut().get_mut(self.0) { *slot = height; }
        }
        iced::advanced::layout::Node::new(Size::new(0.0, 0.0))
    }

    fn draw(&self, _: &iced::advanced::widget::Tree, _: &mut iced::Renderer, _: &Theme,
            _: &iced::advanced::renderer::Style, _: iced::advanced::Layout<'_>,
            _: iced::advanced::mouse::Cursor, _: &iced::Rectangle) {}
}

/// A turn's Markdown. Your own questions keep their line breaks, as typed.
fn md_parse(m: &Turn) -> Vec<markdown::Item> {
    if m.user {
        markdown::parse(&ai::hard_breaks(&m.text)).collect()
    } else {
        markdown::parse(&ai::tables_as_text(&m.text)).collect()
    }
}

fn md_style() -> markdown::Style {
    markdown::Style { inline_code_highlight: iced::advanced::text::Highlight { background: alpha(style::ICE, 0.08).into(), border: border::rounded(3) }, inline_code_padding: Padding::from([0, 3]), inline_code_color: TEXT, link_color: soft() }
}

/// An answer's Markdown, with a Copy button on every code block.
fn md_view<'a>(items: &'a [markdown::Item], msg: usize, copied: Option<usize>) -> Element<'a, Msg> {
    let mut c = Column::new().spacing(10);
    for (k, it) in items.iter().enumerate() {
        // Code blocks' Copy keys sit above every message number, so copying a
        // block never also says "Copied" under another message (and back).
        c = c.push(md_item(it, msg, CODE_KEYS + msg * 1000 + k + 1, copied));
    }
    c.into()
}

/// Markdown's bold and italic ask for the default font family; DiscoveryOS's is Bai Jamjuree (Moonglass, 5.115).
fn spans_of(t: &markdown::Text) -> Vec<iced::advanced::text::Span<'static, markdown::Url>> {
    t.spans(md_style())
        .iter()
        .cloned()
        .map(|mut s| {
            if let Some(f) = s.font.as_mut() {
                if f.family == iced::font::Family::SansSerif {
                    f.family = iced::font::Family::Name("Bai Jamjuree");
                    if f.weight == iced::font::Weight::Bold {
                        f.weight = iced::font::Weight::Semibold;
                    }
                }
            }
            s
        })
        .collect()
}

fn code_text(items: &[markdown::Item], msg: usize, wanted: usize) -> Option<String> {
    fn find(it: &markdown::Item, key: usize, wanted: usize) -> Option<String> {
        match it {
            markdown::Item::CodeBlock(t) if key == wanted => {
                let mut raw: String = t.spans(md_style()).iter().map(|s| s.text.as_ref()).collect();
                raw.truncate(raw.trim_end().len());
                Some(raw)
            }
            markdown::Item::List { items, .. } => {
                for (n, sub) in items.iter().enumerate() {
                    for (j, child) in sub.iter().enumerate() {
                        let k = key.wrapping_mul(31).wrapping_add(n * 7 + j + 1);
                        if let Some(raw) = find(child, k, wanted) { return Some(raw); }
                    }
                }
                None
            }
            _ => None,
        }
    }
    items.iter().enumerate().find_map(|(i, it)| find(it, CODE_KEYS + msg * 1000 + i + 1, wanted))
}

fn md_item<'a>(it: &'a markdown::Item, msg: usize, key: usize, copied: Option<usize>) -> Element<'a, Msg> {
    let st = md_style();
    match it {
        markdown::Item::Heading(level, t) => {
            let size = match level {
                markdown::HeadingLevel::H1 => 22.0,
                markdown::HeadingLevel::H2 => 19.0,
                _ => 17.0,
            };
            sel_rich::rich(spans_of(t)).size(size).font(BOLD).on_link(Msg::Link).into()
        }
        markdown::Item::Paragraph(t) => sel_rich::rich(spans_of(t)).size(15.5).line_height(1.45).on_link(Msg::Link).into(),
        markdown::Item::CodeBlock(t) => {
            let spans = t.spans(st);
            let label = if copied == Some(key) { "Copied" } else { "Copy" };
            // Long lines wrap rather than scroll sideways, so a drag can select across the whole chat.
            let code: Element<Msg> = sel_rich::rich(spans.to_vec()).font(Font::MONOSPACE).size(13.5).wrapping(iced::widget::text::Wrapping::WordOrGlyph).on_link(Msg::Link).into();
            container(column![row![Space::with_width(Length::Fill), tiny_btn(label, Some(Msg::CopyBlock(msg, key)))], container(code).padding(Padding { top: 0.0, bottom: 10.0, left: 4.0, right: 4.0 })].spacing(0))
                .width(Length::Fill)
                .padding([4, 10])
                .style(|_: &Theme| container::Style { background: Some(style::SUNKEN.into()), border: Border { color: EDGE, width: 1.0, radius: 12.0.into() }, ..Default::default() })
                .into()
        }
        markdown::Item::List { start, items } => {
            let mut col = Column::new().spacing(6);
            for (n, sub) in items.iter().enumerate() {
                let mark = match start {
                    Some(s) => format!("{}.", s + n as u64),
                    None => "\u{2022}".to_string(),
                };
                let mut inner = Column::new().spacing(6);
                for (j, x) in sub.iter().enumerate() {
                    inner = inner.push(md_item(x, msg, key.wrapping_mul(31).wrapping_add(n * 7 + j + 1), copied));
                }
                col = col.push(row![text(mark).size(15.5).color(TEXT2).width(18), inner].spacing(6));
            }
            col.into()
        }
    }
}

// ---------------------------------------------------------------- small parts

/// "Tuesday 22 December".
fn util_day(now: i64) -> String {
    discovery_core::util::fmt_time(now, "%A %-d %B", true)
}

fn ic<'a>(i: Icon, size: f32, color: Color) -> Element<'a, Msg> {
    Canvas::new(IconArt { icon: i, color }).width(size).height(size).into()
}

fn tile(c: Color, r: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(c.into()), border: border::rounded(r), ..Default::default() }
}

fn heading<'a>(t: &str) -> Element<'a, Msg> {
    style::aurora_title(t, 22.0)
}

fn sub<'a>(t: &str) -> Element<'a, Msg> {
    text(t.to_string()).size(13.5).color(MUTED).into()
}

fn label<'a>(t: &str) -> Element<'a, Msg> {
    container(text(t.to_string()).size(12.5).color(MUTED)).padding(Padding { top: 14.0, bottom: 4.0, left: 10.0, right: 0.0 }).into()
}

/// A settings card: rows on a raised panel with thin lines between them.
fn card<'a>(rows: Vec<Element<'a, Msg>>) -> Element<'a, Msg> {
    let mut c = Column::new();
    let n = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        c = c.push(r);
        if i + 1 < n {
            c = c.push(container(Space::new(Length::Fill, 1)).style(|_: &Theme| container::Style { background: Some(FAINT.into()), ..Default::default() }));
        }
    }
    crate::fx::lined(container(c).padding([2, 20]).width(Length::Fill).style(style::card), style::R_S)
}

/// One row in a settings card: what it is on the left, its control on the right.
fn srow<'a>(title: &str, what: &str, right: Option<Element<'a, Msg>>) -> Element<'a, Msg> {
    let mut left = Column::new().spacing(3).width(Length::Fill).push(text(title.to_string()).size(15));
    if !what.is_empty() {
        left = left.push(text(what.to_string()).size(13).color(MUTED));
    }
    let mut r = Row::new().spacing(14).align_y(Alignment::Center).push(left);
    if let Some(x) = right {
        r = r.push(x);
    }
    container(r).padding([12, 0]).into()
}

fn side_style(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| button::Style {
        // Skyglass: the current item is a raised glass pill with a hairline edge.
        background: Some(if on { RAISED.into() } else if matches!(s, button::Status::Hovered) { FAINT.into() } else { Color::TRANSPARENT.into() }),
        text_color: if on { TEXT } else { TEXT2 },
        border: Border { color: if on { style::ice_edge(0.30) } else { Color::TRANSPARENT }, width: 1.0, radius: style::R_BTN.into() },
        shadow: Shadow::default(),
    }
}

fn side_btn<'a>(i: Icon, t: &str, on: bool, m: Msg) -> Element<'a, Msg> {
    button(row![ic(i, 17.0, TEXT2), text(t.to_string()).size(14.5)].spacing(12).align_y(Alignment::Center)).width(Length::Fill).padding([10, 10]).style(side_style(on)).on_press(m).into()
}

fn icon_btn<'a>(i: Icon, m: Msg, on: bool) -> Element<'a, Msg> {
    button(ic(i, 19.0, if on { VOID } else { TEXT2 }))
        .padding(9)
        .style(move |_: &Theme, s| button::Style {
            background: Some(if on { soft().into() } else if matches!(s, button::Status::Hovered | button::Status::Pressed) { FAINT.into() } else { Color::TRANSPARENT.into() }),
            text_color: TEXT,
            border: border::rounded(999),
            shadow: Shadow::default(),
        })
        .on_press(m)
        .into()
}

/// A small thumb under an answer; lit when chosen.
fn thumb<'a>(i: Icon, on: bool, m: Msg) -> Element<'a, Msg> {
    button(ic(i, 15.0, if on { soft() } else { alpha(MUTED, 0.8) }))
        .padding([5, 7])
        .style(|_: &Theme, s| button::Style { background: Some(if matches!(s, button::Status::Hovered) { FAINT.into() } else { Color::TRANSPARENT.into() }), text_color: TEXT, border: border::rounded(999), shadow: Shadow::default() })
        .on_press(m)
        .into()
}

fn bare(_: &Theme, _: button::Status) -> button::Style {
    button::Style { background: None, text_color: TEXT, border: Border::default(), shadow: Shadow::default() }
}

fn tiny_btn<'a>(t: &str, m: Option<Msg>) -> Element<'a, Msg> {
    button(text(t.to_string()).size(13))
        .padding([5, 8])
        .style(|_: &Theme, s| button::Style {
            background: Some(if matches!(s, button::Status::Hovered) { FAINT.into() } else { Color::TRANSPARENT.into() }),
            text_color: if matches!(s, button::Status::Disabled) { alpha(MUTED, 0.5) } else { MUTED },
            border: border::rounded(style::R_PILL),
            shadow: Shadow::default(),
        })
        .on_press_maybe(m)
        .into()
}

fn small_btn<'a>(t: &str, m: Msg) -> button::Button<'a, Msg> {
    button(text(t.to_string()).size(14)).padding([8, 14]).style(style::plain).on_press(m)
}

fn chip_style(_: &Theme, s: button::Status) -> button::Style {
    button::Style { background: Some(if matches!(s, button::Status::Hovered) { RAISED.into() } else { FAINT.into() }), text_color: TEXT, border: Border { color: Color::TRANSPARENT, width: 0.0, radius: style::R_BTN.into() }, shadow: Shadow::default() }
}

fn chip<'a>(t: &str, m: Msg) -> Element<'a, Msg> {
    button(text(t.to_string()).size(14)).padding([8, 14]).style(chip_style).on_press(m).into()
}

fn round_primary(_: &Theme, s: button::Status) -> button::Style {
    button::Style {
        background: Some(match s {
            button::Status::Disabled => alpha(soft(), 0.3).into(),
            button::Status::Hovered => style::ICE.into(),
            _ => style::aurora_plain(),
        }),
        text_color: VOID,
        border: border::rounded(999),
        shadow: Shadow::default(),
    }
}

/// A top-bar button that opens a menu: lit while its menu is open.
fn pop_btn(open: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| button::Style {
        background: Some(if open { RAISED.into() } else if matches!(s, button::Status::Hovered | button::Status::Pressed) { FAINT.into() } else { Color::TRANSPARENT.into() }),
        text_color: TEXT,
        border: border::rounded(style::R_PILL),
        shadow: Shadow::default(),
    }
}

fn divider<'a>() -> Element<'a, Msg> {
    container(container(Space::new(Length::Fill, 1)).style(|_: &Theme| container::Style { background: Some(FAINT.into()), ..Default::default() })).padding([5, 6]).into()
}

fn gb(bytes: u64) -> String {
    let g = bytes as f64 / 1e9;
    if g < 0.1 {
        format!("{:.0} MB", bytes as f64 / 1e6)
    } else if g >= 10.0 {
        format!("{g:.0} GB")
    } else {
        format!("{g:.1} GB")
    }
}

/// The Downloads folder, wherever this language keeps it.
fn downloads_dir(home: &Path) -> PathBuf {
    std::process::Command::new("xdg-user-dir")
        .arg("DOWNLOAD")
        .output()
        .ok()
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .filter(|p| p.starts_with(home) && p != home && p.is_absolute())
        .unwrap_or_else(|| home.join("Downloads"))
}

/// Open the folder a file is in with the file picked out (the file
/// manager's ShowItems), or just the folder.
fn show_in_folder(p: &str) {
    let uri = format!("file://{}", p.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>());
    let ok = std::process::Command::new("gdbus")
        .args(["call", "--session", "--dest", "org.freedesktop.FileManager1", "--object-path", "/org/freedesktop/FileManager1", "--method", "org.freedesktop.FileManager1.ShowItems", &format!("['{uri}']"), ""])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        if let Some(d) = Path::new(p).parent() {
            open(&d.display().to_string());
        }
    }
}

async fn pick_skill_folder() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title("A skill folder (with a SKILL.md)").set_directory(home()).pick_folder().await.map(|f| f.path().to_path_buf())
}

async fn pick_folder() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title("A folder Local AI may look in").set_directory(home()).pick_folder().await.map(|f| f.path().to_path_buf())
}

fn link_opens(url: &str) -> bool {
    let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
    matches!(scheme.as_str(), "http" | "https" | "mailto" | "obsidian")
}

fn open(target: &str) {
    let _ = std::process::Command::new("xdg-open").arg(target).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
}

/// The question box's keys: Return sends (or carries on a list), Shift + Return
/// starts a new line, and Shift + Insert pastes as well as Ctrl + V, since
/// that is how dictation (Handy) types on Linux.
fn composer_keys(kp: text_editor::KeyPress) -> Option<text_editor::Binding<Msg>> {
    use keyboard::key::Named;
    if kp.status != text_editor::Status::Focused {
        return None;
    }
    let m = kp.modifiers;
    let paste = || Some(text_editor::Binding::Sequence(vec![text_editor::Binding::Paste, text_editor::Binding::Custom(Msg::PasteImage)]));
    match kp.key.as_ref() {
        keyboard::Key::Named(Named::Enter) if !m.shift() => Some(text_editor::Binding::Custom(Msg::EnterKey)),
        // The box has the keyboard from the start: Esc and the window's own keys
        // (Ctrl + K, Ctrl + + and the like) go on to the window.
        keyboard::Key::Named(Named::Escape) => Some(text_editor::Binding::Custom(Msg::Escape)),
        keyboard::Key::Character(c) if m.command() && !m.alt() && !["a", "c", "v", "x"].iter().any(|k| c.eq_ignore_ascii_case(k)) => None,
        keyboard::Key::Named(Named::Insert) if m.shift() && !m.command() => paste(),
        keyboard::Key::Named(Named::Insert) if m.command() && !m.shift() => Some(text_editor::Binding::Copy),
        keyboard::Key::Named(Named::Delete) if m.shift() && !m.command() => Some(text_editor::Binding::Cut),
        keyboard::Key::Character(c) if c.eq_ignore_ascii_case("v") && m.command() && !m.alt() => paste(),
        _ => text_editor::Binding::from_key_press(kp),
    }
}

fn speaker_msg(n: Option<String>) -> Msg {
    match n {
        Some(e) => Msg::SpeechFailed(e),
        None => Msg::SpeechDone,
    }
}

/// A recording that was cut short (the computer went off), kept as a chat
/// whose notes are still to be written.
fn recording_left(home: &Path, model: &str, from: &Path, began: i64) -> Option<Chat> {
    let mut chat = Chat::new("", model, 1);
    chat.title = sound::name_for(began);
    let a = sound::save_cut_short(home, from, began, &chat.id).ok()?;
    notes_to_come(&mut chat, a);
    ai::save_chat(home, &chat).ok()?;
    Some(chat)
}

/// The question a recording is asked with, and an answer that Try again writes.
fn notes_to_come(chat: &mut Chat, a: ai::Attachment) {
    chat.msgs.push(Turn { attachments: vec![a], ..Turn::ask(sound::SUM_UP) });
    chat.msgs.push(Turn { user: false, stopped: true, ..Default::default() });
}

/// Finds which one-line box has the keyboard, so a Shift + Insert paste lands there.
struct FocusedField(Option<iced::advanced::widget::Id>);

impl iced::advanced::widget::Operation<Option<iced::advanced::widget::Id>> for FocusedField {
    fn container(&mut self, _id: Option<&iced::advanced::widget::Id>, _b: iced::Rectangle, children: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<Option<iced::advanced::widget::Id>>)) {
        children(self);
    }
    fn focusable(&mut self, state: &mut dyn iced::advanced::widget::operation::Focusable, id: Option<&iced::advanced::widget::Id>) {
        if state.is_focused() {
            self.0 = id.cloned();
        }
    }
    fn finish(&self) -> iced::advanced::widget::operation::Outcome<Option<iced::advanced::widget::Id>> {
        iced::advanced::widget::operation::Outcome::Some(self.0.clone())
    }
}

fn text_editor_focus() -> Task<Msg> {
    Task::none()
}

async fn pick_files() -> Vec<PathBuf> {
    rfd::AsyncFileDialog::new().set_title("Add files or pictures").set_directory(home()).pick_files().await.map(|v| v.into_iter().map(|f| f.path().to_path_buf()).collect()).unwrap_or_default()
}

async fn pick_one() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title("Choose a tool file").add_filter("Tool file", &["json"]).set_directory(home()).pick_file().await.map(|f| f.path().to_path_buf())
}

async fn save_copy(src: PathBuf) -> Option<String> {
    let name = src.file_name()?.to_string_lossy().into_owned();
    let docs = home().join("Documents");
    let f = rfd::AsyncFileDialog::new().set_title("Save the file").set_directory(if docs.is_dir() { docs } else { home() }).set_file_name(&name).save_file().await?;
    std::fs::copy(&src, f.path()).ok()?;
    Some(f.path().display().to_string())
}

async fn save_text(name: String, body: String) -> Result<Option<String>, String> {
    let docs = home().join("Documents");
    let Some(f) = rfd::AsyncFileDialog::new().set_title("Export the chat").set_directory(if docs.is_dir() { docs } else { home() }).set_file_name(&name).save_file().await else { return Ok(None) };
    std::fs::write(f.path(), body).map_err(|e| e.to_string())?;
    Ok(Some(f.path().display().to_string()))
}

async fn export_all(h: PathBuf) -> Result<Option<String>, String> {
    let Some(dir) = rfd::AsyncFileDialog::new().set_title("Export all chats to a folder").set_directory(&h).pick_folder().await else { return Ok(None) };
    let to = discovery_core::localai_tools::unique(&dir.path().join("Local AI chats"));
    ai::export_chats(&h, &to).map_err(|e| format!("{} ({e})", to.display()))?;
    Ok(Some(to.display().to_string()))
}

async fn export_project(h: PathBuf, p: Project) -> Result<Option<String>, String> {
    let Some(dir) = rfd::AsyncFileDialog::new().set_title("Export the project to a folder").set_directory(&h).pick_folder().await else { return Ok(None) };
    ai::export_project(&h, &p, dir.path()).map_err(|e| e.to_string())?;
    Ok(Some(dir.path().display().to_string()))
}

fn runtime_dir() -> PathBuf {
    discovery_core::util::runtime_dir()
}

/// Take a screenshot with COSMIC's own tool (pick the part to keep), to
/// ask about. Picking "copy" in its bar comes back through the clipboard.
async fn snap(dir: PathBuf) -> Result<Option<PathBuf>, String> {
    std::thread::spawn(move || {
        let tmp = dir.join(format!("local-ai-snap-{}", discovery_core::util::now_unix_ms()));
        let _ = std::fs::create_dir_all(&tmp);
        let o = std::process::Command::new("cosmic-screenshot").args(["--interactive=true", "--modal=true", "--notify=false"]).arg("--save-dir").arg(&tmp).output();
        match o {
            Err(_) => Err("Screenshots need COSMIC's screenshot tool, which isn't here.".to_string()),
            Ok(o) => {
                let path = String::from_utf8_lossy(&o.stdout).lines().last().unwrap_or("").trim().to_string();
                if path.starts_with('/') && Path::new(&path).exists() {
                    Ok(Some(PathBuf::from(path)))
                } else if path.contains("cancelled") {
                    Ok(None)
                } else {
                    Ok(clipboard_image(&tmp))
                }
            }
        }
    })
    .join()
    .unwrap_or(Ok(None))
}

/// A picture on the clipboard, saved as a PNG file, if there is one.
fn clipboard_image(dir: &Path) -> Option<PathBuf> {
    let types = std::process::Command::new("wl-paste").arg("--list-types").output().ok()?;
    let types = String::from_utf8_lossy(&types.stdout);
    let kind = ["image/png", "image/jpeg", "image/webp"].into_iter().find(|k| types.lines().any(|l| l.trim() == *k))?;
    let data = std::process::Command::new("wl-paste").args(["--no-newline", "--type", kind]).output().ok()?;
    if !data.status.success() || data.stdout.is_empty() {
        return None;
    }
    let _ = std::fs::create_dir_all(dir);
    let p = dir.join(format!("Pasted picture {}.{}", discovery_core::util::fmt_time(discovery_core::util::now_unix(), "%H-%M-%S", true), kind.trim_start_matches("image/").replace("jpeg", "jpg")));
    std::fs::write(&p, data.stdout).ok()?;
    Some(p)
}

/// Ctrl+V with a picture on the clipboard drops it into the question.
async fn paste_image(dir: PathBuf) -> Option<PathBuf> {
    std::thread::spawn(move || clipboard_image(&dir.join("local-ai-paste"))).join().ok().flatten()
}

/// While an answer is being written, the chat is written down this often (seconds).
/// Where code blocks' Copy keys start (message Copy keys are message numbers).
const CODE_KEYS: usize = 1 << 32;
/// Said when the chat can't change while an answer is coming.
const WAIT_FIRST: &str = "Still answering here. Wait for it to finish, or press Stop first.";
const KEEP_EVERY: u64 = 20;
/// Loading a very big model from a slow drive and reading a long chat on a
/// slow computer take minutes without a word. Nothing takes this long.
const GONE_QUIET: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// How often it is looked at again whether a download may keep the computer awake.
const AWAKE_AGAIN: std::time::Duration = std::time::Duration::from_secs(60);

/// The answer coming in is drawn again at most this often (20 times a
/// second): smooth to read, and a long answer is not parsed again for every
/// word, which slowed slow computers down more the longer it got.
const REDRAW_EVERY: std::time::Duration = std::time::Duration::from_millis(50);

/// Msg::ShowNewText once REDRAW_EVERY has passed, so the last words before
/// a pause are not left undrawn until the next ones come.
fn show_new_text_later() -> Task<Msg> {
    let (tx, rx) = iced::futures::channel::oneshot::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(REDRAW_EVERY);
        let _ = tx.send(());
    });
    Task::perform(rx, |_| Msg::ShowNewText)
}

#[cfg(not(test))]
fn on_battery() -> bool {
    discovery_core::policy::on_battery()
}

#[cfg(test)]
thread_local!(static UNPLUGGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
#[cfg(test)]
fn on_battery() -> bool {
    UNPLUGGED.get()
}

fn raise_file() -> PathBuf {
    runtime_dir().join("discovery-local-ai.raise")
}

/// Leave word for the window that is already open: come forward, with these
/// files. Written aside and moved into place, so it is never read half-written.
fn call_up(files: &[PathBuf]) {
    let aside = runtime_dir().join(format!("discovery-local-ai.raise.{}", std::process::id()));
    if std::fs::write(&aside, serde_json::to_vec(files).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&aside, raise_file());
    }
}

/// Look at the screen once, so COSMIC asks whether apps may take screenshots
/// if it hasn't yet (`again`: even if the person once said no).
fn see_screen(again: bool) -> Task<Msg> {
    Task::perform(
        async move {
            std::thread::spawn(move || {
                if again {
                    pc::ask_to_see_again();
                }
                match pc::can_see(&AtomicBool::new(false), &mut || {}) {
                    Ok(_) if again => "Local AI can see the screen.".to_string(),
                    Ok(_) => String::new(),
                    Err(b) => b.words(),
                }
            })
            .join()
            .unwrap_or_default()
        },
        Msg::Note,
    )
}

/// The files a second start left (none: it only calls the window up).
fn take_raised() -> Vec<PathBuf> {
    let files = std::fs::read(raise_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let _ = std::fs::remove_file(raise_file());
    files
}

/// Files handed over by the file manager's "Open with", with their whole path.
fn given(args: &[String]) -> Vec<PathBuf> {
    args.iter().filter_map(|a| std::fs::canonicalize(a).ok()).filter(|p| p.is_file()).collect()
}

fn open_window(was: Option<Size>) -> Task<Msg> {
    pc::window_is(true);
    let (_, open) = window::open(window::Settings {
        // Closing goes through Msg::CloseRequested, which keeps an unfinished answer and tidies up.
        exit_on_close_request: false,
        size: std::env::var("DISCOVERY_DEMO_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some(Size::new(w.parse().ok()?, h.parse().ok()?)))).or(was).unwrap_or(Size::new(1100.0, 760.0)),
        min_size: Some(Size::new(360.0, 480.0)),
        platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.to_string(), ..Default::default() },
        ..Default::default()
    });
    open.then(window::get_size).map(Msg::Resized)
}

pub fn run(args: &[String]) -> iced::Result {
    let files = given(args);
    // One window: starting it again (the dock, the shortcut) brings it forward with a new chat.
    let lock = runtime_dir().join("discovery-local-ai.lock");
    match discovery_core::util::Lock::take(&lock) {
        Ok(l) => {
            let _ = std::fs::remove_file(raise_file());
            std::mem::forget(l);
        }
        Err(_) => {
            call_up(&files);
            return Ok(());
        }
    }
    // A daemon: it can finish an answer or a download with its window closed.
    iced::daemon("Local AI", App::step, App::window_view)
        .subscription(App::subscription)
        .theme(|_, _| style::theme())
        .font(crate::textimg::FONTS[0])
        .font(crate::textimg::FONTS[1])
        .font(crate::textimg::FONTS[2])
        .font(crate::textimg::FONTS[3])
        .font(crate::textimg::FONTS[4])
        .font(crate::textimg::FONTS[5])
        .font(crate::textimg::FONTS[6])
        .font(crate::textimg::FONTS[7])
        .font(crate::textimg::FONTS[8])
        .default_font(BODY)
        .antialiasing(true)
        .scale_factor(|a, _| a.scale())
        .run_with(move || {
            let (a, t) = App::new();
            let mut t = Task::batch([open_window(None), t]);
            if !files.is_empty() {
                t = Task::batch([t, Task::done(Msg::Attached(a.attachment_epoch, files))]);
            }
            (a, t)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn app(name: &str) -> App {
        let (mut a, _) = App::new();
        a.home = std::env::temp_dir().join(format!("discovery-localai-ui-{name}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&a.home);
        a.models = vec![Model { id: "m:7b".into(), name: "M".into(), size: "7B".into(), think: true, tools: true, bytes: 4 << 30, ..Default::default() }];
        a.chat.model = "m:7b".into();
        a
    }

    #[test]
    fn missing_local_model_requires_explicit_online_confirmation() {
        let mut a = app("online-choice");
        a.prefs.offline = false;
        a.chat.msgs.push(Turn { user: true, text: "local".into(), ..Default::default() });
        a.prefs.default_model = "remote".into();
        let _ = a.update(Msg::Loaded(vec![Model { id: "remote".into(), online: true, ..Default::default() }]));
        assert!(!a.can_ask());
        let pick = Pick { id: "remote".into(), label: "Claude".into() };
        let _ = a.update(Msg::PickModel(pick.clone()));
        assert!(!a.can_ask());
        let _ = a.update(Msg::ConfirmOnline("other".into(), pick.id.clone()));
        assert!(!a.can_ask());
        let _ = a.update(Msg::PickModel(pick.clone()));
        let _ = a.update(Msg::ConfirmOnline(a.chat.id.clone(), pick.id));
        assert!(a.can_ask());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn model_refreshes_coalesce_while_busy() {
        let mut a = app("refresh-busy");
        a.scanning = true;
        a.loaded = true;
        a.models.clear();
        a.model_looks = 3;
        let _ = a.update(Msg::Tick);
        assert!(!a.scan_again);
        let _ = a.load_models();
        let _ = a.load_models();
        assert!(a.scan_again && a.scanning);
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn links_in_answers_open_pages_not_files() {
        assert!(link_opens("https://a.org") && link_opens("HTTP://127.0.0.1:8080/x") && link_opens("obsidian://open?vault=v"));
        assert!(!link_opens("file:///usr/share/applications/x.desktop") && !link_opens("steam://run/1") && !link_opens("javascript:alert(1)"));
    }

    #[test]
    fn code_is_extracted_only_for_the_requested_copy() {
        let items = md_parse(&Turn { text: "```\nhello\n```".into(), ..Default::default() });
        assert_eq!(code_text(&items, 0, CODE_KEYS + 1).as_deref(), Some("hello"));
        assert!(code_text(&items, 0, CODE_KEYS + 2).is_none());
    }

    #[test]
    fn timer_snapshot_expires_and_preserves_stopwatch() {
        let mut a = app("timer-snapshot");
        a.timers = vec![extras::Timer::default(), extras::Timer { id: "stopwatch".into(), ..Default::default() }];
        let _ = a.update(Msg::Tick);
        assert_eq!(a.timers.len(), 1);
        assert_eq!(a.timers[0].id, "stopwatch");
        let _ = a.update(Msg::TimersChanged);
        assert!(a.timers.is_empty());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn late_attachment_cannot_cross_chats() {
        let mut a = app("copy-epoch");
        let epoch = a.attachment_epoch;
        a.copying = Some(epoch);
        a.draft = text_editor::Content::with_text("hold");
        let _ = a.update(Msg::Send);
        assert!(a.chat.msgs.is_empty());
        let f = a.home.join("old.txt");
        std::fs::write(&f, "old").unwrap();
        let _ = a.update(Msg::NewChat);
        let file = ai::Attachment { path: f.display().to_string(), ..Default::default() };
        let _ = a.update(Msg::CopiedFiles(epoch, vec![file], vec![]));
        assert!(!f.exists() && a.pending.is_empty());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn viewport_preserves_unknown_and_nearby_rows() {
        assert!(!outside_chat(0.0, 0.0, 4000.0, 600.0));
        assert!(!outside_chat(2000.0, 1300.0, 4000.0, 600.0));
        assert!(outside_chat(0.0, 400.0, 4000.0, 600.0));
        assert!(outside_chat(4900.0, 100.0, 4000.0, 600.0));
        let mut a = app("viewport");
        a.chat.msgs = vec![Turn::default(); 80];
        a.row_heights.get_mut().resize(80, 100.0);
        let _ = a.messages_view();
        let _ = a.update(Msg::ToggleSide);
        assert!(a.row_heights.borrow().is_empty());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn only_an_answer_is_tried_again() {
        let mut a = app("retry-report");
        a.chat.id = "retry-report".into();
        a.chat.msgs = vec![Turn { user: true, text: "move it".into(), ..Default::default() }, Turn { text: "Here is the plan".into(), ..Default::default() }];
        assert!(a.can_retry());
        App::add_report(&mut a.chat, false, "Done: all 1 step.".into(), "Done after your OK");
        let _ = a.update(Msg::Retry);
        assert!(a.busy.is_none() && a.chat.msgs.len() == 3);
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn closing_the_window_finishes_the_work_first() {
        let mut a = app("away");
        a.prefs = Prefs::default();
        a.chat.msgs.push(Turn { user: true, text: "What is a comet?".into(), ..Default::default() });
        a.chat.msgs.push(Turn { user: false, ..Default::default() });
        let stop = Arc::new(AtomicBool::new(false));
        a.busy = Some(stop.clone());
        let _ = a.step(Msg::Engine(Event::Text("A ball ".into())));
        let _ = a.step(Msg::CloseRequested);
        // The window goes, the answer carries on.
        assert!(a.away && a.busy.is_some() && !stop.load(Ordering::Relaxed));
        let _ = a.step(Msg::Engine(Event::Text("of ice.".into())));
        // Called up again: the same chat, still being answered.
        let _ = a.step(Msg::Raise);
        assert!(!a.away && a.chat.msgs.len() == 2 && a.busy.is_some());
        let _ = a.step(Msg::CloseRequested);
        let _ = a.step(Msg::Engine(Event::Done(None)));
        assert!(a.busy.is_none() && !a.at_work());
        let kept = ai::load_chat(&a.home, &a.chat.id).unwrap();
        assert!(kept.msgs[1].text == "A ball of ice." && !kept.msgs[1].stopped);
        let _ = std::fs::remove_dir_all(&a.home);

        // A download goes on; a private chat's answer doesn't, and nothing of it stays.
        let mut b = app("away-private");
        b.prefs = Prefs::default();
        b.chat.temporary = true;
        b.chat.msgs.push(Turn { user: true, text: "Secret".into(), ..Default::default() });
        b.chat.msgs.push(Turn { user: false, ..Default::default() });
        let (answer, pull) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        b.busy = Some(answer.clone());
        assert!(!b.at_work());
        b.pulling = Some(("m:7b".into(), 1, 2, pull.clone()));
        let _ = b.step(Msg::CloseRequested);
        assert!(b.away && answer.load(Ordering::Relaxed) && !pull.load(Ordering::Relaxed));
        let _ = b.step(Msg::Engine(Event::Done(None)));
        assert!(b.chat.msgs.is_empty() && b.busy.is_none() && b.at_work());
        // Work on the screen is not started for a closed window.
        b.busy = Some(Arc::new(AtomicBool::new(false)));
        let _ = b.step(Msg::Engine(Event::Status(pc::STARTING.into())));
        assert!(b.busy.as_ref().unwrap().load(Ordering::Relaxed) && !b.stepped_aside);
        let _ = b.step(Msg::Engine(Event::Done(None)));
        // It fails: said in a notice, and there is nothing left to do.
        let _ = b.step(Msg::Pulled(PullEvent::Done(Some("The drive is full.".into()))));
        assert!(b.notice.is_none() && !b.at_work());
        let _ = std::fs::remove_dir_all(&b.home);
    }

    #[test]
    fn it_steps_aside_for_a_job_and_comes_back_with_its_card() {
        let mut a = app("aside");
        let job = "Click the Save button on my screen";
        a.chat.msgs = vec![Turn::ask(job), Turn { user: false, ..Default::default() }];
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        let id = a.chat.id.clone();
        let _ = a.step(Msg::Engine(Event::Status(pc::STARTING.into())));
        assert!(a.stepped_aside && !a.focused);
        // Called up meanwhile: back it comes, with the same chat.
        let _ = a.step(Msg::Raise);
        assert!(!a.stepped_aside && a.focused && a.chat.id == id);
        // A step waits for an OK, and the window is there to ask.
        let _ = a.step(Msg::Engine(Event::Status(pc::STARTING.into())));
        let waiting = pc::Session { task: job.into(), waiting: Some(pc::Step { action: "click".into(), target: "the Save button".into(), ..Default::default() }), ..Default::default() };
        pc::keep(&a.home, &id, &waiting);
        a.chat.msgs[1].text = "It waits for your OK.".into();
        a.chat_offset = 700.0;
        let _ = a.step(Msg::Engine(Event::Done(None)));
        assert!(!a.stepped_aside && a.computer.is_some());
        // The new window starts at the top of a long chat and is then tiled:
        // it goes on to the end, where the card is.
        let _ = a.step(Msg::ChatScrolled(0.0, 400.0));
        assert!(a.follow_reply);
        // Looking for it from the dock doesn't bring an empty chat.
        let _ = a.step(Msg::Raise);
        assert!(a.chat.id == id && a.computer.is_some());
        // "No" in the question box answers the card.
        a.draft = text_editor::Content::with_text("no");
        let _ = a.step(Msg::Send);
        assert!(a.computer.is_none() && a.chat.msgs.iter().filter(|m| m.user).count() <= 2);
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn asked_for_the_screen_while_it_is_off_it_offers_to_turn_it_on() {
        let mut a = app("offer");
        for (ask, offered) in [("Click the Save button on my screen", true), ("What is a good name for a cat?", false)] {
            a.chat.msgs = vec![Turn::ask(ask), Turn { user: false, text: "An answer.".into(), ..Default::default() }];
            a.busy = Some(Arc::new(AtomicBool::new(false)));
            let _ = a.step(Msg::Engine(Event::Done(None)));
            assert_eq!(a.offer_card().is_some(), offered, "{ask}");
        }
        a.chat.msgs = vec![Turn::ask("Click the Save button on my screen"), Turn { user: false, text: "It is off.".into(), ..Default::default() }];
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        let _ = a.step(Msg::Engine(Event::Done(None)));
        let _ = a.step(Msg::ComputerOn);
        assert!(a.prefs.computer && a.offer_card().is_none());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn a_recording_waits_its_turn_and_its_to_dos_go_on_the_list() {
        let mut a = app("recorded");
        let sound = ai::Attachment { name: "Recording.mp3".into(), path: "/x/Recording.mp3".into(), image: false };
        let chat = Box::new(Chat { title: "Recording".into(), ..Chat::new("", "", 1) });
        // An answer is being written: the notes come after it.
        a.chat.msgs = vec![Turn::ask("Hello"), Turn { user: false, ..Default::default() }];
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        a.recording_kept = true;
        let _ = a.step(Msg::Recorded(chat.clone(), Ok(sound.clone())));
        assert!(a.recorded.is_some() && a.at_work() && a.chat.id != chat.id);
        a.models.clear();
        let _ = a.step(Msg::Engine(Event::Done(None)));
        // No model here to write them: its own chat says so, and Try again is there.
        assert!(a.recorded.is_none() && a.chat.id == chat.id && a.chat.title == "Recording");
        assert!(a.chat.msgs[0].attachments == vec![sound.clone()] && a.chat.msgs[0].text == sound::SUM_UP && a.can_retry() && a.notice.is_some());
        // One that couldn't be kept says why.
        a.recording_kept = true;
        let _ = a.step(Msg::Recorded(chat, Err("The drive is full.".into())));
        assert!(!a.recording_kept && a.notice.as_deref() == Some("The drive is full."));

        a.pending.clear();
        a.chat.msgs = vec![Turn { attachments: vec![sound], ..Turn::ask(sound::SUM_UP) }, Turn { text: "## To do\n- Sam: call the bank\n- You: buy tape".into(), ..Default::default() }];
        td::add_todo(&a.home, "You: buy tape").unwrap();
        a.today = td::load(&a.home);
        let _ = a.step(Msg::TodosToToday(1));
        let _ = a.step(Msg::TodosToToday(9));
        assert_eq!(td::load(&a.home).open().filter(|i| i.title == "You: buy tape").count(), 1);
        assert!(td::load(&a.home).open().any(|i| i.title == "Sam: call the bank") && a.todos_added.len() == 1);
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn a_hung_engine_keeps_nothing_awake_and_nothing_running() {
        let mut a = app("hung");
        a.prefs = Prefs::default();
        a.chat.msgs.push(Turn { user: true, text: "What is a comet?".into(), ..Default::default() });
        a.chat.msgs.push(Turn { user: false, ..Default::default() });
        let stop = Arc::new(AtomicBool::new(false));
        a.busy = Some(stop.clone());
        let _ = a.step(Msg::Engine(Event::Text("A ball ".into())));
        assert!(a.awake.is_some());
        let _ = a.step(Msg::CloseRequested);
        let _ = a.step(Msg::Tick);
        assert!(a.away && a.busy.is_some() && a.awake.is_some());
        // Nothing more ever comes: the computer may sleep, and Local AI ends.
        a.heard_at = std::time::Instant::now().checked_sub(GONE_QUIET).unwrap();
        let _ = a.step(Msg::Tick);
        assert!(a.awake.is_none() && a.busy.is_none() && stop.load(Ordering::Relaxed));
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn a_download_stops_keeping_the_computer_awake_without_the_charger() {
        let mut a = app("unplugged");
        a.prefs = Prefs::default();
        a.pulling = Some(("m:7b".into(), 0, 9, Arc::new(AtomicBool::new(false))));
        let _ = a.step(Msg::Pulled(PullEvent::Progress(1, 9)));
        assert!(a.awake.is_some());
        UNPLUGGED.set(true);
        a.awake_at = std::time::Instant::now().checked_sub(AWAKE_AGAIN).unwrap();
        let _ = a.step(Msg::Pulled(PullEvent::Progress(2, 9)));
        assert!(a.awake.is_none() && a.pulling.is_some());
        UNPLUGGED.set(false);
        a.awake_at = std::time::Instant::now().checked_sub(AWAKE_AGAIN).unwrap();
        let _ = a.step(Msg::Pulled(PullEvent::Progress(3, 9)));
        assert!(a.awake.is_some());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn a_recording_is_never_lost_and_costs_nothing_else() {
        let kept = |a: &App, id: &str| ai::load_chat(&a.home, id).is_some_and(|c| c.msgs.iter().any(|m| m.attachments.iter().any(|x| Path::new(&x.path).exists())));
        let made = |a: &App| {
            let chat = Chat { title: "Recording Dec 24".into(), ..Chat::new("", "", 1) };
            let dir = ai::attachments_dir(&a.home, &chat.id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("Recording.mp3"), "sound").unwrap();
            let at = ai::Attachment { name: "Recording.mp3".into(), path: dir.join("Recording.mp3").display().to_string(), image: false };
            (Box::new(chat), at)
        };
        // No model yet (or its engine is still starting): another chat is opened.
        let mut a = app("rec-no-model");
        a.models.clear();
        a.recording_kept = true;
        let (chat, at) = made(&a);
        let _ = a.step(Msg::Recorded(chat.clone(), Ok(at)));
        let _ = a.step(Msg::NewChat);
        assert!(kept(&a, &chat.id), "opening a new chat threw the recording away");
        // The window was closed on it.
        a.away = true;
        a.recording_kept = true;
        let (chat, at) = made(&a);
        let _ = a.step(Msg::Recorded(chat.clone(), Ok(at)));
        assert!(kept(&a, &chat.id), "closing the window threw the recording away");
        let _ = std::fs::remove_dir_all(&a.home);

        // What was typed while it was put together stays.
        let mut a = app("rec-typing");
        a.draft = text_editor::Content::with_text("Ask Sam about the hall");
        a.recording_kept = true;
        let (chat, at) = made(&a);
        let _ = a.step(Msg::Recorded(chat.clone(), Ok(at)));
        assert_eq!(a.draft.text().trim(), "Ask Sam about the hall");
        assert!(kept(&a, &chat.id) && a.notice.as_deref().is_some_and(|n| n.contains("Try again")));
        // So does a private chat, which is kept nowhere else.
        a.draft = text_editor::Content::new();
        a.chat.temporary = true;
        a.chat.msgs = vec![Turn::ask("Between us"), Turn { text: "Yes.".into(), ..Default::default() }];
        a.recording_kept = true;
        let (chat, at) = made(&a);
        let _ = a.step(Msg::Recorded(chat.clone(), Ok(at)));
        assert!(a.chat.temporary && a.chat.msgs.len() == 2 && kept(&a, &chat.id));
        let _ = std::fs::remove_dir_all(&a.home);

        // It waits for an answer from an engine that hangs, and the window is closed.
        let mut a = app("rec-hung");
        a.chat.msgs = vec![Turn::ask("Hello"), Turn { user: false, ..Default::default() }];
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        a.recording_kept = true;
        let (chat, at) = made(&a);
        let _ = a.step(Msg::Recorded(chat.clone(), Ok(at)));
        assert!(kept(&a, &chat.id) && a.at_work());
        a.heard_at = std::time::Instant::now().checked_sub(GONE_QUIET).unwrap();
        assert!(!a.at_work(), "it would stay without a window for good");
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn a_recording_goes_online_only_when_that_is_said() {
        let mut a = app("rec-online");
        a.loaded = true;
        a.models.push(Model { id: "claude-x".into(), name: "Claude".into(), online: true, ..Default::default() });
        let at = || ai::Attachment { name: "Recording.mp3".into(), path: "/x/Recording.mp3".into(), image: false };
        let shown = |a: &App| sound::leaves(a.models.iter().find(|m| m.id == a.recording_model())).is_some();
        // New chats go to a service the person picked, this one to a model here: the notes are a new chat.
        a.prefs.default_model = "claude-x".into();
        assert!(shown(&a), "it says it all stays here, and the words go to Claude");
        // The engine here isn't up, and nobody picked the service that is left.
        a.prefs.default_model.clear();
        a.models.retain(|m| m.online);
        assert!(!shown(&a) && a.recording_model().is_empty());
        let mut chat = Chat::new("", &a.recording_model(), 1);
        chat.title = "Recording".into();
        a.recording_kept = true;
        let _ = a.step(Msg::Recorded(Box::new(chat), Ok(at())));
        assert!(a.busy.is_none() && a.can_retry() && a.notice.is_some());
        // It is there now: Try again finds it by itself, as after a recording that was cut short.
        a.models.push(Model { id: "m:7b".into(), name: "M".into(), bytes: 4 << 30, ..Default::default() });
        let _ = a.step(Msg::Retry);
        assert!(a.busy.is_some() && a.chat.model == "m:7b");
        a.busy.take().unwrap().store(true, Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn files_opened_with_local_ai_are_the_ones_that_are_there() {
        let d = std::env::temp_dir().join(format!("discovery-openwith-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("a letter.pdf");
        std::fs::write(&f, "x").unwrap();
        let args = [f.display().to_string(), d.display().to_string(), d.join("gone.txt").display().to_string()];
        assert_eq!(given(&args), [std::fs::canonicalize(&f).unwrap()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_private_chat_stays_when_the_window_is_called_up() {
        let mut a = app("raise-private");
        a.chat.msgs.push(Turn { user: true, text: "secret".into(), ..Default::default() });
        a.chat.temporary = true;
        let _ = a.update(Msg::Raise);
        assert_eq!(a.chat.msgs.len(), 1);
        a.chat.temporary = false;
        let _ = a.update(Msg::Raise);
        assert!(a.chat.msgs.is_empty());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn effort_and_tool_files_are_kept_once() {
        let mut a = app("effort-tools");
        a.chat.id = "effort".into();
        a.chat.msgs.push(Turn { user: true, text: "hi".into(), ..Default::default() });
        let _ = a.update(Msg::PickEffort(EFFORTS[2]));
        assert_eq!(ai::load_chat(&a.home, "effort").unwrap().effort, 2);
        let f = a.home.join("dice.json");
        std::fs::write(&f, "{\"command\":[\"true\"]}").unwrap();
        let before = a.prefs.extra_tools.len();
        let _ = a.update(Msg::ToolFile(Some(f.clone())));
        let _ = a.update(Msg::ToolFile(Some(f)));
        // Picked from where it is kept: not emptied.
        let kept = ai::data_dir(&a.home).join("tools/dice.json");
        let _ = a.update(Msg::ToolFile(Some(kept.clone())));
        assert_eq!(a.prefs.extra_tools.len(), before + 1);
        assert!(std::fs::read_to_string(kept).unwrap().contains("true"));
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn unavailable_model_preserves_work() {
        let mut a = app("unavailable");
        a.models.clear();
        a.draft = text_editor::Content::with_text("waiting");
        let _ = a.update(Msg::Send);
        assert_eq!(a.draft.text().trim(), "waiting");
        assert!(a.chat.msgs.is_empty());
        a.chat.msgs.push(Turn { user: true, text: "before".into(), ..Default::default() });
        a.chat.msgs.push(Turn { text: "reply".into(), ..Default::default() });
        let _ = a.update(Msg::Retry);
        a.editing = Some((0, "after".into()));
        let _ = a.update(Msg::EditSend);
        assert_eq!(a.chat.msgs[0].text, "before");
        assert_eq!(a.chat.msgs[1].text, "reply");
        assert!(a.editing.is_some());
        a.prefs.offline = true;
        a.models.push(Model { online: true, ..Default::default() });
        assert!(!a.can_ask());
        let _ = a.update(Msg::Loaded(a.models.clone()));
        assert!(a.models.is_empty());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn incomplete_export_is_reported() {
        let mut a = app("export-error");
        let dir = ai::data_dir(&a.home).join("chats");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bad.json"), "{").unwrap();
        let result = ai::export_chats(&a.home, &a.home.join("out"));
        let _ = a.update(Msg::Exported(Err(result.unwrap_err().to_string())));
        assert!(a.notice.unwrap().contains("incomplete"));
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn another_reply_cannot_replace_an_open_or_sending_draft() {
        let mut a = app("today-two-replies");
        let first = td::add_draft(&a.home, "First", td::Draft { body: "Original".into(), ..Default::default() }).unwrap();
        let second = td::add_draft(&a.home, "Second", td::Draft { body: "Second".into(), ..Default::default() }).unwrap();
        a.today = td::load(&a.home);
        let _ = a.update(Msg::TodayEdit(first.id.clone()));
        let _ = a.update(Msg::TodayEditAct(text_editor::Action::Edit(text_editor::Edit::Insert('!'))));
        let _ = a.update(Msg::TodayEdit(second.id.clone()));
        let (id, text) = a.today_edit.as_ref().unwrap();
        assert_eq!(id, &first.id);
        assert!(text.text().contains('!'));
        let _ = a.update(Msg::TodayEditCancel);
        a.today_sending = Some(first.id.clone());
        let _ = a.update(Msg::TodayEdit(first.id));
        assert!(a.today_edit.is_none());
        let _ = a.update(Msg::TodayEdit(second.id.clone()));
        assert_eq!(a.today_edit.as_ref().unwrap().0, second.id);
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn drafts_belong_to_saved_chats_only() {
        let mut a = app("draft-scope");
        a.chat.msgs.push(Turn { user: true, text: "sent".into(), ..Default::default() });
        a.save();
        let id = a.chat.id.clone();
        a.draft = text_editor::Content::with_text("unfinished");
        let _ = a.update(Msg::TempChat);
        assert!(a.draft.text().trim().is_empty());
        a.draft = text_editor::Content::with_text("private");
        let _ = a.update(Msg::OpenChat(id));
        assert_eq!(a.draft.text().trim(), "unfinished");
        assert!(a.drafts.is_empty());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn failed_preference_write_keeps_previous_value() {
        let mut a = app("prefs-error");
        std::fs::create_dir_all(ai::data_dir(&a.home).join("prefs.json")).unwrap();
        let old = a.prefs.keep_days;
        let _ = a.update(Msg::PrefKeep(if old == 0 { 30 } else { 0 }));
        assert_eq!(a.prefs.keep_days, old);
        assert!(a.notice.as_deref().unwrap().contains("saved"));
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn scrolling_up_pauses_following_until_jump() {
        let mut a = app("scroll");
        let _ = a.update(Msg::ChatScrolled(700.0, 0.0));
        let _ = a.update(Msg::ChatScrolled(700.0, 50.0));
        assert!(a.follow_reply);
        let _ = a.update(Msg::ChatScrolled(300.0, 450.0));
        let _ = a.update(Msg::Engine(Event::Text("more".into())));
        assert!(!a.follow_reply);
        let _ = a.update(Msg::JumpLatest);
        assert!(a.follow_reply);
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn stale_search_cannot_replace_current_query() {
        let mut a = app("search-generation");
        a.sheet = Sheet::Search;
        let _ = a.update(Msg::SearchText("first".into()));
        let old = a.search_generation;
        let cancel = a.search_cancel.clone().unwrap();
        let _ = a.update(Msg::SearchText("second".into()));
        assert!(cancel.load(Ordering::Relaxed));
        let _ = a.update(Msg::SearchDone(old, vec![]));
        assert!(a.search_cancel.is_some());
        let _ = a.update(Msg::SearchText(String::new()));
        assert!(a.search_cancel.is_none());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn incremental_sidebar_matches_disk_order() {
        let mut a = app("sidebar-order");
        a.refresh_lists();
        for pinned in [false, true, false] {
            a.start_chat("");
            a.chat.pinned = pinned;
            a.chat.msgs.push(Turn { user: true, text: "hi".into(), ..Default::default() });
            a.keep_unfinished();
            a.save();
            assert_eq!(a.chats, ai::list_chats(&a.home));
        }
        a.start_chat("");
        a.chat.temporary = true;
        a.chat.msgs.push(Turn { user: true, text: "private".into(), ..Default::default() });
        a.save();
        assert_eq!(a.chats, ai::list_chats(&a.home));
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn failed_today_writes_keep_the_text_for_retry() {
        let mut a = app("today-retry");
        std::fs::create_dir_all(ai::data_dir(&a.home).join("today.json")).unwrap();
        let _ = a.update(Msg::TodayNew("Keep me".into()));
        let _ = a.update(Msg::TodayAdd);
        assert_eq!(a.today_new, "Keep me");
        a.today_edit = Some(("id".into(), text_editor::Content::with_text("New reply")));
        let _ = a.update(Msg::TodayEditSave);
        assert_eq!(a.today_edit.as_ref().unwrap().1.text().trim(), "New reply");
        assert!(a.notice.as_deref().unwrap().contains("draft"));
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn project_removal_waits_for_active_request() {
        let mut a = app("project-removal");
        let project = ai::new_project(&a.home, "Files").unwrap();
        let source = a.home.join("note.txt");
        std::fs::write(&source, "example").unwrap();
        let stored = ai::add_project_file(&a.home, &project.id, &source).unwrap();
        a.sheet = Sheet::Project(project.id.clone());
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        let _ = a.update(Msg::ProjRemoveFile("note.txt".into()));
        assert!(stored.exists());
        let _ = a.update(Msg::ProjDelete);
        assert!(ai::load_project(&a.home, &project.id).is_some());
        a.busy = None;
        let _ = a.update(Msg::ProjRemoveFile("note.txt".into()));
        assert!(!stored.exists());
        let _ = a.update(Msg::ProjDelete);
        assert!(ai::load_project(&a.home, &project.id).is_none());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn removing_the_last_calendar_sticks_and_stops_checkins_only_when_empty() {
        let mut a = app("calendar-removal");
        a.prefs.checkins = true;
        a.account = td::Account { calendars: vec!["https://example.org/a.ics".into(), "https://example.org/b.ics".into()], ..Default::default() };
        td::save_account(&a.home, &a.account).unwrap();
        let _ = a.update(Msg::CalRemove(0));
        assert_eq!(td::account(&a.home).calendars, ["https://example.org/b.ics"]);
        assert!(a.prefs.checkins);
        let mut connecting = a.account.clone();
        connecting.address = "user@example.org".into();
        connecting.password = "sample".into();
        connecting.imap = "imap.example.org".into();
        let _ = a.update(Msg::CalRemove(0));
        assert!(!td::account(&a.home).set_up());
        assert!(!a.prefs.checkins && !ai::load_prefs(&a.home).checkins);
        // A sign-in started before removal must not bring the calendar back.
        let _ = a.update(Msg::MailSaved(Ok(connecting)));
        assert!(td::account(&a.home).calendars.is_empty());
        a.prefs.checkins = true;
        let _ = a.update(Msg::CalText("https://example.org/c.ics".into()));
        let _ = a.update(Msg::CalAdd);
        let _ = a.update(Msg::CalRemove(0));
        assert!(a.prefs.checkins && td::account(&a.home).has_mail());
        assert!(td::account(&a.home).calendars.is_empty());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn a_report_never_lands_in_the_answer_being_written() {
        let mut a = app("report");
        a.chat.msgs = vec![Turn { user: true, text: "tidy".into(), ..Default::default() }, Turn { text: "plan".into(), ..Default::default() }, Turn { user: true, text: "and?".into(), ..Default::default() }, Turn::default()];
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        let id = a.chat.id.clone();
        let _ = a.update(Msg::PlanDone(id, vec![("Moved".into(), true, String::new())]));
        let _ = a.update(Msg::Engine(Event::Text("Hello".into())));
        assert_eq!(a.chat.msgs.len(), 5);
        assert!(a.chat.msgs[2].text.contains("Moved") && a.chat.msgs[3].text == "and?" && a.chat.msgs[4].text == "Hello");
        // A job writes into the saved chat while it is open here.
        a.busy = None;
        a.save();
        let mut other = ai::load_chat(&a.home, &a.chat.id).unwrap();
        other.msgs.push(Turn { text: "By morning".into(), by: "Q \u{00b7} overnight".into(), ..Default::default() });
        std::thread::sleep(std::time::Duration::from_millis(20));
        ai::save_chat(&a.home, &other).unwrap();
        a.save();
        assert_eq!(ai::load_chat(&a.home, &a.chat.id).unwrap().msgs.last().unwrap().text, "By morning");
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn web_switches_keep_chat_and_settings_separate() {
        let mut a = app("web");
        a.prefs = Prefs::default();
        a.chat.msgs.push(Turn { user: true, text: "Hi".into(), ..Default::default() });
        let updated = a.chat.updated;
        let stop = Arc::new(AtomicBool::new(false));
        a.busy = Some(stop.clone());
        a.popup = Popup::Tools;
        for on in [false, false, true, false] {
            let _ = a.update(Msg::ChatTool("search", on));
            let _ = a.view();
            assert_eq!(a.tool_state("search").0, on);
            let saved = ai::load_chat(&a.home, &a.chat.id).unwrap();
            assert_eq!(saved.updated, updated);
            assert_eq!(saved.tools_off.len(), usize::from(!on));
            assert!(ai::load_prefs(&a.home).tool_on("web"));
        }
        assert!(stop.load(Ordering::Relaxed));
        a.busy = None;
        a.popup = Popup::None;
        a.sheet = Sheet::Settings;
        a.tab = Tab::Tools;
        for page in [None, Some("search")] {
            a.tool_page = page;
            for on in [false, true] {
                let _ = a.update(Msg::PrefTool("search", on));
                let _ = a.view();
                assert_eq!(a.tool_page, page);
                assert_eq!(ai::load_prefs(&a.home).tool_on("web"), on);
                assert!(!a.tool_state("search").0);
            }
        }
        a.chat.tools_off = vec!["web".into()];
        assert!(!a.tool_state("search").0);
        let _ = a.update(Msg::ChatTool("search", true));
        assert!(a.chat.tools_off.is_empty());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn an_unfinished_answer_is_kept_as_it_comes_and_when_the_window_closes() {
        let mut a = app("keep");
        a.prefs = Prefs::default();
        a.chat.msgs.push(Turn { user: true, text: "What is a comet?".into(), ..Default::default() });
        a.chat.msgs.push(Turn { user: false, ..Default::default() });
        let stop = Arc::new(AtomicBool::new(false));
        a.busy = Some(stop.clone());
        // From the moment it is sent, the question is on the drive.
        a.keep_unfinished();
        let kept = ai::load_chat(&a.home, &a.chat.id).unwrap();
        assert_eq!(kept.msgs[0].text, "What is a comet?");
        assert!(kept.msgs[1].stopped && kept.msgs[1].text.is_empty());
        a.kept_at = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(KEEP_EVERY + 1));
        let old = a.kept_at;
        let _ = a.update(Msg::Engine(Event::Status("loading".into())));
        assert_eq!(a.kept_at, old);
        // Soon after, nothing is written again; later on, it is.
        let _ = a.update(Msg::Engine(Event::Text("A comet is ".into())));
        assert!(ai::load_chat(&a.home, &a.chat.id).unwrap().msgs[1].text.is_empty());
        a.kept_at = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(KEEP_EVERY + 1));
        let _ = a.update(Msg::Engine(Event::Text("a ball of ice ".into())));
        assert_eq!(ai::load_chat(&a.home, &a.chat.id).unwrap().msgs[1].text, "A comet is");
        assert_eq!(a.chat.msgs[1].text, "A comet is a ball of ice ");
        // In the window itself the answer is still being written, not stopped.
        assert!(!a.chat.msgs[1].stopped && a.busy.is_some());
        // Closing the window: the answer so far is kept, marked as stopped, and its work is told to stop.
        let src = a.home.join("notes.txt");
        std::fs::write(&src, "notes").unwrap();
        let unsent = ai::attach(&a.home, &a.chat.id, &src).unwrap();
        let unsent_path = PathBuf::from(&unsent.path);
        a.pending.push(unsent);
        a.wind_down();
        assert!(stop.load(Ordering::Relaxed));
        let kept = ai::load_chat(&a.home, &a.chat.id).unwrap();
        assert_eq!(kept.msgs[1].text, "A comet is a ball of ice");
        assert!(kept.msgs[1].stopped);
        assert!(!unsent_path.exists());
        // A finished answer is not marked as stopped by closing.
        let mut b = app("keep-done");
        b.prefs = Prefs::default();
        b.chat.msgs.push(Turn { user: true, text: "Hi".into(), ..Default::default() });
        b.chat.msgs.push(Turn { user: false, ..Default::default() });
        b.busy = Some(Arc::new(AtomicBool::new(false)));
        let _ = b.update(Msg::Engine(Event::Text("Hello.".into())));
        let _ = b.update(Msg::Engine(Event::Done(None)));
        b.wind_down();
        let done = ai::load_chat(&b.home, &b.chat.id).unwrap();
        assert!(!done.msgs[1].stopped && done.msgs[1].text == "Hello.");
        // A private chat is never written, and its files go with the window.
        let mut c = app("keep-private");
        c.prefs = Prefs::default();
        c.chat.temporary = true;
        let made = ai::outputs_dir(&c.home, &c.chat.id);
        std::fs::create_dir_all(&made).unwrap();
        std::fs::write(made.join("list.txt"), "milk").unwrap();
        c.chat.msgs.push(Turn { user: true, text: "Secret".into(), ..Default::default() });
        c.chat.msgs.push(Turn { user: false, ..Default::default() });
        c.busy = Some(Arc::new(AtomicBool::new(false)));
        c.keep_unfinished();
        c.wind_down();
        assert!(ai::load_chat(&c.home, &c.chat.id).is_none());
        assert!(!made.exists());
        for h in [&a.home, &b.home, &c.home] {
            let _ = std::fs::remove_dir_all(h);
        }
    }

    #[test]
    fn failed_web_setting_write_does_not_show_a_false_off_state() {
        let mut a = app("web-save-error");
        a.prefs = Prefs::default();
        std::fs::create_dir_all(ai::data_dir(&a.home).join("prefs.json")).unwrap();
        let _ = a.update(Msg::PrefTool("search", false));
        assert!(a.prefs.tool_on("search"));
        assert!(a.notice.is_some());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn switching_chats_removes_only_unsent_attachment_copies() {
        let mut a = app("pending-files");
        let src = a.home.join("notes.txt");
        std::fs::write(&src, "notes").unwrap();
        let sent = ai::attach(&a.home, &a.chat.id, &src).unwrap();
        let unsent = ai::attach(&a.home, &a.chat.id, &src).unwrap();
        let sent_path = PathBuf::from(&sent.path);
        let unsent_path = PathBuf::from(&unsent.path);
        a.chat.msgs.push(Turn { user: true, attachments: vec![sent], ..Default::default() });
        a.pending.push(unsent);
        let mut other = Chat::new("", "m:7b", 1);
        other.msgs.push(Turn { user: true, text: "other".into(), ..Default::default() });
        ai::save_chat(&a.home, &other).unwrap();
        let _ = a.update(Msg::OpenChat(other.id));
        assert!(a.pending.is_empty());
        assert!(!unsent_path.exists());
        assert!(sent_path.exists() && src.exists());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn esc_closes_then_stops_and_busy_clicks_say_why() {
        let mut a = app("esc");
        a.chat.msgs.push(Turn { user: true, text: "Hi".into(), ..Default::default() });
        a.chat.msgs.push(Turn { user: false, ..Default::default() });
        let stop = Arc::new(AtomicBool::new(false));
        a.busy = Some(stop.clone());
        // The loading line goes once words start.
        let _ = a.update(Msg::Engine(Event::Status("Loading M 7B into memory\u{2026}".into())));
        let _ = a.view();
        let _ = a.update(Msg::Engine(Event::Thinking("hmm".into())));
        assert!(a.status.is_empty());
        // Another chat can't open mid-answer, and that is said, not silent.
        let _ = a.update(Msg::NewChat);
        assert_eq!(a.notice.as_deref(), Some(WAIT_FIRST));
        assert_eq!(a.chat.msgs.len(), 2);
        let before = ai::list_projects(&a.home).len();
        let id = a.chat.id.clone();
        let _ = a.update(Msg::NewProject);
        assert_eq!(a.chat.id, id);
        assert_eq!(ai::list_projects(&a.home).len(), before);
        let _ = a.update(Msg::Engine(Event::Text("Still here".into())));
        assert_eq!(a.chat.msgs.last().unwrap().text, "Still here");
        // Esc first closes what is open, then stops the answer.
        let _ = a.update(Msg::Sheet(Sheet::Search));
        let _ = a.update(Msg::Escape);
        assert!(a.sheet == Sheet::None && !stop.load(Ordering::Relaxed));
        let _ = a.update(Msg::Escape);
        assert!(stop.load(Ordering::Relaxed));
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn a_fast_answer_is_drawn_at_most_every_so_often() {
        let mut a = app("redraw");
        a.chat.msgs.push(Turn { user: true, text: "Hi".into(), ..Default::default() });
        a.chat.msgs.push(Turn { user: false, ..Default::default() });
        a.reparse();
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        let _ = a.update(Msg::Engine(Event::Text("One ".into())));
        assert!(!a.undrawn && a.drawn_at.is_some(), "the first words are drawn at once");
        let _ = a.update(Msg::Engine(Event::Text("two ".into())));
        let _ = a.update(Msg::Engine(Event::Text("three".into())));
        assert!(a.undrawn, "words straight after wait for the next drawing");
        assert_eq!(a.chat.msgs[1].text, "One two three", "but none of them is lost");
        let _ = a.update(Msg::ShowNewText);
        assert!(!a.undrawn);
        let _ = a.update(Msg::Engine(Event::Text(" four".into())));
        let _ = a.update(Msg::Engine(Event::Done(None)));
        assert!(!a.undrawn && a.drawn_at.is_none() && a.md.len() == 2);
        // A late reminder after the answer is done changes nothing.
        let _ = a.update(Msg::ShowNewText);
        assert_eq!(a.chat.msgs[1].text, "One two three four");
    }

    #[test]
    fn the_model_gets_ready_while_the_question_is_typed() {
        let mut a = app("ready");
        let m = |id: &str, gb: u64| Model { id: id.into(), name: id.into(), bytes: gb << 30, tools: true, ..Default::default() };
        a.models = vec![m("big", 12), m("small", 3)];
        a.chat.model = "small".into();
        a.get_ready("How do I ", false);
        let (key, _, stop) = a.ready.clone().expect("reading ahead");
        // More words that change nothing: the same reading goes on.
        a.get_ready("How do I fold a ", false);
        assert!(a.ready.as_ref().unwrap().0 == key && !stop.load(Ordering::Relaxed));
        // Words that call for other tools start it again, and end the first.
        a.get_ready("How do I fold a hat, and what's the weather ", false);
        assert!(a.ready.as_ref().unwrap().0 != key && stop.load(Ordering::Relaxed));
        // Never while an answer is on its way, nor for research.
        a.ready = None;
        a.chat.research = true;
        a.get_ready("How do I ", false);
        a.chat.research = false;
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        a.get_ready("How do I ", false);
        assert!(a.ready.is_none());
        // Auto waits until the words tell a quick question from a hard one.
        a.busy = None;
        a.chat.model = "auto".into();
        a.get_ready("Can you ", false);
        assert!(a.ready.is_none());
        a.get_ready("Can you explain ", false);
        assert!(a.ready.as_ref().unwrap().0.contains("|big|"));
    }

    #[test]
    fn streamed_answer_lands_in_the_chat_and_is_saved() {
        let mut a = app("stream");
        a.chat.msgs.push(Turn { user: true, text: "Hi there".into(), ..Default::default() });
        a.chat.title = ai::title_for("Hi there");
        a.chat.msgs.push(Turn { user: false, by: "M 7B".into(), ..Default::default() });
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        let _ = a.update(Msg::Engine(Event::Thinking("hmm".into())));
        let _ = a.update(Msg::Engine(Event::Tool(ai::ToolNote { name: "calculate".into(), words: "Worked out 6*7".into() })));
        let _ = a.update(Msg::Engine(Event::Text("It's **42**.".into())));
        let _ = a.update(Msg::Engine(Event::CutShort));
        let _ = a.update(Msg::Engine(Event::Done(None)));
        assert!(a.busy.is_none() && a.cut_short);
        let m = a.chat.msgs.last().unwrap();
        assert_eq!(m.text, "It's **42**.");
        assert_eq!(m.thinking, "hmm");
        assert_eq!(m.tools.len(), 1);
        assert_eq!(a.md.len(), 2);
        assert!(ai::load_chat(&a.home, &a.chat.id).is_some());
        let _ = a.view();
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn every_sheet_draws() {
        let mut a = app("sheets");
        for s in [Sheet::Search, Sheet::Settings, Sheet::Models] {
            let _ = a.update(Msg::Sheet(s));
            let _ = a.view();
        }
        let _ = a.update(Msg::Resized(Size::new(400.0, 800.0)));
        assert!(!a.side_open);
        let _ = a.view();
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn every_settings_part_draws_wide_and_narrow() {
        let mut a = app("settings");
        let _ = a.update(Msg::Sheet(Sheet::Settings));
        for w in [1100.0, 400.0] {
            let _ = a.update(Msg::Resized(Size::new(w, 800.0)));
            for (t, _, _) in TABS {
                let _ = a.update(Msg::SettingsTab(t));
                let _ = a.view();
            }
        }
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn the_phone_page_shows_a_code_and_the_linked_phones() {
        let mut a = app("phone");
        let d = phone::dir(&a.home);
        std::fs::create_dir_all(&d).unwrap();
        let addon = addons::dir(&a.home, "phone");
        std::fs::create_dir_all(addon.join("core-1/libs")).unwrap();
        std::fs::write(addon.join("core-1/libs/libsimplex.so"), "").unwrap();
        std::fs::write(addon.join(".ready"), "").unwrap();
        let _ = a.update(Msg::OpenSettingsAt(Tab::Phone));
        let _ = a.update(Msg::PrefPhone(true));
        assert!(a.prefs.phone && a.phone.asked > 0, "turning it on asks for the first code");
        assert_eq!(std::fs::read_dir(d.join("asks")).unwrap().count(), 1);
        std::fs::write(d.join("state.json"), r#"{"link":{"address":"https://s.example/i#abc","made":1},"phones":[{"id":3,"name":"Pixel","since":1}],"servers":["smp://k@my.server"]}"#).unwrap();
        let _ = a.update(Msg::Tick);
        assert!(a.phone.code.is_some() && a.phone.asked == 0);
        for w in [1100.0, 400.0] {
            let _ = a.update(Msg::Resized(Size::new(w, 800.0)));
            let _ = a.view();
        }
        let _ = a.update(Msg::PhoneRemove(3));
        assert!(a.phone.state.phones.is_empty());
        let _ = a.update(Msg::PhoneServers("my.server".into()));
        let _ = a.update(Msg::PhoneServersSave);
        assert!(a.phone.error.as_ref().is_some_and(|e| e.contains("smp://")));
        let _ = a.update(Msg::PhoneServersUsual);
        assert!(a.phone.error.is_none() && a.phone.state.servers.is_empty());
        let _ = a.update(Msg::PhoneUnlink);
        assert!(a.phone.code.is_none());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn a_skill_is_only_kept_when_the_person_saves_it() {
        let mut a = app("skill-offer");
        a.chat.title = "Bills".into();
        a.chat.msgs = vec![Turn::ask("Which bill went up?"), Turn::default()];
        a.reparse();
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        for t in ["search_my_files", "read_file", "read_file", "calculate", "save_file"] {
            let _ = a.update(Msg::Engine(Event::Tool(ai::ToolNote { name: t.into(), words: "Did it".into() })));
        }
        let _ = a.update(Msg::Engine(Event::Text("The phone bill.".into())));
        let _ = a.update(Msg::Engine(Event::Done(None)));
        assert!(a.chat.skill_offer && a.skill_card().is_some());
        let mine = |a: &App| sk::all(&a.home).into_iter().filter(|k| !k.builtin).count();
        let draft = sk::Draft { name: "Compare bills".into(), when: "When a bill went up".into(), steps: "1. Read both.".into() };
        let _ = a.update(Msg::SkillWritten(a.chat.id.clone(), Ok(draft.clone())));
        assert!(a.skill_form.is_some() && a.sheet == Sheet::Settings && mine(&a) == 0, "shown, not saved");
        // Cancel: back in the chat, the card still there, nothing kept.
        let _ = a.update(Msg::SkillCancel);
        assert!(a.sheet == Sheet::None && a.skill_card().is_some() && mine(&a) == 0);
        let _ = a.update(Msg::SkillLook);
        let _ = a.update(Msg::SkillSave);
        assert_eq!(mine(&a), 1);
        assert!(a.sheet == Sheet::None && a.skill_card().is_none() && a.notice.as_ref().is_some_and(|n| n.contains("Compare bills")));
        assert!(!ai::load_chat(&a.home, &a.chat.id).unwrap().skill_offer, "answered for good");
        // Written while the person is in another chat: it waits in its own.
        a.chat.skill_offer = true;
        a.chat.skill_seen = 0;
        a.save();
        let first = a.chat.id.clone();
        let _ = a.update(Msg::NewChat);
        let _ = a.update(Msg::SkillWritten(first.clone(), Ok(draft)));
        assert!(a.sheet == Sheet::None && a.skill_form.is_none());
        let _ = a.update(Msg::OpenChat(first));
        assert!(a.skill_card().is_some());
        let _ = a.update(Msg::SkillNotNow);
        assert!(a.skill_card().is_none() && a.skill_draft.is_none() && mine(&a) == 1);
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn a_job_is_set_changed_and_removed_in_settings() {
        let mut a = app("schedules");
        let _ = a.update(Msg::OpenSettingsAt(Tab::Schedules));
        let _ = a.update(Msg::PlanNew);
        let _ = a.update(Msg::PlanSave);
        assert!(a.plan_form.as_ref().unwrap().error.is_some());
        a.plan_form.as_mut().unwrap().task = text_editor::Content::with_text("Write my weekly review");
        let _ = a.update(Msg::PlanDay(4));
        let _ = a.update(Msg::PlanTime("5".into()));
        let _ = a.update(Msg::PlanSave);
        assert!(a.plan_form.as_ref().unwrap().error.as_ref().unwrap().contains("AM or"));
        let _ = a.update(Msg::PlanTime("5 PM".into()));
        let _ = a.update(Msg::PlanSave);
        assert!(a.plan_form.is_none() && a.plan_note.as_ref().unwrap().contains("Next: "));
        let s = jobs::all(&a.home).remove(0);
        assert_eq!((s.title.as_str(), s.when.words().as_str()), ("Write my weekly review", "Every Friday at 5:00 PM"));
        let _ = a.update(Msg::PlanEdit(s.id.clone()));
        assert_eq!(a.plan_form.as_ref().unwrap().time, "5:00 PM");
        let _ = a.update(Msg::PlanKind(Repeat::Month));
        let _ = a.update(Msg::PlanSave);
        let list = jobs::all(&a.home);
        assert_eq!((list.len(), list[0].when.month_day, list[0].when.days.len()), (1, 1, 0));
        let _ = a.update(Msg::PlanOn(s.id.clone(), false));
        assert!(!jobs::all(&a.home)[0].on);
        let _ = a.update(Msg::PlanRemove(s.id));
        assert!(jobs::all(&a.home).is_empty());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn spoken_words_go_into_the_box_and_thumbs_are_kept() {
        let mut a = app("voice");
        // The microphone button: what was heard lands in the box, to check.
        a.voice = Some(Voice { live: false, stop: Arc::new(AtomicBool::new(false)), speaking: Arc::new(AtomicBool::new(false)), phase: Phase::Hearing, before: None });
        let _ = a.update(Msg::HeardText(Ok("What's the weather tomorrow?".into())));
        assert!(a.voice.is_none());
        assert_eq!(a.draft.text().trim(), "What's the weather tomorrow?");
        // Heard but no words: it says so instead of going quiet.
        a.voice = Some(Voice { live: false, stop: Arc::new(AtomicBool::new(false)), speaking: Arc::new(AtomicBool::new(false)), phase: Phase::Hearing, before: None });
        let _ = a.update(Msg::HeardText(Ok(String::new())));
        assert!(a.voice.is_none());
        assert!(a.notice.as_deref().unwrap_or("").contains("couldn't make out"));
        assert_eq!(a.draft.text().trim(), "What's the weather tomorrow?");
        a.notice = None;
        // Voice mode draws its own panel.
        a.voice = Some(Voice { live: true, stop: Arc::new(AtomicBool::new(false)), speaking: Arc::new(AtomicBool::new(false)), phase: Phase::Speaking, before: None });
        let _ = a.view();
        let _ = a.update(Msg::VoiceMode);
        assert!(a.voice.is_none(), "End leaves voice mode");
        // A thumb on an answer is remembered, and pressing it again takes it back.
        a.chat.msgs.push(Turn { user: true, text: "hi".into(), ..Default::default() });
        a.chat.msgs.push(Turn { user: false, text: "Hello there.".into(), ..Default::default() });
        let _ = a.update(Msg::Rate(1, Some(true)));
        assert_eq!(a.chat.msgs[1].liked, Some(true));
        assert_eq!(extras::ratings(&a.home).len(), 1);
        let _ = a.update(Msg::Rate(1, Some(true)));
        assert_eq!(a.chat.msgs[1].liked, None);
        assert!(extras::ratings(&a.home).is_empty());
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn lists_carry_on_in_the_box_and_dictation_can_paste() {
        let mut a = app("lists");
        let typed = |a: &mut App, s: &str| {
            for c in s.chars() {
                let _ = a.update(Msg::Draft(text_editor::Action::Edit(text_editor::Edit::Insert(c))));
            }
        };
        typed(&mut a, "Thoughts:");
        let _ = a.update(Msg::Draft(text_editor::Action::Edit(text_editor::Edit::Enter)));
        typed(&mut a, "- one");
        assert_eq!(a.draft.text().trim_end(), "Thoughts:\n\u{2022} one", "a dash and a space become a bullet");
        let _ = a.update(Msg::EnterKey);
        typed(&mut a, "two");
        assert_eq!(a.draft.text().trim_end(), "Thoughts:\n\u{2022} one\n\u{2022} two", "Return starts the next bullet");
        let _ = a.update(Msg::EnterKey);
        let _ = a.update(Msg::EnterKey);
        assert_eq!(a.draft.text().trim_end(), "Thoughts:\n\u{2022} one\n\u{2022} two", "Return on an empty bullet ends the list");
        assert!(a.busy.is_none(), "nothing was sent");
        assert_eq!(discovery_core::localai::from_box(a.draft.text().trim()), "Thoughts:\n- one\n- two");
        // A sent question with a list is drawn as one.
        a.chat.msgs.push(Turn { user: true, text: "Thoughts:\n- one\n- two".into(), ..Default::default() });
        a.reparse();
        assert!(matches!(a.md[0].last(), Some(markdown::Item::List { .. })));
        let _ = a.view();
        // Handy pastes with Shift + Insert.
        let kp = |key, modifiers| text_editor::KeyPress { key, modifiers, text: None, status: text_editor::Status::Focused };
        let ins = keyboard::Key::Named(keyboard::key::Named::Insert);
        assert!(matches!(composer_keys(kp(ins.clone(), keyboard::Modifiers::SHIFT)), Some(text_editor::Binding::Sequence(_))));
        assert!(matches!(composer_keys(kp(keyboard::Key::Character("V".into()), keyboard::Modifiers::CTRL | keyboard::Modifiers::SHIFT)), Some(text_editor::Binding::Sequence(_))));
        assert!(matches!(composer_keys(kp(keyboard::Key::Named(keyboard::key::Named::Enter), keyboard::Modifiers::SHIFT)), Some(text_editor::Binding::Enter)));
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn editing_a_question_drops_what_came_after() {
        let mut a = app("edit");
        a.chat.msgs.push(Turn { user: true, text: "one".into(), ..Default::default() });
        a.chat.msgs.push(Turn { user: false, text: "a".into(), ..Default::default() });
        a.chat.msgs.push(Turn { user: true, text: "two".into(), ..Default::default() });
        a.chat.msgs.push(Turn { user: false, text: "b".into(), ..Default::default() });
        let _ = a.update(Msg::EditStart(0));
        let _ = a.update(Msg::EditText("uno".into()));
        let _ = a.update(Msg::EditSend);
        // The question, then the new answer being written.
        assert_eq!(a.chat.msgs.len(), 2);
        assert_eq!(a.chat.msgs[0].text, "uno");
        if let Some(s) = &a.busy {
            s.store(true, Ordering::Relaxed);
        }
        let _ = std::fs::remove_dir_all(&a.home);
    }
}

/// Every part of Local AI, on a computer in use (see looks.rs).
#[cfg(test)]
mod looks {
    use super::*;
    use crate::looks;

    const ANSWER: &str = "## What to do\n\nIt depends on the *weather*, and on **how much time** you have. See [the guide](https://example.org) and `discovery doctor`.\n\n1. Turn it off\n2. Take the back off, slowly:\n   - four screws\n     - one is under the sticker\n   - a cable\n3. Run this:\n   ```bash\n   sudo journalctl -b -1 -p warning --no-pager | grep -v 'some very long pattern to look for' | tail -n 200\n   ```\n10. Done\n\n| Item | Price | Where |\n|---|---:|---|\n| Battery | $41.00 | https://example.org/a/very/long/address/that/does/not/break/anywhere/at-all |\n| Screws | $2 | Shop |\n\nhttps://example.org/a/very/long/address/that/does/not/break/anywhere/at-all/and/goes/on/and/on";

    fn used(name: &str) -> App {
        let mut a = super::tests::app(name);
        a.loaded = true;
        a.models = vec![
            Model { id: "qwen4:35b-a3b".into(), name: "Qwen4".into(), size: "35B".into(), think: true, tools: true, bytes: 22 << 30, ..Default::default() },
            Model { id: "hf.co/someone/A-Model-With-A-Very-Long-Name-Instruct:Q4".into(), name: "A Model With A Very Long Name Instruct".into(), size: "7.6B".into(), bytes: 4 << 30, ..Default::default() },
        ];
        a.chat.model = "qwen4:35b-a3b".into();
        for (n, title) in ["Fix the sound after waking", "A very long title that says everything there is to say about the holiday in the mountains", "Recipe"].iter().cycle().take(40).enumerate() {
            a.chats.push(ChatInfo { id: format!("c{n}"), title: title.to_string(), pinned: n < 2, project: String::new(), updated: 0 });
        }
        for (n, p) in ["Garden", "The house renovation, second floor and the roof", "Work"].iter().enumerate() {
            a.projects.push(Project { id: format!("p{n}"), name: p.to_string(), color: n as u8, ..Default::default() });
        }
        a
    }

    fn talked(name: &str) -> App {
        let mut a = used(name);
        a.chat.id = "c0".into();
        for _ in 0..2 {
            a.chat.msgs.push(Turn { user: true, text: "My laptop won't wake up.\nWhat now?".into(), ..Default::default() });
            a.chat.msgs.push(Turn { text: ANSWER.into(), thinking: "The person wants steps.".into(), by: "A Model With A Very Long Name Instruct 7.6B".into(), files: vec!["Budget for the holiday in the mountains, second version.xlsx".into()], ..Default::default() });
        }
        a.reparse();
        a
    }

    /// A recording that hears nothing, so no test ever listens to the room.
    fn recorder(home: &Path) -> sound::Recorder {
        std::env::set_var("DISCOVERY_TEST_MICROPHONE_SOUND", "true");
        std::env::set_var("DISCOVERY_TEST_COMPUTER_SOUND", "true");
        sound::Recorder::start(home).unwrap()
    }

    fn look(name: &str, a: &mut App, out: &mut Vec<String>) {
        for (x, y) in looks::sizes(6000.0) {
            a.width = x;
            a.window_height = y;
            a.side_open = !a.narrow();
            a.row_heights.get_mut().clear();
            out.extend(looks::faults(&format!("Local AI {name}"), Size::new(x, y), a.view()));
        }
        let _ = std::fs::remove_dir_all(&a.home);
    }

    /// What is new in 5.150, held against the same chat without it.
    #[test]
    fn using_the_computer_looks_right() {
        let mut before = Vec::new();
        // What these screens had to say before any of this.
        let mut plain = talked("look-chat-2");
        look("", &mut plain, &mut before);
        plain.prefs.computer = true;
        look("", &mut plain, &mut before);
        plain.sheet = Sheet::Settings;
        look("", &mut plain, &mut before);
        let known: HashSet<String> = before.into_iter().collect();
        let mut out = Vec::new();
        let mut a = talked("look-computer");
        a.offer_computer = true;
        look("", &mut a, &mut out);
        a.offer_computer = false;
        a.prefs.computer = true;
        let step = pc::Step { action: "click".into(), target: "the Send button of the message to the whole neighborhood".into(), app: "Thunderbird".into(), ..Default::default() };
        for s in [
            pc::Session { task: "Write to the neighbors".into(), waiting: Some(step), ..Default::default() },
            pc::Session { task: "Write to the neighbors".into(), paused: true, ..Default::default() },
            pc::Session { task: "Write to the neighbors, then put the date in the calendar and tell me when it is".into(), to_start: true, ..Default::default() },
        ] {
            a.computer = Some(s);
            look("", &mut a, &mut out);
        }
        a.computer = None;
        a.sheet = Sheet::Settings;
        a.tool_page = Some("computer");
        look("", &mut a, &mut out);
        out.retain(|f| !known.contains(f));
        looks::none(out);
    }

    #[test]
    fn recording_looks_right() {
        let mut before = Vec::new();
        look("", &mut talked("look-chat"), &mut before);
        let known: HashSet<String> = before.into_iter().collect();
        let mut out = Vec::new();
        let mut a = talked("look-recording");
        a.recording = Some(recorder(&a.home));
        look("", &mut a, &mut out);
        a.recording_trouble = Some(discovery_core::mic::Problem::Unplugged.what());
        a.recording_sure = true;
        look("", &mut a, &mut out);
        a.recording = None;
        a.recording_kept = true;
        look("", &mut a, &mut out);
        a.recording_kept = false;
        a.recorded = Some(Box::new(Chat::new("", "", 1)));
        look("", &mut a, &mut out);
        a.recorded = None;
        a.chat.msgs[2].attachments = vec![ai::Attachment { name: "Recording, Thursday 24 December, 2:05 PM.mp3".into(), path: "/x/r.mp3".into(), image: false }];
        a.chat.msgs[3].text = "## In short\n\nThe hall is free.\n\n## To do\n\n- **Sam**: call the bank\n- **You**: pick up the boxes before five".into();
        a.reparse();
        look("", &mut a, &mut out);
        a.pending = ["Lease agreement for the flat above the bakery.pdf", "Photo.jpg"].map(|n| ai::Attachment { name: n.into(), path: format!("/x/{n}"), image: n.ends_with("jpg") }).into();
        look("", &mut a, &mut out);
        a.pending = vec![ai::Attachment { name: "Call.mp3".into(), path: "/x/Call.mp3".into(), image: false }];
        look("", &mut a, &mut out);
        out.retain(|f| !known.contains(f));
        looks::none(out);
    }

    /// What is new in 5.151: the skill card in a chat, and Schedules.
    #[test]
    fn skills_and_schedules_look_right() {
        let mut before = Vec::new();
        look("", &mut talked("look-chat-2"), &mut before);
        let known: HashSet<String> = before.into_iter().collect();
        let mut out = Vec::new();
        let mut a = talked("look-skill");
        a.chat.skill_offer = true;
        look("skill offer", &mut a, &mut out);
        a.skill_writing = Some(a.chat.id.clone());
        look("skill offer", &mut a, &mut out);
        a.skill_writing = None;
        a.skill_draft = Some((a.chat.id.clone(), sk::Draft { name: "Compare bills".into(), when: "When I ask which bill went up, or why".into(), steps: "1. Find both bills.\n2. Compare them line by line.".into() }));
        look("skill offer", &mut a, &mut out);
        out.retain(|f| !known.contains(&f.replace("skill offer", "")));
        let mut a = talked("look-skill-form");
        a.chat.skill_offer = true;
        a.skill_draft = Some((a.chat.id.clone(), sk::Draft { name: "Compare bills".into(), when: "When I ask which bill went up, or why".into(), steps: "1. Find both bills.\n2. Compare them line by line.".into() }));
        let _ = a.update(Msg::SkillLook);
        look("skill form", &mut a, &mut out);
        let mut a = used("look-schedules");
        let _ = a.update(Msg::OpenSettingsAt(Tab::Schedules));
        look("no schedules", &mut a, &mut out);
        for (n, w) in [jobs::When { time: 1020, days: vec![4], ..Default::default() }, jobs::When { time: 485, days: vec![0, 1, 2, 4], ..Default::default() }, jobs::When { time: 720, month_day: 31, ..Default::default() }].into_iter().enumerate() {
            let name = ["Weekly review", "The news about the things I follow, in a few short lines", "Bills"][n];
            jobs::save(&a.home, "", name, "Do it", w, "").unwrap();
        }
        // look() clears the home after itself: the list is read while it draws.
        let list = std::fs::read(ai::data_dir(&a.home).join("schedules.json")).unwrap();
        look("schedules", &mut a, &mut out);
        std::fs::create_dir_all(ai::data_dir(&a.home)).unwrap();
        std::fs::write(ai::data_dir(&a.home).join("schedules.json"), list).unwrap();
        for kind in [Repeat::Week, Repeat::Month, Repeat::Once] {
            let _ = a.update(Msg::PlanNew);
            let _ = a.update(Msg::PlanKind(kind));
            let _ = a.update(Msg::PlanDays(vec![4]));
            let _ = a.update(Msg::PlanTime("5 PM".into()));
            look("schedule form", &mut a, &mut out);
        }
        looks::none(out);
    }

    /// Thousands of random presses in every part: nothing may crash,
    /// and Esc always leads back to the chat (`looks::press`).
    #[test]
    #[ignore = "run by itself: tests/run-all.sh"]
    fn pressing_everything_in_local_ai() {
        let dir = looks::somewhere_safe("localai");
        let mut out = Vec::new();
        let starts: Vec<Option<Msg>> = [None, Some(Msg::RecordKeep), Some(Msg::Sheet(Sheet::Search)), Some(Msg::Sheet(Sheet::Today)), Some(Msg::Sheet(Sheet::Project("p1".into())))]
            .into_iter()
            .chain(TABS.iter().map(|t| Some(Msg::OpenSettingsAt(t.0))))
            .collect();
        for seed in 0..looks::rounds(2) {
            for (n, start) in starts.iter().enumerate() {
                let mut dice = looks::Dice(seed * 1000 + n as u64);
                let mut a = talked("pressing");
                let size = [Size::new(1366.0, 700.0), Size::new(910.0, 480.0), Size::new(400.0, 620.0)][dice.roll(3)];
                let _ = a.update(Msg::Resized(size));
                a.window_height = size.height;
                if matches!(start, Some(Msg::RecordKeep)) {
                    a.recording = Some(recorder(&a.home));
                }
                if let Some(m) = start {
                    let _ = a.update(m.clone());
                }
                let mut last = std::collections::VecDeque::new();
                for _ in 0..40 {
                    for m in looks::press(size, a.view(), &mut dice) {
                        last.push_back(format!("{m:?}").chars().take(80).collect::<String>());
                        if last.len() > 6 {
                            last.pop_front();
                        }
                        looks::doing(&format!("Local AI, start {n}, seed {seed}: {last:?}"));
                        let _ = a.update(m);
                    }
                }
                for _ in 0..6 {
                    let _ = a.update(Msg::Escape);
                }
                if a.sheet != Sheet::None || a.popup != Popup::None || a.editing.is_some() || a.chat_menu.is_some() {
                    out.push(format!("Esc does not lead back to the chat from {:?} {:?} after {last:?}", a.sheet, a.popup));
                }
                let _ = std::fs::remove_dir_all(&a.home);
            }
        }
        let _ = std::fs::remove_dir_all(dir);
        looks::none(out);
    }
}
