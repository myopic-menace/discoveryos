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
    (w.old_versions, w.more_fixes, w.all_checks, w.claude_settings, w.local_settings) = (true, true, true, true, true);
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
    w.claude.menu = true;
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
    for (p, ..) in NAV {
        v.push((format!("{p:?}"), at(*p)));
        v.push((format!("{p:?}-filled"), filled(*p)));
    }
    for i in 0..TOUR.len() {
        let mut w = at(Page::Home);
        w.tour = Some(i);
        v.push((format!("Tour{}", i + 1), w));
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
        v.push((format!("Job-{name}"), job::looks_like(Some(ask), job::Stage::Running)));
    }
    v.push(("Job-running".into(), job::looks_like(None, job::Stage::Running)));
    v.push(("Job-done".into(), job::looks_like(None, job::Stage::Done)));
    v.push(("Job-failed".into(), job::looks_like(None, job::Stage::Failed("An update is waiting.".into()))));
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
    let _ = w.update(Msg::AndroidResetAsk(true));
    assert!(w.dialog_view().is_some());
    let _ = w.update(Msg::AndroidResetAsk(false));
    assert!(w.dialog_view().is_none());
}


/// Scratch, pictures only: the whole window, as it is and with a quieter
/// idea (QUIET=4, 5 or 6), saved to DRAW as name-TAG-look.ppm at twice the size.
#[test]
#[ignore]
fn draw_quiet() {
    use cosmic::app::cosmic::Cosmic;
    use cosmic::app::{Action, ApplicationExt};
    use cosmic::iced::{window, Event};
    use cosmic::Application;
    fonts();
    let folder = PathBuf::from(std::env::var("DRAW").expect("DRAW"));
    let tag = std::env::var("TAG").unwrap_or_default();
    let check = |level, title: &str, detail: &str, fix: Option<&str>| health::Check { level, title: title.into(), detail: detail.into(), fix: fix.map(String::from) };
    let good = ["Updates are working", "The startup menu entry is there", "The drive has room", "The drive is healthy", "The clock is right", "The firewall is on", "Apps can update", "The graphics driver is loaded", "Sound is working", "The last three starts went well"];
    let make = |name: &str| -> App {
        let mut w = match name {
            "job" => {
                let mut w = super::job::looks_like(None, job::Stage::Running);
                if let Some(j) = w.job.as_mut() {
                    j.title = "Repair the startup menu".into();
                    j.upd.said = ["==> Checking /boot/efi (vfat, 511M, 38% used)", "efibootmgr: BootOrder: 0001,0000,2001", "Boot0001* DiscoveryOS HD(1,GPT,6f1c...)/File(\\EFI\\systemd\\systemd-bootx64.efi)", "==> bootctl install --esp-path=/boot/efi --no-variables", "Copied \"/usr/lib/systemd/boot/efi/systemd-bootx64.efi\" to \"/boot/efi/EFI/systemd/systemd-bootx64.efi\".", "==> Writing loader entries (3)", "kernel-install: 6.18.2-arch1-1 ... ok"].iter().map(|s| s.to_string()).collect();
                }
                w
            }
            "checks" => at(Page::Tools),
            _ => at(Page::Home),
        };
        w.file_history = std::env::var("ODD").is_err();
        w.release.version = "5.158".into();
        if name != "job" {
            let mut checks: Vec<_> = good.iter().map(|t| check(Level::Good, t, "", None)).collect();
            if name == "checks" || std::env::var("ODD").is_ok() {
                checks.insert(3, check(Level::Note, "The drive is 85% full", "Free up space on this page, or move large files to another drive.", None));
            }
            w.report = Some(Report { when: util::now_unix() - 3000, checks });
            w.all_checks = name == "checks";
        }
        w.sync_nav();
        w
    };
    let size = Size::new(1100.0, std::env::var("H").ok().and_then(|h| h.parse().ok()).unwrap_or(600.0));
    let scale = 2.0f32;
    for name in std::env::var("ONLY").unwrap_or("home job checks".into()).split_whitespace() {
        for (look, theme) in [("dark", cosmic::theme::system_dark()), ("light", cosmic::theme::system_light())] {
            let mut app = make(name);
            app.core_mut().set_main_window_id(Some(window::Id::unique()));
            let id = app.core().main_window_id().unwrap();
            let mut c = Cosmic::new(app);
            let _ = c.update(cosmic::Action::Cosmic(Action::WindowResize(id, size.width, size.height)));
            std::thread::sleep(std::time::Duration::from_millis(300));
            let _ = c.update(cosmic::Action::Cosmic(Action::AppThemeChange(theme.clone())));
            let mut r: cosmic::Renderer = block_on(<cosmic::Renderer as Headless>::new(cosmic::font::default(), Pixels(14.0), Some("tiny-skia"))).expect("the software renderer");
            let mut ui = UserInterface::build(c.app.view_main(), size, Cache::new(), &mut r);
            let now = Event::Window(window::Event::RedrawRequested(std::time::Instant::now()));
            let _ = ui.update(&[now], mouse::Cursor::Unavailable, &mut r, &mut cosmic::iced::advanced::clipboard::Null, &mut Vec::new());
            let k = theme.cosmic();
            let (back, text): (Color, Color) = (k.background(false).base.into(), k.background(false).on.into());
            ui.draw(&mut r, &theme, &Style { icon_color: text, text_color: text, scale_factor: scale.into() }, mouse::Cursor::Unavailable);
            let (pw, ph) = ((size.width * scale) as u32, (size.height * scale) as u32);
            let px = r.screenshot(Size::new(pw, ph), scale.into(), back);
            let mut out = format!("P6 {pw} {ph} 255\n").into_bytes();
            out.extend(px.chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
            std::fs::write(folder.join(format!("{name}-{tag}-{look}.ppm")), out).unwrap();
        }
    }
}
