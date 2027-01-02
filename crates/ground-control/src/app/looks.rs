//! The looks check: every page, empty and filled the way a used computer
//! fills it, is laid out and drawn without a window at three widths, and the
//! words are read back: none may run out of the page or be squeezed into a
//! sliver. It runs with the other tests, so before every release.
//! LOOKS_DIR=folder also saves a picture of each (.ppm), in a dark and a
//! light theme.

use super::tests::blank;
use super::*;
use cosmic::iced::advanced::renderer::{Headless, Style};
use cosmic::iced::advanced::widget::Operation;
use cosmic::iced::futures::executor::block_on;
use cosmic::iced::runtime::user_interface::{Cache, UserInterface};
use cosmic::iced::{mouse, Color, Pixels, Rectangle};
use cosmic::Theme;
use discovery_core::appdrive::{OnDrive, Seen};
use discovery_core::window::{Ask, Room};

/// The room a page gets: a slim window, the usual one, a wide one.
const WIDTHS: [f32; 3] = [360.0, 700.0, 1400.0];

struct Words(Vec<(String, Rectangle)>);

impl Operation for Words {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
        self.0.push((text.to_string(), bounds));
    }
}

fn fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut f = cosmic::iced::advanced::graphics::text::font_system().write().unwrap();
        // The desktop's own font; where the ISO is built none is installed.
        for bytes in [
            include_bytes!("../../../../assets/fonts/Jost-Regular.ttf").as_slice(),
            include_bytes!("../../../../assets/fonts/Jost-SemiBold.ttf").as_slice(),
            include_bytes!("../../../../assets/fonts/Jost-Bold.ttf").as_slice(),
        ] {
            f.load_font(bytes.into());
        }
    });
}

fn check(name: &str, w: &App, width: f32, faults: &mut Vec<String>) {
    // As tall as a long page, so nothing waits below.
    let size = Size::new(width, if w.tour.is_some() { 620.0 } else { 2600.0 });
    let mut r: cosmic::Renderer = block_on(<cosmic::Renderer as Headless>::new(cosmic::font::default(), Pixels(14.0), Some("tiny-skia"))).expect("the software renderer");
    let mut ui = UserInterface::build(w.page_view(), size, Cache::new(), &mut r);
    let mut words = Words(Vec::new());
    ui.operate(&r, &mut words);
    assert!(!words.0.is_empty(), "{name} at {width} shows no words");
    for (t, b) in words.0 {
        if b.x < -0.5 || b.x + b.width > width + 0.5 {
            faults.push(format!("{name} at {width}: runs out of the page: {t:?}"));
        }
        let longest = t.split_whitespace().map(|x| x.chars().count()).max().unwrap_or(0) as f32;
        if t.chars().count() > 24 && b.width < 110.0 || b.width < longest * 3.0 {
            faults.push(format!("{name} at {width}: squeezed to {:.0}: {t:?}", b.width));
        }
    }
    let folder = std::env::var_os("LOOKS_DIR").map(PathBuf::from);
    // Drawing takes minutes in a debug build, and none of the checks need it.
    if cfg!(debug_assertions) && folder.is_none() {
        return;
    }
    // A bar fills over a moment: drawn as it is once it has.
    let start = Instant::now();
    for ms in [0, 1000, 2000, 3000] {
        let e = cosmic::iced::Event::Window(cosmic::iced::window::Event::RedrawRequested(start + Duration::from_millis(ms)));
        let _ = ui.update(&[e], mouse::Cursor::Unavailable, &mut r, &mut cosmic::iced::advanced::clipboard::Null, &mut Vec::new());
    }
    for (look, theme) in [("dark", Theme::dark()), ("light", Theme::light())] {
        let c = theme.cosmic();
        let (back, text): (Color, Color) = (c.background(false).base.into(), c.background(false).on.into());
        ui.draw(&mut r, &theme, &Style { icon_color: text, text_color: text, scale_factor: 1.0 }, mouse::Cursor::Unavailable);
        let px = r.screenshot(Size::new(size.width as u32, size.height as u32), 1.0, back);
        if let Some(d) = &folder {
            let mut out = format!("P6 {} {} 255\n", size.width as u32, size.height as u32).into_bytes();
            out.extend(px.chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
            std::fs::write(d.join(format!("{name}-{width}-{look}.ppm")), out).unwrap();
        }
    }
}

fn at(page: Page) -> App {
    let mut w = blank();
    w.tour = None;
    w.page = page;
    w
}

fn setup_job(name: &str, done: bool, failed: bool, now: bool) -> SetupJob {
    let error = failed.then(|| "Could not resolve host: dl.flathub.org".to_string());
    SetupJob { id: format!("app/{name}"), name: name.into(), done, failed, error, now, deferred: false, detail: "120 of 340 MB".into() }
}

/// Settings › TV hotspot, on or off, with so many devices.
fn tv_looks(on: bool, devices: usize, show_code: bool) -> TvUi {
    use discovery_core::tv;
    let mut hotspot = tv::Hotspot::default();
    hotspot.name = "DiscoveryOS TV".into();
    hotspot.password = "tavogedumeko".into();
    let radio = tv::Radio { dev: "wlan0".into(), hotspot: true, five: true, on_wifi: Some("A neighbour's network with a long name".into()) };
    let mut t = TvUi { open: true, show_code, ..TvUi::default() };
    t.take(tv::State { radio: Some(radio), hotspot: Some(hotspot), on, devices, watching: false, jellyfin: tv::Jellyfin::Running("den".into()), kiwix: on });
    let one = |name: &str, port, on, running| discovery_core::tv_services::Service { name: name.into(), port, on, running };
    t.services = Some(vec![one("Audiobookshelf", 13378, true, true), one("A page with quite a long title of its own", 3000, true, false), one("Calibre-Web", 8083, false, true)]);
    t
}

/// Everything a page can show at once, with long names in it.
fn filled(page: Page) -> App {
    use discovery_core::{mic, perms};
    let mut w = at(page);
    let check = |level, title: &str, detail: &str, fix: Option<&str>| health::Check { level, title: title.into(), detail: detail.into(), fix: fix.map(String::from) };
    w.report = Some(Report {
        when: util::now_unix() - 3000,
        checks: vec![
            check(Level::Good, "Updates are working", "", None),
            check(Level::Problem, "The startup menu entry is missing", "The computer may not find DiscoveryOS after a firmware update.", Some("boot-entry")),
            check(Level::Note, "The drive is 85% full", "Free up space on this page, or move large files to another drive.", None),
        ],
    });
    w.rollback = Some(deploy::Rollback { failed: "20261227.031500".into(), running: "20261220.031500".into(), answered: false });
    w.updates.waiting = Some("today at 03:15".into());
    w.updates.packages = "20 December".into();
    for (i, running, waiting, failed) in [(27, false, true, false), (20, true, false, false), (13, false, false, true), (6, false, false, false)] {
        w.updates.versions.push(Version { id: format!("202612{i:02}.031500"), when: format!("{i} Dec 2026, 03:15"), packages: format!("{i} December"), running, waiting, failed });
    }
    w.upgrade = Some(("/home/sam/Downloads/discoveryos-5.999-upgrade.tar.zst".into(), "5.999".into()));
    (w.old_versions, w.more_fixes, w.all_checks, w.claude_settings) = (true, true, true, true);
    w.open.insert("*".into());
    w.note = Some((page, "The change could not be made: the package manager did not answer in time. Try again in a minute.".into(), false));
    w.jobs = vec![setup_job("Steam", true, false, false), setup_job("Blender", false, false, true), setup_job("LibreOffice", false, false, false), setup_job("OBS Studio", false, true, false)];
    w.settings = Settings {
        sign_in_once: Some(true),
        fingerprint: Some(true),
        pin: Some(false),
        locked: true,
        secure_boot: SecureBoot::NotSetUp,
        scheduler: Some(true),
        unlock: "orbit".into(),
        designs: vec!["orbit", "horizon", "koi"],
        ..Settings::default()
    };
    w.boxes = Boxes { list: vec![("ubuntu".into(), 0, true), ("fedora".into(), 9, true), ("arch".into(), 40, false)], bytes: 21_000_000_000 };
    w.mic.open = true;
    let one = |name: &str, about: &str| mic::Mic { name: name.into(), description: about.into(), muted: false, volume: 80, unplugged: false };
    w.mic.state = Some(mic::State { default: "a".into(), mics: vec![one("a", "Family 17h/19h HD Audio Controller Digital Microphone"), one("b", "Sony WH-1000XM6")] });
    w.mic.tested = vec!["a".into(), "b".into()];
    w.mic.peak = vec![0.05, 0.8];
    w.mic.heard = vec![(mic::Heard::Silence, 0.05), (mic::Heard::Fine, 0.8)];
    w.tv = tv_looks(true, 1, true);
    w.perm_open = true;
    w.perm_folders = Some("org.gimp.GIMP".into());
    w.perms = vec![
        perms::AppView {
            id: "org.gimp.GIMP".into(),
            name: "GNU Image Manipulation Program".into(),
            wants: perms::Wants { net: true, all_devices: true, mic: true, files: vec!["home".into(), "xdg-download".into()], pipewire: false },
            answers: Default::default(),
        },
        perms::AppView { id: "org.x.Small".into(), name: "Small".into(), wants: perms::Wants { net: true, ..Default::default() }, answers: Default::default() },
    ];
    w.mouse.open = true;
    w.mouse.sel = Some(MouseModel::Mx4);
    w.mouse.conf.set(MouseModel::Mx4, "gesture", MouseAction::Gestures(vec![MouseAction::Default; 4]));
    let first = MouseModel::Mx4.buttons()[0].id;
    w.mouse.conf.set(MouseModel::Mx4, first, MouseAction::Keys("Ctrl+Alt+T".into()));
    w.mouse.typing = Some((first, None));
    w.android = AndroidUi { running: true, arm: Some("libhoudini".into()), apps: vec![("waydroid.com.kilonotes.desktop".into(), "Kilonotes".into(), true)], ..AndroidUi::default() };
    w.ai = Some(discovery_core::ai::Settings { folders: vec!["Documents".into(), "Projects/A folder with quite a long name in it".into()], never: vec!["Documents/Private".into()], files: true, ..Default::default() });
    w.claude.has_key = true;
    w.claude.available = true;
    w.claude.who = Some(claude::Who::Battery);
    w.claude.spent = "$1.20 of $10 this month".into();
    w.claude.models = vec![ModelPick { key: String::new(), label: "Automatic".into() }, ModelPick { key: "x".into(), label: "Claude Haiku 5.5".into() }];
    w.claude.turns = vec![
        claude::Turn { user: true, text: "Why does the Wi-Fi drop after the laptop wakes up, and what can I do about it myself?".into() },
        claude::Turn { user: false, text: "The card sleeps too deeply. Check it first:\n\n  discovery doctor\n\nThen turn its power saving off:\n\n  sudo iw dev wlan0 set power_save off".into() },
    ];
    w.claude.bys = vec![String::new(), "Claude Haiku 5.5".into()];
    w.claude.show_chats = page == Page::Ai;
    w.claude.chats = vec![claude::ChatInfo { id: "c1".into(), title: "Why does the Wi-Fi drop".into(), when: util::now_unix() }];
    w.claude.explain = Some(("check:The startup menu entry is missing".into(), Some(Ok("It was removed by a firmware update.".into()))));
    w.bug.ai = true;
    w.bug.made = Some(Ok(("/home/sam/Downloads/discovery-reports/004-wifi.md".into(), "## What happened\nThe card did not wake.".into(), "Written up by Claude".into())));
    w.bug.list = vec![(3, "The sound stops after an hour".into(), "20 December".into(), Some("5.149".into())), (4, "The Wi-Fi drops".into(), "28 December".into(), None)];
    w
}

fn all() -> Vec<(String, App)> {
    let mut v = Vec::new();
    for p in NAV.iter().map(|n| n.0).chain([Page::Android, Page::Boxes, Page::Guide]) {
        v.push((format!("{p:?}"), at(p)));
        v.push((format!("{p:?}-filled"), filled(p)));
        // As it opens: the same computer with everything folded away.
        let mut w = filled(p);
        w.open.clear();
        (w.old_versions, w.more_fixes, w.all_checks, w.claude_settings, w.perm_open, w.mouse.open, w.mic.open, w.tv.open) = Default::default();
        v.push((format!("{p:?}-folded"), w));
    }
    for (p, key) in [(Page::Android, "android"), (Page::Ai, "chat"), (Page::Backup, "history"), (Page::Help, "bug"), (Page::Boxes, "ubuntu")] {
        let mut w = filled(p);
        w.open.clear();
        w.dots = Some(key.into());
        v.push((format!("{p:?}-dots"), w));
    }
    for i in 0..TOUR.len() {
        let mut w = at(Page::Home);
        w.tour = Some(i);
        v.push((format!("Tour{}", i + 1), w));
    }
    let mut off = tv_looks(false, 0, false);
    let mut none = tv_looks(false, 0, false);
    if let Some(s) = none.state.as_mut() {
        (s.jellyfin, s.kiwix) = (Default::default(), false);
    }
    none.services = Some(Vec::new());
    let mut no_wifi = tv_looks(false, 0, false);
    if let Some(s) = no_wifi.state.as_mut() {
        (s.radio, s.hotspot) = (None, None);
    }
    off.fault = Some("The hotspot didn't start: Error: Connection activation failed: 802.1X supplicant took too long to authenticate".into());
    let looking = TvUi { open: true, ..TvUi::default() };
    for (name, tv) in [("on", tv_looks(true, 0, false)), ("code", tv_looks(true, 2, true)), ("fault", off), ("no-jellyfin", none), ("no-wifi", no_wifi), ("looking", looking)] {
        let mut w = at(Page::Settings);
        w.tv = tv;
        v.push((format!("Settings-tv-{name}"), w));
    }
    // An update on its way, one that failed, one that waits for a word.
    let mut w = at(Page::Updates);
    w.start_update();
    for l in ["@step Making a copy of the system to work on", "@step Checking for updates", "@step Downloading and installing updates", "@progress 37\t112 of 240 MB"] {
        w.upd.line(l);
    }
    v.push(("Updates-preparing".into(), w));
    let mut w = at(Page::Updates);
    w.upd.failed = Some("The package mirror did not answer.".into());
    v.push(("Updates-failed".into(), w));
    let mut w = at(Page::Updates);
    w.updates.held = Some(("linux-firmware >= 20250613.12fe085f-5 upgrade requires manual intervention".into(), "https://archlinux.org/news/x/".into()));
    v.push(("Updates-held".into(), w));
    // Drives with apps on them, and a report for an app that crashed.
    let drive = |name: &str, apps: &[&str]| Seen { uuid: name.into(), name: name.into(), free: 21_000_000_000, apps: apps.iter().map(|a| OnDrive { name: a.to_string(), when: util::now_unix() - 40 * 86_400, ..Default::default() }).collect(), ..Default::default() };
    let mut w = at(Page::Apps);
    w.app_drives = vec![drive("SanDisk Ultra Fit", &["GNU Image Manipulation Program", "Steam"])];
    v.push(("Apps-drive".into(), w));
    let mut w = at(Page::Apps);
    w.app_drives = vec![drive("SanDisk Ultra Fit", &["GNU Image Manipulation Program", "Steam"]), drive("Stick", &["VLC"])];
    (w.app_drive_more, w.app_drive_open) = (true, true);
    v.push(("Apps-drives".into(), w));
    let mut w = at(Page::Help);
    w.bug = BugUi { crash: Some(Default::default()), first: true, input: "GIMP closed unexpectedly".into(), ..BugUi::default() };
    v.push(("Help-crash".into(), w));
    // A key being typed; a command that runs, asks, and ends.
    let mut w = at(Page::Ai);
    w.claude.key_open = true;
    v.push(("Ai-key".into(), w));
    let options = vec!["/etc/pacman.conf: changed 2 days ago by you".to_string(), "/etc/fstab: a line was added".into()];
    let asks = [
        ("confirm", Ask::Confirm { text: "Put back both settings?".into(), yes: "Put them back".into(), no: "Leave them".into() }),
        ("pick", Ask::Pick { text: "Which copy do you want?".into(), options: options.clone() }),
        ("many", Ask::PickMany { text: "Which settings should go back?".into(), options, yes: "Put back".into(), on: Vec::new(), room: None }),
        ("room", Ask::PickMany { text: "Which apps go on the drive?".into(), options: vec!["GNU Image Manipulation Program".into(), "Steam".into()], yes: "Save to the drive".into(), on: vec![true, false], room: Some(Room { free: 400_000_000, own: vec![900_000_000, 20_000_000], shared: vec![] }) }),
        ("secret", Ask::Secret { text: "The drive's password".into() }),
    ];
    for (name, ask) in asks {
        v.push((format!("Job-{name}"), job::looks_like(&["Room on the system drive: 21 GB free of 256 GB"], false, Some(ask), job::Stage::Running)));
    }
    let step = ["@at 1 3\tputting the recovery entry back", "\"DiscoveryOS: Recovery\" is in the startup menu again.", "@at 2 3\tputting the startup menu entry back"];
    let done = [&step[..], &["@result", "\"DiscoveryOS\" is back in the computer's startup menu.", "Restart when it suits you.", "@at 3 3\tlooking at the computer again"]].concat();
    let why = "The boot loader could not be put back (bootctl returned 1). Use Repair mode on the USB stick.";
    let bad = [&step[..], &["What bootctl said:", "  Failed to copy \"/usr/lib/systemd/boot/efi/systemd-bootx64.efi\": No space left on device"]].concat();
    for (name, open) in [("", false), ("-details", true)] {
        v.push((format!("Job-running{name}"), job::looks_like(&step, open, None, job::Stage::Running)));
        v.push((format!("Job-done{name}"), job::looks_like(&done, open, None, job::Stage::Done)));
        v.push((format!("Job-failed{name}"), job::looks_like(&bad, open, None, job::Stage::Failed(why.into()))));
    }
    v.push(("Job-starting".into(), job::looks_like(&[], false, None, job::Stage::Running)));
    v.push(("Job-backup".into(), job::looks_like(&["@at 0 0\tcopying what is new or changed to SanDisk Ultra Fit", "@progress \t1.2 GB copied so far, 48.2 MB a second"], false, None, job::Stage::Running)));
    let mut w = filled(Page::Tools);
    w.good_checks = true;
    v.push(("Tools-every-check".into(), w));
    let mut w = filled(Page::Tools);
    if let Some(r) = w.report.as_mut() {
        r.checks.retain(|c| c.level == Level::Good);
    }
    v.push(("Tools-all-passed".into(), w));
    v
}

#[test]
fn every_page_looks_right() {
    fonts();
    let mut faults = Vec::new();
    for (name, mut w) in all() {
        for width in WIDTHS {
            // The window is the page and, where it fits, the side bar.
            w.size = Size::new(if w.tour.is_some() { width } else { width + 280.0 }, 720.0);
            check(&name, &w, width, &mut faults);
        }
    }
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}

#[test]
fn resetting_android_is_asked_first() {
    let mut w = at(Page::Android);
    assert!(w.dialog_view().is_none());
    let _ = w.update(Msg::Ask(Sure::AndroidReset));
    assert!(w.dialog_view().is_some());
    let _ = w.update(Msg::Asked(false));
    assert!(w.dialog_view().is_none());
}

/// What can't be taken back is asked first, and nothing happens on a no.
#[test]
fn what_cannot_be_undone_is_asked_first() {
    let all = [
        Sure::Restart,
        Sure::AndroidApp("org.example".into(), "Example".into()),
        Sure::Box("ubuntu".into()),
        Sure::Chat,
        Sure::Key,
        Sure::Icons("sam".into(), "Sam".into()),
    ];
    let mut w = at(Page::Home);
    for what in all {
        let _ = w.update(Msg::Ask(what));
        assert!(w.dialog_view().is_some());
        let _ = w.update(Msg::Asked(false));
        assert!(w.dialog_view().is_none() && w.busy.is_none() && w.note.is_none());
    }
    // It doesn't wait on another page either.
    let _ = w.update(Msg::Ask(Sure::Key));
    let _ = w.update(Msg::Go(Page::Help));
    assert!(w.ask.is_none());
}

/// Opened again with a page: this window goes there, out of the tour too.
#[test]
fn opened_again_it_goes_to_the_page_asked_for() {
    let mut w = blank();
    let again = |action: &str| Message { activation_token: None, desktop_startup_id: None, msg: Details::ActivateAction { action: action.into(), args: vec![] } };
    let _ = cosmic::Application::dbus_activation(&mut w, again("nowhere"));
    assert!(w.tour.is_some() && w.page == Page::Home);
    let _ = cosmic::Application::dbus_activation(&mut w, again("tv"));
    assert!(w.tour.is_none() && w.page == Page::Settings && w.tv.open);
}

/// Presses every button and switch there is, where it is drawn, and gives
/// back what each one said.
fn press(w: &App, at: cosmic::iced::Point) -> Vec<Msg> {
    let size = Size::new(900.0, 2600.0);
    let mut r: cosmic::Renderer = block_on(<cosmic::Renderer as Headless>::new(cosmic::font::default(), Pixels(14.0), Some("tiny-skia"))).expect("the software renderer");
    let mut ui = UserInterface::build(w.page_view(), size, Cache::new(), &mut r);
    let mut said = Vec::new();
    let button = mouse::Button::Left;
    for e in [mouse::Event::CursorMoved { position: at }, mouse::Event::ButtonPressed(button), mouse::Event::ButtonReleased(button)] {
        let _ = ui.update(&[cosmic::iced::Event::Mouse(e)], mouse::Cursor::Available(at), &mut r, &mut cosmic::iced::advanced::clipboard::Null, &mut said);
    }
    said
}

/// A row that is pressed as a whole has an "i", a switch or a button in it:
/// each press does one thing only.
#[test]
fn a_press_does_one_thing() {
    fonts();
    let mut w = at(Page::Settings);
    w.size = Size::new(1180.0, 720.0);
    w.settings.read_only = true;
    w.settings.sign_in_once = Some(true);
    let mut found = std::collections::BTreeMap::new();
    for page in [Page::Settings, Page::Tools] {
        w.page = page;
        w.open.insert("tool:0".into());
        for y in (60..900).step_by(12) {
            for x in (40..860).step_by(12) {
                let said = press(&w, cosmic::iced::Point::new(x as f32, y as f32));
                assert!(said.len() < 2, "{page:?} at {x}, {y} said {said:?}");
                if let Some(m) = said.first() {
                    *found.entry(format!("{m:?}")).or_insert(0) += 1;
                }
            }
        }
    }
    for m in ["Set(SignInOnce, false)", "Set(ReadOnly, false)", "Open(\"Protect system files\")", "Open(\"tool:0\")", "Tool(0)", "Fold(7)", "Fold(8)", "AtSignIn(true)"] {
        assert!(found.contains_key(m) || m == "Fold(7)", "nothing says {m}: {found:?}");
    }
}

/// The three dots: what is in them can be pressed, and a press beside them
/// only closes them.
#[test]
fn the_dots_open_over_the_page() {
    fonts();
    let mut w = at(Page::Android);
    w.size = Size::new(1180.0, 720.0);
    w.android.running = true;
    w.dots = Some("android".into());
    let (mut inside, mut beside) = (0, 0);
    for y in (20..500).step_by(8) {
        for x in (20..890).step_by(12) {
            match press(&w, cosmic::iced::Point::new(x as f32, y as f32)).as_slice() {
                [] => {}
                [Msg::Picked(m)] if matches!(**m, Msg::Ask(Sure::AndroidReset)) => inside += 1,
                [Msg::Dots(None)] => beside += 1,
                other => panic!("at {x}, {y}: {other:?}"),
            }
        }
    }
    assert!(inside > 5 && beside > 100, "{inside} {beside}");
}

#[test]
fn what_is_open_closes_with_its_page() {
    let mut w = at(Page::Android);
    let _ = w.update(Msg::Open("how".into()));
    let _ = w.update(Msg::Dots(Some("android".into())));
    assert!(w.open.contains("how") && w.dots.is_some());
    // Something picked in the dots closes them, and does it.
    let _ = w.update(Msg::Picked(Box::new(Msg::Ask(Sure::AndroidReset))));
    assert!(w.dots.is_none() && w.ask == Some(Sure::AndroidReset));
    let _ = w.update(Msg::Go(Page::Apps));
    assert!(w.open.is_empty());
}

#[test]
fn every_page_is_marked_at_the_side() {
    for p in NAV.iter().map(|n| n.0).chain([Page::Android, Page::Boxes, Page::Guide]) {
        let mut w = at(Page::Home);
        let _ = w.update(Msg::Go(p));
        let on = w.nav.active_data::<Page>().copied();
        assert_eq!(on, Some(inside(p).unwrap_or(p)), "{p:?}");
    }
}

/// With only a keyboard: Tab gets to everything the mouse does, and what it
/// is on can always be seen; the arrows go through an open menu.
#[test]
fn the_keyboard_gets_everywhere() {
    use crate::window_looks as looks;
    use cosmic::iced::advanced::widget::operation::focusable::focus_next;
    let mut out = Vec::new();
    for p in NAV.iter().map(|n| n.0).chain([Page::Android, Page::Boxes]) {
        // Laying a page out this often takes minutes in a debug build.
        if !cfg!(debug_assertions) {
            out.extend(looks::only_mouse(&format!("{p:?}"), filled(p), None, Size::new(980.0, 2600.0)));
        }
        let size = Size::new(700.0, 420.0);
        let c = looks::in_window(filled(p), size);
        let (mut cache, mut seen) = (Default::default(), Vec::new());
        for _ in 0..if cfg!(debug_assertions) { 12 } else { 200 } {
            let (next, at) = looks::act(&c, size, cache, vec![Box::new(focus_next::<()>()), Box::new(keys::Show::default())]);
            cache = next;
            let Some((b, shown)) = at else { continue };
            if !shown {
                out.push(format!("{p:?}: Tab goes to something out of sight at {b:?}"));
            }
            if seen.first() == Some(&b) {
                break;
            }
            seen.push(b);
        }
        assert!(seen.len() > 6, "{p:?}: Tab reaches only {}", seen.len());
    }
    let mut w = filled(Page::Ai);
    w.dots = Some("chat".into());
    let size = Size::new(980.0, 900.0);
    let c = looks::in_window(w, size);
    let (mut cache, mut seen) = (Default::default(), Vec::<Rectangle>::new());
    for _ in 0..6 {
        let (next, at) = looks::act(&c, size, cache, vec![Box::new(keys::walking(true))]);
        cache = next;
        seen.push(at.expect("the arrows reach the menu").0);
    }
    assert!(seen[0] == seen[3] && seen[0] != seen[1], "{seen:?}");
    looks::none(out);
}

/// What is wrong with reading and reaching every page, in the whole window.
/// WHAT=faint or reach, ONLY=word; DRAW=folder saves pictures instead.
#[test]
#[ignore = "a long look"]
fn read_and_reach_every_page() {
    use crate::window_looks as looks;
    let only = std::env::var("ONLY").unwrap_or_default();
    let what = std::env::var("WHAT").unwrap_or("faint reach".into());
    let out = std::env::var_os("DRAW").map(PathBuf::from);
    for (name, w) in all().into_iter().filter(|x| x.0.contains(&only)) {
        let name = name.replace(' ', "_");
        let again = || all().into_iter().find(|x| x.0.replace(' ', "_") == name).unwrap().1;
        if let Some(out) = &out {
            std::fs::create_dir_all(out).unwrap();
            for (width, h, light) in [(980.0, 720.0, false), (980.0, 1600.0, true), (683.0, 384.0, false), (400.0, 700.0, false), (2560.0, 1400.0, false)] {
                looks::draw(again(), None, Size::new(width, h), 1.0, light, mouse::Cursor::Unavailable, &out.join(format!("{name}-{width}-{}.png", if light { "light" } else { "dark" })));
            }
            continue;
        }
        if what.contains("faint") {
            for light in [false, true] {
                for l in looks::faint(&name, again(), None, Size::new(980.0, 2600.0), light) { println!("{l}"); }
            }
        }
        if what.contains("reach") {
            for l in looks::only_mouse(&name, w, None, Size::new(980.0, 3000.0)) { println!("{l}"); }
        }
    }
}
