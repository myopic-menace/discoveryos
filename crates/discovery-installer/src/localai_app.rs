//! The Local AI window (build 5.83): one screen like Claude's. Chats and
//! projects down the side, the model and effort at the top, the chat in the
//! middle and a box to write in at the bottom. Settings, a project's
//! instructions and files, search and downloading models open as sheets on
//! top. All the work (models, tools, saving) is in discovery_core::localai.

use crate::gc_art::{Icon, IconArt};
use crate::style::{self, alpha, AQUA, BODY, BOLD, CARD, DIVIDER, EDGE, FAINT, GREEN, MUTED, NAVY, RAISED, RED, TEAL, TEXT, TEXT2, VOID, AMBER, PERI, VIOLET, ROSE};
use discovery_core::localai::{self as ai, Chat, ChatInfo, Event, Model, Msg as Turn, Prefs, Project};
use iced::widget::{button, column, container, markdown, mouse_area, opaque, pick_list, rich_text, row, scrollable, stack, text, text_editor, text_input, toggler, Canvas, Column, Row, Space};
use iced::{border, keyboard, window, Alignment, Background, Border, Color, Element, Font, Length, Padding, Shadow, Size, Subscription, Task, Theme};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const APP_ID: &str = "org.discoveryos.LocalAI";
const NARROW: f32 = 760.0;
const DOTS: [Color; 6] = [GREEN, AQUA, AMBER, PERI, VIOLET, ROSE];
const EFFORTS: [&str; 3] = ["Quick", "Normal", "Think hard"];

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

#[derive(Debug, Clone, PartialEq)]
pub enum Sheet {
    None,
    Search,
    Settings,
    Project(String),
    Models,
    Tools,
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
    Loaded(Vec<Model>),
    Resized(Size),
    ToggleSide,
    NewChat,
    TempChat,
    OpenChat(String),
    OpenProject(String),
    NewProject,
    PinChat,
    DeleteChat,
    ExportChat,
    Exported(Option<String>),
    PickModel(Pick),
    PickEffort(&'static str),
    Draft(text_editor::Action),
    Send,
    Stop,
    Engine(Event),
    Retry,
    Continue,
    EditStart(usize),
    EditText(String),
    EditSend,
    EditCancel,
    CopyText(String, usize),
    Copied,
    ThinkToggle(usize),
    Link(markdown::Url),
    OpenFile(String),
    SaveFileAs(String),
    Saved(Option<String>),
    Attach,
    Attached(Vec<PathBuf>),
    Dropped(PathBuf),
    Unattach(usize),
    Sheet(Sheet),
    SearchText(String),
    // Settings
    PrefAbout(String),
    PrefDefault(Pick),
    PrefKeep(u32),
    PrefOffline(bool),
    Forget(usize),
    ToolUrl(String),
    ToolName(String),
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
    ProjFiles(Vec<PathBuf>),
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
}

#[derive(Debug, Clone)]
pub enum PullEvent {
    Progress(u64, u64),
    Done(Option<String>),
}

pub struct App {
    home: PathBuf,
    prefs: Prefs,
    models: Vec<Model>,
    loaded: bool,
    room: u64,
    run_room: u64,
    chats: Vec<ChatInfo>,
    projects: Vec<Project>,
    chat: Chat,
    /// The project whose page shows while its new chat is empty.
    in_project: Option<String>,
    draft: text_editor::Content,
    pending: Vec<ai::Attachment>,
    busy: Option<Arc<AtomicBool>>,
    cut_short: bool,
    md: Vec<Vec<markdown::Item>>,
    think_open: HashSet<usize>,
    editing: Option<(usize, String)>,
    sheet: Sheet,
    search: String,
    found: Vec<(ChatInfo, String)>,
    side_open: bool,
    width: f32,
    copied: Option<usize>,
    notice: Option<String>,
    proj_name: String,
    proj_text: text_editor::Content,
    tool_url: String,
    tool_name: String,
    pull_name: String,
    pulling: Option<(String, u64, u64, Arc<AtomicBool>)>,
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
            home: h,
            prefs,
            models: Vec::new(),
            loaded: false,
            room: 0,
            run_room: 0,
            in_project: None,
            draft: text_editor::Content::new(),
            pending: Vec::new(),
            busy: None,
            cut_short: false,
            md: Vec::new(),
            think_open: HashSet::new(),
            editing: None,
            sheet: Sheet::None,
            search: String::new(),
            found: Vec::new(),
            side_open: true,
            width: 1100.0,
            copied: None,
            notice: None,
            proj_name: String::new(),
            proj_text: text_editor::Content::new(),
            tool_url: String::new(),
            tool_name: String::new(),
            pull_name: String::new(),
            pulling: None,
        };
        a.chat.temporary = false;
        // Super + Shift + A opens Local AI from anywhere: added once, the first time it opens.
        if !a.prefs.shortcut_added && !cfg!(test) && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() {
            if discovery_core::setup::add_shortcut(&a.home, &["Super", "Shift"], "a", "local-ai").is_ok() {
                a.prefs.shortcut_added = true;
                let _ = ai::save_prefs(&a.home, &a.prefs);
            }
        }
        // The offline library's small server, so it is ready by the first question.
        let _ = std::process::Command::new("systemctl").args(["--user", "--no-block", "start", "discovery-ai-library.service"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
        // DISCOVERY_DEMO_* open a chat or a sheet straight away, to look at it.
        let mut t = Task::batch([Self::load_models(), window::get_oldest().and_then(window::get_size).map(Msg::Resized)]);
        {
            if let Ok(id) = std::env::var("DISCOVERY_DEMO_CHAT") {
                t = Task::batch([t, Task::done(Msg::OpenChat(id))]);
            }
            match std::env::var("DISCOVERY_DEMO_SHEET").as_deref() {
                Ok("settings") => t = Task::batch([t, Task::done(Msg::Sheet(Sheet::Settings))]),
                Ok("models") => t = Task::batch([t, Task::done(Msg::Sheet(Sheet::Models))]),
                Ok("tools") => t = Task::batch([t, Task::done(Msg::Sheet(Sheet::Tools))]),
                _ => {}
            }
        }
        (a, t)
    }

    fn load_models() -> Task<Msg> {
        let h = home();
        Task::perform(
            async move {
                std::thread::spawn(move || {
                    let p = ai::load_prefs(&h);
                    ai::models(&h, &p)
                })
                .join()
                .unwrap_or_default()
            },
            Msg::Loaded,
        )
    }

    fn model(&self) -> Option<&Model> {
        self.models.iter().find(|m| m.id == self.chat.model).or_else(|| self.models.first())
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

    pub fn scale(&self) -> f64 {
        self.prefs.text_scale as f64
    }

    /// Leaving a private chat: its dropped files and made files go too.
    fn leave_private(&mut self) {
        if self.chat.temporary {
            let _ = std::fs::remove_dir_all(ai::attachments_dir(&self.home, &self.chat.id));
            let _ = std::fs::remove_dir_all(ai::outputs_dir(&self.home, &self.chat.id));
        }
    }

    fn narrow(&self) -> bool {
        self.width < NARROW
    }

    fn reparse(&mut self) {
        self.md = self.chat.msgs.iter().map(|m| if m.user { Vec::new() } else { markdown::parse(&m.text).collect() }).collect();
    }

    fn reparse_last(&mut self) {
        let n = self.chat.msgs.len();
        if self.md.len() != n {
            return self.reparse();
        }
        if let Some(m) = self.chat.msgs.last() {
            self.md[n - 1] = if m.user { Vec::new() } else { markdown::parse(&m.text).collect() };
        }
    }

    fn refresh_lists(&mut self) {
        self.chats = ai::list_chats(&self.home);
        self.projects = ai::list_projects(&self.home);
    }

    fn start_chat(&mut self, project: &str) {
        self.leave_private();
        let model = self.new_chat_model();
        self.chat = Chat::new(project, &model, self.prefs.default_effort);
        self.in_project = (!project.is_empty()).then(|| project.to_string());
        self.md.clear();
        self.think_open.clear();
        self.editing = None;
        self.cut_short = false;
        self.pending.clear();
    }

    /// Send the chat to the model; the answer streams into a new message.
    fn ask(&mut self, carry_on: bool) -> Task<Msg> {
        let picked = if self.auto() {
            let q = self.chat.msgs.iter().rev().find(|m| m.user);
            let text = q.map(|m| m.text.clone()).unwrap_or_default();
            let pics = q.map(|m| m.attachments.iter().any(|a| a.image)).unwrap_or(false);
            ai::auto_pick(&self.models, &text, self.chat.effort, pics, self.run_room)
        } else {
            self.model().cloned()
        };
        let Some(model) = picked else {
            self.notice = Some("There's no model yet. Open Settings \u{203a} Models to download one.".into());
            return Task::none();
        };
        if !self.auto() {
            self.chat.model = model.id.clone();
        }
        if self.chat.title.is_empty() {
            if let Some(q) = self.chat.msgs.iter().find(|m| m.user) {
                self.chat.title = ai::title_for(&q.text);
            }
        }
        if !carry_on {
            let by = if self.auto() { format!("Auto \u{00b7} {}", model.label()) } else { model.label() };
            self.chat.msgs.push(Turn { user: false, by, ..Default::default() });
        }
        self.cut_short = false;
        self.notice = None;
        self.reparse();
        let stop = Arc::new(AtomicBool::new(false));
        self.busy = Some(stop.clone());
        let mut chat = self.chat.clone();
        // The engine sees the chat up to the question (and the partial answer when carrying on).
        if !carry_on {
            chat.msgs.pop();
        }
        let req = ai::Request { home: self.home.clone(), chat, model, carry_on };
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            ai::run(&req, &stop, &mut |e| {
                let _ = tx.unbounded_send(e);
            });
        });
        Task::run(rx, Msg::Engine)
    }

    fn save(&mut self) {
        self.chat.updated = discovery_core::util::now_unix();
        let _ = ai::save_chat(&self.home, &self.chat);
        self.refresh_lists();
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Loaded(m) => {
                self.models = m;
                self.loaded = true;
                self.room = ai::model_room();
                self.run_room = ai::run_room();
                if self.chat.msgs.is_empty() || self.chat.model.is_empty() || (!self.auto() && !self.models.iter().any(|x| x.id == self.chat.model)) {
                    self.chat.model = self.new_chat_model();
                }
            }
            Msg::Resized(s) => {
                let was = self.narrow();
                self.width = s.width;
                if self.narrow() != was {
                    self.side_open = !self.narrow();
                }
            }
            Msg::ToggleSide => self.side_open = !self.side_open,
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
                    self.leave_private();
                    self.chat = c;
                    self.in_project = None;
                    self.editing = None;
                    self.cut_short = false;
                    self.think_open.clear();
                    self.reparse();
                    self.sheet = Sheet::None;
                    if self.narrow() {
                        self.side_open = false;
                    }
                    return scrollable::snap_to(scrollable::Id::new("chat"), scrollable::RelativeOffset::END);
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
            Msg::PinChat => {
                self.chat.pinned = !self.chat.pinned;
                if !self.chat.msgs.is_empty() {
                    let _ = ai::save_chat(&self.home, &self.chat);
                    self.refresh_lists();
                }
            }
            Msg::DeleteChat => {
                if self.busy.is_none() {
                    ai::delete_chat(&self.home, &self.chat.id);
                    let p = self.chat.project.clone();
                    self.refresh_lists();
                    self.start_chat(&p);
                }
            }
            Msg::ExportChat => {
                let md = ai::chat_markdown(&self.chat);
                let name = format!("{}.md", discovery_core::localai_tools::safe_name(&format!("{}.x", if self.chat.title.is_empty() { "Chat" } else { &self.chat.title })).trim_end_matches(".x"));
                return Task::perform(save_text(name, md), Msg::Exported);
            }
            Msg::Exported(r) | Msg::Saved(r) => {
                if let Some(p) = r {
                    self.notice = Some(format!("Saved to {p}"));
                }
            }
            Msg::PickModel(p) => {
                self.chat.model = p.id;
                if !self.chat.msgs.is_empty() {
                    self.save();
                }
            }
            Msg::PickEffort(e) => {
                self.chat.effort = EFFORTS.iter().position(|x| *x == e).unwrap_or(1) as u8;
            }
            Msg::Draft(a) => {
                self.draft.perform(a);
            }
            Msg::Send => {
                let q = self.draft.text().trim().to_string();
                if (q.is_empty() && self.pending.is_empty()) || self.busy.is_some() {
                    return Task::none();
                }
                self.draft = text_editor::Content::new();
                let attachments = std::mem::take(&mut self.pending);
                self.chat.msgs.push(Turn { user: true, text: q, attachments, ..Default::default() });
                self.in_project = None;
                let t = self.ask(false);
                return Task::batch([t, scrollable::snap_to(scrollable::Id::new("chat"), scrollable::RelativeOffset::END)]);
            }
            Msg::Stop => {
                if let Some(s) = &self.busy {
                    s.store(true, Ordering::Relaxed);
                }
            }
            Msg::Engine(e) => {
                let last = self.chat.msgs.len().saturating_sub(1);
                match e {
                    Event::Text(t) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.text.push_str(&t);
                        }
                        self.reparse_last();
                        return scrollable::snap_to(scrollable::Id::new("chat"), scrollable::RelativeOffset::END);
                    }
                    Event::Thinking(t) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.thinking.push_str(&t);
                        }
                    }
                    Event::Tool(n) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.tools.push(n);
                        }
                    }
                    Event::File(f) => {
                        if let Some(m) = self.chat.msgs.last_mut() {
                            m.files.push(f);
                        }
                    }
                    Event::CutShort => self.cut_short = true,
                    Event::Summary(s, upto) => {
                        self.chat.summary = s;
                        self.chat.summary_upto = upto;
                    }
                    Event::Done(err) => {
                        let stopped = self.busy.as_ref().map(|s| s.load(Ordering::Relaxed)).unwrap_or(false);
                        self.busy = None;
                        if let Some(m) = self.chat.msgs.get_mut(last) {
                            m.text = m.text.trim_end().to_string();
                            m.stopped = stopped;
                            if let Some(e) = err {
                                m.error = e;
                            }
                        }
                        self.reparse();
                        self.save();
                        if self.prefs.read_aloud {
                            // Speech out arrives in part 2.
                        }
                    }
                }
            }
            Msg::Retry => {
                if self.busy.is_none() && self.chat.msgs.last().map(|m| !m.user).unwrap_or(false) {
                    self.chat.msgs.pop();
                    return self.ask(false);
                }
            }
            Msg::Continue => {
                if self.busy.is_none() {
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
                if let Some((i, t)) = self.editing.take() {
                    if self.busy.is_none() && i < self.chat.msgs.len() && !t.trim().is_empty() {
                        self.chat.msgs.truncate(i + 1);
                        self.chat.msgs[i].text = t.trim().to_string();
                        if self.chat.summary_upto > i {
                            self.chat.summary.clear();
                            self.chat.summary_upto = 0;
                        }
                        return self.ask(false);
                    }
                }
            }
            Msg::CopyText(t, i) => {
                self.copied = Some(i);
                return Task::batch([iced::clipboard::write(t), Task::perform(async { std::thread::sleep(std::time::Duration::from_millis(1500)) }, |_| Msg::Copied)]);
            }
            Msg::Copied => self.copied = None,
            Msg::ThinkToggle(i) => {
                if !self.think_open.remove(&i) {
                    self.think_open.insert(i);
                }
            }
            Msg::Link(u) => open(u.as_str()),
            Msg::OpenFile(f) => open(&f),
            Msg::SaveFileAs(f) => return Task::perform(save_copy(PathBuf::from(f)), Msg::Saved),
            Msg::Attach => return Task::perform(pick_files(), Msg::Attached),
            Msg::Attached(files) => {
                for f in files {
                    match ai::attach(&self.home, &self.chat.id, &f) {
                        Ok(a) => self.pending.push(a),
                        Err(e) => self.notice = Some(e.0),
                    }
                }
            }
            Msg::Dropped(f) => return self.update(Msg::Attached(vec![f])),
            Msg::Unattach(i) => {
                if i < self.pending.len() {
                    let a = self.pending.remove(i);
                    let _ = std::fs::remove_file(a.path);
                }
            }
            Msg::Sheet(s) => {
                if let Sheet::Project(id) = &s {
                    if let Some(p) = self.projects.iter().find(|p| &p.id == id) {
                        self.proj_name = p.name.clone();
                        self.proj_text = text_editor::Content::with_text(&p.instructions);
                    }
                }
                if s == Sheet::Search {
                    self.found = ai::search(&self.home, &self.search);
                }
                if s == Sheet::None {
                    self.notice = None;
                }
                self.sheet = s;
                if self.narrow() {
                    self.side_open = false;
                }
                if self.sheet == Sheet::Search {
                    return text_input::focus(text_input::Id::new("search"));
                }
            }
            Msg::SearchText(t) => {
                self.search = t;
                self.found = ai::search(&self.home, &self.search);
            }
            Msg::PrefAbout(t) => {
                self.prefs.about = t;
                let _ = ai::save_prefs(&self.home, &self.prefs);
            }
            Msg::PrefDefault(p) => {
                self.prefs.default_model = p.id;
                let _ = ai::save_prefs(&self.home, &self.prefs);
            }
            Msg::PrefKeep(d) => {
                self.prefs.keep_days = d;
                let _ = ai::save_prefs(&self.home, &self.prefs);
            }
            Msg::PrefOffline(on) => {
                self.prefs.offline = on;
                let _ = ai::save_prefs(&self.home, &self.prefs);
                return Self::load_models();
            }
            Msg::Forget(i) => {
                let mut m = ai::memory(&self.home);
                if i < m.len() {
                    m.remove(i);
                    let _ = ai::save_memory(&self.home, &m);
                }
            }
            Msg::ToolUrl(t) => self.tool_url = t,
            Msg::ToolName(t) => self.tool_name = t,
            Msg::AddServer => {
                let url = self.tool_url.trim().to_string();
                if url.starts_with("http://") || url.starts_with("https://") {
                    let name = if self.tool_name.trim().is_empty() { url.split("://").nth(1).unwrap_or("tool").split(['/', ':']).next().unwrap_or("tool").to_string() } else { self.tool_name.trim().to_string() };
                    self.prefs.extra_tools.push(ai::ExtraTool { name, kind: "server".into(), url, token: String::new() });
                    let _ = ai::save_prefs(&self.home, &self.prefs);
                    self.tool_url.clear();
                    self.tool_name.clear();
                } else {
                    self.notice = Some("A tool's address starts with http:// or https://".into());
                }
            }
            Msg::AddToolFile => return Task::perform(pick_one(), Msg::ToolFile),
            Msg::ToolFile(Some(p)) => {
                let dir = ai::data_dir(&self.home).join("tools");
                let _ = std::fs::create_dir_all(&dir);
                let dst = dir.join(p.file_name().unwrap_or_default());
                if std::fs::copy(&p, &dst).is_ok() {
                    let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "tool".into());
                    self.prefs.extra_tools.push(ai::ExtraTool { name, kind: "file".into(), url: dst.display().to_string(), token: String::new() });
                    let _ = ai::save_prefs(&self.home, &self.prefs);
                }
            }
            Msg::ToolFile(None) => {}
            Msg::RemoveTool(i) => {
                if i < self.prefs.extra_tools.len() {
                    self.prefs.extra_tools.remove(i);
                    let _ = ai::save_prefs(&self.home, &self.prefs);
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
                        let _ = ai::save_project(&self.home, &p);
                        self.refresh_lists();
                    }
                }
                self.sheet = Sheet::None;
            }
            Msg::ProjAddFile => return Task::perform(pick_files(), Msg::ProjFiles),
            Msg::ProjFiles(files) => {
                if let Sheet::Project(id) = &self.sheet {
                    for f in files {
                        if let Err(e) = ai::add_project_file(&self.home, id, &f) {
                            self.notice = Some(e.0);
                        }
                    }
                }
            }
            Msg::ProjRemoveFile(n) => {
                if let Sheet::Project(id) = &self.sheet {
                    ai::remove_project_file(&self.home, id, &n);
                }
            }
            Msg::ProjDelete => {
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
                        return Task::perform(export_project(self.home.clone(), p), Msg::Exported);
                    }
                }
            }
            Msg::PullName(t) => self.pull_name = t,
            Msg::Pull(id) => {
                if self.pulling.is_some() {
                    return Task::none();
                }
                let id = id.trim().to_string();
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
                self.pulling = None;
                self.pull_name.clear();
                if let (Some(e), false) = (err, stopped) {
                    self.notice = Some(e);
                }
                return Self::load_models();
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
                return Self::load_models();
            }
            Msg::Raise => {
                let _ = std::fs::remove_file(raise_file());
                if self.busy.is_none() && !self.chat.msgs.is_empty() {
                    self.start_chat("");
                }
                return window::get_oldest().and_then(window::gain_focus);
            }
            Msg::TextSize(z) => {
                // NAN: a step bigger; -1: a step smaller (from the keys); else that size.
                let z = if z.is_nan() { self.prefs.text_scale + 0.1 } else if z < 0.0 { self.prefs.text_scale - 0.1 } else { z };
                self.prefs.text_scale = (z.clamp(0.8, 1.6) * 10.0).round() / 10.0;
                let _ = ai::save_prefs(&self.home, &self.prefs);
            }
        }
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        let win = iced::event::listen_with(|e, _, _| match e {
            iced::Event::Window(window::Event::Resized(s)) => Some(Msg::Resized(s)),
            iced::Event::Window(window::Event::FileDropped(p)) => Some(Msg::Dropped(p)),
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
            keyboard::Key::Named(keyboard::key::Named::Escape) => Some(Msg::Sheet(Sheet::None)),
            _ => None,
        });
        // A second start of Local AI only leaves this file and quits; this window answers it.
        let raise = Subscription::run_with_id(
            "raise",
            iced::stream::channel(1, move |mut out| async move {
                use iced::futures::{SinkExt, StreamExt};
                let (mut tx, mut rx) = iced::futures::channel::mpsc::channel::<()>(1);
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_millis(600));
                    if raise_file().exists() {
                        match tx.try_send(()) {
                            Err(e) if e.is_disconnected() => break,
                            _ => {}
                        }
                    }
                });
                while rx.next().await.is_some() {
                    let _ = out.send(Msg::Raise).await;
                }
            }),
        );
        Subscription::batch([win, keys, raise])
    }

    // ------------------------------------------------------------ the window

    pub fn view(&self) -> Element<'_, Msg> {
        let main = self.main_view();
        let body: Element<Msg> = if self.side_open && !self.narrow() {
            row![self.side_view(), main].into()
        } else {
            main
        };
        let mut layers = stack![container(body).width(Length::Fill).height(Length::Fill).style(|_: &Theme| container::Style { background: Some(NAVY.into()), ..Default::default() })];
        if self.side_open && self.narrow() {
            layers = layers.push(opaque(mouse_area(container(Space::new(Length::Fill, Length::Fill)).style(|_: &Theme| container::Style { background: Some(alpha(VOID, 0.6).into()), ..Default::default() })).on_press(Msg::ToggleSide)));
            layers = layers.push(row![self.side_view(), Space::with_width(Length::Fill)]);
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
        c = c.push(row![ic(Icon::Ai, 22.0, AQUA), text("Local AI").font(BOLD).size(17), Space::with_width(Length::Fill), icon_btn(Icon::Close, Msg::ToggleSide, false)].spacing(10).align_y(Alignment::Center).padding([4, 6]));
        c = c.push(Space::with_height(8));
        c = c.push(side_btn(Icon::Plus, "New chat", false, Msg::NewChat));
        c = c.push(side_btn(Icon::Shield, "Private chat", self.chat.temporary, Msg::TempChat));
        c = c.push(side_btn(Icon::Search, "Search chats", false, Msg::Sheet(Sheet::Search)));
        c = c.push(label("Projects"));
        for p in &self.projects {
            let on = self.in_project.as_deref() == Some(p.id.as_str()) || (self.chat.project == p.id && !self.chat.msgs.is_empty());
            let dot = container(Space::new(10, 10)).style(tile(DOTS[p.color as usize % 6], 3.0));
            c = c.push(button(row![dot, text(p.name.clone()).size(14.5)].spacing(12).align_y(Alignment::Center)).width(Length::Fill).padding([10, 10]).style(side_style(on)).on_press(Msg::OpenProject(p.id.clone())));
        }
        c = c.push(side_btn(Icon::Folder, "New project", false, Msg::NewProject));
        c = c.push(label("Chats"));
        let mut list = Column::new().spacing(2);
        for ch in self.chats.iter().take(200) {
            let on = ch.id == self.chat.id;
            let mut r = Row::new().spacing(8).align_y(Alignment::Center);
            if ch.pinned {
                r = r.push(ic(Icon::Pin, 13.0, MUTED));
            }
            r = r.push(text(if ch.title.is_empty() { "Chat".to_string() } else { ch.title.clone() }).size(14).color(if on { TEXT } else { TEXT2 }).wrapping(text::Wrapping::None));
            list = list.push(button(r).width(Length::Fill).padding([9, 10]).style(side_style(on)).on_press(Msg::OpenChat(ch.id.clone())));
        }
        if self.chats.is_empty() {
            list = list.push(text("Your chats will be here.").size(13.5).color(MUTED));
        }
        let lower = column![scrollable(list).height(Length::Fill), side_btn(Icon::Settings, "Settings", false, Msg::Sheet(Sheet::Settings))].spacing(4);
        container(column![c, container(lower).padding([0, 12]).height(Length::Fill)].height(Length::Fill))
            .width(272)
            .height(Length::Fill)
            .style(|_: &Theme| container::Style { background: Some(Color::from_rgb8(0x12, 0x1A, 0x2C).into()), border: Border { color: alpha(DIVIDER, 0.7), width: 1.0, radius: 0.0.into() }, ..Default::default() })
            .into()
    }

    fn top_bar(&self) -> Element<'_, Msg> {
        let mut r = Row::new().spacing(8).align_y(Alignment::Center).padding([10, 14]);
        if !self.side_open || self.narrow() {
            r = r.push(icon_btn(Icon::Menu, Msg::ToggleSide, false));
        }
        let mut picks: Vec<Pick> = self.models.iter().map(|m| Pick { id: m.id.clone(), label: m.label() }).collect();
        if self.models.iter().filter(|m| !m.online).count() >= 2 {
            picks.insert(0, Pick { id: "auto".into(), label: "Auto".into() });
        }
        let cur = if self.auto() { picks.first().cloned() } else { self.model().map(|m| Pick { id: m.id.clone(), label: m.label() }) };
        if picks.is_empty() {
            r = r.push(text(if self.loaded { "No models yet" } else { "Looking for models\u{2026}" }).size(14.5).color(MUTED));
        } else {
            r = r.push(pick_list(picks, cur, Msg::PickModel).padding([8, 12]).text_size(14.5).style(pill_select).menu_style(style::dropdown));
        }
        if self.auto() || self.model().map(|m| m.think).unwrap_or(false) {
            r = r.push(pick_list(EFFORTS.to_vec(), Some(EFFORTS[self.chat.effort.min(2) as usize]), Msg::PickEffort).padding([8, 12]).text_size(14.5).style(pill_select).menu_style(style::dropdown));
        }
        r = r.push(Space::with_width(Length::Fill));
        // Online or not, at a glance.
        let online = !self.auto() && self.model().map(|m| m.online).unwrap_or(false);
        let (words, color) = if online { ("Online", AMBER) } else { ("On this computer", GREEN) };
        let dot = container(Space::new(8, 8)).style(tile(color, 4.0));
        if self.narrow() {
            // Just the dot when space is short: green here, amber online.
            r = r.push(container(dot).padding([5, 4]));
        } else {
            r = r.push(container(row![dot, text(words).size(13).color(TEXT2)].spacing(7).align_y(Alignment::Center)).padding([5, 10]).style(|_: &Theme| container::Style { background: Some(FAINT.into()), border: border::rounded(999), ..Default::default() }));
        }
        if self.chat.temporary {
            r = r.push(text("Private").size(13).color(AMBER));
        } else if !self.chat.msgs.is_empty() {
            if !self.narrow() {
                r = r.push(icon_btn(Icon::Pin, Msg::PinChat, self.chat.pinned));
                r = r.push(icon_btn(Icon::Download, Msg::ExportChat, false));
            }
            r = r.push(icon_btn(Icon::Trash, Msg::DeleteChat, false));
        }
        r.into()
    }

    fn main_view(&self) -> Element<'_, Msg> {
        let mut c = Column::new().width(Length::Fill).height(Length::Fill);
        c = c.push(self.top_bar());
        c = c.push(container(Space::new(Length::Fill, 1)).style(|_: &Theme| container::Style { background: Some(alpha(DIVIDER, 0.6).into()), ..Default::default() }));
        let body: Element<Msg> = if self.chat.msgs.is_empty() { self.empty_view() } else { self.messages_view() };
        c = c.push(container(body).height(Length::Fill));
        if let Some(n) = &self.notice {
            c = c.push(container(row![text(n.clone()).size(14).color(AMBER), Space::with_width(Length::Fill), icon_btn(Icon::Close, Msg::Sheet(Sheet::None), false)].align_y(Alignment::Center)).padding([4, 18]));
        }
        c = c.push(self.composer());
        c.into()
    }

    fn empty_view(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(10).align_x(Alignment::Center).max_width(560);
        if let Some(p) = self.in_project.as_ref().and_then(|id| self.projects.iter().find(|p| &p.id == id)) {
            c = c.push(container(Space::new(16, 16)).style(tile(DOTS[p.color as usize % 6], 4.0)));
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
        for (i, m) in self.chat.msgs.iter().enumerate() {
            if m.user {
                c = c.push(self.user_view(i, m));
            } else {
                c = c.push(self.answer_view(i, m, i + 1 == n));
            }
        }
        scrollable(container(c).width(Length::Fill).center_x(Length::Fill)).id(scrollable::Id::new("chat")).height(Length::Fill).into()
    }

    fn user_view<'a>(&'a self, i: usize, m: &'a Turn) -> Element<'a, Msg> {
        if let Some((e, t)) = &self.editing {
            if *e == i {
                return column![
                    text_input("Your message", t).on_input(Msg::EditText).on_submit(Msg::EditSend).padding(12).size(15.5).style(style::input),
                    row![Space::with_width(Length::Fill), small_btn("Cancel", Msg::EditCancel), button(text("Send").font(BOLD).size(14)).padding([8, 16]).style(style::primary).on_press(Msg::EditSend)].spacing(8)
                ]
                .spacing(8)
                .into();
            }
        }
        let mut b = Column::new().spacing(8);
        for a in &m.attachments {
            b = b.push(row![ic(if a.image { Icon::Palette } else { Icon::File }, 16.0, AQUA), text(a.name.clone()).size(13.5).color(TEXT2)].spacing(8).align_y(Alignment::Center));
        }
        if !m.text.is_empty() {
            b = b.push(text(m.text.clone()).size(15.5));
        }
        let bubble = container(b).padding([10, 14]).max_width(560).style(|_: &Theme| container::Style { background: Some(CARD.into()), border: Border { radius: border::Radius { top_left: 16.0, top_right: 16.0, bottom_right: 4.0, bottom_left: 16.0 }, ..Default::default() }, ..Default::default() });
        let acts = row![Space::with_width(Length::Fill), tiny_btn(if self.copied == Some(i) { "Copied" } else { "Copy" }, Some(Msg::CopyText(m.text.clone(), i))), tiny_btn("Edit", self.busy.is_none().then_some(Msg::EditStart(i)))].spacing(2);
        column![row![Space::with_width(Length::Fill), bubble], acts].spacing(2).into()
    }

    fn answer_view<'a>(&'a self, i: usize, m: &'a Turn, last: bool) -> Element<'a, Msg> {
        let mut c = Column::new().spacing(8);
        let busy_here = last && self.busy.is_some();
        if !m.thinking.is_empty() {
            let open = self.think_open.contains(&i);
            let head = button(row![ic(Icon::Ai, 14.0, VIOLET), text(if busy_here && m.text.is_empty() { "Thinking\u{2026}" } else if open { "Hide thinking" } else { "Show thinking" }).size(13.5).color(VIOLET)].spacing(6).align_y(Alignment::Center)).padding([4, 0]).style(bare).on_press(Msg::ThinkToggle(i));
            c = c.push(head);
            if open {
                c = c.push(container(text(m.thinking.trim().to_string()).size(13.5).color(MUTED)).padding([6, 12]).style(|_: &Theme| container::Style { border: Border { color: alpha(VIOLET, 0.4), width: 1.0, radius: 8.0.into() }, ..Default::default() }));
            }
        }
        for t in &m.tools {
            c = c.push(container(row![ic(Icon::Box, 13.0, TEAL), text(t.words.clone()).size(13).color(TEAL)].spacing(7).align_y(Alignment::Center)).padding([4, 10]).style(|_: &Theme| container::Style { background: Some(alpha(TEAL, 0.08).into()), border: Border { color: alpha(TEAL, 0.25), width: 1.0, radius: 999.0.into() }, ..Default::default() }));
        }
        if let Some(items) = self.md.get(i) {
            if !items.is_empty() {
                c = c.push(md_view(items, i, self.copied));
            }
        }
        if busy_here && m.text.is_empty() && m.thinking.is_empty() {
            c = c.push(text(if m.tools.is_empty() { "\u{2026}" } else { "Working\u{2026}" }).size(15).color(MUTED));
        }
        for f in &m.files {
            let name = Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            c = c.push(
                container(row![ic(Icon::File, 22.0, AQUA), column![text(name).font(BOLD).size(14.5), row![tiny_btn("Open", Some(Msg::OpenFile(f.clone()))), tiny_btn("Save\u{2026}", Some(Msg::SaveFileAs(f.clone())))].spacing(4)].spacing(2)].spacing(12).align_y(Alignment::Center))
                    .padding([10, 14])
                    .style(|_: &Theme| container::Style { background: Some(CARD.into()), border: Border { color: DIVIDER, width: 1.0, radius: 12.0.into() }, ..Default::default() }),
            );
        }
        if !m.error.is_empty() {
            c = c.push(text(m.error.clone()).size(14).color(RED));
        }
        if m.stopped {
            c = c.push(text("Stopped.").size(13).color(MUTED));
        }
        if !busy_here {
            let mut acts = Row::new().spacing(2);
            acts = acts.push(tiny_btn(if self.copied == Some(i) { "Copied" } else { "Copy" }, Some(Msg::CopyText(m.text.clone(), i))));
            if last {
                acts = acts.push(tiny_btn("Try again", Some(Msg::Retry)));
                if self.cut_short || m.stopped {
                    acts = acts.push(tiny_btn("Continue", Some(Msg::Continue)));
                }
            }
            if !m.by.is_empty() {
                acts = acts.push(Space::with_width(Length::Fill)).push(text(m.by.clone()).size(12.5).color(alpha(MUTED, 0.8)));
            }
            c = c.push(acts.align_y(Alignment::Center));
        }
        c.into()
    }

    fn composer(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(6);
        if !self.pending.is_empty() {
            let mut r = Row::new().spacing(6);
            for (i, a) in self.pending.iter().enumerate() {
                r = r.push(button(row![ic(if a.image { Icon::Palette } else { Icon::File }, 14.0, AQUA), text(a.name.clone()).size(13), ic(Icon::Close, 12.0, MUTED)].spacing(6).align_y(Alignment::Center)).padding([5, 10]).style(chip_style).on_press(Msg::Unattach(i)));
            }
            c = c.push(r.wrap());
        }
        let send = Msg::Send;
        let editor = text_editor(&self.draft)
            .placeholder(if self.chat.msgs.is_empty() { "Ask anything" } else { "Reply" })
            .on_action(Msg::Draft)
            .size(16)
            .padding(6)
            .height(Length::Shrink)
            .key_binding(move |kp| {
                if let keyboard::Key::Named(keyboard::key::Named::Enter) = kp.key.as_ref() {
                    if !kp.modifiers.shift() && kp.status == text_editor::Status::Focused {
                        return Some(text_editor::Binding::Custom(send.clone()));
                    }
                }
                text_editor::Binding::from_key_press(kp)
            })
            .style(|_: &Theme, _| text_editor::Style { background: Background::Color(Color::TRANSPARENT), border: Border::default(), icon: TEXT2, placeholder: Color::from_rgb8(0x7C, 0x8A, 0xA3), value: TEXT, selection: alpha(AQUA, 0.35) });
        c = c.push(container(editor).max_height(200));
        let mut r = Row::new().spacing(4).align_y(Alignment::Center);
        r = r.push(icon_btn(Icon::Attach, Msg::Attach, false));
        r = r.push(icon_btn(Icon::Box, Msg::Sheet(Sheet::Tools), false));
        r = r.push(Space::with_width(Length::Fill));
        if self.busy.is_some() {
            r = r.push(button(ic(Icon::Stop, 18.0, VOID)).padding(10).style(round_primary).on_press(Msg::Stop));
        } else {
            let ready = !self.draft.text().trim().is_empty() || !self.pending.is_empty();
            r = r.push(button(ic(Icon::Send, 18.0, VOID)).padding(10).style(round_primary).on_press_maybe(ready.then_some(Msg::Send)));
        }
        c = c.push(r);
        container(container(c).padding([8, 10]).max_width(820).style(|_: &Theme| container::Style { background: Some(CARD.into()), border: Border { color: DIVIDER, width: 1.0, radius: 18.0.into() }, ..Default::default() }))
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
            Sheet::Settings => self.settings_sheet(),
            Sheet::Project(id) => self.project_sheet(id),
            Sheet::Models => self.models_sheet(),
            Sheet::Tools => self.tools_sheet(),
        };
        container(scrollable(container(inner).padding(20)))
            .max_width(560)
            .max_height(680)
            .style(|_: &Theme| container::Style { background: Some(NAVY.into()), border: Border { color: DIVIDER, width: 1.0, radius: 18.0.into() }, shadow: Shadow { color: alpha(Color::BLACK, 0.5), offset: iced::Vector::new(0.0, 16.0), blur_radius: 40.0 }, ..Default::default() })
            .into()
    }

    fn search_sheet(&self) -> Element<'_, Msg> {
        let mut c = column![heading("Search chats"), text_input("Type a word", &self.search).id(text_input::Id::new("search")).on_input(Msg::SearchText).padding(12).size(16).style(style::input)].spacing(12);
        let mut l = Column::new().spacing(2);
        for (info, snip) in self.found.iter().take(60) {
            l = l.push(button(column![text(info.title.clone()).size(14.5), text(snip.clone()).size(13).color(MUTED)].spacing(2)).width(Length::Fill).padding([8, 10]).style(side_style(false)).on_press(Msg::OpenChat(info.id.clone())));
        }
        if self.found.is_empty() {
            l = l.push(text("No chats mention that.").size(14).color(MUTED));
        }
        c = c.push(l);
        c.into()
    }

    fn tools_sheet(&self) -> Element<'_, Msg> {
        let mut c = column![heading("Tools"), sub("Always on. Local AI picks what each question needs, so nothing is wasted on the rest. Anything that would change your computer asks you first.")].spacing(10);
        for (k, name, what) in discovery_core::localai_tools::GROUPS {
            let what = match k {
                "search" | "web" if self.prefs.offline => "Off while Offline only is on (Settings)".to_string(),
                "extra" if self.prefs.extra_tools.is_empty() => "Add your own in Settings".to_string(),
                _ => what.to_string(),
            };
            c = c.push(list_row(name, &what, None));
        }
        c = c.push(row![Space::with_width(Length::Fill), button(text("Done").font(BOLD)).padding([10, 18]).style(style::primary).on_press(Msg::Sheet(Sheet::None))]);
        c.into()
    }

    fn settings_sheet(&self) -> Element<'_, Msg> {
        let mut c = column![heading("Settings")].spacing(10);
        let picks: Vec<Pick> = std::iter::once(Pick { id: String::new(), label: "Best for this computer".into() }).chain(self.models.iter().map(|m| Pick { id: m.id.clone(), label: m.label() })).collect();
        let cur = picks.iter().find(|p| p.id == self.prefs.default_model).cloned().or_else(|| picks.first().cloned());
        c = c.push(list_row("Model for new chats", "", Some(pick_list(picks, cur, Msg::PrefDefault).padding([8, 12]).text_size(14).style(style::select).menu_style(style::dropdown).into())));
        c = c.push(list_row("Models", &format!("{} on this computer", self.models.iter().filter(|m| !m.online).count()), Some(small_btn("Download or remove", Msg::Sheet(Sheet::Models)).into())));
        c = c.push(column![text("How it answers").size(15), text_input("A sentence or two about you and how you like answers", &self.prefs.about).on_input(Msg::PrefAbout).padding(10).size(15).style(style::input)].spacing(6));
        let notes = ai::memory(&self.home);
        let mut mem = column![text("Things it remembers").size(15), sub(if notes.is_empty() { "Nothing yet. Say \u{201c}remember that\u{2026}\u{201d} in a chat." } else { "From your chats. Remove any you like." })].spacing(4);
        for (i, n) in notes.iter().enumerate() {
            mem = mem.push(row![text(n.text.clone()).size(14).color(TEXT2).width(Length::Fill), icon_btn(Icon::Trash, Msg::Forget(i), false)].spacing(8).align_y(Alignment::Center));
        }
        c = c.push(mem);
        let keep = |d: u32, l: &'static str| -> Element<'_, Msg> { button(text(l).size(13.5)).padding([6, 10]).style(style::pick(self.prefs.keep_days == d)).on_press(Msg::PrefKeep(d)).into() };
        c = c.push(list_row("Delete chats after", "Project and pinned chats are kept", Some(row![keep(30, "30 days"), keep(365, "1 year"), keep(0, "Never")].spacing(4).into())));
        let size = |z: f32, l: &'static str| -> Element<'_, Msg> { button(text(l).size(13.5)).padding([6, 10]).style(style::pick((self.prefs.text_scale - z).abs() < 0.05)).on_press(Msg::TextSize(z)).into() };
        c = c.push(list_row("Text size", "Ctrl + and Ctrl \u{2212} change it too", Some(row![size(0.9, "Smaller"), size(1.0, "Normal"), size(1.2, "Bigger"), size(1.4, "Biggest")].spacing(4).wrap().into())));
        c = c.push(list_row("Offline only", "Nothing in Local AI uses the internet: no web search, no Claude models", Some(toggler(self.prefs.offline).on_toggle(Msg::PrefOffline).style(style::switch).into())));
        // Tools you added.
        let mut t = column![text("Tools you added").size(15), sub("A tool server's address (the kind Open WebUI uses), or a tool file (.json with a description, parameters and a command).")].spacing(6);
        for (i, x) in self.prefs.extra_tools.iter().enumerate() {
            t = t.push(row![text(format!("{} \u{00b7} {}", x.name, if x.kind == "server" { &x.url } else { "file" })).size(14).color(TEXT2).width(Length::Fill), icon_btn(Icon::Trash, Msg::RemoveTool(i), false)].spacing(8).align_y(Alignment::Center));
        }
        t = t.push(row![text_input("Name", &self.tool_name).on_input(Msg::ToolName).padding(9).size(14).width(110).style(style::input), text_input("http://localhost:9000", &self.tool_url).on_input(Msg::ToolUrl).on_submit(Msg::AddServer).padding(9).size(14).style(style::input), small_btn("Add", Msg::AddServer)].spacing(6).align_y(Alignment::Center));
        t = t.push(small_btn("Add a tool file\u{2026}", Msg::AddToolFile));
        c = c.push(t);
        c = c.push(list_row("Export everything", "All chats as Markdown files, in a folder you pick", Some(small_btn("Export\u{2026}", Msg::ExportAll).into())));
        c = c.push(column![text("Keyboard shortcuts").size(15), sub("Super + Shift + A opens Local AI from anywhere. Enter sends and Shift + Enter starts a new line. Ctrl + N new chat \u{00b7} Ctrl + Shift + N private chat \u{00b7} Ctrl + K search \u{00b7} Ctrl + B side bar \u{00b7} Ctrl + , settings \u{00b7} Esc closes a sheet.")].spacing(4));
        c = c.push(sub("Chats and projects are kept on this computer and go into your backups by themselves."));
        if let Some(n) = &self.notice {
            c = c.push(text(n.clone()).size(13.5).color(AMBER));
        }
        c = c.push(row![Space::with_width(Length::Fill), button(text("Done").font(BOLD)).padding([10, 18]).style(style::primary).on_press(Msg::Sheet(Sheet::None))]);
        c.into()
    }

    fn project_sheet(&self, id: &str) -> Element<'_, Msg> {
        let mut c = column![
            heading("Project"),
            text_input("Name", &self.proj_name).on_input(Msg::ProjName).padding(10).size(16).style(style::input),
            text("Instructions").size(15),
            sub("Every chat in this project starts with these."),
            container(text_editor(&self.proj_text).on_action(Msg::ProjText).placeholder("For example: I garden in zone 5b, raised beds, no pesticides.").height(140).padding(10).size(15)).style(|_: &Theme| container::Style { border: Border { color: DIVIDER, width: 1.0, radius: 8.0.into() }, ..Default::default() }),
            text("Files").size(15),
            sub("Every chat in this project can read them."),
        ]
        .spacing(8);
        for f in ai::project_files(&self.home, id) {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            c = c.push(row![ic(Icon::File, 16.0, AQUA), text(name.clone()).size(14).width(Length::Fill), icon_btn(Icon::Trash, Msg::ProjRemoveFile(name), false)].spacing(8).align_y(Alignment::Center));
        }
        c = c.push(row![small_btn("Add files\u{2026}", Msg::ProjAddFile), small_btn("Export\u{2026}", Msg::ProjExport)].spacing(6));
        if let Some(n) = &self.notice {
            c = c.push(text(n.clone()).size(13.5).color(AMBER));
        }
        c = c.push(row![button(text("Delete project").size(14)).padding([10, 14]).style(style::plain).on_press(Msg::ProjDelete), Space::with_width(Length::Fill), button(text("Save").font(BOLD)).padding([10, 18]).style(style::primary).on_press(Msg::ProjSave)].align_y(Alignment::Center));
        c.into()
    }

    fn models_sheet(&self) -> Element<'_, Msg> {
        let room = self.room;
        let mut c = column![heading("Models"), sub(&format!("Bigger models are cleverer and slower. This computer has room for about {} at full speed.", gb(room)))].spacing(10);
        c = c.push(text("On this computer").size(15));
        for m in self.models.iter().filter(|m| !m.online) {
            c = c.push(list_row(&format!("{}  \u{00b7}  {}", m.label(), gb(m.bytes)), &m.about(), Some(icon_btn(Icon::Trash, Msg::RemoveModel(m.id.clone()), false))));
        }
        if let Some((id, done, total, _)) = &self.pulling {
            let pct = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
            c = c.push(column![text(format!("Downloading {id}\u{2026} {}", if *total > 0 { format!("{} of {}", gb(*done), gb(*total)) } else { String::new() })).size(14), row![iced::widget::progress_bar(0.0..=1.0, pct).height(6).style(style::meter), small_btn("Stop", Msg::PullStop)].spacing(8).align_y(Alignment::Center)].spacing(6));
        }
        c = c.push(text("Get more").size(15));
        let have: HashSet<&str> = self.models.iter().map(|m| m.id.as_str()).collect();
        for o in ai::offers() {
            let bytes = (o.gb * 1e9) as u64;
            let speed = if room == 0 || bytes <= room { "Fits: quick" } else if bytes <= room * 2 { "Slow here" } else { "Too big for this computer" };
            let action: Element<Msg> = if have.contains(o.id.as_str()) || have.contains(format!("{}:latest", o.id).as_str()) {
                text("Installed").size(13).color(GREEN).into()
            } else if bytes > room * 2 && room > 0 {
                text(speed).size(13).color(MUTED).into()
            } else {
                small_btn("Get", Msg::Pull(o.id.clone())).into()
            };
            c = c.push(list_row(&format!("{}  \u{00b7}  {:.0} GB", o.name, o.gb), &format!("{} \u{00b7} {}", o.about, speed), Some(action)));
        }
        c = c.push(row![text_input("Or type a model name from ollama.com, like qwen3:8b", &self.pull_name).on_input(Msg::PullName).on_submit(Msg::Pull(self.pull_name.clone())).padding(9).size(14).style(style::input), small_btn("Get", Msg::Pull(self.pull_name.clone()))].spacing(6).align_y(Alignment::Center));
        if let Some(n) = &self.notice {
            c = c.push(text(n.clone()).size(13.5).color(AMBER));
        }
        c = c.push(row![Space::with_width(Length::Fill), button(text("Done").font(BOLD)).padding([10, 18]).style(style::primary).on_press(Msg::Sheet(Sheet::None))]);
        c.into()
    }
}

// ---------------------------------------------------------------- Markdown

fn md_style() -> markdown::Style {
    markdown::Style { inline_code_highlight: iced::advanced::text::Highlight { background: alpha(iced::Color::WHITE, 0.08).into(), border: border::rounded(3) }, inline_code_padding: Padding::from([0, 3]), inline_code_color: TEXT, link_color: AQUA }
}

/// An answer's Markdown, with a Copy button on every code block.
fn md_view<'a>(items: &'a [markdown::Item], msg: usize, copied: Option<usize>) -> Element<'a, Msg> {
    let mut c = Column::new().spacing(10);
    for (k, it) in items.iter().enumerate() {
        c = c.push(md_item(it, msg * 1000 + k + 1, copied));
    }
    c.into()
}

/// Markdown's bold and italic ask for the default font family; DiscoveryOS's is Inter.
fn spans_of(t: &markdown::Text) -> Vec<iced::advanced::text::Span<'static, markdown::Url>> {
    t.spans(md_style())
        .iter()
        .cloned()
        .map(|mut s| {
            if let Some(f) = s.font.as_mut() {
                if f.family == iced::font::Family::SansSerif {
                    f.family = iced::font::Family::Name("Inter");
                    if f.weight == iced::font::Weight::Bold {
                        f.weight = iced::font::Weight::Semibold;
                    }
                }
            }
            s
        })
        .collect()
}

fn md_item<'a>(it: &'a markdown::Item, key: usize, copied: Option<usize>) -> Element<'a, Msg> {
    let st = md_style();
    match it {
        markdown::Item::Heading(level, t) => {
            let size = match level {
                markdown::HeadingLevel::H1 => 22.0,
                markdown::HeadingLevel::H2 => 19.0,
                _ => 17.0,
            };
            Element::from(rich_text(spans_of(t)).size(size).font(BOLD)).map(Msg::Link)
        }
        markdown::Item::Paragraph(t) => Element::from(rich_text(spans_of(t)).size(15.5).line_height(1.45)).map(Msg::Link),
        markdown::Item::CodeBlock(t) => {
            let spans = t.spans(st);
            let raw: String = spans.iter().map(|s| s.text.as_ref()).collect();
            let label = if copied == Some(key) { "Copied" } else { "Copy" };
            let code = Element::from(rich_text(spans).font(Font::MONOSPACE).size(13.5)).map(Msg::Link);
            container(column![row![Space::with_width(Length::Fill), tiny_btn(label, Some(Msg::CopyText(raw.trim_end().to_string(), key)))], scrollable(container(code).padding(Padding { top: 0.0, bottom: 10.0, left: 4.0, right: 4.0 })).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::default().width(4).scroller_width(4)))].spacing(0))
                .width(Length::Fill)
                .padding([4, 10])
                .style(|_: &Theme| container::Style { background: Some(VOID.into()), border: Border { color: alpha(DIVIDER, 0.6), width: 1.0, radius: 10.0.into() }, ..Default::default() })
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
                    inner = inner.push(md_item(x, key * 31 + n * 7 + j + 1, copied));
                }
                col = col.push(row![text(mark).size(15.5).color(TEXT2).width(18), inner].spacing(6));
            }
            col.into()
        }
    }
}

// ---------------------------------------------------------------- small parts

fn ic<'a>(i: Icon, size: f32, color: Color) -> Element<'a, Msg> {
    Canvas::new(IconArt { icon: i, color }).width(size).height(size).into()
}

fn tile(c: Color, r: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(c.into()), border: border::rounded(r), ..Default::default() }
}

fn heading<'a>(t: &str) -> Element<'a, Msg> {
    text(t.to_string()).font(style::DISPLAY).size(22).into()
}

fn sub<'a>(t: &str) -> Element<'a, Msg> {
    text(t.to_string()).size(13.5).color(MUTED).into()
}

fn label<'a>(t: &str) -> Element<'a, Msg> {
    container(text(t.to_string()).size(12.5).color(MUTED)).padding(Padding { top: 14.0, bottom: 4.0, left: 10.0, right: 0.0 }).into()
}

fn list_row<'a>(title: &str, what: &str, right: Option<Element<'a, Msg>>) -> Element<'a, Msg> {
    let mut left = Column::new().spacing(2).width(Length::Fill).push(text(title.to_string()).size(15));
    if !what.is_empty() {
        left = left.push(text(what.to_string()).size(13).color(MUTED));
    }
    let mut r = Row::new().spacing(12).align_y(Alignment::Center).push(left);
    if let Some(x) = right {
        r = r.push(x);
    }
    container(r).padding([10, 2]).style(|_: &Theme| container::Style { border: Border { color: alpha(DIVIDER, 0.5), width: 0.0, radius: 0.0.into() }, ..Default::default() }).into()
}

fn side_style(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| button::Style {
        background: Some(if on { CARD.into() } else if matches!(s, button::Status::Hovered) { alpha(CARD, 0.7).into() } else { Color::TRANSPARENT.into() }),
        text_color: if on { TEXT } else { TEXT2 },
        border: border::rounded(10),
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
            background: Some(if on { AQUA.into() } else if matches!(s, button::Status::Hovered | button::Status::Pressed) { FAINT.into() } else { Color::TRANSPARENT.into() }),
            text_color: TEXT,
            border: border::rounded(10),
            shadow: Shadow::default(),
        })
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
            border: border::rounded(8),
            shadow: Shadow::default(),
        })
        .on_press_maybe(m)
        .into()
}

fn small_btn<'a>(t: &str, m: Msg) -> button::Button<'a, Msg> {
    button(text(t.to_string()).size(14)).padding([8, 14]).style(style::plain).on_press(m)
}

fn chip_style(_: &Theme, s: button::Status) -> button::Style {
    button::Style { background: Some(if matches!(s, button::Status::Hovered) { RAISED.into() } else { FAINT.into() }), text_color: TEXT, border: Border { color: EDGE, width: 1.0, radius: 999.0.into() }, shadow: Shadow::default() }
}

fn chip<'a>(t: &str, m: Msg) -> Element<'a, Msg> {
    button(text(t.to_string()).size(14)).padding([8, 14]).style(chip_style).on_press(m).into()
}

fn round_primary(_: &Theme, s: button::Status) -> button::Style {
    button::Style {
        background: Some(match s {
            button::Status::Disabled => alpha(AQUA, 0.3).into(),
            button::Status::Hovered => style::ICE.into(),
            _ => AQUA.into(),
        }),
        text_color: VOID,
        border: border::rounded(12),
        shadow: Shadow::default(),
    }
}

fn pill_select(_: &Theme, s: pick_list::Status) -> pick_list::Style {
    pick_list::Style {
        text_color: TEXT,
        placeholder_color: MUTED,
        handle_color: TEXT2,
        background: if matches!(s, pick_list::Status::Hovered | pick_list::Status::Opened) { RAISED.into() } else { CARD.into() },
        border: border::rounded(999),
    }
}

fn gb(bytes: u64) -> String {
    let g = bytes as f64 / 1e9;
    if g >= 10.0 {
        format!("{g:.0} GB")
    } else {
        format!("{g:.1} GB")
    }
}

fn open(target: &str) {
    let _ = std::process::Command::new("xdg-open").arg(target).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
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

async fn save_text(name: String, body: String) -> Option<String> {
    let docs = home().join("Documents");
    let f = rfd::AsyncFileDialog::new().set_title("Export the chat").set_directory(if docs.is_dir() { docs } else { home() }).set_file_name(&name).save_file().await?;
    std::fs::write(f.path(), body).ok()?;
    Some(f.path().display().to_string())
}

async fn export_all(h: PathBuf) -> Option<String> {
    let dir = rfd::AsyncFileDialog::new().set_title("Export all chats to a folder").set_directory(&h).pick_folder().await?;
    let to = discovery_core::localai_tools::unique(&dir.path().join("Local AI chats"));
    std::fs::create_dir_all(&to).ok()?;
    for c in ai::list_chats(&h) {
        if let Some(chat) = ai::load_chat(&h, &c.id) {
            let f = discovery_core::localai_tools::unique(&to.join(format!("{}.md", discovery_core::localai_tools::safe_name(&format!("{}.x", if chat.title.is_empty() { "Chat" } else { &chat.title })).trim_end_matches(".x"))));
            let _ = std::fs::write(f, ai::chat_markdown(&chat));
        }
    }
    Some(to.display().to_string())
}

async fn export_project(h: PathBuf, p: Project) -> Option<String> {
    let dir = rfd::AsyncFileDialog::new().set_title("Export the project to a folder").set_directory(&h).pick_folder().await?;
    ai::export_project(&h, &p, dir.path()).ok()?;
    Some(dir.path().display().to_string())
}

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir)
}

fn raise_file() -> PathBuf {
    runtime_dir().join("discovery-local-ai.raise")
}

pub fn run() -> iced::Result {
    // One window: starting it again (the dock, the shortcut) brings it forward with a new chat.
    let lock = runtime_dir().join("discovery-local-ai.lock");
    match discovery_core::util::Lock::take(&lock) {
        Ok(l) => {
            let _ = std::fs::remove_file(raise_file());
            std::mem::forget(l);
        }
        Err(_) => {
            let _ = std::fs::write(raise_file(), b"");
            return Ok(());
        }
    }
    iced::application("Local AI", App::update, App::view)
        .subscription(App::subscription)
        .theme(|_| style::theme())
        .font(crate::textimg::INTER)
        .font(crate::textimg::INTER_BOLD)
        .font(crate::textimg::SPACE_GROTESK_MEDIUM)
        .font(crate::textimg::SPACE_GROTESK_LIGHT)
        .default_font(BODY)
        .antialiasing(true)
        .scale_factor(App::scale)
        .window(window::Settings {
            size: std::env::var("DISCOVERY_DEMO_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some(Size::new(w.parse().ok()?, h.parse().ok()?)))).unwrap_or(Size::new(1100.0, 760.0)),
            min_size: Some(Size::new(360.0, 480.0)),
            platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.to_string(), ..Default::default() },
            ..Default::default()
        })
        .run_with(App::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> App {
        let (mut a, _) = App::new();
        a.home = std::env::temp_dir().join(format!("discovery-localai-ui-{name}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&a.home);
        a.models = vec![Model { id: "m:7b".into(), name: "M".into(), size: "7B".into(), think: true, tools: true, bytes: 4 << 30, ..Default::default() }];
        a.chat.model = "m:7b".into();
        a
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
        for s in [Sheet::Search, Sheet::Settings, Sheet::Models, Sheet::Tools] {
            let _ = a.update(Msg::Sheet(s));
            let _ = a.view();
        }
        let _ = a.update(Msg::Resized(Size::new(400.0, 800.0)));
        assert!(!a.side_open);
        let _ = a.view();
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
