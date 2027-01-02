//! Local AI's window: chats and projects down the side, the model and effort
//! at the top, the chat in the middle and a box to write in at the bottom.
//! Settings take the window over; searching, the Today list and a project
//! open beside the chat. What is asked and done is here, how it looks in
//! `chat`, `settings` and `sheets`. All the work (models, tools, saving) is
//! in discovery_core::localai.

mod chat;
mod corrections;
mod keys;
mod lesson;
mod marks;
mod models;
mod forge;
mod movies;
mod place;
mod settings;
mod sheets;
#[cfg(test)]
mod looks;
#[cfg(test)]
mod tests;

use crate::rich;
use crate::window as desk;
use marks::{code_text, md_parse, md_view, project_dot, thumb, tool_icon, util_day};
use crate::ui::{self, body, bold, btn, card, field, fill, go, icon_btn, label, meter, pick, px, quiet, secret, section, small, switch, symbol, title, with_icon, Item, Tone, Toned};
use cosmic::iced::widget::{container, mouse_area, scrollable, slider, stack, Column, Row, Space};
use cosmic::iced::{self, keyboard, window, Alignment, Color, Length, Size, Subscription, Task};
use cosmic::widget::text_editor::{self, text_editor};
use cosmic::widget::{markdown, popover, text_input, toggler, Id};
use cosmic::{theme, Core, Element, Theme};
use discovery_core::localai::{self as ai, Chat, ChatInfo, Event, Model, Msg as Turn, Prefs, Project};
use discovery_core::localai_addons as addons;
use discovery_core::localai_extras as extras;
use discovery_core::localai_lesson::Learn;
use discovery_core::localai_online as online;
use discovery_core::localai_today as td;
use discovery_core::localai_actions as act;
use discovery_core::localai_cut as cut;
use discovery_core::localai_undo as undo;
use discovery_core::localai_drop as drop;
use discovery_core::localai_schedule as jobs;
use discovery_core::localai_show as show;
use discovery_core::localai_skills as sk;
use discovery_core::localai_computer as pc;
use discovery_core::localai_sound as sound;
use discovery_core::localai_words as words;
use discovery_core::localai_phone as phone;
use discovery_core::localai_panel as panel;
use discovery_core::localai_voice::{self as voice, Heard};
use discovery_core::util::{caught, held};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

pub const APP_ID: &str = "org.discoveryos.LocalAI";
/// Under this a page has no room for things beside each other.
const NARROW: f32 = 600.0;
/// The size of the words in a chat, and in the box they are written in.
const READ: f32 = 15.0;
/// What a project is called until it gets a name.
const NEW_PROJECT: &str = "New project";

/// A chat's name, pin or project stayed as it was.
const NOT_CHANGED: &str = "That couldn't be changed: the chat's file can't be read or saved. Is there room on the drive?";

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
    code: Option<(String, cosmic::widget::svg::Handle)>,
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
    Forge,
    Skills,
    Schedules,
    Drop,
    Checkins,
    Phone,
    Voice,
    Pictures,
    Memory,
    Data,
}

const TABS: [(Tab, &str, &str); 13] = [
    (Tab::General, "General", "emblem-system-symbolic"),
    (Tab::Models, "Models", "package-x-generic-symbolic"),
    (Tab::Tools, "Tools", "applications-utilities-symbolic"),
    (Tab::Forge, "Forge", "applications-engineering-symbolic"),
    (Tab::Skills, "Skills", "edit-symbolic"),
    (Tab::Schedules, "Schedules", "office-calendar-symbolic"),
    (Tab::Drop, "Drop folder", "folder-download-symbolic"),
    (Tab::Checkins, "Check-ins", "object-select-symbolic"),
    (Tab::Phone, "Phone", "smartphone-symbolic"),
    (Tab::Voice, "Voice", "audio-input-microphone-symbolic"),
    (Tab::Pictures, "Pictures", "image-x-generic-symbolic"),
    (Tab::Memory, "Memory and taste", "user-bookmarks-symbolic"),
    (Tab::Data, "Privacy and data", "security-high-symbolic"),
];

/// The little menus that open over the chat (5.91).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Popup {
    None,
    Model,
    ConfirmOnline,
    /// Something that can't be taken back: `App::sure` says what.
    Sure,
    /// "Ask another model": the online models to try the last question on.
    AskOther,
    Tools,
    /// What can go with the question: the + under it.
    Add,
    /// The ways to talk, beside the microphone.
    Voice,
    /// The three dots beside a made file, an app Forge made, a job at a set
    /// time and the button for a new skill: `App::row_menu` says which one.
    File,
    Built,
    Plan,
    Skill,
    /// The dots or the plus of any other row in Settings: what it is about
    /// is in `row_menu`, like "phone:3".
    Line,
}

/// What to begin a new chat with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    Computer,
    File,
    Meeting,
    Research,
    Writing,
    Daily,
}

/// Which part of a chat's ⋯ menu shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MenuPart {
    Main,
    Move,
    Delete,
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
    /// The button was pressed again: they have finished.
    enough: Arc<AtomicBool>,
    /// Return was pressed while it listened: the question goes off with it.
    send: bool,
    /// Somebody is talking this moment.
    talking: bool,
    /// Turns still being made into words.
    hearing: u32,
    /// The start of a sentence they stopped in the middle of, and which of
    /// the waits for its end counts.
    half: Option<String>,
    wait: u32,
}

impl Voice {
    fn new(live: bool, phase: Phase) -> Voice {
        Voice { live, stop: Arc::default(), speaking: Arc::default(), phase, before: None, enough: Arc::default(), send: false, talking: false, hearing: 0, half: None, wait: 0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Listening,
    Hearing,
    Thinking,
    Speaking,
}

/// Says sentences one after another, making the next while one plays.
/// `speaking` is on while its voice can be heard, and only then: on while the
/// first sentence was still being made, a person who talked in those seconds
/// was taken for its own voice and not heard (5.180).
struct Speaker {
    tx: Option<std::sync::mpsc::Sender<String>>,
    stop: Arc<AtomicBool>,
    /// Held still: someone may be talking over it.
    paused: Arc<AtomicBool>,
    /// Sentences handed over and not yet said.
    pending: Arc<AtomicUsize>,
    speaking: Arc<AtomicBool>,
    /// A sentence is under way, heard or held still.
    playing: Arc<AtomicBool>,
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
                match caught(|| voice::say_to_file(&home, &t, &voice_key, speed)).unwrap_or_else(|| Err(TRIPPED.into())) {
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
        let playing = Arc::new(AtomicBool::new(false));
        let (s2, pa2, p2, sp2, pl2) = (stop.clone(), paused.clone(), pending.clone(), speaking.clone(), playing.clone());
        std::thread::spawn(move || {
            loop {
                // The next one isn't made yet: a silence, in which people may talk.
                let next = match wav_rx.try_recv() {
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        pl2.store(false, Ordering::Relaxed);
                        if !s2.load(Ordering::Relaxed) {
                            sp2.store(false, Ordering::Relaxed);
                        }
                        wav_rx.recv().ok()
                    }
                    w => w.ok(),
                };
                let Some(w) = next else { break };
                if s2.load(Ordering::Relaxed) {
                    let _ = std::fs::remove_file(&w);
                    continue;
                }
                pl2.store(true, Ordering::Relaxed);
                if !pa2.load(Ordering::Relaxed) {
                    sp2.store(true, Ordering::Relaxed);
                }
                let r = caught(|| voice::play(&w, &s2, &pa2)).unwrap_or_else(|| Err(TRIPPED.into()));
                sentence_done(&p2, &sp2, &s2);
                if let Err(e) = r {
                    let _ = done_tx.unbounded_send(Some(e));
                }
            }
            let _ = done_tx.unbounded_send(None);
        });
        (Speaker { tx: Some(tx), stop, paused, pending, speaking, playing }, done_rx)
    }
    fn say(&self, t: &str) {
        let t = voice::aloud(t);
        if !t.is_empty() {
            if let Some(tx) = &self.tx {
                self.pending.fetch_add(1, Ordering::Relaxed);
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
        if self.busy() && self.playing.load(Ordering::Relaxed) {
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
    /// Tidy movies: clear names and subtitles.
    Movies,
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

/// A question before something that can't be taken back.
#[derive(Debug, Clone)]
pub struct Sure {
    title: String,
    what: String,
    yes: &'static str,
    then: Msg,
}

/// Ask first, then do it.
fn sure(title: &str, what: &str, yes: &'static str, then: Msg) -> Msg {
    Msg::Sure(Box::new(Sure { title: title.into(), what: what.into(), yes, then }))
}

/// What the keys do, as Settings lists them.
const SHORTCUTS: [(&str, &str); 12] = [
    ("Open Local AI from anywhere", "Super + Shift + A"),
    ("Help with highlighted words", "Super + Shift + E"),
    ("Stop it using the computer", "Super + Esc"),
    ("Send", "Enter"),
    ("New line", "Shift + Enter"),
    ("New chat", "Ctrl + N"),
    ("Private chat", "Ctrl + Shift + N"),
    ("Search chats", "Ctrl + K"),
    ("Show or hide the side bar", "Ctrl + B"),
    ("Settings", "Ctrl + ,"),
    ("Paste words or a picture", "Ctrl + V"),
    ("Stop an answer, or go back", "Esc"),
];

#[derive(Debug, Clone)]
pub enum Msg {
    /// Something pressed on the lesson card, or lesson mode switched.
    Lesson(lesson::Do),
    Sure(Box<Sure>),
    SureYes,
    /// Tab was pressed: what it went to should be in sight.
    Tabbed,
    InSight,
    /// The arrows, in an open menu: down or up.
    Walk(bool),
    /// More about a model in the list, or less.
    ModelOpen(String),
    OnlineOpen(bool),
    AddOnline,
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
    ShareAbout(bool),
    ShareProject(bool),
    PickEffort(&'static str),
    Start(Start),
    Draft(text_editor::Action),
    EnterKey,
    Send,
    Stop,
    Engine(Event),
    /// Show words that came in since the answer was last drawn (see `REDRAW_EVERY`).
    ShowNewText,
    /// The person may still be reading: the model stays in memory (see `stay_ready`).
    StayReady,
    ChatScrolled(f32, f32),
    JumpLatest,
    Retry,
    Continue,
    EditStart(usize),
    EditAct(text_editor::Action),
    EditSend,
    EditSure,
    CloseSure,
    EditCancel,
    CopyTurn(usize),
    CopyBlock(usize, usize),
    Copied,
    ThinkToggle(usize),
    Link(markdown::Uri),
    OpenFile(String),
    SaveFileAs(String),
    Saved(Option<String>),
    Attach,
    Attached(u64, Vec<PathBuf>),
    CopiedFiles(u64, Vec<ai::Attachment>, Vec<String>),
    Dropped(Vec<PathBuf>),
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
    PrefRecallChats(bool),
    Forget(ai::Note),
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
    McpRefreshed(String, Result<usize, String>),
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
    PullPause,
    /// A paused download that isn't wanted any more, and whether its pieces went.
    PullDrop(String),
    PullDropped(String, bool),
    Place(place::PlaceMsg),
    Forge(forge::ForgeMsg),
    Movies(movies::MoviesMsg),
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
    Recorded(Result<Box<Chat>, String>),
    RecordingFound(Option<Box<Chat>>),
    TodosToToday(usize),
    VoiceMode,
    Heard(Heard),
    HeardText(Result<String, String>),
    /// Nothing more came after half a sentence.
    HalfOver(u32),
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
    /// Put back what was last changed from this chat.
    Undo,
    Undone(String, String),
    /// The question box gets the keyboard again.
    Keyboard,
    /// The window it closed to step aside is gone from the screen.
    WindowGone,
    /// A window opened again needs its name (window.rs tells it by that).
    Named,
    /// The window was minimized, or came back, whoever did it (5.158).
    Moved(bool),
    /// Its glass is off, so it can be minimized now, and back on.
    Lower,
    Glass,
    /// It was to minimize a while ago.
    StillThere,
    /// Something done at the icon in the panel.
    Order(panel::Order),
    PanelIcon(bool),
    /// What a job started from the card is doing, and "turn it on" and
    /// "can it see the screen?" for using the computer.
    ComputerSays(String),
    ComputerOn,
    ComputerNotNow,
    SeeScreen,
    /// The person's answer on the computer card: go ahead, or stop.
    Computer(bool),
    ComputerDone(String, String),
    CheckEveryStep(bool),
    ComputerListens(bool),
    ComputerLead(bool),
    PrefReviewer(String),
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
    /// A kit that waits for the download before it, not wanted after all.
    AddonNotNext(&'static str),
    AddonRemove(&'static str),
    /// A kit's files are off the drive.
    KitGone,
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
    /// Unfolds one mail on the Today list, or folds it again.
    TodayOpen(String),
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
    /// Do a job that was shown once.
    SkillRun(String),
    // Show it once (localai_show.rs): start, what it says, the window can
    // go, the watching is over, and the steps are written.
    ShowOnce,
    ShowSays(String),
    ShowReady,
    ShowOver(Option<String>),
    ShowSeen,
    ShowWritten(Result<sk::Draft, String>),
    ShowStop,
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
    /// Settings › Drop folder: on or off, one of its jobs, an empty list.
    DropOn(bool),
    DropKind(&'static str, bool),
    DropClear,
    PlaceText(String),
    PlaceFind,
    PlaceFound(Option<extras::Place>),
    BriefLoaded(extras::Brief),
    BriefMore,
    /// A line that opens: its name in `unfolded`.
    Fold(&'static str),
    BriefClose,
    SettingsTab(Tab),
    CancelTimer(String),
    CancelJob(String),
    RunJobsNow,
    /// The next question is for tonight.
    Overnight,
    NightModel(String),
    ForgetTaste,
    Fix(corrections::Do),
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
    /// The keyboard left the name being typed.
    RenameLeft,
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
    RowMenu(Popup, usize, String),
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
    /// One of the files it is made of.
    File(String),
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
    /// Something was typed: it waits while another page is looked at.
    touched: bool,
    /// The person showed it on the screen (localai_show.rs).
    shown: bool,
}

/// Somebody is showing something once, or it is being written down.
struct Showing {
    /// The watching is to end; what was seen counts.
    over: Arc<AtomicBool>,
    /// Nothing is to come of it.
    stop: Arc<AtomicBool>,
    writing: bool,
    words: String,
}

/// How often a job runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Repeat {
    Week,
    OtherWeek,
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
    /// Which weeks one that runs every other week has now.
    every_other: Option<u8>,
    month_day: String,
    date: String,
    /// The date as it was understood ("tomorrow", "January 15").
    day: Result<String, String>,
    time: String,
    error: Option<String>,
    /// Something was typed or picked: it waits while another page is looked at.
    touched: bool,
}

impl PlanForm {
    fn new() -> PlanForm {
        PlanForm { id: String::new(), name: String::new(), task: text_editor::Content::new(), kind: Repeat::Week, days: Vec::new(), every_other: None, month_day: "1".into(), date: String::new(), day: jobs::read_date("", 0), time: String::new(), error: None, touched: false }
    }

    /// When it would run, or what is still missing.
    fn when(&self) -> Result<jobs::When, String> {
        let time = if self.time.trim().is_empty() { Err("Say at what time.".to_string()) } else { jobs::read_time(&self.time) };
        let w = match self.kind {
            Repeat::Week | Repeat::OtherWeek if self.days.is_empty() => return Err("Pick one or more days.".into()),
            Repeat::Week => jobs::When { time: time?, days: self.days.clone(), ..Default::default() },
            Repeat::OtherWeek => {
                let w = jobs::When { time: time?, days: self.days.clone(), every_other: self.every_other, ..Default::default() };
                if w.every_other.is_some() { w } else { w.every_other_week(discovery_core::util::now_unix()) }
            }
            Repeat::Month => {
                let d = self.month_day.trim().parse::<u8>().ok().filter(|d| (1..=31).contains(d)).ok_or("Say which day of the month, from 1 to 31.")?;
                jobs::When { time: time?, month_day: d, ..Default::default() }
            }
            Repeat::Once => jobs::When { date: self.day.clone()?, time: time?, ..Default::default() },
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
    /// What is wrong with the calendar's address.
    cal_error: Option<String>,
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
    core: Core,
    home: PathBuf,
    prefs: Prefs,
    models: Vec<Model>,
    online_choice: Option<Pick>,
    /// What the next question may take along to an online model: what is
    /// known about the person, and this project. Off again after it.
    share_about: bool,
    share_project: bool,
    sure: Option<Box<Sure>>,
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
    /// Typed or added and not sent, by chat (see `ai::Unsent`).
    unsent: ai::AllUnsent,
    /// A chat whose answer is still being written while another is open.
    elsewhere: Option<Elsewhere>,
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
    /// The lesson card: the word being typed, whether the sentence it comes
    /// from shows, and whether the list shows instead of the open lesson.
    lesson_typed: String,
    lesson_where: bool,
    lesson_list: bool,
    /// Ticks spent waiting for Local AI's models to show up after opening.
    model_looks: u32,
    scanning: bool,
    scan_again: bool,
    md: Vec<Vec<markdown::Item>>,
    think_open: HashSet<usize>,
    editing: Option<(usize, text_editor::Content)>,
    edit_sure: bool,
    sheet: Sheet,
    search: String,
    search_generation: u64,
    search_cancel: Option<Arc<AtomicBool>>,
    found: Vec<(ChatInfo, String)>,
    width: f32,
    window_height: f32,
    row_heights: std::cell::RefCell<Vec<f32>>,
    copied: Option<usize>,
    notice: Option<String>,
    proj_name: String,
    proj_text: text_editor::Content,
    skill_form: Option<SkillForm>,
    showing: Option<Showing>,
    /// The chat whose job is being written down as a skill, and what came of it.
    skill_writing: Option<String>,
    skill_draft: Option<(String, sk::Draft)>,
    plan_form: Option<PlanForm>,
    plan_note: Option<String>,
    skill_note: Option<String>,
    notebook: corrections::Notebook,
    tool_url: String,
    tool_name: String,
    mcp: McpForm,
    /// A big download waiting for the person's OK (id, GB).
    pull_ask: Option<(String, f64)>,
    pull_name: String,
    pulling: Option<(String, u64, u64, Arc<AtomicBool>)>,
    /// A paused download is being removed; don’t start or move a download yet.
    pull_dropping: Option<String>,
    /// Downloads that aren't finished, as kept on the drive: the paused ones,
    /// and the one that is going (so that nothing is lost with the power).
    halves: Vec<ai::Half>,
    place: place::Place,
    forge: forge::Forge,
    movies: movies::Movies,
    /// A folder picked for the models, and what it would mean.
    place_ask: Option<(PathBuf, discovery_core::localai_place::Look)>,
    moving: Option<place::Moving>,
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
    /// Forge's kits and guides asked for while another was on its way.
    addon_next: Vec<&'static str>,
    brief: Option<extras::Brief>,
    /// The whole brief is shown, not only its three lines.
    brief_open: bool,
    /// The keyboard shortcuts in Settings are unfolded.
    /// The lines pressed open in Settings: "keys", "mail", "calendar", "own-tool", "servers".
    unfolded: std::collections::BTreeSet<&'static str>,
    /// The Today list as last read, the to-do being typed, a reply being
    /// changed, the reply going out and whether a check is going (5.128).
    today: td::Today,
    /// The plan in this chat waiting for Do it (5.131), and whether it is being carried out.
    plan: Option<act::Plan>,
    /// The change under the last answer that Undo takes back.
    can_undo: Option<String>,
    plan_running: bool,
    /// A computer job waiting for an OK in this chat, and whether one is running.
    computer: Option<pc::Session>,
    computer_running: bool,
    /// Local AI's window was moved out of the way while it uses the computer.
    stepped_aside: bool,
    /// The window was closed for that: it can't be minimized here.
    shut: bool,
    /// The window was out of sight already when the work on the screen began,
    /// so it stays there afterwards.
    was_down: bool,
    /// What is going on was asked for at the icon in the panel, with the
    /// window closed.
    tray: bool,
    /// Asked for at the icon while the models were still being looked for.
    tray_ask: Option<String>,
    /// The chat the icon shows the answers of, and something it should say.
    tray_chat: String,
    tray_note: String,
    /// What it is doing on the screen, and what the icon was told last.
    doing: String,
    told: Option<panel::Now>,
    /// Asked for something in an app while using the computer is off: offer to turn it on.
    offer_computer: bool,
    /// The window was just opened: the question box gets the keyboard with it.
    just_opened: bool,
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
    /// The mail that is unfolded there.
    today_open: Option<String>,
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
    /// Chats the drive had no room for: kept here, and tried again.
    unsaved: Vec<Chat>,
    /// Closing was asked for once more, though a chat isn't saved.
    close_sure: bool,
    /// The answer being carried on had used up its room.
    ran_out: bool,
    /// The answer Try again takes the place of, until `ask` has it.
    earlier: Option<Turn>,
    /// It is noted on the drive that this chat is being answered.
    noted: String,
    /// When this chat's file was last written by this window.
    chat_stamp: Option<ai::Stamp>,
    /// When the answer coming in was last read for drawing, and whether
    /// words have come since (shown at most every `REDRAW_EVERY`).
    drawn_at: Option<std::time::Instant>,
    undrawn: bool,
    follow_reply: bool,
    chat_offset: f32,
    /// A chat or a window just opened: whether it goes to the end, or else where to.
    opening: Option<(bool, f32)>,
    // 5.91
    hover_chat: Option<String>,
    chat_menu: Option<(String, MenuPart)>,
    renaming: Option<(String, String)>,
    popup: Popup,
    /// Whose menu is open: for a made file which message and its path, for the
    /// others the id.
    row_menu: (usize, String),
    tool_page: Option<&'static str>,
    books: Vec<discovery_core::library::Book>,
    model_filter: &'static str,
    /// The model the list says more about.
    model_open: Option<String>,
    /// Adding an online service is unfolded.
    online_open: bool,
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
    /// The model of this computer that answered last, and when it was last needed.
    in_use: Option<(String, std::time::Instant)>,
    /// A reminder to keep it ready is on its way (`Msg::StayReady`).
    stay_due: bool,
    /// The model for one question only ("Ask another model").
    once: Option<String>,
    index_looking: bool,
    /// This chat's helper threads (5.127), looked at again while any is unfinished.
    helpers: Vec<extras::Job>,
    /// This chat's questions that wait for the night, and whether the next one will.
    tonight: Vec<extras::Job>,
    overnight: bool,
}

impl App {
    /// Without a window yet (for the tests).
    #[cfg(test)]
    fn new() -> (App, Task<Msg>) {
        App::open(Core::default())
    }

    fn open(core: Core) -> (App, Task<Msg>) {
        let h = home();
        if !cfg!(test) && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() {
            ai::sweep(&h);
        }
        // Before anything saves them again and they look whole.
        let damaged = ai::prefs_damaged(&h);
        let prefs = ai::load_prefs(&h);
        ai::tidy_old(&h, prefs.keep_days);
        drop::kick(&h);
        ui::set_text_size(prefs.text_scale);
        let mut a = App {
            core,
            chats: ai::list_chats(&h),
            projects: ai::list_projects(&h),
            chat: Chat::new("", "", prefs.default_effort),
            images: Arc::default(),
            timers: extras::timers(&h),
            home: h,
            prefs,
            models: Vec::new(),
            online_choice: None,
            share_about: false,
            share_project: false,
            sure: None,
            loaded: false,
            room: 0,
            run_room: 0,
            in_project: None,
            draft: text_editor::Content::new(),
            unsent: ai::AllUnsent::new(),
            elsewhere: None,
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
            lesson_typed: String::new(),
            lesson_where: false,
            lesson_list: false,
            model_looks: 0,
            scanning: false,
            scan_again: false,
            md: Vec::new(),
            think_open: HashSet::new(),
            editing: None,
            edit_sure: false,
            sheet: Sheet::None,
            search: String::new(),
            search_generation: 0,
            search_cancel: None,
            found: Vec::new(),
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
            showing: None,
            plan_form: None,
            plan_note: None,
            skill_note: None,
            notebook: Default::default(),
            tool_url: String::new(),
            tool_name: String::new(),
            mcp: McpForm::default(),
            pull_ask: None,
            pull_name: String::new(),
            pulling: None,
            pull_dropping: None,
            halves: Vec::new(),
            place: Default::default(),
            forge: Default::default(),
            movies: Default::default(),
            place_ask: None,
            moving: None,
            status: String::new(),
            focused: true,
            asked_at: None,
            voice: None,
            speaker: None,
            spoken_upto: 0,
            level: 0.0,
            addon: None,
            addon_next: Vec::new(),
            brief: None,
            brief_open: false,
            unfolded: Default::default(),
            today: td::Today::default(),
            plan: None,
            can_undo: None,
            plan_running: false,
            computer: None,
            computer_running: false,
            stepped_aside: false,
            shut: false,
            was_down: false,
            tray: false,
            tray_ask: None,
            tray_chat: String::new(),
            tray_note: String::new(),
            doing: String::new(),
            told: None,
            offer_computer: false,
            just_opened: true,
            away: false,
            awake: None,
            awake_for: (false, false),
            awake_at: std::time::Instant::now(),
            heard_at: std::time::Instant::now(),
            today_new: String::new(),
            today_edit: None,
            today_open: None,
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
            unsaved: Vec::new(),
            close_sure: false,
            ran_out: false,
            earlier: None,
            noted: String::new(),
            chat_stamp: None,
            drawn_at: None,
            undrawn: false,
            follow_reply: true,
            chat_offset: 0.0,
            opening: None,
            hover_chat: None,
            chat_menu: None,
            renaming: None,
            popup: Popup::None,
            row_menu: Default::default(),
            tool_page: None,
            books: Vec::new(),
            model_filter: "",
            model_open: None,
            online_open: false,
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
            tonight: Vec::new(),
            overnight: false,
            online: online::Online::default(),
            on: OnlineForm::default(),
            once: None,
            ready: None,
            in_use: None,
            stay_due: false,
        };
        if damaged {
            a.notice = Some(if ai::save_prefs(&a.home, &a.prefs).is_ok() {
                format!("Local AI's settings were damaged. What could still be read was kept.{} Please look through Settings.", if a.prefs.offline { " Offline only is on." } else { "" })
            } else {
                "Local AI's settings are damaged and couldn't be saved again. Is the drive full?".into()
            });
        }
        a.online = online::load(&a.home);
        a.folders = discovery_core::ai::Settings::for_user(&a.home);
        a.place_text = a.prefs.place.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        a.chat.temporary = false;
        a.unsent = ai::load_unsent(&a.home);
        a.take_unsent();
        a.halves = ai::halves(&a.home);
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
        discovery_core::util::let_go(std::process::Command::new("systemctl").args(["--user", "--no-block", "start", "discovery-ai-library.service"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()));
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
        if !cfg!(test) && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() {
            let h = a.home.clone();
            std::thread::spawn(move || addons::mend_kits(&h));
            // So the first words typed don't wait for the list of apps.
            let h = a.home.clone();
            std::thread::spawn(move || discovery_core::localai_apps::apps(&h));
        }
        a.let_browsers_tell();
        a.first_icon();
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
                Ok("voice-menu") => t = Task::batch([t, Task::done(Msg::Popup(Popup::Voice))]),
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
                        "settings-forge" => Tab::Forge,
                        "settings-schedules" => Tab::Schedules,
                        "settings-drop" => Tab::Drop,
                        "settings-data" => Tab::Data,
                        _ => Tab::General,
                    };
                    t = Task::batch([t, Task::done(Msg::Sheet(Sheet::Settings)), Task::done(Msg::SettingsTab(which))]);
                }
                Ok("voice") => {
                    a.voice = Some(Voice::new(true, Phase::Listening));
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

    /// An answer went wrong: when it was their drive that went away, the list
    /// is looked through again until the models are back.
    fn models_gone(&mut self, failed: bool) -> Task<Msg> {
        if !failed || self.place.shown.as_os_str().is_empty() || self.place.shown == Path::new(discovery_core::localai_place::USUAL) || cfg!(test) {
            return Task::none();
        }
        self.load_models()
    }

    /// No model of this computer's yet, while Ollama may still be starting
    /// (looked for about two minutes, then left to Settings › Models; for as
    /// long as it takes when their drive isn't connected).
    fn waiting_for_models(&self) -> bool {
        self.loaded && self.pulling.is_none() && (self.model_looks < 120 || self.place.missing.is_some()) && !self.models.iter().any(|m| !m.online)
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
        (self.share_about, self.share_project) = (false, false);
        self.popup = Popup::None;
        self.follow_reply = true;
        self.chat_offset = 0.0;
        self.keep_unsent();
        self.draft = text_editor::Content::new();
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
            ai::note_temporary(&self.home, None);
        }
        self.chat_stamp = None;
    }

    /// The shared folders, written where Ground Control › AI helpers keeps them.
    fn change_folders(&mut self, edit: impl FnOnce(&mut discovery_core::ai::Settings)) {
        match discovery_core::ai::Settings::change(&self.home, edit) {
            Ok(s) => self.folders = s,
            Err(_) => {
                self.folders = discovery_core::ai::Settings::for_user(&self.home);
                self.notice = Some("That couldn't be saved.".into());
            }
        }
    }

    fn commit_prefs(&mut self, next: Prefs) -> bool {
        if let Err(e) = ai::save_prefs(&self.home, &next) {
            self.place_text = self.prefs.place.as_ref().map(|p| p.name.clone()).unwrap_or_default();
            self.notice = Some(format!("Settings couldn't be saved ({e}). Your previous settings are still active."));
            return false;
        }
        if self.prefs.text_scale != next.text_scale {
            self.row_heights.get_mut().clear();
            ui::set_text_size(next.text_scale);
        }
        self.prefs = next;
        true
    }

    /// The width there is beside the list of chats.
    fn beside_chats(&self) -> f32 {
        self.width - if self.core.nav_bar_active() && !self.core.is_condensed() { 296.0 } else { 0.0 }
    }

    fn narrow(&self) -> bool {
        self.beside_chats() < ui::room(NARROW)
    }

    /// Hardly room for a name and two buttons: large words in a small window.
    fn tight(&self) -> bool {
        self.beside_chats() < ui::px(310.0)
    }

    /// With room for both, what opens beside the chat stands next to it;
    /// over it, it would cover the end of every line and the Send button.
    fn place_beside(&mut self) {
        self.core.window.context_is_overlay = self.width < 1100.0;
    }

    /// Something is open beside the chat.
    fn beside(&self) -> bool {
        matches!(self.sheet, Sheet::Search | Sheet::Today | Sheet::Movies | Sheet::Project(_))
    }

    /// In a small window the side covers the chat, so it goes when something is picked in it.
    fn close_side(&mut self) {
        if self.core.is_condensed() {
            self.core.nav_bar_set_toggled(false);
        }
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
            to("chat", 1.0)
        } else {
            Task::none()
        }
    }

    /// What is typed and added here, and not sent, is kept for when this chat
    /// is open again. Private text is kept nowhere.
    fn keep_unsent(&mut self) {
        if self.chat.temporary {
            return;
        }
        let key = unsent_key(&self.chat);
        let text = self.draft.text().trim_end().to_string();
        let before = if text.trim().is_empty() && self.pending.is_empty() {
            let had = self.unsent.remove(&key);
            if had.is_none() {
                return;
            }
            had
        } else {
            let now = ai::Unsent { chat: self.chat.id.clone(), text, files: std::mem::take(&mut self.pending) };
            if self.unsent.get(&key) == Some(&now) {
                return;
            }
            self.unsent.insert(key.clone(), now)
        };
        // Files of an older one that nothing shows any more.
        for f in before.into_iter().flat_map(|u| u.files) {
            let used = self.unsent.get(&key).is_some_and(|u| u.files.contains(&f)) || self.chat.msgs.iter().any(|m| m.attachments.contains(&f));
            if !used {
                let _ = std::fs::remove_file(f.path);
            }
        }
        self.write_unsent();
    }

    fn forget_unsent(&mut self, key: &str) {
        if let Some(u) = self.unsent.remove(key) {
            for f in u.files {
                let _ = std::fs::remove_file(f.path);
            }
            self.write_unsent();
        }
    }

    fn write_unsent(&mut self) {
        if let Err(e) = ai::save_unsent(&self.home, &self.unsent) {
            self.notice = Some(format!("What you typed is kept until Local AI closes, but couldn't be saved ({e})."));
        }
    }

    /// Put back what was typed and added here, and not sent.
    fn take_unsent(&mut self) {
        let Some(u) = self.unsent.get(&unsent_key(&self.chat)).cloned() else { return };
        if self.chat.msgs.is_empty() {
            // Its files are kept under the name of the chat they were added to.
            self.chat.id = u.chat;
        }
        self.draft = text_editor::Content::with_text(&u.text);
        self.draft.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
        self.pending = u.files;
    }

    /// Is an answer being written, here or in a chat that isn't open now?
    fn answering(&self) -> bool {
        self.busy.is_some() || self.elsewhere.is_some()
    }

    /// Can another chat be opened now? While an answer is being written here
    /// it goes on by itself, except where that chat has to stay: a private
    /// one is kept nowhere, voice mode is talking, or it works on the screen.
    fn may_leave(&self) -> bool {
        self.busy.is_none() || !self.chat.temporary && self.voice.is_none() && !self.stepped_aside && !self.computer_running && self.elsewhere.is_none()
    }

    /// Before another chat opens: the answer being written here goes on.
    fn set_aside(&mut self) {
        let Some(stop) = self.busy.take() else { return };
        self.keep_unfinished();
        let status = std::mem::take(&mut self.status);
        (self.drawn_at, self.undrawn) = (None, false);
        self.notice = Some(format!("The answer in \u{201c}{}\u{201d} is still being written.", self.chat.title));
        self.elsewhere = Some(Elsewhere { chat: self.chat.clone(), stamp: self.chat_stamp, stop, status, gone: false });
    }

    /// The chat being answered is opened again.
    fn bring_back(&mut self) -> Task<Msg> {
        let Some(e) = self.elsewhere.take() else { return Task::none() };
        self.leave_chat();
        (self.chat, self.chat_stamp, self.busy, self.status) = (e.chat, e.stamp, Some(e.stop), e.status);
        self.opened()
    }

    /// Another chat stands in `self.chat` now.
    fn opened(&mut self) -> Task<Msg> {
        self.take_unsent();
        self.cancel_search();
        self.look_at_helpers();
        self.in_project = None;
        self.editing = None;
        self.think_open.clear();
        self.fresh_step();
        self.reparse();
        self.sheet = Sheet::None;
        self.close_side();
        self.update(Msg::JumpLatest)
    }

    /// Save the name and instructions typed for the project that is open
    /// beside the chat, however it is left. False when that didn't work.
    fn keep_project(&mut self) -> bool {
        let Sheet::Project(id) = &self.sheet else { return true };
        let Some(mut p) = self.projects.iter().find(|p| &p.id == id).cloned() else { return true };
        let was = p.clone();
        if !self.proj_name.trim().is_empty() {
            p.name = self.proj_name.trim().to_string();
        }
        p.instructions = self.proj_text.text().trim().to_string();
        if p == was {
            return true;
        }
        if let Err(e) = ai::save_project(&self.home, &p) {
            self.notice = Some(format!("Project couldn't be saved ({e}). Your edits are still here."));
            return false;
        }
        self.refresh_lists();
        true
    }

    /// Do something with the chat that is being answered elsewhere as if it
    /// were the open one: saving it goes the same way.
    fn with_elsewhere(&mut self, f: impl FnOnce(&mut Self)) {
        let Some(mut e) = self.elsewhere.take_if(|e| !e.gone) else { return };
        std::mem::swap(&mut self.chat, &mut e.chat);
        std::mem::swap(&mut self.chat_stamp, &mut e.stamp);
        let md = std::mem::take(&mut self.md);
        self.busy = Some(e.stop.clone());
        f(self);
        self.busy = None;
        self.md = md;
        std::mem::swap(&mut self.chat, &mut e.chat);
        std::mem::swap(&mut self.chat_stamp, &mut e.stamp);
        self.elsewhere = Some(e);
    }

    /// News from the answer being written in a chat that isn't open.
    fn heard_elsewhere(&mut self, e: Event) -> Task<Msg> {
        let screen_taken = self.private_open() || self.voice.is_some() || self.recording.is_some();
        let Some(there) = &mut self.elsewhere else { return Task::none() };
        let Some(m) = there.chat.msgs.last_mut() else { return Task::none() };
        self.checkpoint_dirty |= !matches!(e, Event::Status(_) | Event::CutShort | Event::Done(_));
        match e {
            Event::Text(t) => {
                m.text.push_str(&t);
                there.status.clear();
            }
            Event::TakeBack(t) => m.take_back(&t),
            Event::Thinking(t) => {
                m.thinking.push_str(&t);
                there.status.clear();
            }
            Event::Tool(n) => {
                m.tools.push(n);
                there.status.clear();
            }
            Event::File(f) => m.add_file(f, None),
            Event::FileInstead(old, f) => m.add_file(f, Some(&old)),
            Event::Source(src) => {
                if !m.sources.iter().any(|x| x.path == src.path) {
                    m.sources.push(src);
                }
            }
            Event::CutShort => m.cut = true,
            Event::Lesson(l) => there.chat.lesson = Some(l),
            Event::Status(w) if w == pc::STARTING => {
                // It is about to work on the screen: its own chat has to be there.
                if screen_taken {
                    there.stop.store(true, Ordering::Relaxed);
                    let words = format!("\u{201c}{}\u{201d} needed the screen while a private chat, voice or a recording was on, so it stopped. Ask again there.", there.chat.title);
                    self.notice = Some(words);
                    return Task::none();
                }
                let back = self.bring_back();
                return Task::batch([back, self.update(Msg::Engine(Event::Status(w)))]);
            }
            Event::Status(w) => there.status = w,
            Event::Summary(s, upto) => (there.chat.summary, there.chat.summary_upto) = (s, upto),
            Event::Done(err) => {
                let stopped = there.stop.load(Ordering::Relaxed);
                m.text = m.text.trim_end().to_string();
                m.stopped = stopped;
                m.error = err.unwrap_or_default();
                let failed = stopped || !m.error.is_empty();
                let back = Self::settled(m);
                there.chat.skill_offer = sk::worth_saving(&there.chat, &self.prefs);
                let (gone, title, corrected) = (there.gone, there.chat.title.clone(), there.chat.clone());
                self.with_elsewhere(|a| a.save());
                self.elsewhere = None;
                self.answered();
                if let Some(w) = back.filter(|_| !gone) {
                    self.notice = Some(w);
                }
                let learn = if gone { Task::none() } else { self.learn_from(corrected) };
                self.checkpoint_dirty = false;
                // What the person stopped themselves needs no word.
                if !gone && !stopped {
                    let words = if failed { "Your answer didn't finish" } else { "Your answer is ready" };
                    if self.away || !self.focused {
                        self.tell(words, &title);
                    }
                    if !self.away {
                        self.notice.get_or_insert(format!("{words} in \u{201c}{title}\u{201d}."));
                    }
                }
                if let Some(chat) = self.recorded.take() {
                    return self.sum_up_recording(*chat);
                }
                return Task::batch([learn, self.models_gone(failed && !stopped)]);
            }
        }
        if self.checkpoint_dirty && self.kept_at.is_none_or(|t| t.elapsed().as_secs() >= KEEP_EVERY) {
            self.with_elsewhere(|a| a.keep_unfinished());
        }
        Task::none()
    }

    fn refresh_lists(&mut self) {
        self.chats = ai::list_chats(&self.home);
        self.projects = ai::list_projects(&self.home);
    }

    fn start_chat(&mut self, project: &str) {
        self.blank_chat(project);
        self.take_unsent();
    }

    /// A new chat was asked for: what covers it goes (Settings, another
    /// project, and in a small window whatever is open beside it).
    fn show_chat(&mut self) {
        if matches!(self.sheet, Sheet::Settings | Sheet::Project(_)) || self.core.window.context_is_overlay {
            self.cancel_search();
            self.sheet = Sheet::None;
        }
        self.popup = Popup::None;
        self.close_side();
    }

    fn blank_chat(&mut self, project: &str) {
        self.set_aside();
        self.leave_chat();
        self.offer_computer = false;
        let model = self.new_chat_model();
        self.chat = Chat::new(project, &model, self.prefs.default_effort);
        self.in_project = (!project.is_empty()).then(|| project.to_string());
        self.md.clear();
        self.row_heights.get_mut().clear();
        self.think_open.clear();
        self.editing = None;
    }

    // Check before consuming a draft, removing a reply or shortening history.
    fn can_ask(&mut self) -> bool {
        if let Some(e) = &self.elsewhere {
            self.notice = Some(format!("Still answering in \u{201c}{}\u{201d}. Send this when that is done, or open that chat and press Stop.", e.chat.title));
            return false;
        }
        let available = if self.auto() {
            self.models.iter().any(|m| !m.online)
        } else {
            self.model().is_some_and(|m| !m.online || !self.prefs.offline)
        };
        if !available {
            self.notice = Some(if self.waiting_for_models() && self.place.missing.is_none() && !cfg!(test) && !ai::ollama_up() {
                "Local AI is still starting. Send this again in a moment; what you typed stays here.".into()
            } else if self.loaded && self.models.is_empty() && self.place.missing.is_none() {
                "There's no model on this computer yet. Get one in Settings \u{203a} Models; what you typed stays here.".into()
            } else if self.prefs.offline || self.auto() {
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
        self.blank_chat("");
        self.chat = chat;
        self.chat_stamp = ai::chat_stamp(&self.home, &self.chat.id);
        self.reparse();
        self.update(Msg::Retry)
    }

    /// Send the chat to the model; the answer streams into a new message.
    fn ask(&mut self, carry_on: bool) -> Task<Msg> {
        // A lesson is made anew with its answer: no old words for a new one.
        let lesson = self.chat.msgs.last().is_some_and(|q| q.learn != Learn::No);
        let was_cut = std::mem::take(&mut self.ran_out);
        let earlier = self.earlier.take().filter(|m| !m.blank() && !lesson);
        self.learn_later();
        // The question itself comes first now: reading ahead for it stops.
        if let Some(r) = self.ready.take() {
            r.2.store(true, Ordering::Relaxed);
        }
        let once = self.once.take();
        let asked_other = once.is_some();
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
                self.chat.title = ai::title_of(q);
            }
        }
        if !carry_on {
            let by = if self.auto() && once.is_none() { format!("{}{}", ai::AUTO_SIGN, model.label()) } else { model.label() };
            self.chat.msgs.push(Turn { user: false, by, earlier: earlier.map(|m| Box::new(Turn { earlier: None, ..m })), ..Default::default() });
        }
        // Stopped before a word of it came (the pages or the recording were
        // still being read): there is nothing to go on from, so it begins
        // again, in the same place.
        let anew = carry_on && self.chat.msgs.last().is_some_and(|m| m.text.trim().is_empty() && m.tools.iter().all(|t| ai::only_looks(&t.name)) && (m.files.is_empty() || m.tools.iter().any(|t| t.name == "recording"))) && !was_cut;
        if let Some(m) = self.chat.msgs.last_mut().filter(|_| anew) {
            m.thinking.clear();
            m.tools.retain(|t| t.name == "recording");
        }
        self.offer_computer = false;
        self.notice = None;
        self.status.clear();
        self.follow_reply = true;
        self.asked_at = Some(std::time::Instant::now());
        if !model.online {
            self.in_use = Some((model.id.clone(), std::time::Instant::now()));
        }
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
        if !carry_on || anew {
            chat.msgs.pop();
        }
        self.keep_offline(&mut chat);
        // What waits for the night is answered then, not along with this.
        let last = chat.msgs.len().saturating_sub(1);
        for i in (0..last).rev().filter(|_| !self.tonight.is_empty()) {
            if self.tonight.iter().any(|j| j.is_for(&chat.msgs[i])) {
                chat.msgs.remove(i);
                chat.summary_upto -= usize::from(i < chat.summary_upto);
            }
        }
        // Shared with the model the switches named, and no other.
        let include = model.online && !asked_other && !carry_on && !live && !self.auto();
        chat.share_about = std::mem::take(&mut self.share_about) && include;
        chat.share_project = std::mem::take(&mut self.share_project) && include;
        let req = ai::Request { home: self.home.clone(), chat, model, carry_on: carry_on && !anew };
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        let images = self.images.clone();
        std::thread::spawn(move || {
            answer_or_say(&tx, |tell| ai::run_with_images(&req, &stop, images, tell));
        });
        Task::batch([Task::run(rx, Msg::Engine), speech])
    }

    /// The question just sent goes on tonight's list instead of being answered.
    fn leave_for_tonight(&mut self) -> Task<Msg> {
        if self.chat.title.is_empty() {
            if let Some(q) = self.chat.msgs.iter().find(|m| m.user) {
                self.chat.title = ai::title_of(q);
            }
        }
        let start = self.md.len().min(self.chat.msgs.len() - 1);
        self.md.truncate(start);
        self.md.extend(self.chat.msgs[start..].iter().map(md_parse));
        self.notice = None;
        self.save();
        if self.notice.is_some() {
            // Not saved, and that was said.
            return Task::none();
        }
        match extras::add_question(&self.home, &self.chat) {
            Ok(_) => {
                self.overnight = false;
                self.notice = Some("It starts around 2:30 AM. Leave the computer on, plugged in and signed in.".into());
            }
            Err(e) => self.notice = Some(format!("It couldn't be put on tonight's list ({e}).")),
        }
        self.look_at_helpers();
        to("chat", 1.0)
    }

    /// The model that answers this chat's last question: the one picked, or
    /// Auto's choice for it.
    fn model_for(&self, chat: &Chat) -> Option<Model> {
        if !self.auto() {
            return self.model().cloned();
        }
        ai::auto_with(&self.models, &self.prefs, chat, self.run_room, self.room)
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
        if self.answering() || self.computer_running || self.chat.research || self.chat.learning || self.chat.lesson.is_some() {
            return;
        }
        // Auto can't tell a quick question from a hard one by its first words,
        // and loading the wrong model first would only slow things down.
        let unclear = self.auto() && !spoken && typed.split_whitespace().count() < 5 && !ai::looks_hard(typed, self.chat.effort);
        let mut chat = self.chat.clone();
        chat.spoken = spoken;
        chat.msgs.push(Turn { attachments: self.pending.clone(), ..Turn::ask(typed) });
        self.keep_offline(&mut chat);
        let Some(model) = self.model_for(&chat).filter(|m| !m.online) else { return };
        // Forge reads something else, and may load the model with more room.
        if !spoken && discovery_core::localai_build::expects(&self.home, &chat) {
            if let Some(r) = self.ready.take() {
                r.2.store(true, Ordering::Relaxed);
            }
            return;
        }
        // In a chat that stays with its model either way, it can.
        if unclear && !self.either_way(&chat, &model) {
            return;
        }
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

    /// A long chat is summed up while its answer is read, so the next
    /// question doesn't wait for that. Only in the window in use: a game gets
    /// the whole computer.
    fn sum_up_ahead(&mut self) {
        if !self.focused || self.computer_running || self.chat.learning || self.chat.lesson.is_some() {
            return;
        }
        let mut chat = self.chat.clone();
        self.keep_offline(&mut chat);
        let Some(model) = self.model_for(&chat).filter(|m| !m.online) else { return };
        if let Some((_, _, stop)) = &self.ready {
            stop.store(true, Ordering::Relaxed);
        }
        // Under no question's name: the first word typed gets ready as ever.
        let stop = Arc::new(AtomicBool::new(false));
        self.ready = Some((String::new(), std::time::Instant::now(), stop.clone()));
        if !cfg!(test) {
            let home = self.home.clone();
            std::thread::spawn(move || ai::sum_up_ahead(&home, &chat, &model, &stop));
        }
    }

    /// Would Auto pick this model too if the question turned out a hard one?
    fn either_way(&self, chat: &Chat, model: &Model) -> bool {
        let hard = Chat { effort: 2, ..chat.clone() };
        self.model_for(&hard).is_some_and(|m| m.id == model.id)
    }

    /// While the person reads an answer or thinks about the next question, the
    /// model stays in memory: Ollama takes it out after five minutes, and the
    /// next question then waits for all of it again. Only while this window is
    /// the one in use, so a game or another program gets the memory soon
    /// after, and for half an hour at most.
    fn stay_ready(&mut self) -> Task<Msg> {
        let Some((id, at)) = &self.in_use else { return Task::none() };
        if at.elapsed() >= STAY_READY {
            return Task::none();
        }
        // Once another model is picked, the old one can go.
        let same = self.model_for(&self.chat).is_none_or(|m| m.id == *id);
        if same && at.elapsed().as_secs() >= 45 && !self.answering() && !cfg!(test) {
            let id = id.clone();
            std::thread::spawn(move || ai::keep_ready(&id));
        }
        if std::mem::replace(&mut self.stay_due, true) {
            return Task::none();
        }
        later(STAY_EVERY, Msg::StayReady)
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
        if live && self.elsewhere.is_some() && !self.can_ask() {
            return Task::none();
        }
        // Ready by the time they have finished.
        #[cfg(not(test))]
        discovery_core::localai_engine::wake(&self.home, live);
        let v = Voice::new(live, Phase::Listening);
        let (stop, enough, speaking) = (v.stop.clone(), v.enough.clone(), v.speaking.clone());
        self.voice = Some(v);
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            let heard = caught(|| voice::listen(&stop, &enough, &speaking, !live, if live { 700 } else { 1500 }, &mut |h| {
                let _ = tx.unbounded_send(h);
            }));
            if heard.is_none() {
                let _ = tx.unbounded_send(Heard::Failed(TRIPPED.into()));
            }
        });
        Task::run(rx, Msg::Heard)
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
        self.mind_panel();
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
        // Not when the person stopped it: they know.
        if let Some(e) = self.elsewhere.as_ref().filter(|e| !e.stop.load(Ordering::Relaxed)) {
            self.tell("Your answer didn't finish", &e.chat.title);
        } else if self.busy.as_ref().is_some_and(|b| !b.load(Ordering::Relaxed)) && !self.chat.temporary {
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
            extras::notify_soon(title, body);
        }
    }

    /// The person called the window up while it was out of the way: a job on
    /// the screen pauses, and watching them ends as with Done.
    fn called_up(&self) {
        match &self.showing {
            Some(s) => s.over.store(true, Ordering::Relaxed),
            None => pc::pause_now(),
        }
    }

    /// Write down how far the download that is going has come.
    fn keep_half(&mut self) {
        let Some(p) = &self.pulling else { return };
        if let Some(h) = self.halves.iter_mut().find(|h| h.id == p.0) {
            (h.done, h.total) = (p.1, p.2);
            ai::save_halves(&self.home, &self.halves);
        }
    }

    fn mind_awake(&mut self) {
        let now = ((self.answering() && !self.gone_quiet()) || self.recording.is_some() || self.computer_running || self.showing.is_some(), self.pulling.is_some() || self.pull_dropping.is_some() || self.addon.is_some() || self.moving.is_some() || self.movies.busy() || self.forge.busy());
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
        (self.elsewhere.is_some() && !self.gone_quiet()) || (self.busy.is_some() && (!self.stepped_aside || self.tray) && !self.chat.temporary && !self.gone_quiet()) || (self.computer_running && self.tray) || self.tray_ask.is_some() || self.pulling.is_some() || self.pull_dropping.is_some() || self.moving.is_some() || self.movies.busy() || self.forge.busy() || self.addon.is_some() || self.plan_running || self.today_sending.is_some() || self.android_making.is_some() || self.recording_kept || self.notebook.reading.is_some() || (self.recorded.is_some() && !self.gone_quiet())
    }

    /// Close the window and carry on without it.
    fn go_away(&mut self) -> Task<Msg> {
        self.end_voice();
        // Nothing is watched, or made of what was, without the window.
        if let Some(s) = self.showing.take() {
            s.stop.store(true, Ordering::Relaxed);
            s.over.store(true, Ordering::Relaxed);
        }
        (self.tray, self.tray_ask) = (false, None);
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
        } else if self.elsewhere.is_some() {
            self.with_elsewhere(|a| a.keep_unfinished());
            if self.chat.temporary {
                self.start_chat("");
            }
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
            if answering || self.elsewhere.is_some() { "The window is closed, but your answer is still being written. You get a notice when it's ready." } else { "The window is closed, but it finishes what it was doing. You get a notice when it's done." },
        );
        self.close_window()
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
        let working = self.answering() || self.pulling.is_some() || self.addon.is_some() || self.forge.busy();
        self.stop_moving();
        self.movies.halt();
        if let Some((_, stop)) = &self.forge.saving {
            stop.store(true, Ordering::Relaxed);
        }
        if let Some(stop) = self.busy.take() {
            stop.store(true, Ordering::Relaxed);
            self.keep_unfinished();
        }
        if let Some(e) = &self.elsewhere {
            e.stop.store(true, Ordering::Relaxed);
            self.with_elsewhere(|a| a.keep_unfinished());
            self.elsewhere = None;
        }
        if let Some(p) = &self.pulling {
            p.3.store(true, Ordering::Relaxed);
            self.keep_half();
        }
        self.addon_next.clear();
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

    /// Half a sentence is waiting for its end: not for ever.
    fn wait_for_more(&mut self) -> Task<Msg> {
        let Some(v) = self.voice.as_mut().filter(|v| v.half.is_some() && !v.talking && v.hearing == 0) else { return Task::none() };
        v.wait += 1;
        let n = v.wait;
        Task::perform(async { std::thread::sleep(std::time::Duration::from_millis(1600)) }, move |_| Msg::HalfOver(n))
    }

    /// Spoken words go into the box where the cursor is.
    fn write_in(&mut self, words: &str) {
        let (at, text) = (self.draft.cursor(), self.draft.text());
        // A box nobody has clicked in has its cursor before the first letter.
        if text.trim().is_empty() {
            self.draft = text_editor::Content::new();
        } else if at.selection.is_none() && (at.position.line, at.position.column) == (0, 0) {
            self.draft.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
        }
        // What is selected is replaced.
        let at = self.draft.cursor();
        let spot = |p: text_editor::Position| (p.line, p.column);
        let here = spot(at.position);
        let (from, to) = at.selection.map_or((here, here), |s| (here.min(spot(s)), here.max(spot(s))));
        let line = |n: usize| self.draft.line(n).map(|l| l.text.to_string()).unwrap_or_default();
        let before = line(from.0).get(..from.1).and_then(|t| t.chars().last());
        let after = line(to.0).get(to.1..).and_then(|t| t.chars().next());
        let words = voice::fitted(before, words, after);
        self.draft.perform(text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(words))));
    }

    /// Said in a talk, whole: ask it.
    fn said(&mut self, mut t: String) -> Task<Msg> {
        if let Some(b) = &self.busy {
            b.store(true, Ordering::Relaxed);
            // Said in two goes while it was stopping: both count.
            self.queued = Some(match self.queued.take() {
                Some(q) => format!("{q} {t}"),
                None => t,
            });
            return Task::none();
        }
        if !self.can_ask() {
            self.end_voice();
            // Nothing here can answer: the words wait in the box.
            self.write_in(&t);
            return Task::none();
        }
        // More came before the answer had begun: it is all one question.
        if let [.., q, a] = &self.chat.msgs[..] {
            let begun = !a.text.trim().is_empty() || !a.tools.is_empty() || !a.files.is_empty();
            if self.voice.is_some() && q.user && q.attachments.is_empty() && !a.user && !begun && a.error.is_empty() {
                t = format!("{} {t}", q.text);
                self.chat.msgs.truncate(self.chat.msgs.len() - 2);
            }
        }
        self.chat.msgs.push(Turn::ask(t));
        self.in_project = None;
        let a = self.ask(false);
        Task::batch([a, to("chat", 1.0)])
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
        self.write_unfinished(discovery_core::util::now_unix());
    }

    /// The same, with the time the list goes by.
    fn write_unfinished(&mut self, updated: i64) {
        self.kept_at = Some(std::time::Instant::now());
        if self.chat.temporary {
            return;
        }
        let _turn = ai::chat_turn(&self.home);
        self.take_in_jobs();
        self.chat.updated = updated;
        // Only the on-disk tail is stopped. Restore it before handling either result.
        let tail = self.chat.msgs.last_mut().filter(|m| !m.user).map(|m| {
            let whitespace = m.text.split_off(m.text.trim_end().len());
            m.cut_off = true;
            (whitespace, std::mem::replace(&mut m.stopped, true))
        });
        if self.noted != self.chat.id {
            cut::answering(&self.home, Some(&self.chat.id));
            self.noted = self.chat.id.clone();
        }
        let result = ai::save_chat(&self.home, &self.chat);
        self.chat_stamp = ai::chat_stamp(&self.home, &self.chat.id);
        self.keep_here(result.is_err());
        if let (Some((suffix, stopped)), Some(m)) = (tail, self.chat.msgs.last_mut()) {
            m.text.push_str(&suffix);
            (m.stopped, m.cut_off) = (stopped, false);
        }
        self.checkpoint_dirty = result.is_err();
        if let Err(e) = result {
            self.notice = Some(not_kept(&e));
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
            if ai::take_in_jobs(&mut self.chat, &saved, self.busy.is_some()) {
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
    /// Research reads the web, so the web has to be allowed.
    fn can_research(&self) -> bool {
        !self.prefs.offline && self.prefs.tool_on("search")
    }

    fn can_retry(&self) -> bool {
        matches!(self.chat.msgs.as_slice(), [.., q, a] if q.user && !a.user)
    }

    fn add_report(chat: &mut Chat, writing: bool, text: String, by: &str) {
        let at = if writing { chat.msgs.iter().rposition(|m| m.user).unwrap_or(chat.msgs.len()) } else { chat.msgs.len() };
        chat.msgs.insert(at, Turn { user: false, text, by: by.into(), ..Default::default() });
        chat.updated = discovery_core::util::now_unix();
    }

    fn save(&mut self) {
        let _turn = ai::chat_turn(&self.home);
        self.take_in_jobs();
        self.chat.updated = discovery_core::util::now_unix();
        let saved = ai::save_chat(&self.home, &self.chat);
        self.chat_stamp = ai::chat_stamp(&self.home, &self.chat.id);
        self.keep_here(saved.is_err());
        if let Err(e) = saved {
            self.notice = Some(not_kept(&e));
            return;
        }
        self.refresh_current();
    }

    /// A switch of this chat (its effort, its tools, a thumb): saved as `save`
    /// does, but the chat keeps its place in the list. False when it wasn't.
    fn save_switch(&mut self) -> bool {
        if self.chat.temporary || self.chat.msgs.is_empty() {
            return true;
        }
        if self.busy.is_some() {
            self.write_unfinished(self.chat.updated);
            return !self.checkpoint_dirty;
        }
        let _turn = ai::chat_turn(&self.home);
        self.take_in_jobs();
        let saved = ai::save_chat(&self.home, &self.chat);
        self.chat_stamp = ai::chat_stamp(&self.home, &self.chat.id);
        self.keep_here(saved.is_err());
        saved.is_ok()
    }

    /// The open chat couldn't be written down, or now it could.
    fn keep_here(&mut self, failed: bool) {
        self.unsaved.retain(|c| c.id != self.chat.id);
        if failed {
            self.unsaved.push(self.chat.clone());
        }
    }

    /// Try again what the drive had no room for. True when all of it is kept.
    fn save_again(&mut self) -> bool {
        if self.unsaved.is_empty() {
            return true;
        }
        for mut c in std::mem::take(&mut self.unsaved) {
            if self.chat.id == c.id {
                // Said once, not every few seconds.
                let said = self.notice.clone();
                if self.busy.is_some() { self.keep_unfinished() } else { self.save() }
                if !self.unsaved.is_empty() {
                    self.notice = said;
                }
                continue;
            }
            if self.elsewhere.as_ref().is_some_and(|e| e.chat.id == c.id && !e.gone) {
                self.with_elsewhere(|a| a.keep_unfinished());
                continue;
            }
            let _turn = ai::chat_turn(&self.home);
            if let Some(saved) = ai::load_chat(&self.home, &c.id) {
                ai::take_in_jobs(&mut c, &saved, false);
            }
            if ai::save_chat(&self.home, &c).is_err() {
                self.unsaved.push(c);
            }
        }
        if self.unsaved.is_empty() {
            self.chats = ai::list_chats(&self.home);
            self.notice = Some("There is room again, and your chats are saved.".into());
        }
        self.unsaved.is_empty()
    }

    /// The new answer is over: when nothing came of Try again, the one that
    /// was there stands again. Gives what to say then.
    fn settled(m: &mut Turn) -> Option<String> {
        let error = m.error.clone();
        m.settle().then(|| format!("{}{}Your earlier answer is back.", error, if error.is_empty() { "" } else { " " }))
    }

    /// Nothing is being answered any more.
    fn answered(&mut self) {
        if !std::mem::take(&mut self.noted).is_empty() {
            cut::answering(&self.home, None);
        }
    }

    /// What was cut off when Local AI last ended. The chat whose answer it
    /// was opens, with Continue at its end, unless that is long ago.
    fn pick_up(&mut self) -> Task<Msg> {
        let Some(c) = cut::left_open(&self.home) else { return Task::none() };
        if discovery_core::util::now_unix() - c.updated > 12 * 3600 {
            return Task::none();
        }
        self.update(Msg::OpenChat(c.id))
    }

    /// Something happened to a chat that may not be the open one: the open
    /// chat, the one being answered elsewhere (saving the copy on the drive
    /// was lost there when its answer was done, 5.161), or a saved one.
    /// `f` gets whether an answer is being written in it.
    fn in_chat(&mut self, id: &str, f: impl FnOnce(&mut Chat, bool)) {
        if self.chat.id == id {
            f(&mut self.chat, self.busy.is_some());
            self.reparse();
            self.save();
            return;
        }
        if self.elsewhere.as_ref().is_some_and(|e| e.chat.id == id) {
            self.with_elsewhere(|a| {
                f(&mut a.chat, true);
                a.keep_unfinished();
            });
            return;
        }
        let _turn = ai::chat_turn(&self.home);
        if let Some(mut c) = ai::load_chat(&self.home, id) {
            f(&mut c, false);
            if let Err(e) = ai::save_chat(&self.home, &c) {
                self.notice = Some(format!("What was done couldn't be written into \u{201c}{}\u{201d} ({e}).", c.title));
            }
        }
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
        let top = |id: &'static str| to(id, 0.0);
        Task::batch([task, top("settings"), top("sheet")])
    }

    fn update_app(&mut self, msg: Msg) -> Task<Msg> {
        // The running answer has a snapshot of the old permissions. Stop it
        // before saving so it cannot start another lookup with that snapshot.
        if matches!(&msg, Msg::ChatTool("search", false) | Msg::PrefTool("search", false) | Msg::PrefOffline(true)) {
            if let Some(stop) = self.busy.as_ref().or(self.elsewhere.as_ref().filter(|_| !matches!(msg, Msg::ChatTool(..))).map(|e| &e.stop)) {
                stop.store(true, Ordering::Relaxed);
            }
        }
        // Picked from a menu by the question box: it has done its work.
        if self.popup == Popup::Voice && matches!(&msg, Msg::Mic | Msg::VoiceMode | Msg::Record) || self.popup == Popup::Add && matches!(&msg, Msg::Attach | Msg::Snap | Msg::Research | Msg::Overnight | Msg::Lesson(lesson::Do::Mode) | Msg::Sheet(Sheet::Movies) | Msg::ShowOnce) || self.popup == Popup::File && matches!(&msg, Msg::SaveFileAs(_) | Msg::AddApp(_) | Msg::MakeAndroid(_) | Msg::ShowFile(_)) || self.popup == Popup::Line && matches!(&msg, Msg::FolderShare(..) | Msg::FolderPick | Msg::IndexStart | Msg::SkillEdit(_) | Msg::SettingsTab(_) | Msg::OpenSettingsAt(_)) || matches!(self.popup, Popup::Built | Popup::Plan | Popup::Skill) && matches!(&msg, Msg::Forge(forge::ForgeMsg::Points(_)) | Msg::PlanEdit(_) | Msg::OpenChat(_) | Msg::ShowOnce | Msg::SkillAdd | Msg::SkillFolder | Msg::SkillOffers(_) | Msg::SettingsTab(_) | Msg::OpenSettingsAt(_)) {
            self.popup = Popup::None;
        }
        match msg {
            Msg::Loaded(mut m) => {
                self.scanning = false;
                if std::mem::take(&mut self.scan_again) { return self.load_models(); }
                if self.prefs.offline { m.retain(|model| !model.online); }
                self.models = m;
                self.loaded = true;
                // Got in another way since.
                let (had, going) = (self.halves.len(), self.pulling.as_ref().map(|p| p.0.clone()));
                self.halves.retain(|h| going.as_ref() == Some(&h.id) || !self.models.iter().any(|m| !m.online && (m.id == h.id || m.id == format!("{}:latest", h.id))));
                if self.halves.len() != had {
                    ai::save_halves(&self.home, &self.halves);
                }
                self.room = ai::model_room();
                self.run_room = ai::run_room();
                if self.chat.msgs.is_empty() && self.chat.model.is_empty() {
                    self.chat.model = self.new_chat_model();
                }
                if !self.waiting_for_models() {
                    if let Some(q) = self.tray_ask.take_if(|q| !q.is_empty()) {
                        return self.ask_from_panel(q);
                    }
                }
                if self.place.shown.as_os_str().is_empty() || self.models.iter().filter(|m| !m.online).count() != self.place.models {
                    return self.read_place();
                }
            }
            Msg::Resized(s) => {
                if self.width != s.width { self.row_heights.get_mut().clear(); }
                self.width = s.width;
                self.window_height = s.height;
            }
            Msg::ToggleSide => {
                self.core.nav_bar_toggle();
                self.row_heights.get_mut().clear();
            }
            Msg::NewChat | Msg::TempChat | Msg::NewProject | Msg::OpenChat(_) | Msg::OpenProject(_) if !self.may_leave() => {
                // A click that seems to do nothing feels broken: say why.
                self.notice = Some(WAIT_FIRST.into());
            }
            Msg::NewChat => {
                self.start_chat("");
                self.show_chat();
            }
            Msg::TempChat => {
                self.sheet = Sheet::None;
                self.blank_chat("");
                self.show_chat();
                self.chat.temporary = true;
                ai::note_temporary(&self.home, Some(&self.chat.id));
            }
            Msg::OpenChat(id) => {
                if self.elsewhere.as_ref().is_some_and(|e| e.chat.id == id) {
                    return self.bring_back();
                }
                if self.busy.is_some() && self.chat.id == id {
                    self.sheet = Sheet::None;
                    self.close_side();
                    return Task::none();
                }
                // One the drive had no room for is newer here.
                let here = self.unsaved.iter().find(|c| c.id == id).cloned();
                if let Some(mut c) = here.or_else(|| ai::load_chat(&self.home, &id)) {
                    if let Some(m) = c.msgs.last_mut().filter(|m| m.cut_off) {
                        m.settle();
                    }
                    if self.chat.id != c.id {
                        self.set_aside();
                        self.leave_chat();
                    } else {
                        self.keep_unsent();
                    }
                    self.chat = c;
                    self.chat_stamp = ai::chat_stamp(&self.home, &self.chat.id);
                    return self.opened();
                }
                self.notice = Some("That chat can't be read. Its file is damaged, or it was deleted.".into());
            }
            Msg::OpenProject(id) => {
                self.start_chat(&id);
                self.show_chat();
            }
            Msg::NewProject => {
                // Pressed again before anything was done with the last one:
                // that one opens, instead of a row of empty ones.
                let untouched = self.projects.iter().find(|p| p.name == NEW_PROJECT && p.instructions.is_empty() && ai::project_files(&self.home, &p.id).is_empty() && !self.chats.iter().any(|c| c.project == p.id)).cloned();
                match untouched.map(Ok).unwrap_or_else(|| ai::new_project(&self.home, NEW_PROJECT)) {
                    Ok(p) => {
                        self.refresh_lists();
                        self.start_chat(&p.id);
                        return self.update(Msg::Sheet(Sheet::Project(p.id)));
                    }
                    Err(e) => self.notice = Some(format!("The project couldn't be made ({e}).")),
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
            Msg::ShareAbout(on) => self.share_about = on,
            Msg::ShareProject(on) => self.share_project = on,
            Msg::PickModel(p) => {
                (self.share_about, self.share_project) = (false, false);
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
                // The one just picked is loaded right away, not at the first words.
                if !self.auto() {
                    self.get_ready("", false);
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
            Msg::Sure(s) => {
                self.sure = Some(s);
                self.popup = Popup::Sure;
            }
            Msg::SureYes => {
                if self.popup != Popup::Sure {
                    return Task::none();
                }
                self.popup = Popup::None;
                if let Some(s) = self.sure.take() {
                    return self.update(s.then);
                }
            }
            Msg::PickEffort(e) => {
                // The menu stays open: its line says what this one does.
                self.chat.effort = EFFORTS.iter().position(|x| *x == e).unwrap_or(1) as u8;
                self.save_switch();
            }
            Msg::Start(s) => {
                let words = match s {
                    Start::Computer => "Use my computer to ",
                    Start::Writing => "Fix the spelling and grammar, but keep my own words:\n\n",
                    Start::File => return Task::batch([keyboard_in(ASK), self.update(Msg::Attach)]),
                    Start::Meeting => return self.update(Msg::Record),
                    Start::Research => {
                        let on = if self.chat.research { Task::none() } else { self.update(Msg::Research) };
                        return Task::batch([on, keyboard_in(ASK)]);
                    }
                    Start::Daily => {
                        let open = self.update(Msg::OpenSettingsAt(Tab::Schedules));
                        if self.plan_form.as_ref().is_some_and(|f| f.touched) {
                            return open;
                        }
                        return Task::batch([open, self.update(Msg::PlanNew), self.update(Msg::PlanDays((0..7).collect()))]);
                    }
                };
                // What was typed already is what it is about.
                let typed = self.draft.text();
                if typed.trim() == words.trim() {
                    return keyboard_in(ASK);
                }
                let typed = typed.trim_end_matches('\n');
                if !typed.starts_with(words) {
                    self.draft = text_editor::Content::with_text(&format!("{words}{typed}"));
                }
                self.draft.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                return keyboard_in(ASK);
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
                    let at = self.draft.cursor().position;
                    let (line, col) = (at.line, at.column);
                    let before = self.draft.line(line).map(|l| l.text.chars().take(col).collect::<String>()).unwrap_or_default();
                    let t = before.trim_start();
                    if (t == "- " || t == "* ") && before.len() == col {
                        self.draft.perform(text_editor::Action::Edit(text_editor::Edit::Backspace));
                        self.draft.perform(text_editor::Action::Edit(text_editor::Edit::Backspace));
                        self.draft.perform(text_editor::Action::Edit(text_editor::Edit::Paste(std::sync::Arc::new("\u{2022} ".to_string()))));
                    }
                }
            }
            Msg::EnterKey => {
                // In a list, Return starts the next item; on an empty item it ends the list.
                let line = self.draft.cursor().position.line;
                let here = self.draft.line(line).map(|l| l.text.to_string()).unwrap_or_default();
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
            // Still listening: it goes off once the words are in.
            Msg::Send if self.voice.as_ref().is_some_and(|v| !v.live && !v.send) => {
                if let Some(v) = &mut self.voice {
                    v.send = true;
                    v.enough.store(true, Ordering::Relaxed);
                }
            }
            Msg::Send => {
                let q = ai::from_box(self.draft.text().trim());
                // "Go ahead" typed or said instead of pressed.
                if let Some(yes) = self.computer.as_ref().filter(|_| self.pending.is_empty() && self.busy.is_none() && !self.computer_running).and_then(|_| pc::yes_or_no(&q)) {
                    self.draft = text_editor::Content::new();
                    return self.update(Msg::Computer(yes));
                }
                if q.is_empty() && self.pending.is_empty() {
                    return Task::none();
                }
                if self.busy.is_some() {
                    self.notice = Some("Still answering. Send this when it's done, or press Stop first.".into());
                    return Task::none();
                }
                let tonight = self.overnight && !self.chat.temporary;
                if tonight && !self.models.iter().any(|m| !m.online) {
                    self.notice = Some("Overnight needs a model on this computer. Get one in Settings \u{203a} Models.".into());
                    return Task::none();
                }
                if !tonight && !self.can_ask() {
                    return Task::none();
                }
                self.draft = text_editor::Content::new();
                if self.brief.take().is_some() {
                    extras::brief_seen(&self.home, &mut self.prefs);
                }
                let attachments = std::mem::take(&mut self.pending);
                if self.unsent.remove(&unsent_key(&self.chat)).is_some() {
                    self.write_unsent();
                }
                let learn = self.learn_of(&q, !attachments.is_empty());
                self.chat.msgs.push(Turn { attachments, learn, ..Turn::ask(q) });
                self.in_project = None;
                if tonight {
                    return self.leave_for_tonight();
                }
                let t = self.ask(false);
                return Task::batch([t, to("chat", 1.0)]);
            }
            Msg::Stop => {
                if let Some(s) = self.busy.as_ref().or(self.elsewhere.as_ref().map(|e| &e.stop)) {
                    s.store(true, Ordering::Relaxed);
                }
            }
            Msg::CloseRequested if self.recording.is_some() => {
                // Nothing records behind a closed window: it ends here, and
                // the notes are written as if Finish had been pressed.
                let kept = self.update(Msg::RecordFinish);
                return Task::batch([kept, self.go_away()]);
            }
            Msg::CloseRequested if !self.unsaved.is_empty() && !std::mem::take(&mut self.close_sure) && !self.save_again() => {
                let n = self.unsaved.len();
                let what = if n == 1 { format!("\u{201c}{}\u{201d} isn't saved: the drive has no room. Make some and it saves itself.", self.unsaved[0].title) } else { format!("{n} chats aren't saved: the drive has no room. Make some and they save themselves.") };
                return self.update(sure("Close without saving?", &what, "Close", Msg::CloseSure));
            }
            Msg::CloseSure => {
                self.close_sure = true;
                let t = self.update(Msg::CloseRequested);
                self.close_sure = false;
                return t;
            }
            Msg::CloseRequested => {
                if self.at_work() {
                    return self.go_away();
                }
                self.wind_down();
                return iced::exit();
            }
            Msg::Engine(e) if self.elsewhere.is_some() => return self.heard_elsewhere(e),
            Msg::Engine(e) => {
                let last = self.chat.msgs.len().saturating_sub(1);
                if self.checkpoint_dirty && !matches!(e, Event::Done(_)) && self.busy.is_some() && self.kept_at.map(|t| t.elapsed().as_secs() >= KEEP_EVERY).unwrap_or(true) {
                    self.keep_unfinished();
                }
                if matches!(&e, Event::Text(_) | Event::TakeBack(_) | Event::Thinking(_) | Event::File(_) | Event::FileInstead(..) | Event::Source(_) | Event::Tool(_) | Event::Summary(..) | Event::Lesson(_)) {
                    self.checkpoint_dirty = true;
                }
                match e {
                    Event::Lesson(l) => self.take_lesson(l),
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
                    Event::CutShort => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.cut = true;
                        }
                    }
                    Event::Status(w) => {
                        // Out of the way while it works on the screen, back when it's done.
                        let aside = w == pc::STARTING && !self.stepped_aside;
                        if aside && self.away && !self.tray {
                            // The person closed the window: nothing works on their screen now.
                            return self.update(Msg::Stop);
                        }
                        self.doing = w.clone();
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
                        let failed = self.chat.msgs.get(last).is_some_and(|m| !m.error.is_empty());
                        if let Some(w) = self.chat.msgs.get_mut(last).and_then(Self::settled) {
                            self.notice = Some(w);
                        }
                        self.answered();
                        // Nothing is written down yet: a card asks first.
                        self.chat.skill_offer = self.chat.lesson.is_none() && sk::worth_saving(&self.chat, &self.prefs);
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
                        if self.away && self.chat.temporary {
                            self.start_chat("");
                        } else if self.away && (failed || stopped) {
                            self.tell("Your answer didn't finish", &self.chat.title);
                        } else if self.stepped_aside && self.computer.is_some() {
                            // Its card has a notice of its own, below.
                        } else if self.away || (!self.focused && (slow || picture || self.was_down && self.stepped_aside) && !stopped) {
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
                            return Task::batch([back, self.said(q)]);
                        }
                        let look = self.models_gone(failed && !stopped);
                        if let Some(u) = &mut self.in_use {
                            u.1 = std::time::Instant::now();
                        }
                        let learn = self.learn_from(self.chat.clone());
                        if !failed && !stopped && self.notebook.reading.is_none() {
                            self.sum_up_ahead();
                        }
                        return Task::batch([back, look, learn, self.follow_end(), self.stay_ready()]);
                    }
                }
            }
            // The first word from a chat just opened, or in a new window: it
            // starts at the top by itself, that is not him scrolling.
            Msg::ChatScrolled(at, _) if self.opening.is_some() => {
                return match self.opening.take() {
                    Some((false, y)) => iced::widget::operation::scroll_to(Id::new("chat"), scrollable::AbsoluteOffset { x: None, y: Some(y) }),
                    _ => {
                        // A new window starts at the top, which isn't scrolling up.
                        self.chat_offset = at;
                        to("chat", 1.0)
                    }
                };
            }
            Msg::ChatScrolled(y, remaining) => {
                if remaining <= 12.0 {
                    self.follow_reply = true;
                } else if y < self.chat_offset {
                    self.follow_reply = false;
                } else if y == self.chat_offset {
                    // Not scrolled: the chat grew, or was drawn anew.
                    return self.follow_end();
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
            Msg::StayReady => {
                self.stay_due = false;
                if self.focused && !self.away {
                    return self.stay_ready();
                }
            }
            Msg::Retry => {
                if self.busy.is_none() && self.can_retry() {
                    // A recording kept before the models were there has none yet.
                    if self.chat.model.is_empty() {
                        self.chat.model = self.recording_model();
                    }
                    if !self.can_ask() { return Task::none(); }
                    self.earlier = self.chat.msgs.pop();
                    if let Some(q) = self.chat.msgs.last_mut() {
                        q.at = discovery_core::util::now_unix();
                    }
                    return self.ask(false);
                }
            }
            Msg::Continue => {
                if self.busy.is_none() && self.can_ask() {
                    if let Some(m) = self.chat.msgs.last_mut() {
                        self.ran_out = m.cut;
                        (m.stopped, m.cut, m.cut_off) = (false, false, false);
                        m.error.clear();
                    }
                    return self.ask(true);
                }
            }
            Msg::EditStart(i) => {
                if self.busy.is_none() {
                    if let Some(m) = self.chat.msgs.get(i) {
                        let mut c = text_editor::Content::with_text(&m.text);
                        c.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                        self.editing = Some((i, c));
                        return keyboard_in(EDIT);
                    }
                }
            }
            Msg::EditAct(a) => {
                if let Some(e) = &mut self.editing {
                    e.1.perform(a);
                }
            }
            Msg::EditCancel => self.editing = None,
            Msg::EditSend => {
                if self.busy.is_some() || !self.can_ask() { return Task::none(); }
                let Some((i, t)) = &self.editing else { return Task::none() };
                let (i, t) = (*i, t.text().trim().to_string());
                let Some(m) = self.chat.msgs.get(i) else { return Task::none() };
                if t.is_empty() && m.attachments.is_empty() {
                    return Task::none();
                }
                // Its own answer is written anew, which is what's asked for. More than that is asked about.
                let after = self.chat.msgs[i + 1..].iter().filter(|m| m.user).count();
                if after > 0 && !std::mem::take(&mut self.edit_sure) {
                    let what = if after == 1 { "The question after it and its answer go too.".to_string() } else { format!("The {after} questions after it and their answers go too.") };
                    return self.update(sure("Send this question again?", &format!("The chat carries on from here. {what}"), "Send", Msg::EditSure));
                }
                self.editing = None;
                // A lesson goes with the question it was made for.
                let asked = |m: &Turn| matches!(m.learn, Learn::Topic | Learn::Maybe);
                if self.chat.msgs[i..].iter().any(asked) && (!self.chat.msgs[..i].iter().any(asked) || self.chat.msgs[i..].iter().any(|m| m.learn == Learn::Topic)) {
                    self.chat.lesson = None;
                    self.fresh_step();
                }
                self.chat.msgs.truncate(i + 1);
                // Other words than "Lesson 1: …" are a question like any other.
                if matches!(self.chat.msgs[i].learn, Learn::Open(_)) && self.chat.msgs[i].text != t {
                    self.chat.msgs[i].learn = Learn::No;
                }
                self.chat.msgs[i].text = t;
                self.chat.msgs[i].at = discovery_core::util::now_unix();
                if self.chat.summary_upto > i {
                    self.chat.summary.clear();
                    self.chat.summary_upto = 0;
                }
                return self.ask(false);
            }
            Msg::EditSure => {
                self.edit_sure = true;
                let t = self.update(Msg::EditSend);
                self.edit_sure = false;
                return t;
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
            Msg::OpenFile(f) if !Path::new(&f).exists() => self.notice = Some("That file isn't there any more. It may have been moved or deleted.".into()),
            Msg::OpenFile(f) => match discovery_core::localai_build::made_as(&self.home, Path::new(&f)) {
                Some(id) => crate::run_app::start(&id),
                None if discovery_core::localai_extras::is_kept_app(&self.home, Path::new(&f)) => crate::run_app::page(&f),
                None => open(&f),
            },
            Msg::SaveFileAs(f) => return Task::perform(save_copy(PathBuf::from(f.clone())), move |r| match r {
                Ok(to) => Msg::FileSaved(f.clone(), to),
                Err(e) => Msg::Exported(Err(e)),
            }),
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
            Msg::Dropped(f) => return self.update(Msg::Attached(self.attachment_epoch, f)),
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
            Msg::Sheet(Sheet::None) if self.popup != Popup::None || self.chat_menu.is_some() || self.renaming.is_some() || self.pull_ask.is_some() => {
                // Esc closes a little menu or a question first.
                self.pull_ask = None;
                self.popup = Popup::None;
                self.chat_menu = None;
                self.renaming = None;
            }
            Msg::Sheet(Sheet::None) if self.sheet == Sheet::Settings && self.tool_page.is_some() => self.tool_page = None,
            Msg::Sheet(s) => {
                if !self.keep_project() {
                    return Task::none();
                }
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
                self.close_side();
                if self.sheet == Sheet::Movies {
                    return self.open_movies();
                }
                if self.sheet == Sheet::Search {
                    return Task::batch([text_input::focus(Id::new("search")), self.begin_search()]);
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
            Msg::PrefRecallChats(on) => {
                let mut next = self.prefs.clone();
                next.recall_chats = on;
                if !self.commit_prefs(next) { return Task::none(); }
            }
            Msg::Forget(note) => {
                if let Err(e) = ai::forget_note(&self.home, &note) {
                    self.notice = Some(format!("That memory couldn't be removed ({e})."));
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
                    self.unfolded.remove("own-tool");
                } else {
                    self.notice = Some("A tool's address starts with http:// or https://".into());
                }
            }
            Msg::McpHelper(pkg) => {
                discovery_core::util::let_go(std::process::Command::new("pkexec").args(["/usr/bin/discovery", "ai", "tool-helper", pkg]));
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
                        self.unfolded.remove("own-tool");
                        self.notice = Some(format!("{} added, with {n} tool{}.", x.name, if n == 1 { "" } else { "s" }));
                    }
                    Err(e) => {
                        self.mcp.error = Some(e);
                        self.unfolded.insert("own-tool");
                    }
                }
            }
            Msg::McpRefresh(i) => {
                if let Some(x) = self.prefs.extra_tools.get(i).cloned() {
                    self.mcp.busy = true;
                    let h = self.home.clone();
                    let x2 = x.clone();
                    return Task::perform(async move { std::thread::spawn(move || discovery_core::localai_mcp::refresh(&h, &discovery_core::localai_tools::slug(&x2.name), &x2.url, &x2.token)).join().unwrap_or_else(|_| Err("Something went wrong.".into())) }, move |r| Msg::McpRefreshed(x.name.clone(), r));
                }
            }
            // Taken out while it was asked: it stays out.
            Msg::McpRefreshed(name, r) => {
                self.mcp.busy = false;
                if self.prefs.extra_tools.iter().any(|t| t.name == name) {
                    self.notice = Some(match r {
                        Ok(n) => format!("{name} was looked through again: {n} tool{}.", if n == 1 { "" } else { "s" }),
                        Err(e) => e,
                    });
                }
            }
            Msg::AddToolFile => return Task::perform(pick_one(), Msg::ToolFile),
            Msg::ToolFile(Some(p)) => {
                let dir = ai::data_dir(&self.home).join("tools");
                let _ = std::fs::create_dir_all(&dir);
                let dst = dir.join(p.file_name().unwrap_or_default());
                // One already in that folder stays as it is: copied onto itself it would be emptied.
                let there = p.canonicalize().is_ok_and(|a| dst.canonicalize().is_ok_and(|b| a == b));
                let copied = if there { Ok(()) } else { discovery_core::util::copy_over(&p, &dst) };
                if let Err(e) = copied {
                    self.notice = Some(format!("The tool couldn't be added ({e})."));
                } else {
                    let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "tool".into());
                    let mut next = self.prefs.clone();
                    let url = dst.display().to_string();
                    // Added again (a newer copy, say): still one tool.
                    if !next.extra_tools.iter().any(|x| x.kind == "file" && x.url == url) {
                        next.extra_tools.push(ai::ExtraTool { name, kind: "file".into(), url, token: String::new() });
                    }
                    if !self.commit_prefs(next) { return Task::none(); }
                    self.unfolded.remove("own-tool");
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
                if self.keep_project() {
                    self.sheet = Sheet::None;
                }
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
                // Its panel may have been closed while the files were picked.
                if !self.projects.iter().any(|p| p.id == id) || files.is_empty() || self.copying_project { return Task::none(); }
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
                if self.answering() {
                    self.notice = Some("Stop the current answer before removing project files.".into());
                    return Task::none();
                }
                if let Sheet::Project(id) = &self.sheet {
                    ai::remove_project_file(&self.home, id, &n);
                }
            }
            Msg::ProjDelete => {
                if self.answering() {
                    self.notice = Some("Stop the current answer before deleting a project.".into());
                    return Task::none();
                }
                if let Sheet::Project(id) = self.sheet.clone() {
                    ai::delete_project(&self.home, &id);
                    self.forget_unsent(&format!("new:{id}"));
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
                    if self.pulling.is_none() && self.pull_dropping.is_none() {
                        self.pull_ask = Some((id, o.gb));
                    }
                    return Task::none();
                }
                return self.update(Msg::PullNow(id));
            }
            Msg::PullNow(id) => {
                if self.pull_dropping.is_some() {
                    self.notice = Some("Wait for the paused download to finish being removed, then try again.".into());
                    return Task::none();
                }
                if self.moving.is_some() {
                    self.notice = Some("Your models are being moved. Get this one when that's done.".into());
                }
                if self.pulling.is_some() || self.moving.is_some() {
                    return Task::none();
                }
                if let Some(w) = discovery_core::localai_place::missing() {
                    self.place.missing = Some(w.clone());
                    self.notice = Some(w);
                    return Task::none();
                }
                let id = id.trim().to_string();
                // Known size: make sure it fits before starting.
                let offers = ai::offers();
                // Those Local AI fetches itself wait in the home folder.
                let apart = |id: &str| offers.iter().any(|o| o.id == id && o.import.is_some());
                let half = self.halves.iter().find(|h| h.id == id).cloned();
                if let Some(o) = offers.iter().find(|o| o.id == id) {
                    let own = half.as_ref().filter(|_| o.import.is_none()).map_or(0, |h| h.done);
                    let others = self.halves.iter().filter(|h| h.id != id && !apart(&h.id)).map(|h| h.done).sum();
                    if let Err(e) = ai::room_to_download((o.gb * 1e9) as u64, own, others, &ai::models_folder()) {
                        self.notice = Some(e);
                        return Task::none();
                    }
                }
                let stop = Arc::new(AtomicBool::new(false));
                // The bar goes on from where it was.
                let (done, total) = half.as_ref().map_or((0, 0), |h| (h.done, h.total));
                self.pulling = Some((id.clone(), done, total, stop.clone()));
                if half.is_none() {
                    self.halves.push(ai::Half { id: id.clone(), ..Default::default() });
                }
                self.keep_half();
                if cfg!(test) {
                    return Task::none();
                }
                let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                std::thread::spawn(move || {
                    let tx2 = tx.clone();
                    let tx3 = tx.clone();
                    let r = caught(|| ai::pull_naming(&id, &stop, &mut |c, t| {
                        let _ = tx2.unbounded_send(PullEvent::Progress(c, t));
                    }, &mut |f| {
                        let _ = tx3.unbounded_send(PullEvent::File(f.to_string()));
                    })).unwrap_or_else(|| Err(TRIPPED.into()));
                    let _ = tx.unbounded_send(PullEvent::Done(r.err()));
                });
                return Task::run(rx, Msg::Pulled);
            }
            Msg::Pulled(PullEvent::Progress(c, t)) => {
                if let Some(p) = &mut self.pulling {
                    p.1 = c;
                    p.2 = t;
                    // Written down every twentieth, in case the power goes.
                    if self.halves.iter().any(|h| h.id == p.0 && (h.total != t || c < h.done || c - h.done > t / 20)) {
                        self.keep_half();
                    }
                }
            }
            Msg::Pulled(PullEvent::File(f)) => {
                if let Some(h) = self.pulling.as_ref().and_then(|p| self.halves.iter_mut().find(|h| h.id == p.0)).filter(|h| !h.files.contains(&f)) {
                    h.files.push(f);
                    self.keep_half();
                }
            }
            Msg::Pulled(PullEvent::Done(err)) => {
                let stopped = self.pulling.as_ref().map(|p| p.3.load(Ordering::Relaxed)).unwrap_or(false);
                self.keep_half();
                let id = self.pulling.take().map(|p| p.0).unwrap_or_default();
                if err.is_none() || stopped {
                    self.pull_name.clear();
                }
                // Finished, or nothing came of it: there is nothing to go on with.
                let stays = |h: &ai::Half| err.as_ref().is_some_and(|e| stopped || (h.done > 0 && !e.contains("thrown away")));
                self.halves.retain(|h| h.id != id || stays(h));
                ai::save_halves(&self.home, &self.halves);
                // A file in the drop folder may have waited for it.
                drop::kick(&self.home);
                if self.away && err.is_none() {
                    self.tell("Your model is ready", &id);
                }
                match (err, stopped) {
                    // In a closed window `step` tells it instead.
                    (Some(e), false) => self.notice = Some(e),
                    _ => {}
                }
                return self.load_models();
            }
            Msg::Place(m) => return self.update_place(m),
            Msg::Forge(m) => return self.update_forge(m),
            Msg::Movies(m) => return self.update_movies(m),
            Msg::PullPause => {
                if let Some(p) = &self.pulling {
                    p.3.store(true, Ordering::Relaxed);
                }
            }
            Msg::PullDrop(id) => {
                if self.pulling.is_some() || self.moving.is_some() || self.pull_dropping.is_some() || !self.halves.iter().any(|h| h.id == id) { return Task::none(); }
                let offers = ai::offers();
                let mut import = offers.iter().find(|o| o.id == id).and_then(|o| o.import.clone());
                // The staging directory of imports is also keyed by hash.
                let shared_import = |sha: &str| offers.iter().filter(|o| o.id != id && self.halves.iter().any(|h| h.id == o.id))
                    .filter_map(|o| o.import.as_ref()).any(|other| other.files.iter().any(|f| f.sha256.eq_ignore_ascii_case(sha)));
                if let Some(i) = &mut import {
                    i.files.retain(|f| !shared_import(&f.sha256));
                }
                // The engine's pieces belong to its own account: that takes the password.
                let files = ai::unshared_half_files(&self.halves, &id);
                self.pull_dropping = Some(id.clone());
                return Task::perform(
                    async move {
                        std::thread::spawn(move || match import {
                            _ if cfg!(test) => true,
                            Some(i) => {
                                discovery_core::localai_import::forget(&i);
                                true
                            }
                            None if files.is_empty() => true,
                            None => std::process::Command::new("pkexec").args(["/usr/bin/discovery", "ai", "models", "drop"]).args(files).output().is_ok_and(|o| o.status.success()),
                        })
                        .join()
                        .unwrap_or_default()
                    },
                    move |ok| Msg::PullDropped(id.clone(), ok),
                );
            }
            Msg::PullDropped(id, ok) => {
                if self.pull_dropping.as_ref() != Some(&id) { return Task::none(); }
                self.pull_dropping = None;
                // Without the password it stays as it was.
                if ok {
                    self.halves.retain(|h| h.id != id);
                    ai::save_halves(&self.home, &self.halves);
                    return self.read_place();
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
                self.called_up();
                self.stepped_aside = false;
                let files = take_raised();
                let front = self.show_window();
                return if files.is_empty() { front } else { Task::batch([front, self.update(Msg::Attached(self.attachment_epoch, files))]) };
            }
            Msg::Raise => {
                let files = take_raised();
                let was_away = self.away;
                // A private chat is kept nowhere: it stays until it is closed on purpose (5.147).
                // Neither does one go whose window was only closed for a while.
                // Nor one where a card waits for an answer: calling the window up is how
                // people went looking for it, and got an empty chat instead.
                let card = self.computer.is_some() || self.computer_running || self.plan.is_some();
                if self.busy.is_none() && !self.chat.msgs.is_empty() && !self.chat.temporary && (!was_away && !card || !files.is_empty()) {
                    self.start_chat("");
                }
                let front = self.show_window();
                if files.is_empty() {
                    return front;
                }
                // Opened with Local AI: they go with the next question, like dropped files.
                self.sheet = Sheet::None;
                return Task::batch([front, self.update(Msg::Attached(self.attachment_epoch, files))]);
            }
            Msg::Note(n) => self.notice = (!n.is_empty()).then_some(n),
            Msg::Escape => {
                if self.sheet == Sheet::None && self.popup == Popup::None && self.voice.is_none() && self.chat_menu.is_none() && self.renaming.is_none() {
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
                if r.mic_gone() {
                    if self.recording_trouble.is_none() {
                        self.recording_trouble = Some("Your microphone stopped sending sound. Is it still plugged in and switched on?".into());
                    }
                } else if r.heard().0 {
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
                // A chat on the drive from the start: whatever happens to its
                // notes, the recording is there to find.
                let keep = move || {
                    r.finish(&home, &id, &mut |a| {
                        notes_to_come(&mut chat, a.clone());
                        ai::save_chat(&home, &chat).map_err(|e| e.0)
                    })?;
                    Ok(Box::new(chat))
                };
                return Task::perform(async move { std::thread::spawn(keep).join().unwrap_or_else(|_| Err("The recording couldn't be kept.".into())) }, Msg::Recorded);
            }
            Msg::Recorded(kept) => {
                self.recording_kept = false;
                match kept {
                    Err(e) => self.notice = Some(e),
                    Ok(chat) => {
                        self.refresh_lists();
                        if self.answering() {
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
                match &self.voice {
                    // Pressed again when they have finished: what was said
                    // counts (5.178; it was thrown away).
                    Some(v) if !v.live && v.phase == Phase::Listening && !v.enough.load(Ordering::Relaxed) => {
                        v.enough.store(true, Ordering::Relaxed);
                        return Task::none();
                    }
                    Some(v) if !v.live => {
                        self.end_voice();
                        return Task::none();
                    }
                    _ => {}
                }
                if !voice::ready(&self.home) {
                    self.tab = Tab::Voice;
                    self.sheet = Sheet::Settings;
                    self.notice = Some("To talk to Local AI, get the voice first (about 0.8 GB, all on this computer).".into());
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
                Heard::Level(l) => self.level = if l == 0.0 { 0.0 } else { self.level * 0.5 + l * 0.5 },
                Heard::Started => {
                    // Maybe talking over it: hold the voice still and listen.
                    // The answer is stopped only once real words come back
                    // (HeardText), so a cough or its own voice can't cut it short.
                    if let Some(v) = &mut self.voice {
                        v.talking = true;
                        // More of the sentence is on its way.
                        v.wait += 1;
                        if v.live && matches!(v.phase, Phase::Speaking | Phase::Thinking) {
                            v.before = Some(v.phase);
                            if let Some(sp) = &self.speaker {
                                sp.pause();
                            }
                        }
                        v.phase = Phase::Listening;
                    }
                }
                Heard::Nothing => {
                    if let Some(v) = &mut self.voice {
                        v.talking = false;
                    }
                    self.carry_on_speaking();
                    return self.wait_for_more();
                }
                Heard::Ended => {
                    let send = self.voice.as_ref().is_some_and(|v| v.send);
                    self.end_voice();
                    if send {
                        return self.update(Msg::Send);
                    }
                }
                Heard::Done(wav) => {
                    if let Some(v) = &mut self.voice {
                        v.talking = false;
                        v.hearing += 1;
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
                    if let Some(h) = self.voice.as_mut().and_then(|v| v.half.take()) {
                        self.write_in(&h);
                    }
                    self.end_voice();
                    self.notice = Some(e);
                }
            },
            // The window was closed while the last words were written out.
            Msg::HeardText(_) if self.away => {}
            Msg::HalfOver(n) => {
                if let Some(h) = self.voice.as_mut().filter(|v| v.wait == n && !v.talking && v.hearing == 0).and_then(|v| v.half.take()) {
                    return self.said(h);
                }
            }
            Msg::HeardText(r) => {
                let live = self.voice.as_ref().map(|v| v.live).unwrap_or(false);
                let send = self.voice.as_ref().is_some_and(|v| v.send);
                if let Some(v) = &mut self.voice {
                    v.hearing = v.hearing.saturating_sub(1);
                }
                match r {
                    Err(e) => {
                        self.notice = Some(e);
                        if !live {
                            self.end_voice();
                        } else if let Some(v) = &mut self.voice {
                            v.phase = Phase::Listening;
                            return self.wait_for_more();
                        }
                    }
                    Ok(t) if !live => {
                        self.end_voice();
                        if t.is_empty() {
                            // Say so, rather than the microphone just going quiet.
                            self.notice = Some("I heard you, but couldn't make out any words. Try again, a little closer to the microphone.".into());
                        } else {
                            self.write_in(&t);
                            return if send { self.update(Msg::Send) } else { Task::none() };
                        }
                    }
                    Ok(t) => {
                        // Nothing, or its own answer coming back from the speakers.
                        let over_voice = self.voice.as_ref().map(|v| v.before.is_some()).unwrap_or(false);
                        let said = self.chat.msgs.last().filter(|m| !m.user).map(|m| m.text.clone()).unwrap_or_default();
                        if t.trim().is_empty() || (over_voice && voice::is_echo(&t, &said)) {
                            self.carry_on_speaking();
                            return self.wait_for_more();
                        }
                        // While it works on the screen, that job listens for itself
                        // ("stop", "wait", or what to change), so voice mode stays out of it.
                        if self.stepped_aside {
                            return Task::none();
                        }
                        // Not for the model either: "mm-hmm", "stop", "goodbye".
                        // And a card that waits is answered by a yes or a no.
                        let alone = self.voice.as_ref().is_some_and(|v| v.half.is_none() && !v.talking && v.hearing == 0);
                        // "Yes, go ahead" to a card that waits, as when it is typed
                        // (5.180: the model was asked instead). Said while its voice
                        // is heard, "yeah" only means that they are listening.
                        let no = || (voice::aside(&t) == Some(voice::Aside::Stop) && !t.to_lowercase().contains("thank")).then_some(false);
                        if let Some(yes) = pc::yes_or_no(&t).or_else(no).filter(|_| alone && !(over_voice && voice::aside(&t).is_some()) && self.busy.is_none()) {
                            let answer = if self.computer.is_some() && !self.computer_running {
                                // It asks only before what can't be taken back.
                                Some(if yes { Msg::SpeechFailed("This one needs a press on \u{201c}Go ahead\u{201d}.".into()) } else { Msg::Computer(false) })
                            } else if let Some(p) = self.plan.as_ref().filter(|_| !self.plan_running) {
                                Some(match yes {
                                    true if act::by_word(p) => Msg::PlanDo,
                                    true => Msg::SpeechFailed("This one needs a press on \u{201c}Do it\u{201d}.".into()),
                                    false => Msg::PlanSkip,
                                })
                            } else {
                                None
                            };
                            if let Some(m) = answer {
                                if let Some(mut sp) = self.speaker.take() {
                                    sp.hush();
                                }
                                if let Some(v) = &mut self.voice {
                                    v.before = None;
                                    v.phase = Phase::Listening;
                                }
                                return self.update(m);
                            }
                        }
                        let under_way = over_voice || self.busy.is_some();
                        match voice::aside(&t).filter(|_| alone) {
                            Some(voice::Aside::Along) if over_voice => {
                                self.carry_on_speaking();
                                return self.wait_for_more();
                            }
                            Some(voice::Aside::Stop) if under_way => {
                                if let Some(mut sp) = self.speaker.take() {
                                    sp.hush();
                                }
                                if let Some(b) = &self.busy {
                                    b.store(true, Ordering::Relaxed);
                                }
                                if let Some(v) = &mut self.voice {
                                    v.before = None;
                                    v.phase = Phase::Listening;
                                }
                                return Task::none();
                            }
                            Some(voice::Aside::End) => {
                                if let Some(b) = &self.busy {
                                    b.store(true, Ordering::Relaxed);
                                }
                                self.end_voice();
                                return Task::none();
                            }
                            _ => {}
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
                        }
                        // A pause for thought isn't the end of the question:
                        // one cut in two was answered before it was asked (5.178).
                        if let Some(v) = &mut self.voice {
                            let t = match v.half.take() {
                                Some(h) => format!("{h} {t}"),
                                None => t,
                            };
                            if v.talking || v.hearing > 0 || voice::unfinished(&t) {
                                v.half = Some(t);
                                if !v.talking && v.hearing == 0 {
                                    v.phase = Phase::Listening;
                                }
                                return self.wait_for_more();
                            }
                            return self.said(t);
                        }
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
                if let Some(shown) = self.plan.clone().filter(|_| !self.plan_running && self.busy.is_none()) {
                    self.plan_running = true;
                    let (h, id) = (self.home.clone(), self.chat.id.clone());
                    return Task::perform(async move { std::thread::spawn(move || { let r = act::carry_out(&h, &id, &shown); (id, r) }).join().unwrap_or_default() }, |(id, r)| Msg::PlanDone(id, r));
                }
            }
            // It tripped over something in the middle: its note tells how far it came.
            Msg::PlanDone(id, _) if id.is_empty() => {
                self.plan_running = false;
                let told = cut::cut_off(&self.home, &|_| true, "");
                self.notice = Some(TRIPPED.into());
                if let Some(c) = told.into_iter().find(|c| c.chat == self.chat.id) {
                    return self.update(Msg::OpenChat(c.chat));
                }
            }
            Msg::PlanDone(id, results) => {
                self.plan_running = false;
                // Another chat may be open by now, with a plan of its own.
                self.plan = act::pending(&self.home, &self.chat.id);
                let words = if results.is_empty() { "The plan was already gone, so nothing was done.".to_string() } else { act::report(&results) };
                // The results go into the chat the plan came from, even if another is open now.
                let mine = self.chat.id == id;
                self.in_chat(&id, |c, writing| Self::add_report(c, writing, words, "Done after your OK"));
                if mine {
                    self.look_at_helpers();
                    self.today = td::load(&self.home);
                    return self.follow_end();
                }
            }
            Msg::Undo => {
                if let Some(change) = self.can_undo.take().filter(|_| self.busy.is_none()) {
                    let (h, id) = (self.home.clone(), self.chat.id.clone());
                    return Task::perform(async move { std::thread::spawn(move || (id, undo::report(&undo::undo(&h, &change)))).join().unwrap_or_default() }, |(id, w)| Msg::Undone(id, w));
                }
            }
            Msg::Undone(id, words) => {
                let mine = self.chat.id == id;
                self.in_chat(&id, |c, writing| Self::add_report(c, writing, words, ""));
                if mine {
                    self.today = td::load(&self.home);
                    self.look_at_helpers();
                    return self.follow_end();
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
                        let words = caught(|| pc::answer(&h, &id, true, &AtomicBool::new(false), &mut |w| {
                            let _ = tx.unbounded_send(Msg::ComputerSays(w.to_string()));
                        })).unwrap_or_else(|| TRIPPED.into());
                        let _ = tx.unbounded_send(Msg::ComputerDone(id, words));
                    });
                    return Task::run(rx, |m| m);
                }
            }
            Msg::Keyboard => {
                if self.typing() {
                    return keyboard_in(ASK);
                }
            }
            Msg::WindowGone => {
                if self.stepped_aside && self.shut {
                    pc::window_is(false);
                }
            }
            Msg::Moved(down) => {
                if down && self.stepped_aside {
                    // The core takes its first look now.
                    pc::window_is(false);
                } else if !down && self.stepped_aside {
                    // Brought back by the person, from the panel or the
                    // dock: the same as calling it up.
                    self.called_up();
                    self.stepped_aside = false;
                    return self.show_window();
                }
            }
            Msg::Lower => {
                if self.stepped_aside && !self.shut {
                    if desk::put_down() {
                        return later(2000, Msg::StillThere);
                    }
                    self.shut = true;
                    return self.close_window().chain(Task::done(Msg::WindowGone));
                }
                return self.glass(true);
            }
            Msg::Glass => {
                if !desk::is_down() {
                    return self.glass(true);
                }
            }
            Msg::StillThere => {
                if self.stepped_aside && !self.was_down && !self.shut && !desk::is_down() {
                    self.shut = true;
                    return self.close_window().chain(Task::done(Msg::WindowGone));
                }
            }
            // Its name is given where the windows are (`update` below).
            Msg::Named => {}
            Msg::Order(o) => {
                self.tray_ask = None;
                return self.order(o);
            }
            Msg::PanelIcon(on) => {
                self.notice = panel::icon(&self.home, on).err().map(|e| e.to_string());
                self.prefs.panel_icon_added = true;
                let _ = ai::save_prefs(&self.home, &self.prefs);
            }
            Msg::ComputerSays(w) => {
                self.doing = w.clone();
                if w == pc::STARTING {
                    self.notice = None;
                    if self.away && !self.tray {
                        pc::stop_now();
                    } else {
                        return self.step_aside(true);
                    }
                } else if !self.stepped_aside {
                    self.notice = Some(w);
                }
            }
            Msg::ComputerNotNow => self.offer_computer = false,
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
                if aside && self.was_down && self.computer.is_none() {
                    self.tell("Local AI is done", words.lines().next().unwrap_or_default());
                }
                self.in_chat(&id, |c, writing| {
                    if !words.is_empty() {
                        Self::add_report(c, writing, words, "On your computer");
                    }
                });
                if mine {
                    return Task::batch([back, self.follow_end()]);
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
            Msg::PrefReviewer(who) => {
                let mut next = self.prefs.clone();
                next.reviewer = who;
                if ai::save_prefs(&self.home, &next).is_ok() {
                    self.prefs = next;
                }
            }
            Msg::ComputerLead(on) => {
                let mut next = self.prefs.clone();
                next.long_model = if on { String::new() } else { pc::NO_LEAD.into() };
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
            Msg::Lesson(d) => return self.lesson(d),
            Msg::Research => {
                self.chat.research = !self.chat.research;
                self.chat.learning = false;
                self.save_switch();
                if self.chat.research {
                    self.notice = Some("Research is on: each question takes a few minutes and ends in a report with sources.".into());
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
                        self.save_switch();
                    }
                }
            }
            Msg::Focus(f) => {
                self.focused = f;
                if f && self.busy.is_none() {
                    self.take_in_jobs();
                }
                let stay = if f { self.stay_ready() } else { Task::none() };
                // Typed right away, also when the window comes back with a card.
                if f && std::mem::take(&mut self.just_opened) && self.typing() {
                    return Task::batch([stay, keyboard_in(ASK)]);
                }
                return stay;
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
                // A notice goes by itself after eight seconds, a long one after
                // the time it takes to read. Not while nobody is looking.
                match (&self.notice, &self.notice_seen) {
                    (Some(_), _) if !self.focused => self.notice_seen = None,
                    (Some(n), Some((seen, at))) if n == seen => {
                        if at.elapsed().as_secs() >= (n.chars().count() as u64 / 12).max(8) {
                            self.notice = None;
                            self.notice_seen = None;
                        }
                    }
                    (Some(n), _) => self.notice_seen = Some((n.clone(), std::time::Instant::now())),
                    (None, _) => self.notice_seen = None,
                }
                if self.now % 5 == 0 {
                    self.save_again();
                }
                // Words that came just before it fell silent (the engine is
                // being started again) are written down too.
                if self.checkpoint_dirty && self.kept_at.is_none_or(|t| t.elapsed().as_secs() >= KEEP_EVERY) {
                    if self.busy.is_some() {
                        self.keep_unfinished();
                    } else {
                        self.with_elsewhere(|a| a.keep_unfinished());
                    }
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
                // What was left for the night began, or is done: its answer
                // joins this chat.
                if !self.tonight.is_empty() && (self.now % 4 == 0 || !self.tonight.iter().any(|j| j.started > 0)) {
                    self.look_at_helpers();
                    self.take_in_jobs();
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
                // Its drive was pulled out on the way: the download says what it waits for.
                if self.pulling.is_some() && self.now % 3 == 0 && !cfg!(test) {
                    self.place.missing = discovery_core::localai_place::missing();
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
                    if addons::kit(key).is_some() && !self.addon_next.contains(&key) {
                        self.addon_next.push(key);
                    }
                    return Task::none();
                }
                let a = match key {
                    "voice" => addons::voice(),
                    "phone" => addons::phone(),
                    _ => addons::kit(key).unwrap_or_else(|| addons::pictures_for(&addons::picture_model(&self.home))),
                };
                let stop = Arc::new(AtomicBool::new(false));
                self.addon = Some((key, 0, a.bytes(), stop.clone()));
                self.notice = None;
                let h = self.home.clone();
                if cfg!(test) {
                    return Task::none();
                }
                let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                std::thread::spawn(move || {
                    let tx2 = tx.clone();
                    let r = caught(|| addons::install(&h, &a, &stop, &mut |d, t| {
                        let _ = tx2.unbounded_send(AddonEvent::Progress(d, t));
                    })).unwrap_or_else(|| Err(TRIPPED.into()));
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
                let mut line = std::mem::take(&mut self.addon_next);
                if !line.is_empty() {
                    let next = line.remove(0);
                    let told = self.update(Msg::AddonEvent(AddonEvent::Done(err)));
                    self.addon_next = line;
                    let note = self.notice.take();
                    let go = self.update(Msg::AddonGet(next));
                    self.notice = note;
                    return Task::batch([told, go]);
                }
                let stopped = self.addon.as_ref().map(|a| a.3.load(Ordering::Relaxed)).unwrap_or(false);
                let key = self.addon.take().map(|a| a.0).unwrap_or("");
                let model = self.addon_model.take();
                drop::kick(&self.home);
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
                            self.tell("Your download is ready", match key {
                                "voice" => "Local AI can listen and speak now.",
                                "phone" => "Now link your phone in Settings \u{203a} Phone.",
                                "pictures" => "Ask for a picture in any chat.",
                                _ => "Apps can be built with it now, also without internet.",
                            });
                        }
                    }
                    None if key == "voice" => return self.update(Msg::HearVoice),
                    _ => {}
                }
            }
            Msg::AddonNotNext(key) => self.addon_next.retain(|k| *k != key),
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
                if addons::kit(key).is_some() {
                    // Tens of thousands of files: the window doesn't wait for them.
                    let h = self.home.clone();
                    return Task::perform(async move { let _ = std::thread::spawn(move || addons::remove(&h, key)).join(); }, |_| Msg::KitGone);
                }
                addons::remove(&self.home, key);
            }
            Msg::KitGone => {}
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
            Msg::TodayOpen(id) => self.today_open = (self.today_open.as_ref() != Some(&id)).then_some(id),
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
                            self.unfolded.remove("mail");
                            self.notice = Some("Your mail is connected. Local AI reads it, and sends only when you press Send.".into());
                        }
                        Err(e) => self.mail.error = Some(format!("Couldn't keep the sign-in: {e}")),
                    },
                    Err(e) => self.mail.error = Some(e),
                }
                // Folded up meanwhile: what went wrong is inside.
                if self.mail.error.is_some() {
                    self.unfolded.insert("mail");
                }
            }
            Msg::GetBridge => {
                discovery_core::util::let_go(std::process::Command::new("pkexec").args(["/usr/bin/discovery", "ai", "tool-helper", "bridge"]));
                self.mail.error = Some("Enter your computer's password to add Proton Mail Bridge. Then press Open Bridge and sign in there with your Proton account.".into());
            }
            Msg::OpenBridge => {
                let prog = ["protonmail-bridge", "proton-mail-bridge", "protonmail-bridge-core"].into_iter().find(|p| discovery_core::util::have(p)).unwrap_or("protonmail-bridge");
                discovery_core::util::let_go(std::process::Command::new(prog).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()));
            }
            Msg::MailForget => {
                if let Err(e) = td::forget_mail(&self.home) {
                    self.notice = Some(format!("The sign-in couldn't be removed ({e})."));
                }
                self.account = td::account(&self.home);
                if !self.account.set_up() && self.prefs.checkins {
                    return self.update(Msg::PrefCheckins(false));
                }
            }
            Msg::CalText(t) => (self.mail.cal, self.mail.cal_error) = (t, None),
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
                                self.mail.cal_error = None;
                                self.unfolded.remove("calendar");
                            }
                            Err(e) => self.mail.cal_error = Some(format!("Couldn't keep it: {e}")),
                        }
                    }
                    None => self.mail.cal_error = Some("That isn't a calendar address. It starts with https:// or webcal:// and usually ends in .ics.".into()),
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
                self.skill_form = Some(SkillForm { was: None, name: String::new(), when: String::new(), steps: text_editor::Content::new(), error: None, from: None, touched: false, shown: false });
            }
            Msg::SkillEdit(name) => {
                self.skill_note = None;
                if let Some(k) = sk::find(&self.home, &name) {
                    self.skill_form = Some(SkillForm { was: Some(k.name.clone()), name: sk::title(&k.name), when: k.description.clone(), steps: text_editor::Content::with_text(&k.body), error: None, from: None, touched: false, shown: show::is_shown(&self.home, &k) });
                }
            }
            Msg::SkillName(v) => if let Some(f) = self.skill_form.as_mut() { (f.name, f.touched) = (v, true) },
            Msg::SkillWhen(v) => if let Some(f) = self.skill_form.as_mut() { (f.when, f.touched) = (v, true) },
            Msg::SkillSteps(a) => if let Some(f) = self.skill_form.as_mut() {
                f.touched |= a.is_edit();
                f.steps.perform(a);
            },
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
                    let clash = f.was.as_deref() != Some(new_name.as_str()) && sk::own(&self.home, &new_name).is_some();
                    if clash {
                        f.error = Some(format!("You already have a skill called {}.", sk::title(&new_name)));
                        return Task::none();
                    }
                    match sk::save_as(&self.home, f.was.as_deref().unwrap_or_default(), &f.name, &f.when, &f.steps.text()) {
                        Ok(k) => {
                            // Renamed: one that was switched off stays off.
                            if let Some(old) = f.was.replace(k.name.clone()).filter(|o| *o != k.name && !sk::has_original(o)) {
                                if let Some(off) = self.prefs.skills_off.iter_mut().find(|x| **x == old) {
                                    *off = k.name.clone();
                                    let _ = ai::save_prefs(&self.home, &self.prefs);
                                }
                            }
                            // What the person looked over is their own word from now on.
                            // When that fails, Save can be pressed again: `was` says
                            // that the skill that is there now is this one.
                            if f.shown {
                                if let Err(e) = show::looked_over(&self.home, &k) {
                                    f.error = Some(e);
                                    return Task::none();
                                }
                            }
                            let said = if f.shown { format!("Saved \u{201c}{0}\u{201d}. Press its arrow, or ask in a chat: \u{201c}do {0}\u{201d}.", sk::title(&k.name)) } else { format!("Saved \u{201c}{}\u{201d}. Chats use it from now on.", sk::title(&k.name)) };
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
            Msg::SkillRun(name) => {
                let Some(k) = sk::find(&self.home, &name) else { return Task::none() };
                if !self.may_leave() || self.showing.is_some() {
                    self.notice = Some(WAIT_FIRST.into());
                    return Task::none();
                }
                self.sheet = Sheet::None;
                let new = if self.chat.msgs.is_empty() && !self.chat.temporary { Task::none() } else { self.update(Msg::NewChat) };
                return Task::batch([new, self.ask_from_panel(show::ask_for(&k))]);
            }
            Msg::ShowOnce => {
                self.popup = Popup::None;
                if self.showing.is_some() || self.stepped_aside || self.computer_running || self.answering() || self.recording.is_some() {
                    self.notice = Some(WAIT_FIRST.into());
                    return Task::none();
                }
                let lacking = if self.prefs.computer { show::missing(&self.home) } else { Some("Switch on Use the computer first: that is how Local AI repeats what you show it.".into()) };
                if let Some(why) = lacking {
                    let open = self.update(Msg::OpenSettingsAt(Tab::Tools));
                    let page = self.update(Msg::ToolPage(Some("computer")));
                    self.notice = Some(why);
                    return Task::batch([open, page]);
                }
                self.end_voice();
                self.notice = None;
                let (over, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
                self.showing = Some(Showing { over: over.clone(), stop: stop.clone(), writing: false, words: String::new() });
                let (home, model) = (self.home.clone(), self.chat.model.clone());
                let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                std::thread::spawn(move || {
                    let say = |m| {
                        let _ = tx.unbounded_send(m);
                    };
                    let whole = caught(|| match show::watch(&home, &over, &mut |w| say(w.map_or(Msg::ShowReady, |w| Msg::ShowSays(w.into())))) {
                        show::Watched::Done(acts) => {
                            say(Msg::ShowSeen);
                            say(Msg::ShowWritten(show::write_down(&home, &model, acts, &stop, &mut |w| say(Msg::ShowSays(w.into())))));
                        }
                        show::Watched::Cancelled => say(Msg::ShowOver(None)),
                        show::Watched::Failed(e) => say(Msg::ShowOver(Some(e))),
                    });
                    if whole.is_none() {
                        say(Msg::ShowOver(Some(TRIPPED.into())));
                    }
                });
                return Task::run(rx, |m| m);
            }
            Msg::ShowSays(w) => match self.showing.as_mut() {
                Some(s) if s.writing => s.words = w,
                Some(_) => self.notice = Some(w),
                None => {}
            },
            Msg::ShowReady => {
                self.notice = None;
                return if self.showing.is_some() && !self.away { self.step_aside(true) } else { Task::none() };
            }
            Msg::ShowOver(why) => {
                self.showing = None;
                let back = self.step_aside(false);
                self.notice = why;
                return back;
            }
            Msg::ShowSeen => {
                let back = self.step_aside(false);
                let Some(s) = self.showing.as_mut() else { return back };
                (s.writing, s.words) = (true, "Looking at what you did".into());
                self.skill_note = None;
                return Task::batch([back, self.update(Msg::OpenSettingsAt(Tab::Skills))]);
            }
            Msg::ShowWritten(draft) => {
                let Some(s) = self.showing.take() else { return Task::none() };
                if s.stop.load(Ordering::Relaxed) {
                    return Task::none();
                }
                match draft {
                    Ok(d) => {
                        let open = self.update(Msg::OpenSettingsAt(Tab::Skills));
                        self.skill_form = Some(SkillForm { was: None, name: d.name, when: d.when, steps: text_editor::Content::with_text(&d.steps), error: None, from: None, touched: true, shown: true });
                        if !self.focused {
                            self.tell("The steps are written down", "Look them over in Local AI, then press Save.");
                        }
                        return open;
                    }
                    Err(e) => self.skill_note = (!e.is_empty()).then_some(e),
                }
            }
            Msg::ShowStop => {
                if let Some(s) = self.showing.take() {
                    s.stop.store(true, Ordering::Relaxed);
                    s.over.store(true, Ordering::Relaxed);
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
                if self.skill_writing.is_some() || self.answering() {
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
                self.skill_form = Some(SkillForm { was: None, name: d.name, when: d.when, steps: text_editor::Content::with_text(&d.steps), error: None, from: Some(chat), touched: false, shown: false });
                return open;
            }
            Msg::SkillNotNow => {
                let id = self.chat.id.clone();
                self.skill_answered(&id);
            }
            Msg::PlanNew => {
                self.plan_note = None;
                // A half-written one is still there.
                if !self.plan_form.as_ref().is_some_and(|f| f.touched) {
                    self.plan_form = Some(PlanForm::new());
                }
            }
            Msg::PlanEdit(id) => {
                self.plan_note = None;
                if let Some(s) = jobs::all(&self.home).into_iter().find(|s| s.id == id) {
                    let kind = if !s.when.date.is_empty() { Repeat::Once } else if s.when.month_day > 0 { Repeat::Month } else if s.when.every_other.is_some() { Repeat::OtherWeek } else { Repeat::Week };
                    self.plan_form = Some(PlanForm { id: s.id, name: s.title, task: text_editor::Content::with_text(&s.task), kind, days: s.when.days, every_other: s.when.every_other, month_day: s.when.month_day.max(1).to_string(), day: Ok(s.when.date.clone()), date: s.when.date, time: jobs::clock(s.when.time), error: None, touched: false });
                }
            }
            Msg::PlanName(v) => if let Some(f) = self.plan_form.as_mut() { (f.name, f.touched) = (v, true) },
            Msg::PlanTask(a) => if let Some(f) = self.plan_form.as_mut() {
                f.touched |= a.is_edit();
                f.task.perform(a);
            },
            Msg::PlanKind(k) => if let Some(f) = self.plan_form.as_mut() { (f.kind, f.error, f.touched) = (k, None, true) },
            Msg::PlanDays(d) => if let Some(f) = self.plan_form.as_mut() { (f.days, f.error) = (d, None) },
            Msg::PlanDay(d) => {
                if let Some(f) = self.plan_form.as_mut() {
                    (f.error, f.touched) = (None, true);
                    if f.days.contains(&d) { f.days.retain(|x| *x != d) } else { f.days.push(d) }
                    f.days.sort();
                }
            }
            Msg::PlanMonthDay(v) => if let Some(f) = self.plan_form.as_mut() { (f.month_day, f.error, f.touched) = (v, None, true) },
            Msg::PlanDate(v) => if let Some(f) = self.plan_form.as_mut() { (f.day, f.date, f.error, f.touched) = (jobs::read_date(&v, discovery_core::util::now_unix()), v, None, true) },
            Msg::PlanTime(v) => if let Some(f) = self.plan_form.as_mut() { (f.time, f.error, f.touched) = (v, None, true) },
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
            Msg::DropOn(on) => self.notice = drop::switch(&self.home, on).err(),
            Msg::DropKind(id, on) => self.notice = drop::switch_kind(&self.home, id, on).err(),
            Msg::DropClear => drop::clear(&self.home),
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
                self.phone.error = phone::drop_link(&self.home).err().map(|e| e.0);
                if self.phone.error.is_none() {
                    (self.phone.state.link, self.phone.code) = (None, None);
                }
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
                    self.unfolded.remove("servers");
                    self.phone.state.servers = l.clone();
                    self.notice = Some(if l.is_empty() { "SimpleX's own servers are used for phones you link from now on.".into() } else { "Your servers are used for phones you link from now on. A phone that is linked already moves over when you remove it and link it again.".into() });
                }
                Err(e) => self.phone.error = Some(e),
            },
            Msg::TryWords => {
                let me = std::env::current_exe().unwrap_or_else(|_| "local-ai".into());
                match std::process::Command::new(me).arg("--words").spawn() {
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
            Msg::BriefMore => self.brief_open = !self.brief_open,
            Msg::Fold(name) => {
                if !self.unfolded.remove(name) {
                    self.unfolded.insert(name);
                    // It says there when the search model would help.
                    if name == "playbook" && self.index.is_none() && !self.index_looking {
                        return self.look_at_index();
                    }
                }
            }
            Msg::BriefClose => {
                self.brief = None;
                extras::brief_seen(&self.home, &mut self.prefs);
            }
            Msg::SettingsTab(t) => {
                self.tab = t;
                // In a small window the list of pages covers the page.
                self.close_side();
                self.tool_page = None;
                self.notice = None;
                // What is half written waits for the way back.
                self.skill_form.take_if(|f| !f.touched);
                self.skill_note = None;
                self.notebook.form = None;
                if t == Tab::Phone {
                    self.phone.error = None;
                    self.look_at_phone();
                }
                self.plan_form.take_if(|f| !f.touched);
                self.plan_note = None;
                if t == Tab::Forge {
                    return self.read_forge();
                }
                if t == Tab::Tools {
                    self.folders = discovery_core::ai::Settings::for_user(&self.home);
                    return Task::perform(async { std::thread::spawn(discovery_core::library::books).join().unwrap_or_default() }, Msg::BooksLoaded);
                }
            }
            Msg::CancelTimer(id) => {
                extras::cancel_timer(&self.home, &id);
                return self.update(Msg::TimersChanged);
            }
            Msg::CancelJob(id) => {
                extras::cancel_job(&self.home, &id);
                self.look_at_helpers();
            }
            Msg::Overnight => self.overnight = !self.overnight,
            Msg::NightModel(id) => {
                let mut next = self.prefs.clone();
                next.night_model = id;
                if ai::save_prefs(&self.home, &next).is_ok() {
                    self.prefs = next;
                }
            }
            Msg::RunJobsNow => {
                // In the background, one at a time, so it carries on with Local AI closed (5.127).
                extras::start_jobs();
                self.notice = Some("Working on them now, one at a time. Each answer goes into its chat, with a notice; you can close Local AI.".into());
                self.look_at_helpers();
            }
            Msg::Fix(d) => return self.fix_update(d),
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
                return text_input::focus(Id::new("rename"));
            }
            Msg::RenameText(t) => {
                if let Some(r) = &mut self.renaming {
                    r.1 = t;
                }
            }
            // A press elsewhere keeps the new name; Esc comes right behind and
            // takes it back.
            Msg::RenameLeft => return later(60, Msg::RenameDone),
            Msg::RenameDone => {
                if let Some((id, t)) = self.renaming.take() {
                    if let Some(c) = ai::change_chat(&self.home, &id, Some(&t), None, None) {
                        if let Some(there) = self.elsewhere.as_mut().filter(|e| e.chat.id == c.id) {
                            there.chat.title = c.title;
                        } else if c.id == self.chat.id {
                            self.chat.title = c.title;
                        }
                    } else {
                        self.notice = Some(NOT_CHANGED.into());
                    }
                    self.refresh_lists();
                }
            }
            Msg::PinChatId(id) => {
                self.chat_menu = None;
                let pin = !self.chats.iter().find(|c| c.id == id).map(|c| c.pinned).unwrap_or(false);
                if ai::change_chat(&self.home, &id, None, None, Some(pin)).is_none() {
                    self.notice = Some(NOT_CHANGED.into());
                } else if id == self.chat.id {
                    self.chat.pinned = pin;
                } else if let Some(e) = self.elsewhere.as_mut().filter(|e| e.chat.id == id) {
                    e.chat.pinned = pin;
                }
                self.refresh_lists();
            }
            Msg::MoveChat(id, project) => {
                self.chat_menu = None;
                if ai::change_chat(&self.home, &id, None, Some(&project), None).is_none() {
                    self.refresh_lists();
                    self.notice = Some(NOT_CHANGED.into());
                    return Task::none();
                }
                if id == self.chat.id {
                    self.chat.project = project.clone();
                } else if let Some(e) = self.elsewhere.as_mut().filter(|e| e.chat.id == id) {
                    e.chat.project = project.clone();
                }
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
                if id == self.chat.id && self.busy.is_some() {
                    self.notice = Some(WAIT_FIRST.into());
                    return Task::none();
                }
                if let Err(e) = ai::delete_chat(&self.home, &id) {
                    self.notice = Some(format!("This chat couldn't be deleted ({e}). Nothing in it was removed."));
                    return Task::none();
                }
                self.forget_to_learn(&id);
                self.unsaved.retain(|c| c.id != id);
                if id == self.chat.id {
                    let p = self.chat.project.clone();
                    self.refresh_lists();
                    self.start_chat(&p);
                } else {
                    self.refresh_lists();
                }
                if let Some(e) = self.elsewhere.as_mut().filter(|e| e.chat.id == id) {
                    // Gone while it was being answered: nothing writes it again.
                    e.gone = true;
                    e.stop.store(true, Ordering::Relaxed);
                }
                self.forget_unsent(&id);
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
                if !self.save_switch() {
                    self.notice = Some("This tool change only applies until you close the chat. Check free space and try again.".into());
                }
            }
            Msg::PrefTool(k, on) => {
                let mut next = self.prefs.clone();
                next.set_tool(k, on);
                if ai::save_prefs(&self.home, &next).is_ok() {
                    self.prefs = next;
                    self.notice = None;
                    if !on && k == "computer" {
                        self.let_browsers_tell();
                    }
                    if on && matches!(k, "computer" | "terminal") {
                        // The stop key works for both; the pointer setting makes clicks land.
                        let _ = discovery_core::setup::add_shortcut(&self.home, &["Super"], "Escape", "discovery ai stop");
                        if k == "computer" {
                            self.let_browsers_tell();
                            let _ = pc::steady_pointer(&self.home);
                            self.first_icon();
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
                if let Err(e) = online::remove(&self.home, &id) {
                    self.notice = Some(format!("The service couldn't be removed ({e}). Its key is still kept on this computer."));
                }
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
                    self.earlier = self.chat.msgs.pop();
                    self.once = Some(id);
                    return self.ask(false);
                }
            }
            Msg::IndexForget => {
                discovery_core::localai_index::forget(&self.home);
                return self.look_at_index();
            }
            Msg::IndexScans => {
                discovery_core::util::let_go(std::process::Command::new("pkexec").args(["/usr/bin/discovery", "ai", "scans"]));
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
                self.change_folders(|s| s.set_edit(&f, on));
            }
            Msg::FolderShare(f, on) => {
                self.change_folders(|s| {
                    s.folders.retain(|x| x != &f);
                    if on {
                        s.folders.push(f);
                        s.files = true;
                    }
                });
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
            // COSMIC moves the keyboard on at the same press: a moment later it is there.
            Msg::Tabbed => return Task::perform(async { std::thread::sleep(std::time::Duration::from_millis(30)) }, |_| Msg::InSight),
            Msg::InSight => return keys::show(),
            Msg::Walk(down) => return keys::walk(down),
            Msg::ModelOpen(id) => self.model_open = (self.model_open.as_ref() != Some(&id)).then_some(id),
            Msg::OnlineOpen(on) => {
                self.online_open = on;
                if !on {
                    (self.on.offer, self.on.error) = (None, None);
                }
            }
            Msg::AddOnline => {
                self.online_open = true;
                (self.pull_name, self.model_filter) = (String::new(), "");
                return self.update(Msg::OpenSettingsAt(Tab::Models));
            }
            // ------------------------------------------------ made files
            Msg::RowMenu(p, i, f) => {
                let again = self.popup == p && self.row_menu == (i, f.clone());
                self.chat_menu = None;
                self.row_menu = (i, f);
                self.popup = if again { Popup::None } else { p };
            }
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
                self.in_chat(&id, |c, _| {
                    if let Some(m) = c.msgs.iter_mut().rev().find(|m| m.files.contains(&page)) {
                        m.add_file(app, None);
                    }
                });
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
                match discovery_core::util::copy_over(&src, &to) {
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
                    let r = caught(|| addons::install(&h, &a, &stop, &mut |d, t| {
                        let _ = tx2.unbounded_send(AddonEvent::Progress(d, t));
                    })).unwrap_or_else(|| Err(TRIPPED.into()));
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

    fn subscriptions(&self) -> Subscription<Msg> {
        let win = iced::event::listen_with(|e, status, _| match e {
            iced::Event::Window(window::Event::FileDropped(p)) => Some(Msg::Dropped(p)),
            iced::Event::Window(window::Event::Focused) => Some(Msg::Focus(true)),
            // Closed from outside the window (the dock, Super + Q).
            iced::Event::Window(window::Event::CloseRequested) => Some(Msg::CloseRequested),
            iced::Event::Window(window::Event::Unfocused) => Some(Msg::Focus(false)),
            // Keys no box took for itself.
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) if status == iced::event::Status::Ignored => shortcut(&key, modifiers),
            _ => None,
        });
        // A second start of Local AI only leaves this file and quits; this window answers it.
        let timer_file = ai::data_dir(&self.home).join("timers.json");
        let jobs_file = ai::data_dir(&self.home).join("jobs.json");
        // Written at each answer to a phone: a chat from there wasn't in the
        // list until the next start, nor its answers in the chat open here.
        let phone_file = phone::dir(&self.home).join("state.json");
        let raise = Subscription::run_with((timer_file, jobs_file, phone_file), |(timer_file, jobs_file, phone_file)| {
            let (timer_file, jobs_file, phone_file) = (timer_file.clone(), jobs_file.clone(), phone_file.clone());
            iced::stream::channel(1, move |mut out: iced::futures::channel::mpsc::Sender<Msg>| async move {
                use iced::futures::{SinkExt, StreamExt};
                let (mut tx, mut rx) = iced::futures::channel::mpsc::channel::<Msg>(8);
                // Minimized or back: the job on the screen hears of it.
                let mut moved = tx.clone();
                if !cfg!(test) { desk::follow(move |down| { let _ = moved.try_send(Msg::Moved(down)); }); }
                let timer_file = timer_file.clone();
                let jobs_file = jobs_file.clone();
                let phone_file = phone_file.clone();
                std::thread::spawn(move || {
                    use std::os::unix::fs::MetadataExt;
                    use std::time::{Duration, Instant};
                    const PAUSE: Duration = Duration::from_millis(600);
                    let (mut seen, mut jobs_seen) = (None, None);
                    // The kernel tells when one of them changes: the window
                    // comes forward at once, and nothing runs until then.
                    let mut files = discovery_core::watch::Files::new(&[raise_file(), panel::order_file(), jobs_file.clone(), phone_file.clone(), timer_file.clone()]);
                    let (mut raised, mut looked): (Option<Instant>, Option<Instant>) = (None, None);
                    std::thread::sleep(PAUSE);
                    loop {
                        if tx.is_closed() { break; }
                        let mut again = Duration::from_secs(60);
                        if raise_file().exists() {
                            // The window takes the file away when it comes. Asked again only if it doesn't.
                            if raised.is_none_or(|t| t.elapsed() >= PAUSE) && tx.try_send(Msg::Raise).is_ok() { raised = Some(Instant::now()); }
                            again = PAUSE;
                        } else {
                            raised = None;
                        }
                        if let Some(o) = panel::take_order() { let _ = tx.try_send(Msg::Order(o)); }
                        // The lists are read anew for these, so not at every one of many changes.
                        let since = looked.map_or(PAUSE, |t| t.elapsed());
                        if since < PAUSE {
                            files.wait(again.min(PAUSE - since));
                            continue;
                        }
                        looked = Some(Instant::now());
                        let stamp_of = |f: &Path| std::fs::metadata(f).ok().map(|m| (m.ino(), m.mtime(), m.mtime_nsec()));
                        let jobs_now = (stamp_of(&jobs_file), stamp_of(&phone_file));
                        if jobs_seen != Some(jobs_now) {
                            if jobs_seen.is_none() || tx.try_send(Msg::JobsChanged).is_ok() { jobs_seen = Some(jobs_now); } else { again = PAUSE; }
                        }
                        let stamp = stamp_of(&timer_file);
                        if seen != Some(stamp) {
                            if tx.try_send(Msg::TimersChanged).is_ok() { seen = Some(stamp); } else { again = PAUSE; }
                        }
                        files.wait(again);
                    }
                });
                while let Some(msg) = rx.next().await {
                    if out.send(msg).await.is_err() { break; }
                }
            })
        });
        // A second hand for timers, the stopwatch and voice mode.
        let busy_clock = extras::clock_needed(&self.timers, discovery_core::util::now_unix()) || self.voice.is_some() || self.notice.is_some() || !self.unsaved.is_empty() || self.answering() || self.pulling.is_some() || self.waiting_for_models() || self.on_phone_page() || (self.sheet == Sheet::Settings && self.tab == Tab::Drop) || (self.tool_page == Some("files") && self.index.as_ref().is_some_and(|s| s.running)) || self.helpers.iter().any(|j| !j.done) || self.tonight.iter().any(|j| j.started > 0);
        let tick = if busy_clock {
            Subscription::run_with("tick", |_| {
                iced::stream::channel(1, move |mut out: iced::futures::channel::mpsc::Sender<Msg>| async move {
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
                })
            })
        } else if !self.tonight.is_empty() {
            // Waiting for the night: a look now and then is enough.
            Subscription::run_with("slow-tick", |_| {
                iced::stream::channel(1, move |mut out: iced::futures::channel::mpsc::Sender<Msg>| async move {
                    use iced::futures::{SinkExt, StreamExt};
                    let (mut tx, mut rx) = iced::futures::channel::mpsc::channel::<()>(1);
                    std::thread::spawn(move || loop {
                        std::thread::sleep(std::time::Duration::from_secs(5));
                        if tx.try_send(()).is_err_and(|e| e.is_disconnected()) {
                            break;
                        }
                    });
                    while rx.next().await.is_some() {
                        let _ = out.send(Msg::Tick).await;
                    }
                })
            })
        } else {
            Subscription::none()
        };
        // The time and the sound of a recording, a few times a second.
        let recording = if self.recording.is_some() {
            Subscription::run_with("recording", |_| {
                iced::stream::channel(1, move |mut out: iced::futures::channel::mpsc::Sender<Msg>| async move {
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
                })
            })
        } else {
            Subscription::none()
        };
        Subscription::batch([win, raise, tick, recording])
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


    /// Browsers tell their buttons' names while Use the computer is on.
    fn let_browsers_tell(&self) {
        if !cfg!(test) {
            let (h, on) = (self.home.clone(), self.prefs.computer);
            std::thread::spawn(move || discovery_core::localai_apps::keep_telling(&h, on));
        }
    }

    /// This chat's helpers and wrap-up, from the jobs list (a small file).
    fn look_at_helpers(&mut self) {
        let id = self.chat.id.clone();
        self.helpers = if id.is_empty() { Vec::new() } else { extras::jobs(&self.home).into_iter().filter(|j| j.parent == id).collect() };
        self.tonight = if id.is_empty() { Vec::new() } else { extras::for_tonight(&self.home, &id) };
        if !self.plan_running {
            self.plan = act::pending(&self.home, &id);
        }
        self.can_undo = undo::fresh(&self.home, &self.chat).map(|b| b.id);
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
        self.in_chat(chat, |c, _| {
            sk::offer_answered(c);
        });
    }

    /// Out of the way while Local AI works on the screen (so it sees the
    /// person's apps, not itself), and back afterwards. Minimized where COSMIC
    /// lets it come back from that (5.158), else closed and opened again; all
    /// that was in it is kept in `self`. A window that was out of sight
    /// before stays so.
    fn step_aside(&mut self, away: bool) -> Task<Msg> {
        if away == self.stepped_aside {
            return Task::none();
        }
        self.stepped_aside = away;
        if !away {
            return if self.was_down { Task::none() } else { self.show_window() };
        }
        self.focused = false;
        self.was_down = self.away || desk::is_down();
        if self.was_down {
            pc::window_is(false);
            return Task::none();
        }
        // The core takes its first look once the window has really gone.
        // COSMIC 1.12 falls over, and every open app with it, when a window
        // with blurred glass moves to or from the panel ("Custom Shaders not
        // initialized"): so the glass goes first, and comes back after.
        if desk::can() {
            return Task::batch([self.glass(false), later(250, Msg::Lower)]);
        }
        self.shut = true;
        self.close_window().chain(Task::done(Msg::WindowGone))
    }

    /// The window in front, whether it was closed, minimized or behind something.
    fn show_window(&mut self) -> Task<Msg> {
        self.was_down = false;
        self.tray = false;
        if std::mem::take(&mut self.away) | std::mem::take(&mut self.shut) {
            self.follow_reply = true;
            return self.open_window();
        }
        if desk::bring_up() {
            pc::window_is(true);
            self.just_opened = true;
            self.focused = true;
            return Task::batch([self.follow_end(), later(900, Msg::Glass)]);
        }
        self.focused = true;
        self.main_window().map(window::gain_focus).unwrap_or_else(Task::none)
    }

    // ------------------------------------------------- the icon in the panel

    /// Its icon comes into the panel by itself once, for those who let it use
    /// the computer. Taken out, it stays out.
    fn first_icon(&mut self) {
        if !self.prefs.computer || self.prefs.panel_icon_added || cfg!(test) || std::env::var_os("DISCOVERY_DEMO_SIZE").is_some() {
            return;
        }
        self.prefs.panel_icon_added = true;
        if ai::save_prefs(&self.home, &self.prefs).is_ok() {
            let _ = panel::icon(&self.home, true);
        }
    }

    /// Something the person did at the icon in the panel (panel.rs).
    fn order(&mut self, o: panel::Order) -> Task<Msg> {
        self.tray_note.clear();
        // While it works on the screen only Stop counts: whatever else is
        // pressed at the icon then may be its own doing.
        let idle = !self.answering() && !self.computer_running && !self.stepped_aside;
        match o {
            panel::Order::Stop => {
                self.tray_ask = None;
                if self.stepped_aside || self.computer_running {
                    pc::stop_now();
                }
                self.update(Msg::Stop)
            }
            panel::Order::Open { chat } => {
                let there = if idle && !self.private_open() && !chat.is_empty() && chat != self.chat.id { self.update(Msg::OpenChat(chat)) } else { Task::none() };
                if self.stepped_aside {
                    return Task::batch([there, self.update(Msg::Raise)]);
                }
                Task::batch([there, self.show_window()])
            }
            _ if !idle => Task::none(),
            _ if self.private_open() => {
                self.tray_note = "A private chat is open in Local AI's window. Close it first, or ask there.".into();
                Task::none()
            }
            panel::Order::Go { chat, yes } => {
                self.tray = self.away;
                self.tray_chat = chat.clone();
                let there = if chat != self.chat.id { self.update(Msg::OpenChat(chat)) } else { Task::none() };
                self.look_at_helpers();
                Task::batch([there, self.update(Msg::Computer(yes))])
            }
            panel::Order::Ask { chat, text } => {
                self.tray = self.away;
                let there = if chat.is_empty() {
                    // A chat with nothing in it yet is new enough.
                    if !self.chat.msgs.is_empty() {
                        self.start_chat("");
                    }
                    Task::none()
                } else if chat != self.chat.id {
                    self.update(Msg::OpenChat(chat))
                } else {
                    Task::none()
                };
                if self.loaded && !self.waiting_for_models() {
                    return Task::batch([there, self.ask_from_panel(text)]);
                }
                self.tray_ask = Some(text);
                there
            }
        }
    }

    /// Send this as if it had been typed in the window. What is typed there
    /// already, and not sent, stays.
    fn ask_from_panel(&mut self, text: String) -> Task<Msg> {
        let typed = std::mem::replace(&mut self.draft, text_editor::Content::with_text(&text));
        let added = std::mem::take(&mut self.pending);
        let t = self.update(Msg::Send);
        if self.busy.is_none() && !self.computer_running && self.computer.is_none() {
            self.tray_note = self.notice.clone().unwrap_or_else(|| "That couldn't be sent. Open Local AI to see why.".into());
        }
        self.draft = typed;
        self.pending = added;
        self.tray_chat = self.chat.id.clone();
        t
    }

    fn private_open(&self) -> bool {
        self.chat.temporary && !self.chat.msgs.is_empty()
    }

    /// Tell the icon in the panel how things stand.
    fn mind_panel(&mut self) {
        let working = self.answering() || self.computer_running || self.tray_ask.is_some();
        // An answer in a chat that isn't open now is what it works on.
        let (chat, status) = self.elsewhere.as_ref().map_or((&self.chat, &self.status), |e| (&e.chat, &e.status));
        let private = chat.temporary;
        let asked = chat.msgs.iter().rev().find(|m| m.user).map(|m| m.text.as_str()).unwrap_or_default();
        let clip = |t: &str, n: usize| if t.chars().count() > n { t.chars().take(n).collect::<String>().trim_end().to_string() + "\u{2026}" } else { t.to_string() };
        let mine = !private && !self.tray_chat.is_empty() && self.tray_chat == self.chat.id;
        // The reports of a job on the screen come after its answer.
        let answer = if working || !mine { String::new() } else {
            let last = self.chat.msgs.iter().rev().take_while(|m| !m.user).find(|m| !m.text.trim().is_empty() || !m.error.is_empty());
            last.map(|m| clip(&if m.text.trim().is_empty() { m.error.clone() } else { panel::plainly(&m.text) }, 1500)).unwrap_or_default()
        };
        let note = if working { "" } else if self.plan.is_some() && !self.plan_running { "It made a plan and waits for your OK in its window." } else if self.offer_computer { "Using the computer is turned off. You can turn it on in the window." } else { &self.tray_note };
        let now = panel::Now {
            pid: std::process::id(),
            chat: if private { String::new() } else { chat.id.clone() },
            asked: if private { "Private chat".into() } else { clip(asked, 160) },
            working,
            screen: self.stepped_aside,
            doing: if !working { String::new() } else if self.stepped_aside { self.doing.clone() } else if status.is_empty() || private { "Writing the answer\u{2026}".into() } else { status.clone() },
            card: self.computer.as_ref().filter(|_| !working && !private).map(|s| panel::Card {
                words: if !s.needs.is_empty() { s.needs.clone() } else if s.paused { s.task.clone() } else if s.to_start { format!("Use your computer for: {}", s.task) } else { s.waiting.as_ref().map(pc::words_to_ok).unwrap_or_default() },
                paused: s.paused,
                needs: !s.needs.is_empty(),
            }),
            answer,
            note: note.to_string(),
        };
        if cfg!(test) { self.told = Some(now) } else { panel::tell(&mut self.told, now) }
    }

    /// A card waits after a job on the screen: a notice as well, in case
    /// something full screen covers the window.
    fn tell_card(&self) {
        if let Some(s) = &self.computer {
            self.tell(if !s.needs.is_empty() { "Local AI waits for you" } else if s.paused { "Local AI paused" } else { "Local AI needs your OK" }, &s.waiting.as_ref().filter(|_| !s.paused).map(pc::words_to_ok).unwrap_or_else(|| if s.needs.is_empty() { s.task.clone() } else { s.needs.clone() }));
        }
    }

    /// Is the question box what words typed now should go to? A sheet or a
    /// menu has the keyboard while it is open; it comes back here after.
    fn typing(&self) -> bool {
        self.sheet == Sheet::None && self.popup == Popup::None && self.chat_menu.is_none() && self.renaming.is_none() && self.editing.is_none()
    }

    /// Look up the meaning search's state off the window's thread (it asks the engine).
    fn look_at_index(&mut self) -> Task<Msg> {
        self.index_looking = true;
        let h = self.home.clone();
        Task::perform(async move { std::thread::spawn(move || discovery_core::localai_index::status(&h)).join().unwrap_or_default() }, Msg::IndexStatus)
    }

    // ------------------------------------------------------------ sheets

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

    // One editor holds the unsaved reply. Keep or cancel it before
    // opening another. A draft that disappeared must not block the rest.
    fn can_edit_reply(&self, id: &str) -> bool {
        self.today_sending.as_deref() != Some(id)
            && !self.today_edit.as_ref().is_some_and(|(open, _)| {
                self.today.open().any(|i| &i.id == open && i.draft.is_some())
            })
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
                    p.code = discovery_core::qr::encode(&l.address).map(|q| (l.address.clone(), cosmic::widget::svg::Handle::from_memory(q.svg().into_bytes())));
                }
            }
            None => p.code = None,
        }
        if !p.state.error.is_empty() || discovery_core::util::now_unix() - p.asked > 60 {
            p.asked = 0;
        }
    }

    // ------------------------------------------------------------ settings parts (5.91)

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
            "fix" => "Finds the cause; each fix waits for your OK".into(),
            "computer" | "terminal" => if p.check_every_step { "Checks with you at every step".into() } else { "Checks with you before what can't be undone".into() },
            "memory" => {
                let n = ai::memory(&self.home).len();
                if n == 0 { "Nothing remembered yet".into() } else { format!("{n} thing{} remembered", if n == 1 { "" } else { "s" }) }
            }
            "time" => {
                let n = self.timers.iter().filter(|t| t.id == "stopwatch" || t.ends > self.now).count();
                if n == 0 { "Nothing running".into() } else { format!("{n} running") }
            }
            "today" => if !self.account.set_up() { "Nothing connected yet".into() } else if self.prefs.checkins { "Checks every three hours".into() } else { "Looks when you ask".into() },
            "skills" => {
                let n = sk::on(&self.home, p).len();
                if n == 0 { "None yet".into() } else { format!("{n} to use") }
            }
            "notes" => {
                let v = discovery_core::localai_obsidian::shared(&self.home);
                if v.is_empty() { "No vault shared yet".into() } else { v.iter().map(|v| v.name.clone()).collect::<Vec<_>>().join(", ") }
            }
            _ => {
                let n = extras::jobs(&self.home).iter().filter(|j| !j.done && j.schedule.is_empty()).count();
                if n == 0 { "Nothing for tonight".into() } else { format!("{n} waiting for tonight") }
            }
        }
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

    fn layout(&mut self, _: &mut iced::advanced::widget::Tree, _: &iced::Renderer,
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

// ---------------------------------------------------------------- small parts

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
    discovery_core::util::let_go(std::process::Command::new("xdg-open").arg(target).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()));
}

/// The question box's keys: Return sends (or carries on a list), Shift + Return
/// starts a new line, and Shift + Insert pastes as well as Ctrl + V, since
/// that is how dictation (Handy) types on Linux.
fn composer_keys(kp: text_editor::KeyPress) -> Option<text_editor::Binding<Msg>> {
    use keyboard::key::Named;
    if !matches!(kp.status, text_editor::Status::Focused { .. }) {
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

/// The same keys for a question that is changed.
fn edit_keys(kp: text_editor::KeyPress) -> Option<text_editor::Binding<Msg>> {
    use text_editor::Binding;
    match composer_keys(kp)? {
        Binding::Custom(Msg::EnterKey) => Some(Binding::Custom(Msg::EditSend)),
        Binding::Sequence(_) => Some(Binding::Paste),
        b => Some(b),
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
    let id = chat.id.clone();
    sound::save_cut_short(home, from, began, &id, &mut |a| {
        notes_to_come(&mut chat, a.clone());
        ai::save_chat(home, &chat).map_err(|e| e.0)
    })
    .ok()?;
    Some(chat)
}

/// The question a recording is asked with, and an answer that Try again writes.
fn notes_to_come(chat: &mut Chat, a: ai::Attachment) {
    chat.msgs.push(Turn { attachments: vec![a], ..Turn::ask(sound::SUM_UP) });
    chat.msgs.push(Turn { user: false, stopped: true, ..Default::default() });
}

async fn pick_files() -> Vec<PathBuf> {
    rfd::AsyncFileDialog::new().set_title("Add files or pictures").set_directory(home()).pick_files().await.map(|v| v.into_iter().map(|f| f.path().to_path_buf()).collect()).unwrap_or_default()
}

async fn pick_one() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title("Choose a tool file").add_filter("Tool file", &["json"]).set_directory(home()).pick_file().await.map(|f| f.path().to_path_buf())
}

/// None: the person didn't pick a place.
async fn save_copy(src: PathBuf) -> Result<Option<String>, String> {
    let name = src.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let docs = home().join("Documents");
    let f = rfd::AsyncFileDialog::new().set_title("Save the file").set_directory(if docs.is_dir() { docs } else { home() }).set_file_name(&name).save_file().await;
    let Some(f) = f else { return Ok(None) };
    // Over itself it would be emptied.
    if f.path().canonicalize().is_ok_and(|to| src.canonicalize().is_ok_and(|s| s == to)) {
        return Ok(Some(f.path().display().to_string()));
    }
    discovery_core::util::copy_over(&src, f.path()).map_err(|e| format!("The file couldn't be saved there ({e})."))?;
    Ok(Some(f.path().display().to_string()))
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
/// A chat that is answered while another one is open.
struct Elsewhere {
    chat: Chat,
    stamp: Option<ai::Stamp>,
    stop: Arc<AtomicBool>,
    status: String,
    /// Deleted meanwhile.
    gone: bool,
}

/// Where a chat's unsent words are kept; one that hasn't begun has no name yet.
fn unsent_key(c: &Chat) -> String {
    if c.msgs.is_empty() { format!("new:{}", c.project) } else { c.id.clone() }
}

const WAIT_FIRST: &str = "Still answering here. Wait for it to finish, or press Stop first.";
const KEEP_EVERY: u64 = 20;
/// Loading a very big model from a slow drive and reading a long chat on a
/// slow computer take minutes without a word. Nothing takes this long.
const GONE_QUIET: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// How long after the last answer a model is kept in memory for the next
/// question, and how often that is said (milliseconds; Ollama's own limit is
/// five minutes).
const STAY_READY: std::time::Duration = std::time::Duration::from_secs(30 * 60);
const STAY_EVERY: u64 = 4 * 60 * 1000;
/// How often it is looked at again whether a download may keep the computer awake.
const AWAKE_AGAIN: std::time::Duration = std::time::Duration::from_secs(60);

/// The answer coming in is drawn again at most this often (20 times a
/// second): smooth to read, and a long answer is not parsed again for every
/// word, which slowed slow computers down more the longer it got.
const REDRAW_EVERY: std::time::Duration = std::time::Duration::from_millis(50);

/// Msg::ShowNewText once REDRAW_EVERY has passed, so the last words before
/// a pause are not left undrawn until the next ones come.
/// A chat couldn't be written down.
fn not_kept(e: &discovery_core::util::Error) -> String {
    let e = e.to_string();
    if ["os error 28", "os error 122"].iter().any(|n| e.contains(n)) {
        "The drive is full, so this chat isn't saved yet. Make room and it saves itself. Keep this window open.".into()
    } else {
        format!("This chat isn't saved yet ({e}). Keep this window open: it is tried again.")
    }
}

/// What is said when a piece of work met something nobody thought of.
const TRIPPED: &str = "Something went wrong inside Local AI, so that stopped. Nothing else was touched; please try again.";

/// The answer's worker: whatever happens in it, the window hears that it ended.
fn answer_or_say(tx: &iced::futures::channel::mpsc::UnboundedSender<Event>, work: impl FnOnce(&mut dyn FnMut(Event))) {
    let done = caught(|| {
        work(&mut |e| {
            let _ = tx.unbounded_send(e);
        })
    });
    if done.is_none() {
        let _ = tx.unbounded_send(Event::Done(Some("Something went wrong inside Local AI while it was answering. Press Try again, or ask in another way.".into())));
    }
}

/// A message for itself, in so many milliseconds.
fn later(ms: u64, msg: Msg) -> Task<Msg> {
    let (tx, rx) = cosmic::iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        let _ = tx.send(msg);
    });
    Task::future(rx).then(|m| m.map(Task::done).unwrap_or_else(|_| Task::none()))
}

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

/// The window's own keys (Escape, Tab and Ctrl + F come from COSMIC).
fn shortcut(key: &keyboard::Key, m: keyboard::Modifiers) -> Option<Msg> {
    match key.as_ref() {
        keyboard::Key::Character("n") if m.command() && m.shift() => Some(Msg::TempChat),
        keyboard::Key::Character("n") if m.command() => Some(Msg::NewChat),
        keyboard::Key::Character("k") if m.command() => Some(Msg::Sheet(Sheet::Search)),
        keyboard::Key::Character(",") if m.command() => Some(Msg::Sheet(Sheet::Settings)),
        keyboard::Key::Character("b") if m.command() => Some(Msg::ToggleSide),
        keyboard::Key::Character("=") | keyboard::Key::Character("+") if m.command() => Some(Msg::TextSize(f32::NAN)),
        keyboard::Key::Character("-") if m.command() => Some(Msg::TextSize(-1.0)),
        keyboard::Key::Character("0") if m.command() => Some(Msg::TextSize(1.0)),
        keyboard::Key::Character("v") if m.command() && !m.shift() => Some(Msg::PasteImage),
        keyboard::Key::Named(keyboard::key::Named::Tab) if !m.control() => Some(Msg::Tabbed),
        keyboard::Key::Named(keyboard::key::Named::ArrowDown) if m.is_empty() => Some(Msg::Walk(true)),
        keyboard::Key::Named(keyboard::key::Named::ArrowUp) if m.is_empty() => Some(Msg::Walk(false)),
        _ => None,
    }
}

fn to(id: &'static str, y: f32) -> Task<Msg> {
    iced::widget::operation::snap_to(Id::new(id), scrollable::RelativeOffset { x: None, y: Some(y) })
}

/// The size to open at, or the one asked for to take a picture of it.
fn first_size() -> Size {
    std::env::var("DISCOVERY_DEMO_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some(Size::new(w.parse().ok()?, h.parse().ok()?)))).unwrap_or(Size::new(1100.0, 760.0))
}
const LEAST: Size = Size::new(360.0, 480.0);

impl App {
    fn main_window(&self) -> Option<window::Id> {
        self.core.main_window_id()
    }

    /// The blur behind the window, where the person's theme has it.
    fn glass(&self, on: bool) -> Task<Msg> {
        let Some(id) = self.main_window().filter(|_| self.core.blur(&cosmic::theme::active(), None)) else { return Task::none() };
        if on { window::enable_blur(id) } else { window::disable_blur(id) }
    }

    fn close_window(&mut self) -> Task<Msg> {
        self.main_window().map(window::close).unwrap_or_else(Task::none)
    }

    /// Open the window again, as it was: COSMIC's own opening is only for the first.
    fn open_window(&mut self) -> Task<Msg> {
        pc::window_is(true);
        (self.away, self.shut) = (false, false);
        self.just_opened = true;
        let (id, open) = window::open(window::Settings {
            size: Size::new(self.width, self.window_height),
            min_size: Some(LEAST),
            exit_on_close_request: false,
            decorations: false,
            transparent: true,
            resize_border: 8,
            platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.to_string(), ..Default::default() },
            ..Default::default()
        });
        self.core.set_main_window_id(Some(id));
        self.focused = true;
        self.opening = Some((self.follow_reply, self.chat_offset));
        open.discard().chain(cosmic::Task::done(Msg::Named))
    }
}

/// Give the keyboard to the box in the part with this name, and take it from
/// every other. (COSMIC's many-line box can't have a name of its own: its
/// right-click menu then shares it, and the two lose their state.)
fn keyboard_in(name: &'static str) -> Task<Msg> {
    use iced::advanced::widget::{operation::Focusable, Operation};
    struct Give {
        to: Id,
        inside: bool,
    }
    impl Operation<Msg> for Give {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
            operate(self);
        }
        fn container(&mut self, id: Option<&Id>, _: iced::Rectangle) {
            self.inside |= id == Some(&self.to);
        }
        fn focusable(&mut self, _: Option<&Id>, _: iced::Rectangle, state: &mut dyn Focusable) {
            if std::mem::take(&mut self.inside) { state.focus() } else { state.unfocus() }
        }
    }
    iced::advanced::widget::operate(Give { to: Id::new(name), inside: false })
}

/// The part the question box is in.
const ASK: &str = "ask";
const EDIT: &str = "edit";

/// How the window is started.
pub struct Flags {
    files: Vec<PathBuf>,
    /// Started from the icon in the panel, for this: no window.
    order: Option<panel::Order>,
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
        let (mut a, t) = App::open(core);
        a.opening = Some((true, 0.0));
        pc::window_is(true);
        let mut all = vec![t.map(cosmic::Action::App)];
        let given = !flags.files.is_empty();
        if given {
            all.push(Task::done(cosmic::Action::App(Msg::Attached(a.attachment_epoch, flags.files))));
        }
        // Plans first: what is said about them is in the chat when it opens.
        let told = cut::cut_off(&a.home, &|_| true, "");
        if !told.is_empty() {
            a.chats = ai::list_chats(&a.home);
        }
        if a.chat.msgs.is_empty() && !given && flags.order.is_none() && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() && std::env::var_os("DISCOVERY_DEMO_CHAT").is_none() {
            let t = match told.into_iter().last() {
                Some(c) => a.update(Msg::OpenChat(c.chat)),
                None => a.pick_up(),
            };
            all.push(t.map(cosmic::Action::App));
        }
        if let Some(id) = a.main_window() {
            all.push(cosmic::ApplicationExt::set_window_title(&mut a, desk::TITLE.into(), id));
        }
        if let Some(o) = flags.order {
            (a.away, a.focused) = (true, false);
            pc::window_is(false);
            // Until the order is read there is nothing to stay for.
            a.tray_ask = Some(String::new());
            all.push(Task::done(cosmic::Action::App(Msg::Order(o))));
        }
        (a, Task::batch(all))
    }

    fn nav_bar_enabled(&self) -> bool {
        true
    }

    fn nav_bar(&self) -> Element<'_, cosmic::Action<Msg>> {
        self.side().map(cosmic::Action::App)
    }

    fn header_start(&self) -> Vec<Element<'_, Msg>> {
        if self.sheet == Sheet::Settings {
            // With the side put away, its way back would be too.
            return if self.core.nav_bar_active() { vec![] } else { vec![icon_btn("go-previous-symbolic", "Back to chats", false, Some(Msg::Sheet(Sheet::None)))] };
        }
        // With the side put away, a new chat is still one press.
        let mut v = if self.core.nav_bar_active() { vec![] } else { vec![icon_btn("list-add-symbolic", "New chat", false, Some(Msg::NewChat))] };
        if !self.narrow() {
            v.extend(self.model_bar());
        }
        v
    }

    fn header_end(&self) -> Vec<Element<'_, Msg>> {
        if self.sheet == Sheet::Settings || self.narrow() { vec![] } else { self.tools_bar() }
    }

    fn context_drawer(&self) -> cosmic::widget::ContextDrawer<'_, Msg> {
        self.drawer()
    }

    fn dialog(&self) -> Option<Element<'_, Msg>> {
        self.dialog_view()
    }

    fn on_escape(&mut self) -> cosmic::app::Task<Msg> {
        cosmic::Application::update(self, Msg::Escape)
    }

    fn on_search(&mut self) -> cosmic::app::Task<Msg> {
        cosmic::Application::update(self, Msg::Sheet(Sheet::Search))
    }

    fn on_window_resize(&mut self, id: window::Id, width: f32, height: f32) {
        if self.main_window() == Some(id) {
            let _ = self.update_app(Msg::Resized(Size::new(width, height)));
            self.place_beside();
        }
    }

    /// The window's own close button: something may still be going.
    fn on_app_exit(&mut self) -> Option<Msg> {
        Some(Msg::CloseRequested)
    }

    fn subscription(&self) -> Subscription<Msg> {
        self.subscriptions()
    }

    fn update(&mut self, msg: Msg) -> cosmic::app::Task<Msg> {
        if matches!(msg, Msg::Named) {
            return match self.main_window() {
                Some(id) => cosmic::ApplicationExt::set_window_title(self, desk::TITLE.into(), id),
                None => Task::none(),
            };
        }
        let before = (self.sheet == Sheet::Settings, self.beside());
        let typed = self.typing();
        // Leaving a project by way of another chat or page keeps what was
        // typed for it. (Not when it is being deleted.)
        if matches!(self.sheet, Sheet::Project(_)) && matches!(msg, Msg::OpenChat(_) | Msg::OpenProject(_) | Msg::NewChat | Msg::TempChat | Msg::NewProject | Msg::OpenSettingsAt(_) | Msg::CloseRequested | Msg::ProjExport | Msg::Send) && !self.keep_project() {
            return Task::none();
        }
        let mut task = self.step(msg);
        if typed != self.typing() {
            // Something came in front of the question box, or went. What came
            // in front may ask for the keyboard itself, so this goes first.
            let first = keyboard_in(if typed { "" } else { ASK });
            task = Task::batch([first, task]);
        }
        let mut task = task.map(cosmic::Action::App);
        let now = (self.sheet == Sheet::Settings, self.beside());
        if before != now && !now.0 {
            // The chat is drawn anew after Settings, and when something opens
            // or closes beside it: back to its place.
            self.opening = Some((self.follow_reply, self.chat_offset));
        }
        if before.1 && !now.1 && self.typing() {
            // Once more when what was beside it has slid away: only then is
            // the question box drawn anew.
            let slid = Task::perform(async { std::thread::sleep(std::time::Duration::from_millis(350)) }, |_| cosmic::Action::App(Msg::Keyboard));
            task = Task::batch([task, slid]);
        }
        self.place_beside();
        if self.core.show_context() != self.beside() {
            self.core.set_show_context(self.beside());
        }
        task
    }

    fn view(&self) -> Element<'_, Msg> {
        // The list of chats isn't told when the pointer leaves it for the page.
        mouse_area(self.page()).on_enter(Msg::HoverChat(None)).into()
    }

    /// A window on its way out, already replaced by another.
    fn view_window(&self, _: window::Id) -> Element<'_, Msg> {
        Space::new().into()
    }
}

pub fn run(args: &[String]) -> iced::Result {
    // `--order`: the icon in the panel left word what to do.
    let ordered = args.first().is_some_and(|a| a == "--order");
    let files = given(args);
    // One window: starting it again (the dock, the shortcut) brings it forward with a new chat.
    let lock = runtime_dir().join("discovery-local-ai.lock");
    match discovery_core::util::Lock::take(&lock) {
        Ok(l) => {
            let _ = std::fs::remove_file(raise_file());
            std::mem::forget(l);
        }
        Err(_) => {
            // The Local AI that runs already reads an order by itself.
            if !ordered {
                call_up(&files);
            }
            return Ok(());
        }
    }
    let order = if ordered { panel::take_order() } else { None };
    if ordered && order.is_none() {
        return Ok(());
    }
    // It can finish an answer or a download with its window closed.
    let settings = cosmic::app::Settings::default()
        .size(first_size())
        .size_limits(iced::Limits::NONE.min_width(LEAST.width).min_height(LEAST.height))
        .exit_on_close(false)
        .no_main_window(order.is_some());
    cosmic::app::run::<App>(settings, Flags { files, order })
}

