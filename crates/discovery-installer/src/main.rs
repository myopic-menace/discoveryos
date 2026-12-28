//! Install DiscoveryOS: a window that asks a few questions, and a root
//! helper (`--backend`) that prepares the drive.

mod apk;
mod art;
mod ask;
mod backend;
mod disk;
mod probe;
mod repair;
mod restore;
mod icons;
mod sky;
mod star_path;
mod style;
mod textimg;
mod ui;
mod welcome;
mod svgpath;
mod gc_art;
mod even_row;
mod foreign;
mod fx;
mod sel_rich;
mod sel_text;
mod localai_app;
mod words;
#[cfg(test)]
mod soft_render;
#[cfg(test)]
mod looks;

use iced::window;
use iced::Size;
use std::process::ExitCode;

pub const APP_ID: &str = "org.discoveryos.Installer";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Started as "ground-control" (a link in /usr/bin): open Ground Control.
    let called = std::env::args().next().unwrap_or_default();
    if called.rsplit('/').next() == Some("ground-control") {
        args.insert(0, "--welcome".into());
    }
    // Started as "local-ai" (a link in /usr/bin): the Local AI chat app (5.83).
    if called.rsplit('/').next() == Some("local-ai") {
        args.insert(0, "--local-ai".into());
    }
    // Moonglass's palette, as the person's desktop has it (5.115).
    // Whether to move asks gsettings (a separate program): a window asks
    // now, while it opens, not in its first frame.
    if !matches!(args.first().map(String::as_str), Some("--backend" | "--repair" | "--restore" | "--probe-disk" | "--label" | "--keyboard-labels" | "--help" | "-h")) {
        std::thread::spawn(fx::calm);
    }
    match args.first().map(|s| s.as_str()) {
        Some("--backend") => ExitCode::from(backend::main()),
        Some("--repair") => ExitCode::from(repair::main(&args[1..])),
        Some("--restore") => ExitCode::from(restore::main(&args[1..])),
        Some("--probe-disk") => {
            // discovery-installer --probe-disk /dev/sda : what is on a drive, as JSON (needs root)
            match args.get(1).map(|p| disk::probe(p)) {
                Some(Ok(d)) => {
                    println!("{}", serde_json::to_string(&d).unwrap_or_default());
                    ExitCode::SUCCESS
                }
                Some(Err(e)) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
                None => ExitCode::from(2),
            }
        }
        Some("--label") => {
            // discovery-installer --label "text" out.png : draw a text label (used when building the unlock screen)
            match (args.get(1), args.get(2)) {
                (Some(text), Some(out)) => match textimg::render_label(text, 34.0, [169, 181, 202], std::path::Path::new(out)) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => {
                        eprintln!("{e}");
                        ExitCode::FAILURE
                    }
                },
                _ => ExitCode::from(2),
            }
        }
        Some("--keyboard-labels") => {
            // discovery-installer --keyboard-labels ROOT : redraw the keyboard
            // label of every unlock screen design in the system at ROOT from
            // the layout that system's unlock screen types with. Run when an
            // update is prepared, so the label can never fall behind.
            let root = std::path::PathBuf::from(args.get(1).map(|s| s.as_str()).unwrap_or("/"));
            let Some(label) = discovery_core::keyboard::unlock_label_on(&root) else {
                return ExitCode::SUCCESS; // no layout recorded: leave the labels alone
            };
            let mut code = ExitCode::SUCCESS;
            if let Ok(rd) = std::fs::read_dir(root.join(discovery_core::unlock::THEMES_DIR)) {
                for dir in rd.flatten().map(|e| e.path()).filter(|p| discovery_core::unlock::is_ours(p)) {
                    if let Err(e) = textimg::render_label(&label, 34.0, [169, 181, 202], &dir.join("keyboard.png")) {
                        eprintln!("{e}");
                        code = ExitCode::FAILURE;
                    }
                }
            }
            println!("{label}");
            code
        }
        // The words highlighted in another app (Super + Shift + E).
        Some("--local-ai") if args.get(1).is_some_and(|a| a == "--words") => match words::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("Local AI could not open: {e}");
                ExitCode::FAILURE
            }
        },
        Some("--local-ai") => match localai_app::run(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("Local AI could not open: {e}");
                ExitCode::FAILURE
            }
        },
        Some("--welcome") => {
            // The welcome window belongs to an installed system, not the USB session.
            if ui::in_live_session() {
                return ExitCode::SUCCESS;
            }
            let page = args.windows(2).find(|w| w[0] == "--page").map(|w| w[1].clone());
            match welcome::run(args.iter().any(|a| a == "--first"), page) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("The welcome window could not open: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        // The first opening of a new App Store app: may it use the internet,
        // camera, microphone, files? (5.47, run by 'discovery app-open').
        Some("--ask-permissions") => match args.get(1) {
            Some(id) if discovery_core::perms::valid_id(id) => ExitCode::from(ask::run(id)),
            _ => ExitCode::from(4),
        },
        Some("--apk-confirm") => match args.get(1) {
            Some(f) if apk::run(f) => ExitCode::SUCCESS,
            _ => ExitCode::FAILURE,
        },
        Some("--not-from-here") => match foreign::run(args.get(1).map(String::as_str).unwrap_or("")) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        Some("--apps") => match gui(true) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("The app picker could not open: {e}");
                ExitCode::FAILURE
            }
        },
        Some("--help") | Some("-h") => {
            println!("Install DiscoveryOS. Run without options to open the installer window.");
            ExitCode::SUCCESS
        }
        _ => match gui(false) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("The installer window could not open: {e}");
                ExitCode::FAILURE
            }
        },
    }
}

/// True when every connected screen is shorter than the window (900 px on
/// its short side), such as a Steam Deck (build 5.32).
fn small_screen(drm: &std::path::Path) -> bool {
    let Ok(rd) = std::fs::read_dir(drm) else { return false };
    let mut any = false;
    for e in rd.flatten() {
        let p = e.path();
        if std::fs::read_to_string(p.join("status")).map(|s| s.trim() != "connected").unwrap_or(true) {
            continue;
        }
        let first = std::fs::read_to_string(p.join("modes")).unwrap_or_default();
        let Some((w, h)) = first.lines().next().and_then(|m| m.split_once('x')) else { continue };
        let (Ok(w), Ok(h)) = (w.trim().parse::<u32>(), h.trim().trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<u32>()) else { continue };
        if w.min(h) >= 900 {
            return false;
        }
        any = true;
    }
    any
}

fn gui(apps_only: bool) -> iced::Result {
    if !apps_only {
        star_path::prepare();
        style::set_on_scene();
    }
    iced::application(if apps_only { "Change your apps" } else { "Install DiscoveryOS" }, ui::App::update, ui::App::view)
        .subscription(ui::App::subscription)
        .theme(|_| style::theme())
        .font(textimg::FONTS[0])
        .font(textimg::FONTS[1])
        .font(textimg::FONTS[2])
        .font(textimg::FONTS[3])
        .font(textimg::FONTS[4])
        .font(textimg::FONTS[5])
        .font(textimg::FONTS[6])
        .font(textimg::FONTS[7])
        .font(textimg::FONTS[8])
        .default_font(style::BODY)
        .antialiasing(true)
        .exit_on_close_request(false)
        .window(window::Settings {
            // DISCOVERY_DEMO_HEIGHT gives a taller window, to look at a whole screen at once.
            size: Size::new(900.0, std::env::var("DISCOVERY_DEMO_HEIGHT").ok().and_then(|h| h.parse().ok()).unwrap_or(840.0)),
            min_size: Some(Size::new(380.0, 560.0)),
            platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.to_string(), ..Default::default() },
            ..Default::default()
        })
        .scale_factor(ui::App::scale)
        .run_with(move || {
            if apps_only {
                return (ui::App::for_apps(), iced::Task::none());
            }
            let app = ui::App::new();
            let mut task = app.boot();
            // Small built-in screens (a Steam Deck's 1280 x 800) get the whole screen.
            if small_screen(std::path::Path::new("/sys/class/drm")) {
                task = iced::Task::batch([task, window::get_oldest().and_then(|id| window::maximize(id, true))]);
            }
            (app, task)
        })
}
