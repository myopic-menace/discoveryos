//! The installer window.

mod bring;
mod drive;
mod more;

pub use drive::{Mode, Swap};

use crate::backend::{Config, Event};
use crate::disk::{self, Disk, Role};
use crate::probe::{self, Drive, Hardware, Lang, Network, Zone, LANGS};
use crate::repair::{self, Found, Opened};
use crate::icons::Icon;
use crate::sky::{Brand, Check, Sky};
use crate::style::{self, AMBER, soft, BODY, BOLD, DISPLAY, GREEN, MUTED, RED, TEXT, TEXT2, VOID};
use discovery_core::catalog::{self, Catalog};
use discovery_core::keyboard::{self, KeyLayout};
use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, StreamExt};
use iced::widget::{
    button, canvas, checkbox, column, combo_box, container, horizontal_space, pick_list, row, scrollable, stack, text, text_input, toggler, Column, Row,
    Space,
};
use iced::{window, Alignment, Element, Length, Size, Subscription, Task};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

const TIPS: [(&str, &str); 4] = [
    ("Updates can't break a running computer", "Each update is prepared on the side and switched on when you restart."),
    ("A bad update undoes itself", "If a new version has trouble starting, the computer goes back to the one before it."),
    ("Earlier copies of your files are kept", "DiscoveryOS saves hourly copies of your home folder for a week, so you can bring one back."),
    ("Apps stay in their own space", "Most apps run sandboxed, away from your files unless you allow it."),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Welcome,
    Keyboard,
    /// Only when a Discovery backup is plugged in (5.153).
    Restore,
    Region,
    Drive,
    Account,
    Apps,
    Extras,
    Review,
    Installing,
    Done,
    Failed,
    /// Reached from the welcome screen, outside the usual order.
    Repair,
}

/// The scroll area every step's page is shown in.
fn page_scroll() -> scrollable::Id {
    scrollable::Id::new("page")
}

/// The room the list of steps takes down the left side.
const STEPS_W: f32 = 214.0;

const ORDER: [Step; 11] =
    [Step::Welcome, Step::Keyboard, Step::Restore, Step::Region, Step::Drive, Step::Account, Step::Extras, Step::Apps, Step::Review, Step::Installing, Step::Done];

impl Step {
    fn stop(self) -> usize {
        match self {
            Step::Welcome => 0,
            Step::Keyboard | Step::Restore => 1,
            Step::Region => 2,
            Step::Drive => 3,
            Step::Account => 4,
            // Use cases come before apps (build 5.3).
            Step::Extras => 5,
            Step::Apps => 6,
            _ => 7,
        }
    }
    fn shift(self, by: isize) -> Step {
        let i = ORDER.iter().position(|s| *s == self).unwrap_or(0) as isize + by;
        ORDER[i.clamp(0, ORDER.len() as isize - 1) as usize]
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Start,
    Leave,
    Next,
    Back,
    Goto(Step),
    /// Bringing a computer back from its backup.
    Bring(bring::Do),
    Zone(Zone),
    Layout(KeyLayout),
    Lang(Lang),
    KbQuery(String),
    KbMore,
    KbTest(String),
    Drive(usize),
    Name(String),
    User(String),
    Host(String),
    Pw(String),
    Pw2(String),
    ShowPw,
    Encrypt(bool),
    Once(bool),
    SecureBoot(bool),
    PinUnlock(bool),
    ExtraProtection,
    App(String),
    Cat(usize),
    RustOnly(bool),
    TogglePicks,
    ToggleSetup,
    Code(String),
    CopyCode,
    UseCode,
    Extra(String, bool),
    Part(String, bool),
    /// Pick one part of a pick-one group (use case, group, part; an empty part is "None").
    PickOne(String, String, String),
    HwOpen,
    Open(String),
    Backend(Event),
    Restart,
    CloseRequested,
    Resized(Size),
    /// Tab was pressed (true with Shift held: go backwards).
    Tab(bool),

    // The drive step.
    Probed(usize, Option<Disk>),
    Mode(Mode),
    Room(u32),
    Replace(u32),
    More,
    Swap(Swap),
    BitlockerOk(bool),
    ManRole(usize, Role),
    ManErase(usize, bool),
    ManDelete(usize),
    ManCreate(usize),
    ManSize(usize, String),
    ManReset,
    OpenDisks,
    /// The Welcome screen's "Hardware report" link (build 5.100).
    HwReport,
    Rescan,
    // Welcome, header, region.
    Checks,
    Booted(bool, Option<String>),
    /// The plugged-in drives with apps on them (discovery_core::appdrive).
    AppDrives(Vec<discovery_core::appdrive::Seen>),
    WifiToggle,
    WifiScan,
    /// The connection came or went, by cable or from the panel.
    Net(bool),
    Nets(Vec<Network>, bool),
    WifiPick(String),
    WifiPw(String),
    WifiJoin,
    WifiJoined(Result<(), String>),
    BigText,
    Clock(bool),
    // Extras.
    Firmware(bool),
    Nvidia(bool),
    // Installing and failing.
    Details,
    CopyLog,
    SaveLog,
    // The app picker on an installed system.
    AddApps,
    AppsAdded(Result<(), String>),
    // Repair mode.
    Repair,
    RepFound(Vec<Found>),
    RepPick(usize),
    RepPw(String),
    RepOpen,
    RepOpened(Result<Opened, String>),
    RepStart(String),
    RepFix,
    RepFixed(Result<String, String>),
    RepFiles,
    RepTerminal,
    RepClose,
}

pub struct App {
    step: Step,
    demo: bool,
    narrow: bool,
    hw: Hardware,
    catalog: Catalog,
    drives: Vec<Drive>,
    /// Drives of files that stay, and open in the home folder (build 5.32).
    others: Vec<discovery_core::drives::DataDrive>,
    taken: Vec<String>,

    zones: combo_box::State<Zone>,
    zone: Option<Zone>,
    zone_time: String,
    layouts: Vec<KeyLayout>,
    layout: Option<KeyLayout>,
    kb_query: String,
    kb_more: bool,
    lang: Lang,
    kb_test: String,

    drive: Option<usize>,

    name: String,
    user: String,
    user_edited: bool,
    host: String,
    host_edited: bool,
    pw: String,
    pw2: String,
    show_pw: bool,
    encrypt: bool,
    once: bool,
    secure_boot: bool,
    pin_unlock: bool,
    /// "Extra protection" is unfolded.
    xp_open: bool,
    strict: bool,

    apps: BTreeSet<String>,
    /// App icons found on the ISO, by app-store id.
    icons: std::collections::HashMap<String, iced::widget::image::Handle>,
    cat: usize,
    rust_only: bool,
    show_picks: bool,
    show_setup: bool,
    code: String,
    code_note: String,
    extras: BTreeSet<String>,
    parts: BTreeSet<String>,
    open: BTreeSet<String>,
    suggested: Vec<String>,

    run: u32,
    progress: f32,
    stage: String,
    error: String,
    error_log: String,

    /// What was read from each drive, by its place in `drives`.
    disks: std::collections::HashMap<usize, Disk>,
    probing: Option<usize>,
    mode: Option<Mode>,
    room_gb: u32,
    replace: Option<u32>,
    more: bool,
    manual: disk::Manual,
    /// What is typed into the size box of each new partition, by where it starts.
    man_sizes: std::collections::HashMap<u64, String>,
    bitlocker_ok: bool,
    swap: Swap,
    strict_drive: bool,

    checks_open: bool,
    online: bool,
    app_drives: Vec<discovery_core::appdrive::Seen>,
    wifi_open: bool,
    nets: Vec<Network>,
    wifi_pick: String,
    wifi_pw: String,
    wifi_note: String,
    wifi_busy: bool,
    big_text: bool,
    /// The time zone was found from the internet connection.
    zone_auto: bool,
    zone_edited: bool,
    clock12: bool,
    clock_edited: bool,

    firmware: bool,
    nvidia: bool,
    ai: discovery_core::ai::Settings,
    /// "Found in this computer" is unfolded.
    hw_open: bool,

    details: bool,
    log_tail: String,
    log_note: String,
    rep: more::Repair,
    bring: bring::Bring,

    /// Opened from an installed system only to add apps.
    apps_only: bool,
    /// Apps that are already installed there.
    have: BTreeSet<String>,
    /// Use case parts ("games/steam") that are already set up there.
    have_parts: BTreeSet<String>,
    apps_busy: bool,
    apps_note: String,
}

pub fn in_live_session() -> bool {
    std::path::Path::new("/run/archiso").is_dir()
}

impl App {
    pub fn new() -> App {
        // Outside the USB session this window is a demonstration: it never touches a drive.
        let demo = std::env::var_os("DISCOVERY_DEMO").is_some() || !in_live_session();
        let catalog = Catalog::load();
        let hw = probe::hardware();
        let zones = probe::zones();
        let zone = zones.iter().find(|z| z.id == "America/Denver").cloned();
        let layouts = probe::layouts();
        let layout = layouts.iter().find(|k| k.layout == "us" && k.variant.is_empty()).cloned().or_else(|| Some(KeyLayout::us()));

        let mut apps = BTreeSet::new();
        for g in &catalog.app_groups {
            for a in &g.apps {
                // Nothing is picked for anyone; only the always-included browser starts on,
                // and a System76 keyboard's configurator when one is plugged in (5.26).
                if a.fixed || (hw.launch_keyboard && !a.aur.is_empty() && a.aur.iter().any(|p| p == "system76-keyboard-configurator")) {
                    apps.insert(a.id.clone());
                }
            }
        }
        let mut parts = BTreeSet::new();
        let extras = BTreeSet::new();
        let mut suggested = Vec::new();
        for e in &catalog.extras {
            for p in &e.parts {
                if p.on || p.fixed {
                    parts.insert(format!("{}/{}", e.id, p.id));
                }
            }
            // Every use case starts off; ones that fit what was found are marked.
            if e.suggest.iter().any(|h| hw.has(h)) {
                suggested.push(e.id.clone());
            }
        }
        let zone_time = zone.as_ref().map(|z| probe::time_in(&z.id)).unwrap_or_default();
        let mut app = App {
            step: Step::Welcome,
            demo,
            narrow: false,
            drives: if demo { probe::demo_drives() } else { probe::drives() },
            others: Vec::new(),
            taken: probe::system_users(),
            hw,
            catalog,
            zones: combo_box::State::new(zones),
            zone,
            zone_time,
            layouts,
            layout,
            kb_query: String::new(),
            kb_more: false,
            lang: LANGS[0].clone(),
            kb_test: String::new(),
            drive: None,
            name: String::new(),
            user: String::new(),
            user_edited: false,
            host: String::new(),
            host_edited: false,
            pw: String::new(),
            pw2: String::new(),
            show_pw: false,
            encrypt: true,
            once: false,
            secure_boot: false,
            pin_unlock: false,
            xp_open: false,
            strict: false,
            apps,
            icons: load_icons(),
            cat: 0,
            rust_only: false,
            show_picks: false,
            show_setup: false,
            code: String::new(),
            code_note: String::new(),
            extras,
            parts,
            open: BTreeSet::new(),
            suggested,
            run: 0,
            progress: 0.0,
            stage: String::new(),
            error: String::new(),
            error_log: String::new(),
            disks: std::collections::HashMap::new(),
            probing: None,
            mode: None,
            room_gb: 60,
            replace: None,
            more: false,
            manual: disk::Manual::default(),
            man_sizes: std::collections::HashMap::new(),
            bitlocker_ok: false,
            swap: Swap::Zram,
            strict_drive: false,
            checks_open: false,
            online: false,
            app_drives: Vec::new(),
            wifi_open: false,
            nets: Vec::new(),
            wifi_pick: String::new(),
            wifi_pw: String::new(),
            wifi_note: String::new(),
            wifi_busy: false,
            big_text: false,
            zone_auto: false,
            zone_edited: false,
            clock12: probe::twelve_hour(LANGS[0].code),
            clock_edited: false,
            firmware: true,
            nvidia: true,
            // No folders are chosen here: that is done in Ground Control after restarting.
            ai: discovery_core::ai::Settings { folders: Vec::new(), ..Default::default() },
            hw_open: false,
            details: false,
            log_tail: String::new(),
            log_note: String::new(),
            rep: more::Repair::default(),
            bring: bring::Bring::default(),
            apps_only: false,
            have: BTreeSet::new(),
            have_parts: BTreeSet::new(),
            apps_busy: false,
            apps_note: String::new(),
        };
        if app.demo {
            if app.hw.graphics.is_empty() {
                app.hw.graphics = vec!["NVIDIA".to_string()];
                app.hw.nvidia_new = true;
            }
            // Made-up drives to look at: the first has Windows on it.
            for (i, d) in app.drives.iter().enumerate() {
                let mut made = disk::demo_disk(&d.path, d.size, i == 0);
                if let Some(p) = made.parts.iter_mut().find(|p| p.is_windows()) {
                    p.os = "Windows 11".into();
                }
                app.disks.insert(i, made);
            }
            app.online = true;
        }
        app.jump_for_preview();
        app
    }

    /// The app picker on its own, for an installed system: what is already
    /// there is ticked, and new picks are handed to `discovery apps --add`.
    pub fn for_apps() -> App {
        let mut app = App::new();
        app.demo = std::env::var_os("DISCOVERY_DEMO").is_some();
        app.apps_only = true;
        app.step = Step::Apps;
        app.app_drives = discovery_core::appdrive::plugged(&discovery_core::layout::Layout::from_env());
        let installed = discovery_core::util::run(&["flatpak", "list", "--app", "--columns=application"]).map(|o| o.out).unwrap_or_default();
        let native = discovery_core::util::run(&["pacman", "-Qq"]).map(|o| o.out).unwrap_or_default();
        let ids: Vec<String> = app
            .catalog
            .apps()
            .filter(|a| {
                let pkgs: Vec<&String> = a.pacman.iter().chain(a.aur.iter()).collect();
                if pkgs.is_empty() { installed.lines().any(|l| l.trim() == a.flatpak) } else { pkgs.iter().all(|p| native.lines().any(|l| l.trim() == p.as_str())) }
            })
            .map(|a| a.id.clone())
            .collect();
        // Use cases and apps: something counts as set up when the first-start
        // list finished it, is still downloading it, or everything it installs
        // is there. What is still downloading is named under the list.
        let queue = discovery_core::catalog::Queue::load(&discovery_core::setup::queue_file(&discovery_core::layout::Layout::from_env()));
        let waiting: Vec<&discovery_core::catalog::Job> = queue
            .as_ref()
            .map(|q| q.jobs.iter().filter(|j| !j.done && j.attempts < discovery_core::setup::MAX_ATTEMPTS && !j.id.starts_with("always/")).collect())
            .unwrap_or_default();
        let mut ids = ids;
        ids.extend(waiting.iter().filter_map(|j| j.id.strip_prefix("app/")).map(String::from));
        for id in ids {
            app.apps.insert(id.clone());
            app.have.insert(id);
        }
        if !waiting.is_empty() {
            let names: Vec<&str> = waiting.iter().map(|j| j.name.as_str()).collect();
            app.apps_note = format!("Still downloading: {}. Ground Control's Home page shows how far along it is.", names.join(", "));
        }
        let list = |t: &str| -> Vec<String> { t.lines().map(|l| l.trim().to_string()).collect() };
        let found = app.catalog.parts_present(queue.as_ref(), &list(&installed), &list(&native)).into_iter().collect();
        app.mark_set_up(found);
        app
    }

    /// Show use cases that are already set up as switched on, with exactly
    /// their parts that are there.
    fn mark_set_up(&mut self, found: BTreeSet<String>) {
        for e in &self.catalog.extras {
            let prefix = format!("{}/", e.id);
            if found.iter().any(|k| k.starts_with(&prefix)) {
                self.extras.insert(e.id.clone());
                self.parts.retain(|k| !k.starts_with(&prefix));
                self.parts.extend(found.iter().filter(|k| k.starts_with(&prefix)).cloned());
            }
        }
        self.have_parts = found;
    }

    /// Use case parts picked now that are not set up yet.
    fn new_parts(&self) -> Vec<String> {
        self.chosen_parts().into_iter().filter(|k| !self.have_parts.contains(k)).collect()
    }

    /// Apps picked now that are not installed yet.
    fn new_picks(&self) -> Vec<String> {
        self.catalog.apps().filter(|a| !a.fixed && self.apps.contains(&a.id) && !self.have.contains(&a.id)).map(|a| a.id.clone()).collect()
    }

    /// Demonstration only: open on a later step with sample answers filled in
    /// (DISCOVERY_DEMO_STEP=apps, for example). Used to look at each screen.
    fn jump_for_preview(&mut self) {
        if !self.demo {
            return;
        }
        let Ok(want) = std::env::var("DISCOVERY_DEMO_STEP") else { return };
        self.name = "Sam Rivera".into();
        self.user = "sam".into();
        self.host = "sam-computer".into();
        self.pw = "correct horse".into();
        self.pw2 = self.pw.clone();
        self.drive = Some(0);
        self.drive_read();
        self.mode = Some(Mode::Erase);
        self.layout = self.layouts.iter().find(|k| k.layout == "us" && k.variant == "colemak").cloned().or(self.layout.take());
        self.step = match want.as_str() {
            "restore" | "restore-locked" => {
                let locked = want == "restore-locked";
                (self.name, self.user, self.host, self.drive) = (String::new(), String::new(), String::new(), None);
                self.bring.sources = bring::demo_sources(locked);
                let _ = self.bring_do(if locked { bring::Do::Lock("demo-lock".into()) } else { bring::Do::Pick(0, 0) });
                Step::Restore
            }
            "region" => Step::Region,
            "keyboard" => Step::Keyboard,
            "keyboard-french" => {
                self.layout = self.layouts.iter().find(|k| k.layout == "fr" && k.variant.is_empty()).cloned().or(self.layout.take());
                Step::Keyboard
            }
            "keyboard-more" => {
                self.kb_more = true;
                self.kb_query = "hung".into();
                Step::Keyboard
            }
            "apps-picked" => {
                for id in ["collabora", "thunderbird", "signal", "vlc", "obsidian", "pika"] {
                    self.apps.insert(id.into());
                }
                self.cat = 1;
                self.show_picks = true;
                self.show_setup = true;
                self.refresh_code();
                Step::Apps
            }
            "drive" => {
                self.mode = None;
                Step::Drive
            }
            "drive-windows" => {
                self.mode = Some(Mode::Alongside);
                Step::Drive
            }
            "drive-replace" => {
                self.mode = Some(Mode::Replace);
                self.replace = Some(4);
                self.more = true;
                Step::Drive
            }
            "drive-manual" => {
                self.mode = Some(Mode::Manual);
                self.more = true;
                self.manual.delete(3);
                let free = self.manual.slots.iter().position(|s| s.kind == disk::SlotKind::Free).unwrap_or(0);
                self.manual.create(free, 1_000_000_000);
                self.manual.set_role(free, Role::Esp);
                let free = self.manual.slots.iter().position(|s| s.kind == disk::SlotKind::Free).unwrap_or(0);
                self.manual.create(free, 200_000_000_000);
                self.manual.set_role(free, Role::Root);
                Step::Drive
            }
            "review-windows" => {
                self.mode = Some(Mode::Alongside);
                self.extras.insert("games".into());
                Step::Review
            }
            "welcome-checks" => {
                self.checks_open = true;
                Step::Welcome
            }
            "wifi" => {
                self.wifi_open = true;
                self.online = false;
                self.nets = probe::networks_from(" :82:WPA2:Home Net\n :67:WPA2:Al Phone\n :40::Cafe Guest\n");
                self.wifi_pick = "Home Net".into();
                Step::Welcome
            }
            "extras-android" => {
                for id in ["android", "access"] {
                    self.extras.insert(id.into());
                    self.open.insert(id.into());
                }
                Step::Extras
            }
            "extras-ai" => {
                self.extras.insert("ai".into());
                self.open.insert("ai".into());
                self.hw.vram_mb = 12_000;
                Step::Extras
            }
            "repair" => {
                self.rep.looked = true;
                self.rep.found = vec![Found { dev: "/dev/demo0p2".into(), locked: true, drive: "1 TB, Samsung 990 Pro".into() }];
                Step::Repair
            }
            "repair-open" => {
                self.rep.looked = true;
                self.rep.opened = Some(Opened {
                    builds: vec![
                        repair::Build { id: "20261203.181755".into(), when: "Thursday 3 December, 6:17 PM".into(), kept: String::new(), current: true },
                        repair::Build { id: "20261126.090210".into(), when: "Thursday 26 November, 9:02 AM".into(), kept: "Checkpoint".into(), current: false },
                        repair::Build { id: "20261101.120000".into(), when: "Sunday 1 November, 12:00 PM".into(), kept: "Original".into(), current: false },
                    ],
                    home: "/run/discovery-repair/home".into(),
                    target: "/run/discovery-repair/target".into(),
                });
                Step::Repair
            }
            "installing-details" => {
                self.run = 1;
                self.details = true;
                self.log_tail = "[2026-12-03 18:02:11] == 1% Preparing the drive\n[2026-12-03 18:02:11] run: sfdisk --json /dev/nvme0n1\n[2026-12-03 18:02:12] drive plan (alongside): shrink Windows to 420 GB\n[2026-12-03 18:02:12] run: ntfsresize --no-action --size 450971566080 /dev/nvme0n1p3\n[2026-12-03 18:02:19] run: ntfsresize --force --size 450971566080 /dev/nvme0n1p3\n[2026-12-03 18:03:40] == 12% Copying DiscoveryOS".into();
                Step::Installing
            }
            "account" => Step::Account,
            "apps" => Step::Apps,
            "extras" => {
                self.extras.insert("games".into());
                self.extras.insert("dev".into());
                self.open.insert("dev".into());
                Step::Extras
            }
            "review" => {
                self.extras.insert("games".into());
                self.apps.insert("signal".into());
                Step::Review
            }
            "installing" => {
                self.run = 1;
                Step::Installing
            }
            "done" => Step::Done,
            "failed" => {
                self.error = "Copying the system failed (rsync code 11): write failed: No space left on device".into();
                self.error_log = crate::backend::LOG.into();
                self.log_tail = "[2026-12-03 18:03:40] == 12% Copying DiscoveryOS\n[2026-12-03 18:09:02] rsync: write failed: No space left on device (28)\n[2026-12-03 18:09:02] FAILED: copying the system failed (rsync code 11)".into();
                Step::Failed
            }
            _ => Step::Welcome,
        };
    }

    // ------------------------------------------------------------ checks

    fn user_problem(&self) -> Option<&'static str> {
        if self.user.is_empty() {
            Some("Type a sign-in name using small letters and numbers.")
        } else if !crate::backend::valid_username(&self.user) {
            Some("Use small letters and numbers only, starting with a letter.")
        } else if probe::username_taken(&self.user, &self.taken) {
            Some("That name is used by the system. Choose another.")
        } else {
            None
        }
    }

    fn host_problem(&self) -> Option<&'static str> {
        if crate::backend::valid_hostname(&self.host) {
            None
        } else {
            Some("Use letters, numbers and dashes, with no spaces.")
        }
    }

    fn account_ok(&self) -> bool {
        !self.name.trim().is_empty()
            && self.user_problem().is_none()
            && self.host_problem().is_none()
            && self.pw.chars().count() >= 8
            && self.pw == self.pw2
    }

    /// Apps picked on top of the always-included ones.
    fn picked(&self) -> Vec<&catalog::App> {
        self.catalog.apps().filter(|a| !a.fixed && self.apps.contains(&a.id)).collect()
    }

    fn refresh_code(&mut self) {
        if self.show_setup {
            let ids: Vec<String> = self.apps.iter().cloned().collect();
            self.code = self.catalog.setup_code(&ids);
            self.code_note.clear();
        }
    }

    fn chosen_parts(&self) -> Vec<String> {
        let mut v = Vec::new();
        for e in &self.catalog.extras {
            if !self.extras.contains(&e.id) {
                continue;
            }
            for p in &e.parts {
                let key = format!("{}/{}", e.id, p.id);
                if p.fixed || self.parts.contains(&key) {
                    v.push(key);
                }
            }
        }
        v
    }

    fn config(&self) -> Config {
        let k = self.layout.clone().unwrap_or_else(KeyLayout::us);
        Config {
            disk: self.drive.and_then(|i| self.drives.get(i)).map(|d| d.path.clone()).unwrap_or_default(),
            disk_size: self.drive.and_then(|i| self.drives.get(i)).map(|d| d.size).filter(|s| *s > 0),
            full_name: self.name.trim().to_string(),
            username: self.user.clone(),
            hostname: self.host.clone(),
            password: self.pw.clone(),
            encrypt: self.encrypt,
            autologin: self.encrypt && self.once,
            secure_boot: self.secure_boot,
            pin_unlock: self.encrypt && self.secure_boot && self.pin_unlock,
            timezone: self.zone.as_ref().map(|z| z.id.clone()).unwrap_or_else(|| "UTC".into()),
            locale: self.lang.code.to_string(),
            kb_layout: k.layout,
            kb_variant: k.variant,
            kb_name: k.name,
            apps: self.apps.iter().cloned().collect(),
            parts: self.chosen_parts(),
            plan: self.plan(),
            swap: self.swap.code().to_string(),
            wishes: self.wishes(),
            clock12: self.clock12,
            ai: (self.extras.contains("ai") && self.parts.contains("ai/local")).then(|| {
                let mut ai = self.ai.clone();
                ai.voice = self.parts.contains("ai/voice");
                ai
            }),
            open_drives: self.others.iter().map(|d| d.uuid.clone()).collect(),
            restore: self.bring_pick(),
            test: None,
        }
    }

    /// Switches from the extras step that are carried out at first start.
    fn wishes(&self) -> Vec<String> {
        let mut w = Vec::new();
        if self.firmware {
            w.push("firmware".to_string());
        }
        if self.nvidia && self.hw.nvidia_new {
            w.push("nvidia".to_string());
        }
        w
    }

    /// What to do as the window opens: see whether the computer is online and,
    /// if it is, which time zone the connection is in.
    pub fn boot(&self) -> Task<Msg> {
        if self.demo {
            return self.look_for_apps();
        }
        Task::perform(
            async {
                let online = probe::online();
                (online, if online { probe::guess_zone() } else { None })
            },
            |(online, zone)| Msg::Booted(online, zone),
        )
    }

    /// Which apps are on a drive that is plugged in, each time the app list
    /// is opened. On an installed system that is known already; from the USB
    /// stick it is looked up now (read-only, and only on this page: never
    /// while a drive is being divided or written to).
    fn look_for_apps(&self) -> Task<Msg> {
        if self.step != Step::Apps {
            return Task::none();
        }
        let installed = self.apps_only || self.demo;
        Task::perform(
            async move {
                if installed {
                    return discovery_core::appdrive::plugged(&discovery_core::layout::Layout::from_env());
                }
                let mut argv = vec!["/usr/bin/discovery", "app-drive", "--look"];
                if !discovery_core::util::is_root() {
                    argv.splice(0..0, ["sudo", "-n"]);
                }
                discovery_core::util::run(&argv).ok().and_then(|o| serde_json::from_str(o.out.trim()).ok()).unwrap_or_default()
            },
            Msg::AppDrives,
        )
    }

    /// Under the app list: where what is picked comes from, and how much.
    fn picked_words(&self) -> String {
        let picked = self.picked();
        // On an installed system what is there already is ticked too.
        let new: Vec<&&catalog::App> = picked.iter().filter(|a| !self.have.contains(&a.id)).collect();
        let from_drive = new.iter().filter(|a| self.on_drive(a)).count();
        let mb: u32 = new.iter().filter(|a| !self.on_drive(a)).map(|a| a.mb).sum();
        if picked.is_empty() && self.apps_only {
            "Nothing new picked yet.".to_string()
        } else if picked.is_empty() {
            "Nothing extra yet. You still get Zen and the built-in desktop apps.".to_string()
        } else if from_drive > 0 {
            let when = if self.apps_only { "Leave the USB drive plugged in" } else { "Leave the USB drive plugged in when you restart" };
            let rest = if mb > 0 { format!(" About {} to download.", size_text((mb + 5) / 10 * 10)) } else { String::new() };
            format!("{from_drive} from the USB drive, no internet needed. {when}.{rest}")
        } else if new.is_empty() {
            "Nothing new picked yet.".to_string()
        } else if self.apps_only {
            format!("About {} to download.", size_text((mb + 5) / 10 * 10))
        } else {
            format!("About {} to download after you restart.", size_text((mb + 5) / 10 * 10))
        }
    }

    /// On the last page: how the apps get here.
    fn first_start_words(&self) -> String {
        match self.app_drives.first().filter(|_| self.picked().iter().any(|a| self.on_drive(a))) {
            Some(d) => format!("Leave the drive with your apps ({}) plugged in: they install from it at the first start. The rest downloads the first time the computer is online.", d.name),
            None => "The first time the computer is online, your browser and the apps you picked download in the background.".to_string(),
        }
    }

    /// This app would come from a plugged-in drive.
    fn on_drive(&self, a: &catalog::App) -> bool {
        !a.flatpak.is_empty() && a.pacman.is_empty() && self.app_drives.iter().any(|d| d.apps.iter().any(|x| x.id == a.flatpak))
    }

    pub fn scale(&self) -> f64 {
        if self.big_text { 1.25 } else { 1.0 }
    }

    fn scan_wifi(&mut self) -> Task<Msg> {
        if self.demo {
            return Task::none();
        }
        self.wifi_busy = true;
        Task::perform(async { (probe::networks(), probe::online()) }, |(n, o)| Msg::Nets(n, o))
    }

    fn probe_drive(&mut self, i: usize) -> Task<Msg> {
        self.others = self.other_drives(i);
        if self.demo {
            self.drive_read();
            return Task::none();
        }
        let Some(path) = self.drives.get(i).map(|d| d.path.clone()) else { return Task::none() };
        self.probing = Some(i);
        Task::perform(async move { probe::disk(&path) }, move |d| Msg::Probed(i, d))
    }

    /// The charger may have been plugged in (or pulled out) since the window
    /// opened, so what is said about it is looked up again when it is shown.
    fn check_power(&mut self) {
        self.hw.on_battery = probe::on_battery_at(std::path::Path::new("/sys/class/power_supply"));
    }

    /// A drive plugged in after the window opened (an external drive, a dock)
    /// is found when the drive step is reached. Once a drive is picked the
    /// list stays as it is, so the pick cannot move.
    fn look_for_drives(&mut self) {
        if self.step == Step::Drive && self.drive.is_none() && !self.demo {
            self.drives = probe::drives();
            self.disks.clear();
        }
    }

    /// The drives of files that stay when drive `i` is picked.
    fn other_drives(&self, i: usize) -> Vec<discovery_core::drives::DataDrive> {
        use discovery_core::drives;
        let Some(target) = self.drives.get(i).map(|d| d.path.clone()) else { return Vec::new() };
        if self.demo {
            let json = r#"{"blockdevices":[{"name":"demo1","path":"/dev/demo1","type":"disk","tran":"sata","size":4000787030016,"children":[{"name":"demo1p1","path":"/dev/demo1p1","type":"part","fstype":"ext4","label":"Games","uuid":"demo-uuid","size":4000785104896}]}]}"#;
            return drives::find(json, &[&target]);
        }
        let live = probe::live_disk();
        let mut skip = vec![target.as_str()];
        if let Some(l) = live.as_deref() {
            skip.push(l);
        }
        drives::find(&drives::lsblk(), &skip)
    }

    // ------------------------------------------------------------ update

    /// A new step starts at its top. The page's scroll area is the same one
    /// for every step, so without this a step opened as far down as the one
    /// before it had been scrolled, with its title and first choices out of
    /// sight.
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let was = self.step;
        let task = self.update_step(msg);
        if self.step == was {
            return task;
        }
        Task::batch([task, scrollable::snap_to(page_scroll(), scrollable::RelativeOffset::START)])
    }

    fn update_step(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Start => self.step = Step::Keyboard,
            Msg::Leave => {
                self.bring_close();
                return iced::exit();
            }
            Msg::Back => {
                self.turn(-1);
                self.look_for_drives();
                self.check_power();
                return self.look_for_apps();
            }
            Msg::Goto(s) => {
                self.step = s;
                self.look_for_drives();
                return self.look_for_apps();
            }
            Msg::Bring(what) => return self.bring_do(what),
            Msg::AppDrives(d) => self.app_drives = d,
            Msg::Next => match self.step {
                Step::Drive if self.drive_problem().is_some() => self.strict_drive = true,
                Step::Restore if self.bring_waits() => self.bring_unopened(),
                Step::Account if !self.account_ok() => self.strict = true,
                Step::Review => {
                    // The drive is checked once more: it may have been changed in Disks since.
                    if self.drive_problem().is_some() {
                        self.strict_drive = true;
                        self.step = Step::Drive;
                    } else {
                        self.check_power();
                        self.run += 1;
                        self.progress = 0.0;
                        self.log_tail.clear();
                        self.log_note.clear();
                        self.stage = "Preparing the drive".into();
                        self.step = Step::Installing;
                    }
                }
                _ => {
                    self.turn(1);
                    self.look_for_drives();
                    return self.look_for_apps();
                }
            },
            Msg::Zone(z) => {
                self.zone_time = probe::time_in(&z.id);
                self.zone = Some(z);
                self.zone_edited = true;
                self.zone_auto = false;
            }
            Msg::Layout(k) => {
                if !self.demo {
                    probe::apply_layout_now(&k);
                }
                self.layout = Some(k);
                self.kb_query.clear();
                self.kb_more = false;
            }
            Msg::KbQuery(q) => self.kb_query = q,
            Msg::KbMore => {
                self.kb_more = !self.kb_more;
                self.kb_query.clear();
            }
            Msg::Lang(l) => {
                if !self.clock_edited {
                    self.clock12 = probe::twelve_hour(l.code);
                }
                self.lang = l;
            }
            Msg::KbTest(s) => self.kb_test = s,
            // Not the drive the files are to come from.
            Msg::Drive(i) if self.drives.get(i).is_some_and(|d| self.has_the_backup(d)) => {}
            Msg::Drive(i) => {
                if self.drive != Some(i) || !self.disks.contains_key(&i) {
                    self.drive = Some(i);
                    self.strict_drive = false;
                    self.mode = None;
                    return self.probe_drive(i);
                }
            }
            // An answer from before the drives were looked for again: another
            // drive may have that place in the list now.
            Msg::Probed(i, Some(d)) if self.drives.get(i).is_none_or(|x| x.path != d.path) => {}
            Msg::Probed(i, d) => {
                // A slower answer for a drive picked earlier must not end the wait for this one.
                if self.probing == Some(i) {
                    self.probing = None;
                }
                match d {
                    Some(d) => {
                        self.disks.insert(i, d);
                    }
                    None => {
                        self.disks.remove(&i);
                    }
                }
                if self.drive == Some(i) {
                    self.drive_read();
                }
            }
            Msg::Mode(m) => {
                self.mode = Some(m);
                self.strict_drive = false;
            }
            Msg::Room(gb) => self.room_gb = gb,
            Msg::Replace(n) => self.replace = Some(n),
            Msg::More => self.more = !self.more,
            Msg::Swap(s) => self.swap = s,
            Msg::BitlockerOk(on) => self.bitlocker_ok = on,
            Msg::ManRole(i, role) => self.manual.set_role(i, role),
            Msg::ManErase(i, on) => self.manual.set_erase(i, on),
            Msg::ManDelete(i) => {
                // A size typed for this partition must not show again in the next one made in its place.
                if let Some(start) = self.manual.slots.get(i).map(|s| s.start) {
                    self.man_sizes.remove(&start);
                }
                self.manual.delete(i);
            }
            Msg::ManCreate(i) => {
                let size = self.manual.slots.get(i).map(|s| s.size).unwrap_or(0);
                self.manual.create(i, size);
            }
            Msg::ManSize(i, typed) => {
                if let Some(start) = self.manual.slots.get(i).map(|s| s.start) {
                    if let Ok(gb) = typed.trim().replace(',', ".").parse::<f64>() {
                        if gb > 0.0 && gb < 1.0e6 {
                            self.manual.resize(i, (gb * 1.0e9) as u64);
                        }
                    }
                    self.man_sizes.insert(start, typed);
                }
            }
            Msg::ManReset => {
                if let Some(d) = self.disk().cloned() {
                    self.manual = disk::Manual::from_disk(&d);
                    self.man_sizes.clear();
                }
            }
            Msg::OpenDisks => {
                if !self.demo {
                    let _ = Command::new("gnome-disks").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
                }
            }
            Msg::HwReport => {
                // Saved in Downloads/discovery-reports and opened in the text editor.
                if !self.demo {
                    let _ = Command::new("discovery").args(["report", "--open"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
                }
            }
            Msg::Rescan => {
                // "Try again" after a failed install: the drive may be half
                // changed, so it is read afresh and the choice made again.
                if self.step == Step::Failed {
                    self.step = Step::Drive;
                }
                if !self.demo {
                    let was = self.drive.and_then(|i| self.drives.get(i)).cloned();
                    self.drives = probe::drives();
                    self.disks.clear();
                    let keep = same_drive(was.as_ref(), &self.drives);
                    self.drive = keep;
                    self.mode = None;
                    if let Some(i) = keep {
                        return self.probe_drive(i);
                    }
                }
            }
            Msg::Checks => {
                self.checks_open = !self.checks_open;
                self.check_power();
            }
            Msg::Booted(online, zone) => {
                // Asked as the window opened, maybe before the cable was ready: Msg::Net knows better about "no".
                self.online |= online;
                if let (Some(id), false) = (zone, self.zone_edited) {
                    if let Some(z) = probe::zones().into_iter().find(|z| z.id == id) {
                        self.zone_time = probe::time_in(&z.id);
                        self.zone = Some(z);
                        self.zone_auto = true;
                    }
                }
            }
            Msg::Net(online) => {
                let was = std::mem::replace(&mut self.online, online);
                if online && !was && !self.zone_edited {
                    return self.boot();
                }
            }
            Msg::WifiToggle => {
                self.wifi_open = !self.wifi_open;
                self.wifi_note.clear();
                if self.wifi_open {
                    return self.scan_wifi();
                }
            }
            Msg::WifiScan => return self.scan_wifi(),
            Msg::Nets(nets, online) => {
                self.wifi_busy = false;
                self.nets = nets;
                let was = self.online;
                self.online = online;
                // Newly online: the time zone can now be found.
                if online && !was && !self.zone_edited {
                    return self.boot();
                }
            }
            Msg::WifiPick(ssid) => {
                self.wifi_pick = ssid;
                self.wifi_pw.clear();
                self.wifi_note.clear();
            }
            Msg::WifiPw(p) => self.wifi_pw = p,
            Msg::WifiJoin => {
                if !self.demo && !self.wifi_pick.is_empty() && !self.wifi_busy {
                    self.wifi_busy = true;
                    self.wifi_note.clear();
                    let (ssid, pw) = (self.wifi_pick.clone(), std::mem::take(&mut self.wifi_pw));
                    return Task::perform(async move { probe::connect(&ssid, &pw) }, Msg::WifiJoined);
                }
            }
            Msg::WifiJoined(r) => {
                self.wifi_busy = false;
                match r {
                    Ok(()) => {
                        self.wifi_pick.clear();
                        return self.scan_wifi();
                    }
                    Err(why) => self.wifi_note = why,
                }
            }
            Msg::BigText => self.big_text = !self.big_text,
            Msg::Clock(twelve) => {
                self.clock12 = twelve;
                self.clock_edited = true;
            }
            Msg::Firmware(on) => self.firmware = on,
            Msg::Nvidia(on) => self.nvidia = on,
            Msg::Details => {
                self.details = !self.details;
                self.read_log();
            }
            Msg::CopyLog => {
                self.log_note = "Copied. Paste it into a message or a note.".into();
                return iced::clipboard::write(self.whole_log());
            }
            Msg::SaveLog => {
                self.log_note = match more::log_destination() {
                    Some(dir) => {
                        let to = dir.join("discovery-install-log.txt");
                        match std::fs::write(&to, self.whole_log()) {
                            Ok(()) => format!("Saved as {}", to.display()),
                            Err(_) => "That drive could not be written to. Use Copy the log instead.".to_string(),
                        }
                    }
                    None => "The stick you started from cannot be written to. Plug in another USB drive, open it once in Files, then press Save the log again.".to_string(),
                };
            }
            Msg::AddApps => {
                let picks = self.new_picks();
                let parts = self.new_parts();
                if !(picks.is_empty() && parts.is_empty()) && !self.apps_busy {
                    if self.demo {
                        self.apps_note = "Demonstration: nothing was added.".into();
                        return Task::none();
                    }
                    self.apps_busy = true;
                    self.apps_note.clear();
                    return Task::perform(
                        async move {
                            let mut argv: Vec<String> = vec!["pkexec".into(), "/usr/bin/discovery".into(), "apps".into(), "--add".into()];
                            argv.extend(picks.iter().map(|id| format!("app/{id}")));
                            argv.extend(parts);
                            let refs: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
                            match discovery_core::util::run(&refs) {
                                Ok(o) if o.code == 0 => Ok(()),
                                Ok(o) if o.code == 126 || o.code == 127 => Err("Nothing was added: the password prompt was closed.".to_string()),
                                Ok(o) => Err(not_added(&o.err)),
                                Err(e) => Err(not_added(&e.to_string())),
                            }
                        },
                        Msg::AppsAdded,
                    );
                }
            }
            Msg::AppsAdded(r) => {
                self.apps_busy = false;
                match r {
                    Ok(()) => {
                        let picks = self.new_picks();
                        self.have.extend(picks);
                        let parts = self.new_parts();
                        self.have_parts.extend(parts);
                        self.apps_note = "Added. They download in the background and appear in your apps when ready; Ground Control's Home page shows how far along they are.".into();
                    }
                    Err(why) => self.apps_note = why,
                }
            }
            Msg::Repair => {
                self.step = Step::Repair;
                self.rep = more::Repair::default();
                if self.demo {
                    self.rep.looked = true;
                } else {
                    return Task::perform(async { repair::call::<Vec<Found>>(&["find"], None).unwrap_or_default() }, Msg::RepFound);
                }
            }
            Msg::RepFound(found) => {
                self.rep.found = found;
                self.rep.looked = true;
            }
            Msg::RepPick(i) => self.rep.pick = i,
            Msg::RepPw(p) => self.rep.pw = p,
            Msg::RepOpen => {
                if let Some(f) = self.rep.found.get(self.rep.pick).cloned() {
                    if !self.demo && !self.rep.busy {
                        self.rep.busy = true;
                        self.rep.error.clear();
                        let pw = std::mem::take(&mut self.rep.pw);
                        return Task::perform(async move { repair::call::<Opened>(&["open", &f.dev], Some(&pw)) }, Msg::RepOpened);
                    }
                }
            }
            Msg::RepOpened(r) => {
                // Left with "Back to the start" while it was being unlocked:
                // not kept open, or an installation could not use the drive.
                if !std::mem::take(&mut self.rep.busy) && r.is_ok() && !self.demo {
                    let _ = repair::call::<bool>(&["close"], None);
                    return Task::none();
                }
                match r {
                    Ok(o) => {
                        self.rep.opened = Some(o);
                        self.rep.error.clear();
                    }
                    Err(why) => {
                        // "Start this one" says it worked before the answer is in: take that back.
                        self.rep.note.clear();
                        self.rep.error = why;
                    }
                }
            }
            Msg::RepStart(id) => {
                if !self.demo && !self.rep.busy {
                    self.rep.busy = true;
                    self.rep.note = "That build starts the next time this computer starts. Take out the USB stick when you restart.".into();
                    return Task::perform(async move { repair::call::<Opened>(&["start", &id], None) }, Msg::RepOpened);
                }
            }
            Msg::RepFix => {
                if !self.demo && !self.rep.busy {
                    self.rep.busy = true;
                    self.rep.note.clear();
                    return Task::perform(async { repair::call::<String>(&["fix-boot"], None) }, Msg::RepFixed);
                }
            }
            Msg::RepFixed(r) => {
                self.rep.busy = false;
                match r {
                    Ok(done) => {
                        self.rep.note = done;
                        self.rep.error.clear();
                    }
                    Err(why) => self.rep.error = why,
                }
            }
            Msg::RepFiles => {
                if let (Some(o), false) = (&self.rep.opened, self.demo) {
                    let _ = Command::new("cosmic-files").arg(&o.home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
                }
            }
            Msg::RepTerminal => {
                if let (Some(o), false) = (&self.rep.opened, self.demo) {
                    let _ = Command::new("cosmic-term").args(["-e", "sudo", "arch-chroot", &o.target]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
                }
            }
            Msg::RepClose => {
                if !self.demo && repair::call::<bool>(&["close"], None) == Ok(false) && self.rep.opened.is_some() {
                    self.rep.note.clear();
                    self.rep.error = "The drive is still in use, so it could not be locked. Close the terminal and any window that shows your files, then try again.".into();
                    return Task::none();
                }
                self.rep = more::Repair::default();
                self.step = Step::Welcome;
            }
            Msg::Name(s) => {
                self.name = s;
                if !self.user_edited {
                    self.user = probe::username_from(&self.name, &self.taken);
                }
                if !self.host_edited {
                    self.host = probe::hostname_from(&self.user);
                }
            }
            Msg::User(s) => {
                self.user = s.to_lowercase();
                self.user_edited = true;
                if !self.host_edited {
                    self.host = probe::hostname_from(&self.user);
                }
            }
            Msg::Host(s) => {
                self.host = s;
                self.host_edited = true;
            }
            Msg::Pw(s) => self.pw = s,
            Msg::Pw2(s) => self.pw2 = s,
            Msg::ShowPw => self.show_pw = !self.show_pw,
            Msg::Encrypt(on) => {
                self.encrypt = on;
                if !on {
                    self.once = false;
                    self.pin_unlock = false;
                }
            }
            Msg::Once(on) => self.once = on,
            Msg::SecureBoot(on) => {
                self.secure_boot = on;
                if !on {
                    self.pin_unlock = false;
                }
            }
            Msg::PinUnlock(on) => self.pin_unlock = on && self.secure_boot,
            Msg::ExtraProtection => self.xp_open = !self.xp_open,
            Msg::App(id) => {
                // Picks stay as they were while they are being added.
                if self.apps_busy {
                    return Task::none();
                }
                if self.have.contains(&id) {
                    return Task::none();
                }
                if !self.apps.remove(&id) {
                    self.apps.insert(id);
                }
                self.refresh_code();
            }
            Msg::Cat(i) => self.cat = i,
            Msg::RustOnly(on) => self.rust_only = on,
            Msg::TogglePicks => self.show_picks = !self.show_picks,
            Msg::ToggleSetup => {
                self.show_setup = !self.show_setup;
                self.refresh_code();
            }
            Msg::Code(text) => {
                self.code = text;
                self.code_note.clear();
            }
            Msg::CopyCode => {
                self.code_note = "Copied.".into();
                return iced::clipboard::write(self.code.clone());
            }
            Msg::UseCode => match self.catalog.read_setup_code(&self.code) {
                Some(ids) => {
                    self.apps = self.catalog.apps().filter(|a| a.fixed).map(|a| a.id.clone()).collect();
                    // What is already on the computer stays ticked (5.78).
                    self.apps.extend(self.have.iter().cloned());
                    self.apps.extend(ids);
                    self.show_picks = true;
                    self.refresh_code();
                    self.code_note = "Done. Your picks are listed above.".into();
                }
                None => self.code_note = "That code doesn't look right. It starts with DOS1-.".into(),
            },
            Msg::Extra(id, on) => {
                // Picks stay as they were while they are being added.
                if self.apps_busy {
                    return Task::none();
                }
                if on {
                    self.extras.insert(id);
                } else {
                    self.extras.remove(&id);
                }
            }
            Msg::Part(key, on) => {
                // Picks stay as they were while they are being added.
                if self.apps_busy {
                    return Task::none();
                }
                if on {
                    self.parts.insert(key);
                } else {
                    self.parts.remove(&key);
                }
            }
            Msg::PickOne(extra, group, part) => {
                // Picks stay as they were while they are being added.
                if self.apps_busy {
                    return Task::none();
                }
                if let Some(e) = self.catalog.extras.iter().find(|e| e.id == extra) {
                    for p in e.in_group(&group) {
                        self.parts.remove(&format!("{extra}/{}", p.id));
                    }
                    if !part.is_empty() {
                        self.parts.insert(format!("{extra}/{part}"));
                    }
                }
            }
            Msg::HwOpen => self.hw_open = !self.hw_open,
            Msg::Open(id) => {
                if !self.open.remove(&id) {
                    self.open.insert(id);
                }
            }
            Msg::Backend(ev) => match ev {
                Event::Progress { percent, stage } => {
                    self.progress = percent.clamp(0.0, 100.0);
                    self.stage = stage;
                    self.check_power();
                    if self.details {
                        self.read_log();
                    }
                }
                Event::Files { back, left } => (self.bring.back, self.bring.left) = (back, left),
                Event::Done => {
                    self.progress = 100.0;
                    self.pw.clear();
                    self.pw2.clear();
                    self.step = Step::Done;
                }
                Event::Error { message, log } => {
                    let mut c = message.chars();
                    self.error = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
                    self.error_log = log;
                    self.read_log();
                    self.step = Step::Failed;
                }
            },
            Msg::Restart => {
                if !self.demo {
                    // Straight away: everything is written and the new drive is
                    // closed. Where the stick's system didn't fit in memory, an
                    // orderly shutdown still reads from the stick, and the page
                    // says to pull that out: it then hung on a black screen (5.177).
                    let now = Command::new("sudo").args(["-n", "systemctl", "reboot", "--force", "--force"]).status();
                    if !now.is_ok_and(|s| s.success()) {
                        let _ = Command::new("systemctl").arg("reboot").status();
                    }
                }
                return iced::exit();
            }
            Msg::CloseRequested => {
                // Closing halfway through would leave the drive unusable.
                if self.step != Step::Installing {
                    if self.rep.opened.is_some() && !self.demo {
                        let _ = repair::call::<bool>(&["close"], None);
                    }
                    self.bring_close();
                    return iced::exit();
                }
            }
            Msg::Resized(size) => self.narrow = size.width < 680.0,
            Msg::Tab(back) => return if back { iced::widget::focus_previous() } else { iced::widget::focus_next() },
        }
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        let mut subs = vec![
            window::close_requests().map(|_| Msg::CloseRequested),
            window::resize_events().map(|(_, size)| Msg::Resized(size)),
            iced::keyboard::on_key_press(|key, mods| match key {
                iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab) => Some(Msg::Tab(mods.shift())),
                _ => None,
            }),
        ];
        // Drives with a backup are looked for until the installation starts.
        if !self.demo && !self.apps_only && !matches!(self.step, Step::Installing | Step::Done | Step::Failed | Step::Repair) {
            subs.push(bring::plugs());
            subs.push(more::connection());
        }
        if self.step == Step::Installing {
            let cfg = self.config();
            let demo = self.demo;
            subs.push(Subscription::run_with_id(
                ("install", self.run),
                iced::stream::channel(64, move |mut out| async move {
                    let (tx, mut rx) = mpsc::unbounded::<Event>();
                    std::thread::spawn(move || run_backend(cfg, demo, tx));
                    while let Some(ev) = rx.next().await {
                        let _ = out.send(Msg::Backend(ev)).await;
                    }
                    std::future::pending::<()>().await;
                }),
            ));
        }
        Subscription::batch(subs)
    }

    // ------------------------------------------------------------ view

    /// The app picker alone, as opened from the welcome window.
    fn apps_only_view(&self) -> Element<'_, Msg> {
        let pad = if self.narrow { 18.0 } else { 34.0 };
        let (apps, parts) = (self.new_picks().len(), self.new_parts().len());
        let n = apps + parts;
        let words = match (apps, parts) {
            (0, 0) => "Pick something to add".to_string(),
            (a, 0) => format!("Add {a} app{}", if a == 1 { "" } else { "s" }),
            _ => format!("Add {n} item{}", if n == 1 { "" } else { "s" }),
        };
        let mut add = button(style::label(&words, 14.5)).padding([12, 24]).height(48).style(style::primary);
        if n > 0 && !self.apps_busy {
            add = add.on_press(Msg::AddApps);
        }
        let note = if self.apps_busy { "Asking for your password\u{2026}".to_string() } else { self.apps_note.clone() };
        // The words get what the buttons leave, never the other way round; in
        // a small window they stand above them.
        let close = button(style::label("Close", 14.5)).padding([12, 24]).height(48).style(style::plain).on_press(Msg::Leave);
        let above = self.narrow && !note.is_empty();
        let note = text(note).size(14).color(MUTED);
        let foot: Element<'_, Msg> = if above {
            column![note, row![close, horizontal_space(), add].spacing(16).align_y(Alignment::Center)].spacing(10).into()
        } else {
            row![close, container(note).width(Length::Fill).align_x(Alignment::End), add].spacing(16).align_y(Alignment::Center).into()
        };
        // Two tabs: apps, and the use cases from the installer.
        let tab = |label: &'static str, step: Step| button(text(label).font(BOLD).size(14.5)).padding([8, 18]).style(style::pick(self.step == step)).on_press(Msg::Goto(step));
        let tabs = row![tab("Apps", Step::Apps), tab("Use cases", Step::Extras)].spacing(8);
        let body = if self.step == Step::Extras { self.extras_step() } else { self.apps_step() };
        let page = scrollable(container(column![tabs, body].spacing(18)).padding([24.0, pad]).width(Length::Fill)).id(page_scroll()).height(Length::Fill).width(Length::Fill).style(style::scroll);
        iced::widget::stack![crate::fx::backdrop(), container(column![page, container(foot).padding(iced::Padding { top: 12.0, right: pad, bottom: 22.0, left: pad })]).width(Length::Fill).height(Length::Fill).style(style::clear)].into()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        if self.apps_only {
            return self.apps_only_view();
        }
        // How far along the star behind the installer is (star_path.rs).
        let along = match self.step {
            Step::Done => 1.0,
            Step::Installing => 0.45 + self.progress / 100.0 * 0.55,
            Step::Welcome => 0.0,
            // On the pages of choices it passes between Back and Continue.
            s => 0.18 + (s.stop() as f32 - 1.0) / 6.0 * 0.27,
        };
        // Skyglass (5.114): on a wide window the steps run down the left
        // side; a narrow one keeps the header with the steps along a line.
        let side = !self.narrow;
        let sky = canvas(Sky { stop: self.step.stop(), complete: self.step == Step::Done })
            .width(Length::Fill)
            .height(if self.narrow { 118.0 } else { 128.0 });
        // Internet and larger text are within reach from every screen.
        let sky: Element<'_, Msg> = if side {
            container(self.header_buttons()).width(Length::Fill).align_x(Alignment::End).padding(iced::Padding { top: 16.0, right: 22.0, bottom: 0.0, left: 22.0 }).into()
        } else {
            stack![sky, container(self.header_buttons()).width(Length::Fill).align_x(Alignment::End).padding([12, 18])].into()
        };

        let body: Element<'_, Msg> = match self.step {
            Step::Welcome => self.welcome(),
            Step::Keyboard => self.keyboard_step(),
            Step::Restore => self.bring_step(),
            Step::Region => self.region(),
            Step::Drive => self.drive_step(),
            Step::Account => self.account(),
            Step::Apps => self.apps_step(),
            Step::Extras => self.extras_step(),
            Step::Review => self.review(),
            Step::Installing => self.installing(),
            Step::Done => self.done(),
            Step::Failed => self.failed(),
            Step::Repair => self.repair_step(),
        };
        let pad = if self.narrow { 18.0 } else { 34.0 };
        let mut page = crate::fx::Rise::new(self.step as u64).spacing(16);
        if self.demo {
            page = page.push(
                container(small("Demonstration. This is not a DiscoveryOS USB session, so nothing on this computer will be changed.", AMBER))
                    .padding([8, 12])
                    .width(Length::Fill)
                    .style(style::warn),
            );
        }
        if self.wifi_open {
            page = page.push(self.wifi_panel());
        }
        if let Some(strip) = self.bring_strip() {
            page = page.push(strip);
        }
        page = page.push(body);
        let scroll = scrollable(container(page).padding([24.0, pad]).width(Length::Fill)).id(page_scroll()).height(Length::Fill).width(Length::Fill).style(style::scroll);

        let mut layout = Column::new().push(sky).push(scroll);
        if !matches!(self.step, Step::Welcome | Step::Installing | Step::Done | Step::Failed | Step::Repair) {
            let (label, red) = match self.step {
                Step::Review => self.install_button(),
                _ => ("Continue", false),
            };
            let next = button(style::label(label, 14.5)).padding([12, 26]).height(48).style(if red { style::danger } else { style::primary }).on_press(Msg::Next);
            let next: Element<'_, Msg> = if red { crate::fx::pop(next) } else { crate::fx::glow(next) };
            // The picks summary sits further down the Apps page, so keep a count in view.
            let note = if self.step == Step::Apps {
                let n = self.picked().len();
                format!("{n} app{} picked", if n == 1 { "" } else { "s" })
            } else {
                String::new()
            };
            let back = crate::fx::pop(button(style::label("Back", 14.5)).padding([12, 24]).height(48).style(style::plain).on_press(Msg::Back));
            layout = layout.push(
                container(row![back, horizontal_space(), text(note).size(14).color(MUTED), next].spacing(16).align_y(Alignment::Center))
                    .padding(iced::Padding { top: 12.0, right: pad, bottom: 22.0, left: pad }),
            );
        }
        let quiet = !matches!(self.step, Step::Welcome | Step::Installing | Step::Done);
        let scene = crate::star_path::star_path(along, self.step == Step::Done, quiet, if side { STEPS_W } else { 0.0 });
        if side {
            // Duskfall: no outline between the steps and the page.
            return iced::widget::stack![crate::fx::backdrop(), scene, container(row![self.side_steps(), layout]).width(Length::Fill).height(Length::Fill).style(style::clear)].into();
        }
        iced::widget::stack![crate::fx::backdrop(), scene, container(layout).width(Length::Fill).height(Length::Fill).style(style::clear)].into()
    }

    /// The steps down the left side (Skyglass, 5.114): finished ones carry the
    /// aurora check, the current one sits on the glass highlight.
    fn side_steps(&self) -> Element<'_, Msg> {
        let now = self.step.stop();
        let done_all = self.step == Step::Done;
        let mut col = Column::new().spacing(2).push(container(canvas(Brand).width(Length::Fill).height(44)).padding(iced::Padding { top: 0.0, right: 0.0, bottom: 14.0, left: 4.0 }));
        for (i, name) in crate::sky::STOPS.iter().enumerate() {
            let done = done_all || i < now;
            let cur = !done_all && i == now;
            let mark: Element<'_, Msg> = if done {
                container(text("\u{2713}").font(style::SYMBOL_BOLD).size(12).color(style::ink()))
                    .width(22)
                    .height(22)
                    .center_x(22)
                    .center_y(22)
                    .style(|_: &iced::Theme| container::Style { background: Some(style::aurora_diag()), border: iced::Border { radius: 11.0.into(), ..Default::default() }, ..Default::default() })
                    .into()
            } else {
                container(text(format!("{}", i + 1)).font(BOLD).size(11).color(if cur { style::ink() } else { MUTED }))
                    .width(22)
                    .height(22)
                    .center_x(22)
                    .center_y(22)
                    .style(move |_: &iced::Theme| container::Style {
                        background: if cur { Some(TEXT.into()) } else { None },
                        border: iced::Border { color: if cur { TEXT } else { style::alpha(TEXT, 0.45) }, width: if cur { 0.0 } else { 1.5 }, radius: 11.0.into() },
                        ..Default::default()
                    })
                    .into()
            };
            // Duskfall: sentence case; the current step on a raised surface in accent 1.
            let label = text(*name).font(if cur { style::MEDIUM } else { BODY }).size(14.5).color(if cur { style::a1() } else if done { TEXT } else { MUTED });
            col = col.push(
                container(row![mark, label].spacing(12).align_y(Alignment::Center))
                    .padding([10, 12])
                    .width(Length::Fill)
                    .style(move |_: &iced::Theme| container::Style {
                        background: if cur { Some(style::CARD.into()) } else { None },
                        border: iced::Border { color: iced::Color::TRANSPARENT, width: 0.0, radius: style::R_BTN.into() },
                        shadow: if cur { style::SHADOW_CONTACT } else { iced::Shadow::default() },
                        ..Default::default()
                    }),
            );
        }
        container(col).padding([18, 14]).width(STEPS_W).height(Length::Fill).style(|_: &iced::Theme| container::Style { background: Some(style::alpha(style::VOID, 0.28).into()), ..Default::default() }).into()
    }

    fn pair<'a>(&self, a: Element<'a, Msg>, b: Element<'a, Msg>) -> Element<'a, Msg> {
        if self.narrow {
            column![a, b].spacing(20).into()
        } else {
            row![container(a).width(Length::FillPortion(1)), container(b).width(Length::FillPortion(1))].spacing(20).into()
        }
    }

    fn welcome(&self) -> Element<'_, Msg> {
        let main = button(
            column![text("Install DiscoveryOS").font(DISPLAY).size(19), text("About 10 minutes").size(14).color(MUTED)].spacing(4),
        )
        .padding([20, 22])
        .width(Length::Fill)
        .style(style::choice_main)
        .on_press(Msg::Start);
        let explore = button(
            column![
                text("Keep Exploring").font(DISPLAY).size(19),
                text("Install later").size(14).color(MUTED)
            ]
            .spacing(4),
        )
        .padding([20, 22])
        .width(Length::Fill)
        .style(style::choice)
        .on_press(Msg::Leave);
        let col = column![
            h1("Welcome to DiscoveryOS"),
            lede("Running from the USB stick. Nothing changes until you choose Install."),
            Space::with_height(4),
            self.pair(container(main).padding(1.5).width(Length::Fill).style(style::aurora_edge(style::R_M)).into(), explore.into()),
            self.precheck_line(),
            small("You can reopen this window any time from Install DiscoveryOS in your apps.", MUTED),
        ]
        .spacing(14);
        let col = col.push(
            row![
                text("Already have DiscoveryOS on this computer and it won't start?").size(14).color(TEXT2),
                button(text("Repair this computer").size(14)).padding(0).style(style::link).on_press(Msg::Repair)
            ]
            .spacing(8)
            .wrap(),
        );
        let col = col.push(
            row![
                text("Asking for help, or checking this computer first?").size(14).color(TEXT2),
                button(text("Hardware report").size(14)).padding(0).style(style::link).on_press(Msg::HwReport)
            ]
            .spacing(8)
            .wrap(),
        );
        col.into()
    }

    fn region(&self) -> Element<'_, Msg> {
        let zone = field(
            "Time zone",
            combo_box(&self.zones, "Type a city", self.zone.as_ref(), Msg::Zone)
                .padding(11)
                .size(15.0)
                .input_style(style::input)
                .menu_style(style::dropdown)
                .into(),
            match (self.zone_time.is_empty(), self.zone_auto) {
                (true, _) => String::new(),
                (false, true) => format!("Found from your internet connection. It's {} there.", self.zone_time),
                (false, false) => format!("It's {} there.", self.zone_time),
            },
            if self.zone_auto { GREEN } else { MUTED },
        );
        let lang = field(
            "Language",
            pick_list(LANGS, Some(self.lang.clone()), Msg::Lang)
                .padding(11)
                .text_size(15.0)
                .width(Length::Fill)
                .style(style::select)
                .menu_style(style::dropdown)
                .into(),
            "For menus, dates and numbers. This installer stays in English.".into(),
            MUTED,
        );

        let chip = |label: &'static str, on: bool, msg: Msg| button(text(label).font(style::pick_font(on)).size(15)).padding([9, 15]).style(style::pick(on)).on_press(msg);
        let clock = field(
            "Clock",
            row![chip("12-hour (3:15 PM)", self.clock12, Msg::Clock(true)), chip("24-hour (15:15)", !self.clock12, Msg::Clock(false))].spacing(8).into(),
            "Follows the language unless you change it.".into(),
            MUTED,
        );
        let lead = if self.zone_auto {
            "These were filled in for you. Change anything that isn't right."
        } else {
            "This sets your clock and the language of menus, dates and numbers."
        };
        column![h1("Where are you?"), lede(lead), self.pair(zone, lang), self.pair(clock, Space::with_height(0).into())].spacing(18).into()
    }

    /// The keyboard has its own step, first, so that everything typed after
    /// it (name, password) comes out as the keys say.
    fn keyboard_step(&self) -> Element<'_, Msg> {
        let current = self.layout.as_ref();
        let cur_layout = current.map(|k| k.layout.as_str()).unwrap_or("us");
        let in_families = keyboard::FAMILIES.iter().any(|(l, _)| *l == cur_layout);
        let chip = |label: String, on: bool, msg: Msg| button(text(label).font(style::pick_font(on)).size(15)).padding([9, 15]).style(style::pick(on)).on_press(msg);

        // Language: the common ones as buttons, the rest behind "More".
        let mut langs = Row::new().spacing(8);
        for (layout, label) in keyboard::FAMILIES {
            if let Some(base) = self.layouts.iter().find(|k| k.layout == *layout && k.variant.is_empty()) {
                langs = langs.push(chip(label.to_string(), cur_layout == *layout, Msg::Layout(base.clone())));
            }
        }
        if !in_families {
            // A language picked through "More" joins the row while it is in use.
            let name = self.layouts.iter().find(|k| k.layout == cur_layout && k.variant.is_empty()).map(|k| k.name.clone()).unwrap_or_else(|| cur_layout.to_string());
            langs = langs.push(chip(name, true, Msg::KbMore));
        }
        langs = langs.push(chip(if self.kb_more { "Close the list".to_string() } else { "More\u{2026}".to_string() }, false, Msg::KbMore));
        let mut col = column![
            h1("Choose your keyboard"),
            lede("Pick the language printed on your keys, then the way you type on it. It switches straight away."),
            text("Language").font(BOLD).size(14.5),
            langs.wrap()
        ]
        .spacing(12);

        if self.kb_more {
            const SHOWN: usize = 6;
            let mut list = Column::new().spacing(2);
            let hits = keyboard::search(&self.layouts, &self.kb_query);
            for k in hits.iter().take(SHOWN) {
                list = list.push(
                    button(text(&k.name).size(14.5)).padding([8, 12]).width(Length::Fill).style(style::result_row(current == Some(*k))).on_press(Msg::Layout((*k).clone())),
                );
            }
            if self.kb_query.trim().is_empty() {
                list = list.push(container(small("Type a language, a country or a layout name.", MUTED)).padding([8, 12]));
            } else if hits.is_empty() {
                list = list.push(container(small("No keyboard has that name. Try a language or a country.", MUTED)).padding([8, 12]));
            } else if hits.len() > SHOWN {
                list = list.push(container(small(format!("{} more. Keep typing to narrow it down.", hits.len() - SHOWN), MUTED)).padding([6, 12]));
            }
            col = col.push(
                container(
                    column![
                        text_input("Search every keyboard, for example Hungarian or Japanese", &self.kb_query).on_input(Msg::KbQuery).padding(11).size(15).style(style::input),
                        list
                    ]
                    .spacing(6),
                )
                .padding(12)
                .width(Length::Fill)
                .style(style::inset),
            );
        }

        // Style: only shown when the language has well-known alternatives.
        let styles = keyboard::styles_for(&self.layouts, cur_layout);
        if styles.len() > 1 {
            let mut row = Row::new().spacing(8);
            let listed = current.map(|c| styles.iter().any(|(k, _)| k == c)).unwrap_or(false);
            for (k, label) in &styles {
                row = row.push(chip(label.clone(), current == Some(k), Msg::Layout(k.clone())));
            }
            if let (false, Some(c)) = (listed, current) {
                row = row.push(chip(c.name.clone(), true, Msg::KbMore));
            }
            col = col.push(text("Style").font(BOLD).size(14.5)).push(row.wrap());
        }

        // A picture of the top row of letters, to recognise the layout by.
        let mut card = Column::new().spacing(10);
        if let Some(row) = current.and_then(|k| keyboard::top_row(&k.layout, &k.variant)) {
            let differs = keyboard::differs_from_qwerty(&row);
            let mut keys = Row::new().spacing(4);
            for (i, cap) in row.iter().enumerate() {
                keys = keys.push(
                    container(text(*cap).font(DISPLAY).size(13.5).color(if differs[i] { soft() } else { TEXT }))
                        .center_x(if self.narrow { 22 } else { 28 })
                        .center_y(28)
                        .style(style::keycap(differs[i])),
                );
            }
            // Small keys on the same line as their label, so the box to try it sits close below.
            card = card.push(row![text("Your top row types").font(BOLD).size(14.5), keys].spacing(12).align_y(Alignment::Center).wrap());
            if differs.iter().any(|d| *d) {
                card = card.push(small("Highlighted keys differ from a standard English keyboard.", MUTED));
            }
        } else if let Some(k) = current {
            card = card.push(text(format!("Using {}", k.name)).font(BOLD).size(14.5));
        }
        card = card.push(
            text_input("Try it here: type a few letters and symbols to check they match", &self.kb_test).on_input(Msg::KbTest).padding(11).size(15).style(style::input),
        );
        col = col.push(crate::fx::lined(container(card).padding(20).width(Length::Fill).style(style::card), style::R_S));
        col.push(small("Used everywhere, including the unlock screen at startup. You can change it later in Settings.", MUTED)).into()
    }

    fn account(&self) -> Element<'_, Msg> {
        let name_hint = if self.strict && self.name.trim().is_empty() { ("Type your name.".to_string(), RED) } else { (String::new(), MUTED) };
        let name = field(
            "Your name",
            text_input("Your first and last name", &self.name).on_input(Msg::Name).padding(11).size(15).style(style::input).into(),
            name_hint.0,
            name_hint.1,
        );
        let user_hint = match self.user_problem() {
            Some(p) if self.strict || (self.user_edited && !self.user.is_empty()) => (p.to_string(), RED),
            _ => ("What you type to sign in.".to_string(), MUTED),
        };
        let user = field(
            "Sign-in name",
            text_input("sam", &self.user).on_input(Msg::User).padding(11).size(15).style(style::input).into(),
            user_hint.0,
            user_hint.1,
        );
        let host_hint = match self.host_problem() {
            Some(p) if self.strict || (self.host_edited && !self.host.is_empty()) => (p.to_string(), RED),
            _ => ("How it appears on your network.".to_string(), MUTED),
        };
        let host = field(
            "Name this computer",
            text_input("sam-computer", &self.host).on_input(Msg::Host).padding(11).size(15).style(style::input).into(),
            host_hint.0,
            host_hint.1,
        );
        let len = self.pw.chars().count();
        let pw_hint = if len >= 8 {
            ("Long enough.".to_string(), GREEN)
        } else if len > 0 || self.strict {
            (format!("Add {} more character{}.", 8 - len, if 8 - len == 1 { "" } else { "s" }), if self.strict { RED } else { MUTED })
        } else {
            ("At least 8 characters. Four random words work well.".to_string(), MUTED)
        };
        let pw = field(
            "Password",
            row![
                text_input("", &self.pw).on_input(Msg::Pw).secure(!self.show_pw).padding(11).size(15).style(style::input),
                button(text(if self.show_pw { "Hide" } else { "Show" }).size(14)).padding([11, 14]).style(style::plain).on_press(Msg::ShowPw)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
            pw_hint.0,
            pw_hint.1,
        );
        let pw2_hint = if !self.pw2.is_empty() && self.pw == self.pw2 {
            ("Passwords match.".to_string(), GREEN)
        } else if !self.pw2.is_empty() || self.strict {
            ("The two passwords don't match yet.".to_string(), if self.strict { RED } else { MUTED })
        } else {
            (String::new(), MUTED)
        };
        let pw2 = field(
            "Password again",
            text_input("", &self.pw2).on_input(Msg::Pw2).secure(!self.show_pw).padding(11).size(15).style(style::input).into(),
            pw2_hint.0,
            pw2_hint.1,
        );
        let lock_text = if self.encrypt {
            "Keeps your files private if the computer is lost. If you forget the password, they can't be recovered."
        } else {
            "Anyone who takes the drive can read your files."
        };
        let mut col = column![
            h1("Set up your account"),
            self.pair(name, user),
            self.pair(pw, pw2),
            self.pair(host, Space::with_height(0).into()),
            switch_card("Lock the drive with this password", lock_text, self.encrypt, Msg::Encrypt),
        ]
        .spacing(16);
        if self.encrypt {
            col = col.push(switch_card(
                "Type your password only once at startup",
                "After you unlock the drive, go straight to your desktop instead of signing in again.",
                self.once,
                Msg::Once,
            ));
        }
        // Extra protection. Both are off unless chosen, and neither is needed to use the computer.
        let sb_text = if self.hw.setup_mode || self.demo {
            "Stops anyone tampering with the startup screen to capture your password. This computer is ready for it, so it is set up during installation."
        } else {
            "Stops anyone tampering with the startup screen to capture your password. It needs one change in this computer's firmware settings first, so you finish it after the first start. You'll be shown how."
        };
        // Firmware without Secure Boot (a Steam Deck): nothing here could be
        // finished, so the fold is left out (build 5.32).
        if !self.hw.secure_boot_capable && !self.demo {
            return col.into();
        }
        // Folded away by default: neither is needed to use the computer.
        let summary = if self.secure_boot {
            if self.pin_unlock && self.encrypt { "Secure Boot and PIN unlock are on." } else { "Secure Boot is on." }
        } else {
            "Startup protection and PIN unlock. Both are off."
        };
        col = col.push(fold("Extra protection (optional)", summary.to_string(), self.xp_open, Msg::ExtraProtection));
        if !self.xp_open {
            return col.into();
        }
        col = col.push(switch_card("Secure Boot with this computer's own keys", sb_text, self.secure_boot, Msg::SecureBoot));
        if self.encrypt && (self.hw.tpm || self.demo) {
            if self.secure_boot {
                col = col.push(switch_card(
                    "Unlock the drive with a short PIN",
                    "A PIN kept by this computer's security chip, which limits wrong guesses. Your password still works as a backup. You choose the PIN after the first start; a reminder shows you the one command.",
                    self.pin_unlock,
                    Msg::PinUnlock,
                ));
            } else {
                col = col.push(
                    crate::fx::lined(container(
                        column![
                            text("Unlock the drive with a short PIN").font(BOLD).size(15).color(MUTED),
                            text("Available when Secure Boot is switched on above.").size(14).color(MUTED)
                        ]
                        .spacing(2),
                    )
                    .padding([13, 16])
                    .width(Length::Fill)
                    .style(style::card), style::R_S),
                );
            }
        }
        col.into()
    }

    fn app_card<'a>(&self, a: &'a catalog::App) -> Element<'a, Msg> {
        let on = a.fixed || self.apps.contains(&a.id);
        let hash = a.id.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
        // The app's own icon when the ISO carries it, otherwise its initials.
        let mono: Element<'a, Msg> = match self.icons.get(&a.flatpak) {
            Some(icon) => iced::widget::image(icon.clone()).width(40).height(40).into(),
            // Skyglass tiles: a dark tint with ice initials and a hairline edge.
            None => container(text(initials(&a.name)).font(DISPLAY).size(15).color(style::ICE))
                .center_x(40)
                .center_y(40)
                .style(style::app_tile(style::TILES[hash as usize % style::TILES.len()], 12.0))
                .into(),
        };
        let mut title = Row::new().spacing(6).align_y(Alignment::Center).push(text(&a.name).font(BOLD).size(14.5));
        if a.rust {
            title = title.push(container(text("Rust").font(BOLD).size(11)).padding([1, 7]).style(style::tag(AMBER)));
        }
        if a.acct {
            title = title.push(container(text("Needs an account").size(11)).padding([1, 7]).style(style::tag(MUTED)));
        }
        let foot = if self.have.contains(&a.id) {
            "Already installed".to_string()
        } else if a.fixed {
            "Always included, your default browser".to_string()
        } else {
            let from = if self.on_drive(a) { "On the USB drive".to_string() } else { size_text(a.mb) };
            if a.like.is_empty() { from } else { format!("Like {}  ·  {from}", a.like) }
        };
        let meta = column![title.wrap(), text(&a.text).size(13.5).color(TEXT2), text(foot).size(12.5).color(MUTED)].spacing(3).width(Length::Fill);
        let mark: Element<'a, Msg> = if on { canvas(Icon::new("tick", VOID)).width(14).height(14).into() } else { Space::new(14, 14).into() };
        let tick = container(mark).center_x(22).center_y(22).style(style::tick_mark(on));
        let mut card = button(row![mono, meta, tick].spacing(12).align_y(Alignment::Center))
            .padding([11, 12])
            .width(Length::Fill)
            .style(style::app_card(on));
        if !self.narrow {
            card = card.height(108);
        }
        if !a.fixed {
            card = card.on_press(Msg::App(a.id.clone()));
        }
        card.into()
    }

    fn apps_step(&self) -> Element<'_, Msg> {
        let cat = self.cat.min(self.catalog.app_groups.len().saturating_sub(1));

        // Category tiles.
        let mut tiles: Vec<Element<'_, Msg>> = Vec::new();
        for (i, g) in self.catalog.app_groups.iter().enumerate() {
            let on = i == cat;
            let picked = g.apps.iter().filter(|a| !a.fixed && self.apps.contains(&a.id)).count();
            let icon = container(canvas(Icon::new(&g.id, if on { VOID } else { soft() })).width(18).height(18))
                .center_x(30)
                .center_y(30)
                .style(style::tile(if on { soft() } else { VOID }, 9.0));
            // Only what was picked is counted; an untouched category just shows its name.
            let mut label = Column::new().spacing(1).width(Length::Fill).push(text(&g.name).font(DISPLAY).size(14));
            if picked > 0 {
                label = label.push(text(format!("{picked} picked")).font(BOLD).size(12).color(soft()));
            }
            tiles.push(
                button(row![icon, label].spacing(10).align_y(Alignment::Center))
                    .padding([8, 10])
                    .width(Length::Fill)
                    .height(56)
                    .style(style::tile_card(on))
                    .on_press(Msg::Cat(i))
                    .into(),
            );
        }
        let tiles = grid(tiles, if self.narrow { 2 } else { 4 }, 12);

        // The apps to show: one category, or matches from all of them.
        let mut shown: Vec<&catalog::App> = Vec::new();
        for (i, g) in self.catalog.app_groups.iter().enumerate() {
            for a in &g.apps {
                if self.rust_only && !a.rust {
                    continue;
                }
                if i != cat {
                    continue;
                }
                shown.push(a);
            }
        }
        let title = self.catalog.app_groups.get(cat).map(|g| g.name.clone()).unwrap_or_default();
        let sub = if self.rust_only { "Showing Rust apps only" } else { "Tap any to add it" };
        let rust = button(text(if self.rust_only { "Show all apps" } else { "Only Rust apps" }).size(13.5).color(MUTED)).padding(0).style(style::link).on_press(Msg::RustOnly(!self.rust_only));
        let head = row![text(title).font(DISPLAY).size(18), horizontal_space(), row![text(sub).size(13.5).color(MUTED), rust].spacing(12).align_y(Alignment::Center)]
            .align_y(Alignment::End)
            .wrap();
        let list: Element<'_, Msg> = if shown.is_empty() {
            container(text("Nothing matches. After you install, the app store has thousands more.").size(14.5).color(TEXT2))
                .padding(18)
                .center_x(Length::Fill)
                .into()
        } else {
            grid(shown.into_iter().map(|a| self.app_card(a)).collect(), if self.narrow { 1 } else { 2 }, 20)
        };

        // What's picked so far, and setup codes.
        let picked = self.picked();
        let sum = self.picked_words();
        let top = row![
            column![
                text(format!("{} app{} picked", picked.len(), if picked.len() == 1 { "" } else { "s" })).font(BOLD).size(15),
                text(sum).size(14).color(TEXT2)
            ]
            .spacing(2)
            .width(Length::Fill),
            button(text(if self.show_picks { "Hide your picks" } else { "See your picks" }).size(14.5)).padding(0).style(style::link).on_press(Msg::TogglePicks),
            button(text("Share or use a saved setup").size(14.5)).padding(0).style(style::link).on_press(Msg::ToggleSetup)
        ]
        .spacing(16)
        .align_y(Alignment::Center);
        let mut tray = Column::new().spacing(10).push(if self.narrow { Element::from(top.wrap()) } else { top.into() });
        if self.show_picks {
            let mut chips = Row::new().spacing(6);
            for a in self.catalog.apps().filter(|a| a.fixed) {
                chips = chips.push(container(text(&a.name).size(13.5)).padding([6, 11]).style(style::chip));
            }
            for a in &picked {
                chips = chips.push(
                    container(
                        row![
                            text(&a.name).size(13.5),
                            button(text("\u{00d7}").size(15)).padding([0, 6]).style(style::ghost).on_press(Msg::App(a.id.clone()))
                        ]
                        .spacing(2)
                        .align_y(Alignment::Center),
                    )
                    .padding(iced::Padding { top: 3.0, right: 4.0, bottom: 3.0, left: 11.0 })
                    .style(style::chip),
                );
            }
            tray = tray.push(chips.wrap());
        }
        if self.show_setup {
            tray = tray.push(container(Space::with_height(1)).width(Length::Fill).style(style::line));
            tray = tray.push(
                text("Setting up another computer the same way? Give it this code, or paste one from another DiscoveryOS computer.").size(14).color(TEXT2),
            );
            tray = tray.push(
                row![
                    text_input("DOS1-", &self.code).on_input(Msg::Code).padding(11).size(15).font(BOLD).style(style::input),
                    button(text("Copy").size(14)).padding([11, 14]).style(style::plain).on_press(Msg::CopyCode),
                    button(text("Use this code").size(14)).padding([11, 14]).style(style::plain).on_press(Msg::UseCode)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
            if !self.code_note.is_empty() {
                tray = tray.push(small(&self.code_note, TEXT2));
            }
        }

        column![
            h1(if self.apps_only { "Change your apps" } else { "Pick your apps" }),
            lede(if self.apps_only {
                "What you already have is ticked. Pick more and press Add; they download in the background. To remove an app, use the app store."
            } else {
                "Pick any you like. They download after you restart."
            }),
            tiles,
            head,
            list,
            crate::fx::lined(container(tray).padding(20).width(Length::Fill).style(style::card), style::R_S)
        ]
        .spacing(14)
        .into()
    }

    fn extras_step(&self) -> Element<'_, Msg> {
        let chip = |label: Element<'static, Msg>, on: bool, msg: Msg| button(label).padding([8, 14]).style(style::pick(on)).on_press(msg);
        let mut list = Column::new();
        for (n, e) in self.catalog.extras.iter().enumerate() {
            if n > 0 {
                list = list.push(container(Space::with_height(1)).width(Length::Fill).style(style::line));
            }
            let on = self.extras.contains(&e.id);
            let key = |p: &catalog::Part| format!("{}/{}", e.id, p.id);
            let mut title = Row::new().spacing(8).align_y(Alignment::Center).push(text(&e.name).font(BOLD).size(15));
            if self.have_parts.iter().any(|k| k.starts_with(&format!("{}/", e.id))) {
                title = title.push(container(text("Set up").size(12)).padding([2, 9]).style(style::chip_safe));
            } else if self.suggested.contains(&e.id) {
                title = title.push(container(text("Suggested").size(12)).padding([2, 9]).style(style::chip_hint));
            }
            let id = e.id.clone();
            let head = row![
                column![title, text(&e.text).size(14).color(TEXT2)].spacing(2).width(Length::Fill),
                toggler(on).on_toggle(move |v| Msg::Extra(id.clone(), v)).size(24).style(style::switch)
            ]
            .spacing(16)
            .align_y(Alignment::Center);
            let mut block = Column::new().spacing(0).push(head);
            if on {
                let names: Vec<&str> = e.parts.iter().filter(|p| p.fixed || self.parts.contains(&key(p))).map(|p| p.name.as_str()).collect();
                let summary = if names.is_empty() { "Nothing picked yet.".to_string() } else { format!("Includes {}.", names.join(", ")) };
                let opened = self.open.contains(&e.id);
                let mut line = Row::new().spacing(8).push(text(summary).size(14).color(MUTED));
                if e.parts.iter().any(|p| !p.fixed) || !e.note.is_empty() {
                    line = line.push(button(text(if opened { "Hide options" } else { "Show options" }).size(14)).padding(0).style(style::link).on_press(Msg::Open(e.id.clone())));
                }
                block = block.push(Space::with_height(6)).push(line.wrap());
                if opened {
                    let mut body = Column::new().spacing(12);
                    let mut groups: Option<Column<'_, Msg>> = Some(Column::new().spacing(12));
                    for g in &e.groups {
                        let mut chips = Row::new().spacing(8);
                        if g.one() {
                            let mut any = false;
                            for p in e.in_group(&g.id) {
                                let picked = self.parts.contains(&key(p));
                                any |= picked;
                                let label: Element<'static, Msg> = row![text(p.name.clone()).size(14.5), text(p.text.clone()).size(13).color(MUTED)].spacing(8).align_y(Alignment::Center).into();
                                chips = chips.push(chip(label, picked, Msg::PickOne(e.id.clone(), g.id.clone(), p.id.clone())));
                            }
                            chips = chips.push(chip(text("None").size(14.5).into(), !any, Msg::PickOne(e.id.clone(), g.id.clone(), String::new())));
                        } else {
                            for p in e.in_group(&g.id) {
                                let k = key(p);
                                let picked = self.parts.contains(&k);
                                chips = chips.push(chip(text(p.name.clone()).size(14.5).into(), picked, Msg::Part(k, !picked)));
                            }
                        }
                        let mut grp = Column::new().spacing(6).push(text(&g.name).font(BOLD).size(14)).push(chips.wrap());
                        if !g.hint.is_empty() {
                            grp = grp.push(small(&g.hint, MUTED));
                        }
                        groups = groups.map(|c| c.push(grp));
                    }
                    // Shown in catalog order: choices first when the first option is part of one.
                    let groups_first = e.parts.iter().find(|p| !p.fixed).map(|p| !p.group.is_empty()).unwrap_or(true);
                    if groups_first && !e.groups.is_empty() {
                        if let Some(g) = groups.take() {
                            body = body.push(g);
                        }
                    }
                    let mut cells: Vec<Element<'_, Msg>> = Vec::new();
                    for p in e.parts.iter().filter(|p| !p.fixed && p.group.is_empty()) {
                        let k = key(p);
                        let checked = self.parts.contains(&k);
                        let cell = container(
                            column![
                                checkbox(p.name.as_str(), checked).on_toggle(move |v| Msg::Part(k.clone(), v)).size(18).spacing(10).text_size(14.5).font(BOLD).style(style::tick),
                                text(&p.text).size(13.5).color(TEXT2)
                            ]
                            .spacing(4),
                        )
                        .padding([10, 12])
                        .width(Length::Fill)
                        .style(style::inset);
                        cells.push(cell.into());
                    }
                    if !cells.is_empty() {
                        body = body.push(grid(cells, if self.narrow { 1 } else { 2 }, 8));
                    }
                    if let Some(g) = groups.take().filter(|_| !e.groups.is_empty()) {
                        body = body.push(g);
                    }
                    if e.id == "ai" && self.parts.contains("ai/local") {
                        body = body.push(self.ai_settings());
                    }
                    if !e.note.is_empty() {
                        body = body.push(small(&e.note, MUTED));
                    }
                    block = block.push(Space::with_height(12)).push(body);
                }
            }
            list = list.push(container(block).padding([14, 20]).width(Length::Fill));
        }
        let mut col = column![h1("Use cases")].spacing(16);
        if self.apps_only {
            col = col.push(lede("What's already set up is switched on. Turn on more, or open the options to add parts, then press Add. They download in the background; nothing is removed here."));
        } else {
            col = col
                .push(lede("Turn on anything you'll use this computer for, then pick what comes with it. All optional. They download after you restart."))
                .push(self.hardware_found());
        }
        col.push(crate::fx::lined(container(list).width(Length::Fill).style(style::card), style::R_S)).into()
    }

    fn review(&self) -> Element<'_, Msg> {
        let mut app_names: Vec<&str> = Vec::new();
        for g in &self.catalog.app_groups {
            for a in &g.apps {
                if a.fixed || self.apps.contains(&a.id) {
                    app_names.push(&a.name);
                }
            }
        }
        let mut extra_names: Vec<String> = Vec::new();
        for e in &self.catalog.extras {
            if !self.extras.contains(&e.id) {
                continue;
            }
            let parts: Vec<&str> = e
                .parts
                .iter()
                .filter(|p| !p.fixed && self.parts.contains(&format!("{}/{}", e.id, p.id)))
                .map(|p| p.name.as_str())
                .collect();
            extra_names.push(if parts.is_empty() { e.name.clone() } else { format!("{} ({})", e.name, parts.join(", ")) });
        }
        let lock = if !self.encrypt {
            "Off".to_string()
        } else if self.once {
            "On. Type your password at startup and go straight to your desktop.".to_string()
        } else {
            "On. Type your password at startup, then sign in.".to_string()
        };
        let mut hardware: Vec<&str> = Vec::new();
        if self.nvidia && self.hw.nvidia_new {
            hardware.push("NVIDIA's driver");
        }
        if self.firmware {
            hardware.push("firmware updates");
        }
        let mut rows: Vec<(&str, Element<'_, Msg>, Step)> = vec![
            ("Storage", text(format!("Btrfs with snapshots, and {}", self.swap.words())).size(15).into(), Step::Drive),
            ("Account", text(format!("{}, signing in as {} on {}", self.name.trim(), self.user, self.host)).size(15).into(), Step::Account),
            ("Drive lock", text(lock).size(15).into(), Step::Account),
            (
                "Protection",
                text(match (self.secure_boot, self.pin_unlock && self.encrypt) {
                    (false, _) => "Secure Boot: not set up (you can add it later with one command)".to_string(),
                    (true, false) if self.hw.setup_mode => "Secure Boot: set up during installation".to_string(),
                    (true, false) => "Secure Boot: finished after the first start".to_string(),
                    (true, true) => "Secure Boot, and a PIN for unlocking, finished after the first start".to_string(),
                })
                .size(15)
                .into(),
                Step::Account,
            ),
            (
                "Region",
                text(format!(
                    "{}. {}, {} clock",
                    self.zone.as_ref().map(|z| z.label.clone()).unwrap_or_default(),
                    self.lang.name,
                    if self.clock12 { "12-hour" } else { "24-hour" }
                ))
                .size(15)
                .into(),
                Step::Region,
            ),
            ("Keyboard", text(self.layout.as_ref().map(|k| k.name.clone()).unwrap_or_default()).size(15).into(), Step::Keyboard),
            ("Use cases", text(if extra_names.is_empty() { "None".to_string() } else { extra_names.join("; ") }).size(15).into(), Step::Extras),
            ("Apps", text(app_names.join(", ")).size(15).into(), Step::Apps),
            ("Hardware", text(if hardware.is_empty() { "Nothing extra".to_string() } else { format!("After restarting: {}", hardware.join(" and ")) }).size(15).into(), Step::Extras),
        ];
        if !self.others.is_empty() {
            let words = self.others.iter().map(discovery_core::drives::describe).collect::<Vec<_>>().join("; ");
            rows.insert(1, ("Other drives", text(format!("Kept as they are: {words}")).size(15).into(), Step::Drive));
        }
        if let Some(words) = self.bring_review() {
            rows.insert(0, ("Your backup", text(words).size(15).into(), Step::Restore));
        }
        let mut table = Column::new();
        for (n, (label, value, step)) in rows.into_iter().enumerate() {
            if n > 0 {
                table = table.push(container(Space::with_height(1)).width(Length::Fill).style(style::line));
            }
            let change = button(text("Change").size(14)).padding(0).style(style::link).on_press(Msg::Goto(step));
            let line: Element<'_, Msg> = if self.narrow {
                column![row![text(label).size(14).color(MUTED), horizontal_space(), change], value].spacing(4).into()
            } else {
                row![text(label).size(14).color(MUTED).width(110), container(value).width(Length::Fill), change].spacing(12).into()
            };
            table = table.push(container(line).padding([12, 20]).width(Length::Fill));
        }
        column![
            h1("Ready to install"),
            crate::fx::lined(container(self.drive_review()).padding(20).width(Length::Fill).style(style::card), style::R_S),
            crate::fx::lined(container(table).width(Length::Fill).style(style::card), style::R_S),
            small("Nothing has been changed yet. Pressing the button below starts the installation.", MUTED)
        ]
        .spacing(18)
        .into()
    }

    fn done(&self) -> Element<'_, Msg> {
        let unlock = if !self.encrypt {
            "Then sign in with your password."
        } else if self.once {
            "You'll type your password once to unlock the drive, and your desktop opens."
        } else {
            "You'll type your password to unlock the drive, then sign in."
        };
        // With a second drive plugged in, which one to pull out is said.
        let stick = if self.bring_done().is_some() { "the USB stick you started from" } else { "the USB stick" };
        column![
            canvas(Check).width(54).height(54),
            h1("DiscoveryOS is installed"),
            lede(format!("Restart, and pull out {stick} when the screen goes dark. {unlock}")),
        ]
        .push_maybe(self.bring_done().map(lede))
        .push(column![
            lede(self.first_start_words()),
            row![
                button(style::label("Restart now", 14.5)).padding([12, 24]).height(48).style(style::primary).on_press(Msg::Restart),
                button(style::label("Keep exploring", 14.5)).padding([12, 24]).height(48).style(style::plain).on_press(Msg::Leave)
            ]
            .spacing(12)
            .wrap(),
        ]
        .spacing(16))
        .spacing(16)
        .into()
    }
}

/// Where the drive that was picked sits in a list that was read again.
/// A drive plugged in or pulled out moves the others up or down the list, so
/// the pick is followed by its path and size, never by its place.
fn same_drive(was: Option<&Drive>, now: &[Drive]) -> Option<usize> {
    let was = was?;
    now.iter().position(|d| d.usable && d.path == was.path && d.size == was.size)
}

/// "Main drive" reads "main drive" inside a sentence. Initials stay as they
/// are: "USB drive".
fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(_) if c.clone().next().is_some_and(|second| second.is_uppercase()) => s.to_string(),
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// The icons the ISO build fetched for the apps on offer. Each file is named
/// after the app's store id. A missing folder or file just means initials.
fn load_icons() -> std::collections::HashMap<String, iced::widget::image::Handle> {
    let dir = std::env::var_os("DISCOVERY_ICONS").map(std::path::PathBuf::from).unwrap_or_else(|| "/usr/share/discovery/app-icons".into());
    let mut out = std::collections::HashMap::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("png") {
                if let Some(id) = p.file_stem().and_then(|s| s.to_str()) {
                    out.insert(id.to_string(), iced::widget::image::Handle::from_path(&p));
                }
            }
        }
    }
    out
}

/// Lay cells out in equal columns.
fn grid<'a>(cells: Vec<Element<'a, Msg>>, columns: usize, gap: u16) -> Element<'a, Msg> {
    let mut col = Column::new().spacing(gap);
    let mut it = cells.into_iter().peekable();
    while it.peek().is_some() {
        let mut line = Row::new().spacing(gap);
        for _ in 0..columns {
            let cell = it.next().unwrap_or_else(|| Space::with_height(0).into());
            line = line.push(container(cell).width(Length::FillPortion(1)));
        }
        col = col.push(line);
    }
    col.into()
}

/// Two letters to stand for an app: "GIMP" gives GI, "OBS Studio" gives OS.
fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let pick: String = if words.len() > 1 {
        words.iter().take(2).filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).collect()
    } else {
        name.chars().filter(|c| c.is_alphanumeric()).take(2).collect()
    };
    pick.to_uppercase()
}

fn size_text(mb: u32) -> String {
    if mb >= 1000 {
        format!("{:.1} GB", mb as f32 / 1000.0)
    } else {
        format!("{mb} MB")
    }
}

/// The page title (Duskfall `sk-h1`): tracked capitals, 23.
fn h1<'a>(s: &'a str) -> Element<'a, Msg> {
    style::aurora_title(s, 22.0)
}

fn lede<'a>(s: impl text::IntoFragment<'a>) -> Element<'a, Msg> {
    text(s).font(BODY).size(16).color(TEXT2).into()
}

fn small<'a>(s: impl text::IntoFragment<'a>, color: iced::Color) -> Element<'a, Msg> {
    text(s).size(13.5).color(color).into()
}

fn field<'a>(label: &'a str, control: Element<'a, Msg>, hint: String, hint_color: iced::Color) -> Element<'a, Msg> {
    let mut col = column![text(label).font(BOLD).size(14.5), control].spacing(6);
    col = col.push(text(hint).size(13.5).color(hint_color));
    col.into()
}

/// A heading that opens and closes what is under it, with a one-line summary.
fn fold<'a>(title: &'a str, summary: String, open: bool, msg: Msg) -> Element<'a, Msg> {
    button(
        row![
            text(if open { "\u{2212}" } else { "+" }).font(style::SYMBOL).size(18).color(soft()).width(14),
            column![text(title).font(BOLD).size(14.5), text(summary).size(13.5).color(MUTED)].spacing(1).width(Length::Fill)
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([6, 2])
    .width(Length::Fill)
    .style(style::ghost)
    .on_press(msg)
    .into()
}

fn switch_card<'a>(title: &'a str, body: &'a str, on: bool, msg: fn(bool) -> Msg) -> Element<'a, Msg> {
    crate::fx::lined(container(
        row![
            column![text(title).font(BOLD).size(15), text(body).size(14).color(TEXT2)].spacing(2).width(Length::Fill),
            toggler(on).on_toggle(msg).size(24).style(style::switch)
        ]
        .spacing(16)
        .align_y(Alignment::Center),
    )
    .padding([13, 16])
    .width(Length::Fill)
    .style(style::card), style::R_S)
    .into()
}

// ---------------------------------------------------------------- talking to the backend

/// What to tell the person when the disk helper ended without reporting.
fn stopped_message(complaint: &str, code: Option<i32>) -> String {
    let last = complaint.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).last().unwrap_or("");
    if last.contains("password is required") || last.contains("not in the sudoers") || last.contains("not allowed to") {
        return "The installer was not given administrator rights, so it changed nothing on the drive.".to_string();
    }
    let how = match code {
        Some(c) => format!("it ended with code {c}"),
        None => "it was stopped by the system, which usually means the computer ran out of memory".to_string(),
    };
    if last.is_empty() {
        format!("The installer stopped unexpectedly ({how}).")
    } else {
        format!("The installer stopped unexpectedly ({how}): {}", last.chars().take(200).collect::<String>())
    }
}

fn run_backend(cfg: Config, demo: bool, tx: mpsc::UnboundedSender<Event>) {
    let send = |e: Event| {
        let _ = tx.unbounded_send(e);
    };
    if demo {
        let stages: [(&str, f32); 6] = [
            ("Preparing the drive", 6.0),
            ("Locking the drive", 12.0),
            ("Copying DiscoveryOS", 72.0),
            ("Creating your account", 80.0),
            ("Setting up startup", 92.0),
            ("Checking everything", 100.0),
        ];
        let mut p = 0.0f32;
        while p < 100.0 {
            p = (p + if (12.0..72.0).contains(&p) { 0.95 } else { 0.6 }).min(100.0);
            let stage = stages.iter().find(|s| p <= s.1 && (cfg.encrypt || s.0 != "Locking the drive")).map(|s| s.0).unwrap_or("Checking everything");
            send(Event::Progress { percent: if cfg.restore.is_some() { p * 0.6 } else { p }, stage: stage.to_string() });
            std::thread::sleep(std::time::Duration::from_millis(110));
        }
        if cfg.restore.is_some() {
            for n in 0..80 {
                send(Event::Progress { percent: 60.0 + n as f32 * 0.5, stage: "Bringing back your files".into() });
                std::thread::sleep(std::time::Duration::from_millis(110));
            }
            send(Event::Files { back: crate::backend::Back::All, left: String::new() });
        }
        send(Event::Done);
        return;
    }
    let fail = |m: &str| Event::Error { message: m.to_string(), log: crate::backend::LOG.to_string() };
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return send(fail("The installer could not find itself.")),
    };
    let mut cmd = if discovery_core::util::is_root() {
        let mut c = Command::new(&exe);
        c.arg("--backend");
        c
    } else {
        let mut c = Command::new("sudo");
        c.arg("-n").arg(&exe).arg("--backend");
        c
    };
    // Keep the computer awake while the drive is being written. This is a
    // separate helper so that failing to get the lock can never stop the install.
    let mut awake = Command::new("systemd-inhibit")
        .args(["--what=sleep:idle", "--who=DiscoveryOS", "--why=Installing", "sleep", "infinity"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok();
    let release = |awake: &mut Option<std::process::Child>| {
        if let Some(mut c) = awake.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    };
    let mut child = match cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => {
            release(&mut awake);
            return send(fail(&format!("The installer could not start its disk helper ({e}).")));
        }
    };
    let json = match serde_json::to_string(&cfg) {
        Ok(j) => j,
        Err(_) => {
            let _ = child.kill();
            release(&mut awake);
            return send(fail("The installer could not pass on your choices."));
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(json.as_bytes());
    }
    drop(json);
    // Read what the helper complains about at the same time as its progress,
    // so a long complaint can never fill its pipe and stall the install.
    let err_pipe = child.stderr.take();
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = err_pipe {
            use std::io::Read;
            let mut e = e;
            let mut buf = [0u8; 4096];
            while let Ok(n) = e.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if s.len() < 64 * 1024 {
                    s.push_str(&String::from_utf8_lossy(&buf[..n]));
                }
            }
        }
        s
    });
    let mut finished = false;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Ok(ev) = serde_json::from_str::<Event>(&line) {
                finished |= matches!(ev, Event::Done | Event::Error { .. });
                send(ev);
            }
        }
    }
    // Whatever the helper (or sudo) complained about, to show if it died without a word.
    let complaint = err_thread.join().unwrap_or_default();
    let status = child.wait().ok();
    release(&mut awake);
    if !finished {
        send(fail(&stopped_message(&complaint, status.and_then(|s| s.code()))));
    }
}

/// Why `discovery apps --add` failed: the last thing it said.
fn not_added(err: &str) -> String {
    let why = err.lines().map(|l| l.trim().trim_start_matches("discovery:").trim()).filter(|l| !l.is_empty()).last().unwrap_or("");
    let mut c = why.chars();
    match c.next() {
        Some(a) => format!("The apps could not be added. {}{}.", a.to_uppercase(), c.as_str().trim_end_matches('.')),
        None => "The apps could not be added. Press Add to try again.".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_add_says_why() {
        assert_eq!(not_added("warning: x\ndiscovery: the drive is full.\n\n"), "The apps could not be added. The drive is full.");
        assert!(not_added("").contains("try again"));
    }

    #[test]
    fn helper_stopping_is_explained() {
        assert!(stopped_message("sudo: a password is required\n", Some(1)).contains("administrator rights"));
        assert_eq!(stopped_message("", Some(101)), "The installer stopped unexpectedly (it ended with code 101).");
        assert!(stopped_message("", None).contains("out of memory"));
        assert!(stopped_message("warn\nthread main panicked at x\n", Some(134)).ends_with("thread main panicked at x"));
        // The other two ways sudo says no.
        assert!(stopped_message("live is not in the sudoers file.\n", Some(1)).contains("administrator rights"));
        assert!(stopped_message("Sorry, user live is not allowed to execute that as root.\n", Some(1)).contains("administrator rights"));
        // Words that are not recognised (another tool, another language) are passed on, cut to a readable length.
        let other = stopped_message("sudo: se requiere una contrase\u{f1}a\n", Some(1));
        assert_eq!(other, "The installer stopped unexpectedly (it ended with code 1): sudo: se requiere una contrase\u{f1}a");
        let long = stopped_message(&"x".repeat(5000), Some(1));
        assert!(long.chars().count() < 280, "{}", long.chars().count());
    }

    #[test]
    fn apps_on_a_plugged_in_drive_are_said_to_be_there() {
        use discovery_core::appdrive::{OnDrive, Seen};
        let mut a = App::new();
        a.apps.clear();
        a.have.clear();
        assert!(a.picked_words().starts_with("Nothing extra yet"));
        let two: Vec<(String, String)> = a.catalog.apps().filter(|x| !x.fixed && x.pacman.is_empty() && x.aur.is_empty() && !x.flatpak.is_empty()).take(2).map(|x| (x.id.clone(), x.flatpak.clone())).collect();
        a.apps.insert(two[0].0.clone());
        let _ = a.update(Msg::AppDrives(vec![Seen { name: "Travel".into(), apps: vec![OnDrive { id: two[0].1.clone(), ..Default::default() }], ..Default::default() }]));
        assert_eq!(a.picked_words(), "1 from the USB drive, no internet needed. Leave the USB drive plugged in when you restart.");
        assert!(a.first_start_words().contains("(Travel) plugged in"));
        a.apps.insert(two[1].0.clone());
        assert!(a.picked_words().contains("to download."));
        // Pulled out again: it all downloads.
        let _ = a.update(Msg::AppDrives(vec![]));
        assert!(a.picked_words().ends_with("to download after you restart."));
        assert!(a.first_start_words().contains("online"));
    }

    #[test]
    fn a_connection_that_comes_late_is_noticed() {
        let mut a = App::new();
        a.online = false;
        let _ = a.update(Msg::Net(true));
        assert!(a.online);
        // The question from when the window opened is answered last.
        let _ = a.update(Msg::Booted(false, None));
        assert!(a.online);
        let _ = a.update(Msg::Net(false));
        assert!(!a.online);
    }

    #[test]
    fn a_build_that_could_not_be_picked_is_not_announced() {
        let mut a = App::new();
        a.rep.note = "That build starts the next time this computer starts. Take out the USB stick when you restart.".into();
        let _ = a.update(Msg::RepOpened(Err("That build is no longer on the drive.".into())));
        assert_eq!(a.rep.note, "");
        assert_eq!(a.rep.error, "That build is no longer on the drive.");
    }

    #[test]
    fn a_reread_list_keeps_the_same_drive() {
        let old = probe::demo_drives();
        // A USB drive was plugged in to save the log: everything after it moves down one place.
        let mut now = old.clone();
        now.insert(1, Drive { path: "/dev/sdx".into(), title: "USB drive 2, 64 GB".into(), detail: "Empty.".into(), size: 64_000_000_000, usable: true });
        assert_eq!(same_drive(Some(&old[1]), &now), Some(2));
        assert_eq!(same_drive(Some(&old[0]), &now), Some(0));
        // Pulled out, swapped for one of another size, or no longer usable: nothing stays picked.
        assert_eq!(same_drive(Some(&old[1]), &now[..2]), None);
        now[2].size += 512;
        assert_eq!(same_drive(Some(&old[1]), &now), None);
        assert_eq!(same_drive(Some(&old[2]), &old), None, "the stick it started from");
        assert_eq!(same_drive(None, &old), None);
    }

    #[test]
    fn drive_names_inside_a_sentence() {
        assert_eq!(lower_first("Main drive"), "main drive");
        assert_eq!(lower_first("Second drive"), "second drive");
        assert_eq!(lower_first("Memory card"), "memory card");
        assert_eq!(lower_first("Drive 3"), "drive 3");
        assert_eq!(lower_first("USB drive"), "USB drive");
        assert_eq!(lower_first("USB drive 2"), "USB drive 2");
        assert_eq!(lower_first(""), "");
    }

    #[test]
    fn sign_in_names_are_checked_for_the_right_reason() {
        let mut a = App::new();
        a.taken = vec!["live".into(), "sam".into()];
        let mut says = |name: &str| {
            a.user = name.into();
            a.user_problem().unwrap_or("")
        };
        assert!(says("").starts_with("Type a sign-in name"));
        for odd in ["9lives", "Sam", "sam rivera", "jos\u{e9}", "-sam", "a-name-that-is-longer-than-thirty-two-letters"] {
            assert!(says(odd).starts_with("Use small letters"), "{odd}");
        }
        for used in ["root", "sam", "live", "games", "systemd-coredump"] {
            assert!(says(used).starts_with("That name is used by the system"), "{used}");
        }
        // Names the system accepts are not called taken (a dash, an underscore, a long one).
        for fine in ["robin", "sam2", "mary-ann", "j_smith", "sam-with-quite-a-long-name-123"] {
            assert_eq!(says(fine), "", "{fine}");
        }
    }
}
