//! `discovery`: look after an installed DiscoveryOS.

mod app_drive;
mod charge_bus;

use discovery_core::catalog::{Catalog, Queue};
use discovery_core::deploy::{self, DateChoice, Staged, State, UpdateOpts};
use discovery_core::layout::{self, Layout, KEEP_OTHERS};
use discovery_core::util::{self, Day, Lock, Result};
use discovery_core::bootentry;
use discovery_core::health::{self, has_boot_entry, Check, Level, Report};
use discovery_core::{hint, window, HELP};
use discovery_core::{android, apparmor, backup, claude, bail, bootcfg, drivehealth, flair, homesnap, policy, progress, readonly, recovery, secure, settings, setup, space, undo, unlock};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;


fn main() -> ExitCode {
    // Local AI's work (`ai`: the phone's service, jobs) outlives a fault in
    // one of its threads; everything else ends at the first one.
    util::end_at_a_fault(std::env::args().nth(1).as_deref() == Some("ai"));
    quiet_when_output_is_cut_short();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Run inside Ground Control: questions go to it, not to a terminal.
    if args.first().map(String::as_str) == Some(window::FLAG) {
        args.remove(0);
        window::enter();
    }
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("\n{e}");
            util::log(&format!("error: {e}"));
            ExitCode::from(1)
        }
    }
}

/// `discovery help | head`, or a pager closed before the end: whoever was
/// reading the output has gone. Other commands then simply stop; this one
/// used to crash with a long message (and leave a crash record) the next time
/// it printed a line. Now it stops quietly, with the exit status a shell
/// expects for it (5.46).
/// Output that cannot be written for another reason (sent to a file on a
/// full drive) was still that crash; it is now one plain line and a failure.
fn quiet_when_output_is_cut_short() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let said = info.payload().downcast_ref::<String>().map(String::as_str).or_else(|| info.payload().downcast_ref::<&str>().copied()).unwrap_or("");
        match output_failure(said) {
            Some((code, None)) => std::process::exit(code),
            Some((code, Some(why))) => {
                use std::io::Write;
                // Not eprintln!: if this cannot be written either, that is the end of it.
                let _ = writeln!(std::io::stderr(), "\nWhat this command says could not be written: {why}");
                std::process::exit(code);
            }
            None => usual(info),
        }
    }));
}

/// A crash message that only says the output could not be written: the exit
/// status to end with, and the reason when there is still someone to tell.
/// (tests/cli.rs checks the wording against the real thing.)
fn output_failure(said: &str) -> Option<(i32, Option<&str>)> {
    // "failed printing to stdout: Broken pipe (os error 32)", and the
    // same from a terminal window that was closed: "Input/output error
    // (os error 5)". Backup now lives on after its window is closed, to
    // unmount and lock the drive; its last words then have no reader.
    let rest = said.strip_prefix("failed printing to std")?;
    let why = rest.split_once(": ").map(|(_, why)| why).unwrap_or(said);
    Some(if said.contains("(os error 32)") || said.contains("(os error 5)") { (141, None) } else { (1, Some(why)) })
}

/// These say more about themselves than their lines in 'discovery help'.
const HELPS_ITSELF: [&str; 6] = ["boxes", "firmware", "ask", "report", "hardware", "drives"];

/// What 'discovery help' says about one command.
fn help_about(cmd: &str) -> Option<String> {
    let cmd = match cmd {
        "rollback" => "back",
        "secure-boot" => "secureboot",
        "battery" => "power",
        "setup" => "apps",
        "microphone" => "mic",
        "changelog" => "about",
        c => c,
    };
    let of = |l: &&str| {
        let mut w = l.split_whitespace().skip_while(|w| *w == "sudo");
        w.next() == Some("discovery") && w.next() == Some(cmd)
    };
    let lines: String = HELP.lines().filter(of).map(|l| format!("{l}\n")).collect();
    (!lines.is_empty()).then_some(lines)
}

fn run(args: &[String]) -> Result<u8> {
    let l = Layout::from_env();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("status");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    // Asking what a command does must never do it: 'discovery windows --help'
    // restarted the computer (5.164).
    if let (Some("--help" | "-h"), Some(lines)) = (rest.last().map(|a| a.as_str()), help_about(cmd)) {
        // A question and a dev box's command may hold any words.
        let own = if rest.len() == 1 { HELPS_ITSELF.contains(&cmd) } else { matches!(cmd, "ask" | "boxes") };
        if !own {
            print!("{lines}");
            return Ok(0);
        }
    }
    if let (Some(extra), "windows" | "reset" | "secureboot" | "secure-boot" | "cleanup") = (rest.first().filter(|r| !(cmd == "cleanup" && *r == "--after-boot")), cmd) {
        bail!("'{extra}' means nothing to 'discovery {cmd}', so nothing was done. Try: discovery {cmd} --help");
    }
    match cmd {
        "status" => status(&l),
        "update" => as_root(args, || update(&l, rest)),
        "back" | "rollback" => as_root(args, || back(&l, rest)),
        "cleanup" => as_root(args, || cleanup(&l, rest)),
        "space" => as_root(args, || space_cmd(&l, rest)),
        "backup" => backup_cmd(&l, args, rest),
        "app-drive" => app_drive::command(&l, args, rest),
        "undo" if rest.first().map(|s| s.as_str()) == Some("settings") => settings_undo(&l, args, &rest[1..]),
        "undo" => as_root(args, || undo_cmd(&l, rest)),
        "pin" => as_root(args, || pin_cmd(&l, rest)),
        "unpin" => as_root(args, || unpin_cmd(&l, rest)),
        "added" => as_root(args, || added(&l, rest)),
        "reset" => as_root(args, || reset(&l)),
        "hotspot-updates" => switch(args, rest, "Background updates over a phone hotspot", |on| policy::set_hotspot_updates(Path::new("/"), on), || {
            Some(policy::hotspot_updates(Path::new("/")))
        }),
        "weekly-updates" => switch(args, rest, "Weekly background updates", |on| {
            util::run_ok(&["systemctl", if on { "enable" } else { "disable" }, "--now", "discovery-auto-update.timer"]).map(|_| ())
        }, || Some(unit_is("is-enabled", "discovery-auto-update.timer", "enabled"))),
        "scheduler" => switch(args, rest, "The LAVD scheduler", set_scheduler, || Some(unit_is("is-enabled", "scx_loader.service", "enabled"))),
        "power-saver" => switch(args, rest, "Power Saver on battery", set_power_saver, || {
            policy::has_battery().then(|| policy::power_saver_auto(Path::new("/")))
        }),
        "charge-limit" if rest.first().map(|s| s.as_str()) == Some("--serve") => charge_bus::serve(),
        // At each start, after the BIOS has set its own (discovery-charge-limit.service).
        "charge-limit" if rest.first().map(|s| s.as_str()) == Some("--again") => {
            // The chip's own driver may still be loading.
            for left in (0..10).rev() {
                match discovery_core::charge::Charging::here().again() {
                    Ok(_) => break,
                    Err(e) if left == 0 => println!("charge limit: {e}"),
                    Err(_) => std::thread::sleep(std::time::Duration::from_secs(1)),
                }
            }
            Ok(0)
        }
        "charge-limit" => switch(args, rest, "Charging stops at 80%", |on| {
            discovery_core::charge::Charging::here().set(if on { (70, discovery_core::charge::LIMIT) } else { (90, 100) })
        }, || if util::is_root() { charge_limits() } else { charge_limits_asked() }.map(|l| l.1 < 100)),
        "power" | "battery" => power_report(),
        "drives" => drives_cmd(args, rest),
        "library" => library_cmd(args, rest),
        // Yours, not the system's: whether Steam opens full-screen at sign-in on a Steam Deck.
        "deck-steam" => {
            let config = match std::env::var_os("XDG_CONFIG_HOME") {
                Some(dir) if !dir.is_empty() => PathBuf::from(dir),
                _ => home_dir()?.join(".config"),
            };
            let file = config.join("discovery/deck-steam");
            match rest.first().map(|s| s.as_str()) {
                None => {
                    let off = util::read_opt(&file).map(|s| s.trim() == "off").unwrap_or(false);
                    let deck = policy::is_handheld(Path::new("/sys/class/dmi/id"));
                    println!("Steam full-screen at sign-in: {}{}", if off { "off" } else { "on" }, if deck { "" } else { " (only acts on a Steam Deck)" });
                    Ok(0)
                }
                Some(w @ ("on" | "off")) => {
                    util::write_atomic(&file, format!("{w}\n").as_bytes(), 0o644)?;
                    println!("Steam full-screen at sign-in: {w}");
                    Ok(0)
                }
                Some(other) => bail!("'{other}' is neither on nor off"),
            }
        }
        // Runs as you, inside the desktop session: COSMIC keeps the setting per screen.
        "adaptive-refresh" => {
            use discovery_core::display;
            match rest.first().map(|s| s.as_str()) {
                None => {
                    match display::panel() {
                        Some(p) if p.supported => println!("Adaptive refresh on the desktop: {}", if p.always { "on" } else { "off (only for full-screen games and video)" }),
                        Some(_) => println!("Adaptive refresh: this screen cannot vary its refresh rate"),
                        None => println!("Adaptive refresh: the built-in screen was not found (run this inside the desktop)"),
                    }
                    Ok(0)
                }
                Some(w @ ("on" | "off")) => {
                    display::set_adaptive(w == "on")?;
                    println!("Adaptive refresh on the desktop: {w}");
                    Ok(0)
                }
                Some(other) => bail!("'{other}' is neither on nor off"),
            }
        }
        "fingerprint" => fingerprint(args, rest),
        "sign-in-once" => sign_in_once(args, rest),
        "secureboot" | "secure-boot" => as_root(args, || secureboot(&l)),
        "pin-unlock" => as_root(args, || pin_unlock(&l, rest)),
        "history" => as_root(args, || history(&l, rest)),
        "restore" => as_root(args, || restore(&l, rest)),
        "apps" | "setup" => apps(&l, args, rest),
        "doctor" => doctor(&l, rest),
        "fix" => fix_cmd(&l, args, rest),
        "android" => android_cmd(args, rest),
        "permissions" => permissions_cmd(rest),
        // What an app's desktop file runs while it still has questions (perms.rs).
        "app-open" => app_open(rest),
        "upgrade" => upgrade_cmd(rest),
        "failed-update" => rollback_cmd(&l, args, rest),
        "read-only" => read_only_cmd(&l, args, rest),
        "firmware" => match rest.first().map(|s| s.as_str()) {
            Some("update") => as_root(args, firmware_update),
            _ => {
                println!("Firmware updates from the computer's maker (through fwupd and the LVFS):");
                println!("  sudo discovery firmware update   check, and install any that are waiting (plug in the charger first)");
                println!("Ground Control › Updates has the same button.");
                Ok(0)
            }
        },
        "apparmor" => apparmor_cmd(args, rest),
        "boxes" => match rest.first().map(|s| s.as_str()) {
            // The first time a dev box is used: the two programs it needs.
            Some("--setup") => as_root(args, || {
                let code = discovery_core::pkg::run_tty(&["pacman", "-S", "--needed", "--noconfirm", "podman", "distrobox"])?;
                if code != 0 {
                    bail!("podman and distrobox could not be installed (pacman returned {code})");
                }
                Ok(0)
            }),
            _ => {
                println!("Dev boxes run commands made for another Linux without touching this one:");
                println!("  ubuntu                     a terminal inside Ubuntu (made the first time)");
                println!("  ubuntu apt install NAME    one command inside Ubuntu");
                println!("  fedora …, debian …         the same for Fedora and Debian");
                println!("  aur install NAME           an app from the AUR, built and run in an Arch box");
                println!("  aur remove NAME            take it away again (also: aur update, aur search, aur list)");
                println!("Pasting an apt or dnf command into the terminal offers the right box by itself;");
                println!("paru and yay go to the Arch box. A driver or system service from the AUR is");
                println!("installed on the system instead, after asking (discovery undo takes it back).");
                println!("Apps installed in a box appear in your apps. Boxes update weekly and are");
                println!("removed after 60 days unused. 'box --help' says more.");
                Ok(0)
            }
        },
        // For background jobs that should wait for mains power and a normal connection.
        "background-ok" => Ok(match policy::background_blocker(Path::new("/")) {
            Some(why) => {
                println!("Not now: {why}.");
                1
            }
            None => 0,
        }),
        "recovery" => recovery_cmd(&l, args, rest),
        "unlock-screen" => unlock_screen(&l, args, rest),
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            if home_dir().map(|h| claude::ai_set_up(&h)).unwrap_or(false) {
                print!("{}", discovery_core::HELP_BUG);
            }
            Ok(0)
        }
        "version" | "--version" => {
            let r = discovery_core::release::Release::load();
            println!("DiscoveryOS {}", r.title());
            // Only for someone looking: a script reading the version gets one line.
            if flair::is_tty(1) {
                let today = util::fmt_time(util::now_unix(), "%m %d", true);
                let mut md = today.split(' ').filter_map(|n| n.parse::<u32>().ok());
                if let Some(line) = md.next().zip(md.next()).and_then(|(m, d)| flair::on_this_day(m, d)) {
                    let (dim, off) = if flair::colour(1) { ("\x1b[2m", "\x1b[0m") } else { ("", "") };
                    println!("{dim}{line}{off}");
                }
            }
            Ok(0)
        }
        "about" | "changelog" => {
            let r = discovery_core::release::Release::load();
            let all = cmd == "changelog" || rest.iter().any(|a| a == "--all");
            println!("DiscoveryOS {}\n\nNew in build {}:", r.title(), r.version);
            for c in r.changes() {
                println!("  - {c}");
            }
            if all {
                for b in r.earlier() {
                    let when = if b.date.is_empty() { String::new() } else { format!(" ({})", b.date) };
                    println!("\nBuild {}{}:", b.version, when);
                    for c in &b.changes {
                        println!("  - {c}");
                    }
                }
            } else if r.earlier().next().is_some() {
                println!("\nEarlier builds: discovery about --all  (or Ground Control's change log)");
            }
            Ok(0)
        }
        "ai" => ai_cmd(args, rest),
        "ask" => ask_cmd(rest),
        "bug" => bug_cmd(rest),
        "report" | "hardware" => report_cmd(rest),
        "dictate" => dictate(args, rest),
        "mic" | "microphone" => mic_cmd(rest),
        "tv" => tv_cmd(rest),
        "keyring" => keyring_cmd(rest),
        "mouse" => mouse_cmd(args, rest),
        "icons" => {
            use discovery_core::icons;
            let home = home_dir()?;
            match rest.first().map(|s| s.to_lowercase()) {
                None => {
                    let now = icons::current(&home);
                    println!("Icons: {}", icons::display_name(&home, &now));
                    let names: Vec<String> = icons::SETS.iter().filter(|(t, _, _)| *t == icons::COSMIC || Path::new("/usr/share/icons").join(t).join("index.theme").exists()).map(|(_, n, _)| n.to_lowercase()).collect();
                    println!("Change with: discovery icons {}", names.join("|"));
                    for set in icons::added(&home) {
                        println!("Added by you: {} (discovery icons {})", set.name, set.id);
                    }
                    Ok(0)
                }
                Some(w) if icons::find_set(&w).is_some() => {
                    let theme = icons::find_set(&w).unwrap_or(icons::DISCOVERY);
                    if theme != icons::COSMIC && !Path::new("/usr/share/icons").join(theme).join("index.theme").exists() {
                        bail!("{} is not on this computer yet; it is not part of this build", icons::display_name(&home, theme));
                    }
                    icons::set(&home, theme)?;
                    icons::refresh_desktop();
                    println!("Icons: {}. The panel redraws in a moment; apps already open show them when reopened.", icons::display_name(&home, theme));
                    Ok(0)
                }
                Some(w) if w == "add" => {
                    let Some(path) = rest.get(1) else { bail!("give the downloaded file or folder: discovery icons add FILE") };
                    let names = icons::add_from(&home, Path::new(path))?;
                    println!("Added: {}", names.join(", "));
                    println!("Use it with: discovery icons {}  (or pick it in Ground Control › Personalization)", names[0]);
                    Ok(0)
                }
                Some(w) if w == "remove" => {
                    let Some(id) = rest.get(1) else { bail!("give the icon set's name: discovery icons remove NAME") };
                    icons::remove(&home, id)?;
                    icons::refresh_desktop();
                    println!("Removed {id}.");
                    Ok(0)
                }
                Some(_) => {
                    let want = rest[0].as_str();
                    let Some(set) = icons::added(&home).into_iter().find(|a| a.id.eq_ignore_ascii_case(want) || a.name.eq_ignore_ascii_case(want)) else {
                        bail!("choose starlight, nebula, cosmic or an icon set you added (discovery icons add FILE)")
                    };
                    icons::set(&home, &set.id)?;
                    icons::refresh_desktop();
                    println!("Icons: {}. The panel redraws in a moment; apps already open show them when reopened.", set.name);
                    Ok(0)
                }
            }
        }
        // The desktop's look: Duskfall (5.120), or an earlier look: Moonglass
        // (5.115) in one of its three palettes, Skyglass (5.114), Northlight
        // (5.101 to 5.113), Frostline (5.96 to 5.100) or the Noctilucent one
        // before them.
        "look" => {
            use discovery_core::look;
            let home = home_dir()?;
            let pick = rest.first().map(|s| s.to_lowercase());
            match pick.as_deref() {
                None => {
                    let now = if look::is_duskfall(&home) {
                        "Duskfall".to_string()
                    } else if look::is_moonglass(&home) {
                        let id = look::palette(&home);
                        let name = look::PALETTES.iter().find(|p| p.0 == id).map(|p| p.1).unwrap_or("Selenite");
                        format!("Moonglass, {name}")
                    } else if look::is_skyglass(&home) {
                        "Skyglass".into()
                    } else if look::is_northlight(&home) {
                        "Northlight".into()
                    } else if look::is_frostline(&home) {
                        "Frostline".into()
                    } else {
                        "your own (or Classic)".into()
                    };
                    println!("Look: {now}");
                    println!("Duskfall: discovery look duskfall");
                    println!("Earlier looks: discovery look selenite|moonstone|holo (Moonglass), skyglass, northlight, frostline, classic");
                    Ok(0)
                }
                Some("duskfall") => {
                    look::set_palette(&home, "duskfall")?;
                    discovery_core::zen::follow_palette(&home, "duskfall");
                    println!("Duskfall is on. The desktop redraws in a moment; apps already open follow when reopened.");
                    Ok(0)
                }
                Some(p @ ("selenite" | "moonstone" | "holo" | "moonglass")) => {
                    let id = if p == "moonglass" { "selenite" } else { p };
                    look::set_palette(&home, id)?;
                    discovery_core::zen::follow_palette(&home, id);
                    let name = look::PALETTES.iter().find(|x| x.0 == id).map(|x| x.1).unwrap_or("Selenite");
                    println!("Moonglass {name} is on. The desktop redraws in a moment; apps already open follow when reopened. Change your apps keeps Duskfall.");
                    Ok(0)
                }
                Some("skyglass") => {
                    look::apply(&home, Path::new(look::SKYGLASS), true)?;
                    look::apply_apps(&home, Path::new(look::SKYGLASS))?;
                    println!("Skyglass is on. The desktop redraws in a moment; apps already open follow when reopened. Change your apps keeps Duskfall.");
                    Ok(0)
                }
                Some("northlight") => {
                    look::apply(&home, Path::new(look::NORTHLIGHT), true)?;
                    look::apply_apps(&home, Path::new(look::NORTHLIGHT))?;
                    println!("Northlight is on. The desktop redraws in a moment; apps already open follow when reopened. Change your apps keeps Duskfall.");
                    Ok(0)
                }
                Some("frostline") => {
                    look::apply(&home, Path::new(look::FROSTLINE), true)?;
                    look::apply_apps(&home, Path::new(look::FROSTLINE))?;
                    println!("Frostline is on. The desktop redraws in a moment; apps already open follow when reopened. Change your apps keeps Duskfall.");
                    Ok(0)
                }
                // For discovery-theme-follow.service only.
                Some("settle") => {
                    look::settle(&home)?;
                    Ok(0)
                }
                Some("classic") => {
                    // GTK apps and the terminal lose the looks' files too
                    // (only those still as shipped).
                    let apps = look::restore_apps(&home, Path::new(look::SHARE));
                    if look::restore(&home)? || apps {
                        println!("The look from before Frostline is back.");
                    } else {
                        println!("There is no earlier look kept for this account. COSMIC Settings › Desktop › Appearance changes colours.");
                    }
                    Ok(0)
                }
                Some(_) => bail!("choose duskfall, or an earlier look: selenite, moonstone or holo (Moonglass), skyglass, northlight, frostline or classic"),
            }
        }
        // Zen's right-click menu: short (the default since 5.15) or full.
        "zen-menu" => {
            use discovery_core::zen;
            let home = home_dir()?;
            let found = zen::profiles(&home);
            match rest.first().map(|s| s.to_lowercase()).as_deref() {
                None => {
                    if found.is_empty() {
                        println!("Zen has not been opened in this account yet.");
                    } else {
                        println!("Zen's right-click menu: {}.", if found.iter().all(|p| zen::is_short(p)) { "short" } else { "full" });
                    }
                    println!("Change with: discovery zen-menu short  (or: discovery zen-menu full)");
                    Ok(0)
                }
                Some(w @ ("short" | "full")) => {
                    let block = std::fs::read_to_string(zen::MENU_CSS).map_err(|_| "the menu rules are missing from this build")?;
                    let n = zen::set_short_menu(&home, w == "short", &block)?;
                    set_marker("zen-menu");
                    if found.is_empty() {
                        println!("Zen has not been opened in this account yet; open it once and run this again.");
                    } else {
                        println!("Zen's right-click menu is {w} ({} changed). Close Zen and open it again to see it.", if n == 1 { "1 profile".to_string() } else { format!("{n} profiles") });
                    }
                    Ok(0)
                }
                Some(_) => bail!("choose short or full"),
            }
        }
        // The COSMIC launcher's "ask ..." plugin.
        "launcher-ask" => launcher_ask(),
        "windows" => as_root(args, windows),
        // Run for the person who is signed in, by their own services.
        "ai-prepare" => {
            let home = home_dir()?;
            let token = discovery_core::ai::prepare(&home)?;
            // Only here, before the chat page starts: added later, the page
            // would not see the tool until it started again.
            discovery_core::library::prepare_webui(&home, &token);
            Ok(0)
        }
        "ai-library" => {
            let home = home_dir()?;
            let token = discovery_core::ai::prepare(&home)?;
            discovery_core::library::serve(&home, &token)?;
            Ok(0)
        }
        "ai-files" => {
            let home = home_dir()?;
            let token = discovery_core::ai::prepare(&home)?;
            discovery_core::ai::serve(&home, discovery_core::ai::FILES_PORT, &token)?;
            Ok(0)
        }
        // Run by the system, not by people.
        "finalize" => internal(&l, || finalize(&l)),
        "health" => health(&l),
        "desk-watch" => desk_watch(&l),
        "publish-startup-image" => internal(&l, || publish(&l)),
        "guard" => guard(&l, rest),
        "home-snapshot" => internal(&l, || {
            let _lock = Lock::take(&l.run.join("home-snapshot.lock"))?;
            homesnap::take(&l)?;
            Ok(0)
        }),
        "notify" => notify(&l),
        // When a crash was kept (discovery-crash.path), and the notices with a
        // button, which wait on their own so nothing else waits for them.
        "crash-look" => crash_look(),
        "crash-notice" => crash_notice(),
        "printer-notice" => printer_notice(),
        // For 95-discovery-ntfs.rules: what the rule should note about the drive.
        "ntfs-check" => {
            if let Some(note) = rest.first().and_then(|d| discovery_core::ntfs::left(Path::new(d))).and_then(|l| l.note()) {
                println!("{note}");
            }
            Ok(0)
        }
        // At sign-in and when Steam's log closes (discovery-steam-tools.service).
        "steam-tools" => steam_tools(false),
        "careful" => careful_cmd(&l, rest),
        "space-check" => space_check(&l),
        "scrub" => scrub_cmd(&l, rest),
        "settings-copy" => internal(&l, || {
            // Early in each start: keep the settings as they are (undo settings).
            let booted = deploy::booted_id()?;
            settings::at_start(&l, &booted, Path::new("/etc"))?;
            Ok(0)
        }),
        "stage-packages" => internal(&l, || {
            let _lock = Lock::take_wait(&l.lock_file(), WAIT)?;
            progress::start("");
            progress::step("Adding new packages");
            let r = deploy::add_to_staged(&l, rest);
            progress::finish(r.is_ok());
            r.map(|_| 0)
        }),
        "flathub" => internal(&l, || {
            match setup::ensure_flathub()? {
                true => println!("Flathub is ready in the COSMIC Store."),
                false => {
                    println!("Offline: Flathub is added the next time the computer is online.");
                    // The service tries again later (75: try again).
                    if rest.first().map(|s| s.as_str()) == Some("--until-ready") {
                        return Ok(75);
                    }
                }
            }
            Ok(0)
        }),
        "animations" => animations_cmd(args, rest),
        "sky" | "stars" => Ok(show_piece(flair::sky(util::now_unix()), "The night sky needs a terminal window to draw in (and animations on). Try: discovery moon")),
        "orbit" => Ok(show_piece(flair::orbit(), "Orbit needs a terminal window to draw in (and animations on).")),
        "moon" => {
            flair::moon(util::now_unix());
            Ok(0)
        }
        "liftoff" | "launch" => {
            flair::liftoff();
            flair::shine("Liftoff. DiscoveryOS has cleared the tower.");
            Ok(0)
        }
        "warp" | "engage" => {
            flair::warp();
            flair::shine("Warp complete. You are exactly where you started, only sooner.");
            Ok(0)
        }
        "42" => {
            println!("That is the answer. The question is still being worked out.");
            Ok(0)
        }
        "plugh" | "plover" => {
            println!("Nothing happens.");
            Ok(0)
        }
        // The fireworks at the end of an upgrade (upgrade.sh shows them).
        "celebrate" => {
            flair::celebrate();
            Ok(0)
        }
        "hello" | "hi" | "houston" => {
            flair::shine("Ground Control here. We read you loud and clear.");
            Ok(0)
        }
        "open" if rest.join(" ").to_lowercase().contains("pod bay door") => {
            println!("Opening them now. This computer does what you ask.");
            Ok(0)
        }
        "make" if rest.join(" ").to_lowercase().contains("sandwich") => {
            println!("{}", if util::is_root() { "Okay." } else { "What? Make it yourself." });
            Ok(0)
        }
        "beam" | "scotty" => {
            println!("Energizing. (Only data travels this way so far.)");
            Ok(0)
        }
        other => {
            match closest_command(other) {
                Some(c) => eprintln!("'{other}' is not something discovery knows. Did you mean: discovery {c}\n(discovery help lists everything.)"),
                None => eprintln!("'{other}' is not something discovery knows. Try: discovery help"),
            }
            Ok(2)
        }
    }
}

/// A full-window piece ran (true), or could not: say why in one plain line.
fn show_piece(ran: bool, otherwise: &str) -> u8 {
    if !ran {
        println!("{otherwise}");
    }
    0
}

/// `discovery animations on|off`: whether the terminal's progress screens
/// and finishing touches move. Colours stay either way (NO_COLOR is the
/// usual way to switch those off). One setting for the whole computer.
fn animations_cmd(args: &[String], rest: &[String]) -> Result<u8> {
    let file = Path::new(flair::SETTING_FILE);
    let on = match rest.first().map(|s| s.as_str()) {
        Some("on") => true,
        Some("off") => false,
        None | Some("status") => {
            let off = flair::setting_is_off(std::fs::read_to_string(file).ok().as_deref());
            println!("Animations in the terminal are {}.", if off { "off" } else { "on" });
            println!("They only ever run in a terminal window: never in a log, a pipe or a script.");
            println!("Change it with: discovery animations {}", if off { "on" } else { "off" });
            return Ok(0);
        }
        // What an update looks like, without updating anything.
        Some("preview") | Some("show") => {
            progress::set_journey("now", "new");
            let fancy = progress::start("Preview");
            let run = |label: &str, ms: u64, words: &[&str]| {
                progress::step(label);
                let n = ms / 40;
                for i in 0..=n {
                    let at = (i as usize * words.len() / (n as usize + 1)).min(words.len().saturating_sub(1));
                    progress::within(i as f64 / n as f64, words.get(at).copied().unwrap_or(""));
                    std::thread::sleep(Duration::from_millis(if fancy { 40 } else { 0 }));
                }
            };
            run("Checking for updates", 500, &[]);
            run("Downloading and installing updates", 2600, &["412 MB of 1,204 MB", "803 MB of 1,204 MB", "1,204 MB of 1,204 MB", "installing 38 of 112", "installing 97 of 112"]);
            run("Building the startup image", 700, &[]);
            progress::finish(true);
            flair::celebrate();
            flair::shine("\nThat was only a preview: nothing on this computer was changed.");
            return Ok(0);
        }
        Some(other) => bail!("'{other}' is not a choice here. Use: discovery animations on, off or preview"),
    };
    as_root(args, || {
        if on {
            match std::fs::remove_file(file) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            flair::shine("Animations are on.");
        } else {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            util::write_atomic(file, b"off\n", 0o644)?;
            println!("Animations are off. Progress screens still show, without the moving light.");
        }
        Ok(0)
    })
}

/// The commands people type (the ones `discovery help` shows). Tab completion
/// offers exactly these, and a mistyped word is matched against them.
const COMMANDS: &[&str] = &[
    "status", "update", "back", "undo", "history", "restore", "apps", "app-drive", "backup", "space", "doctor", "fix", "upgrade", "recovery", "failed-update", "read-only", "apparmor", "boxes",
    "hotspot-updates", "weekly-updates", "pin", "unpin", "cleanup", "added", "reset", "firmware", "secureboot", "pin-unlock", "fingerprint", "sign-in-once", "scheduler", "power-saver", "charge-limit",
    "adaptive-refresh", "unlock-screen", "icons", "zen-menu", "ask", "bug", "ai", "dictate", "android", "mouse", "windows", "power", "deck-steam", "drives", "permissions", "about", "changelog",
    "version", "help", "animations", "sky", "orbit", "moon", "library", "report", "mic", "keyring", "tv",
];

/// How many single-letter changes turn one word into the other.
fn letters_apart(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = if ca == cb { last } else { 1 + last.min(here).min(row[j]) };
            last = here;
        }
    }
    row[b.len()]
}

/// The command a mistyped word most likely meant: the only one it begins, or
/// the nearest one within a letter or two. None when nothing is close.
fn closest_command(word: &str) -> Option<&'static str> {
    let w = word.trim_start_matches('-').to_lowercase();
    if w.len() < 2 {
        return None;
    }
    let begins: Vec<&&str> = COMMANDS.iter().filter(|c| c.starts_with(&w)).collect();
    if begins.len() == 1 {
        return Some(begins[0]);
    }
    let allowed = if w.len() <= 4 { 1 } else { 2 };
    let mut near: Vec<(usize, &str)> = COMMANDS.iter().map(|c| (letters_apart(&w, c), *c)).filter(|(d, _)| *d <= allowed).collect();
    near.sort();
    match near.as_slice() {
        [(_, c)] => Some(c),
        // Two equally near words: no guess.
        [(d1, c), (d2, _), ..] if d1 < d2 => Some(c),
        _ => None,
    }
}

#[cfg(test)]
mod command_words {
    use super::*;

    #[test]
    fn a_mistyped_command_gets_the_nearest_one() {
        assert_eq!(closest_command("updte"), Some("update"));
        assert_eq!(closest_command("upate"), Some("update"));
        assert_eq!(closest_command("docter"), Some("doctor"));
        assert_eq!(closest_command("staus"), Some("status"));
        assert_eq!(closest_command("--status"), Some("status"));
        assert_eq!(closest_command("Backup"), Some("backup"));
        assert_eq!(closest_command("fingerprnt"), Some("fingerprint"));
        // The only command a word begins.
        assert_eq!(closest_command("doc"), Some("doctor"));
        assert_eq!(closest_command("andr"), Some("android"));
        assert_eq!(closest_command("reprot"), Some("report"));
        assert_eq!(closest_command("rep"), Some("report"));
        // Nothing close, or more than one equally close: no guess.
        assert_eq!(closest_command("install"), None);
        assert_eq!(closest_command("xyzzy"), None);
        assert_eq!(closest_command("p"), None);
        assert_eq!(closest_command("up"), None, "update and upgrade both begin with it");
        assert_eq!(letters_apart("kitten", "sitting"), 3);
        assert_eq!(letters_apart("", "abc"), 3);
    }

    #[test]
    fn every_fix_the_health_check_offers_is_one_discovery_fix_knows() {
        // 'discovery fix NAME' (and the Fix button, which runs it) refuses a
        // name that is not in health::FIXES. "drive-open" was offered for a
        // second drive that did not open, and refused every time.
        let offered = |src: &str| -> Vec<String> { src.split(".with_fix(\"").skip(1).filter_map(|s| s.split('"').next()).map(String::from).collect() };
        let mut names = offered(include_str!("main.rs"));
        names.extend(offered(include_str!("../../discovery-core/src/health.rs")));
        assert!(names.iter().any(|n| n == "drive-open") && names.iter().any(|n| n == "sleep"), "the fixes on offer were not found in the source");
        for n in &names {
            assert!(health::fix_about(n).is_some(), "the health check offers 'discovery fix {n}', which discovery fix does not know");
        }
        // And each one it knows does something ('_ => 2' is "nothing done").
        let src = include_str!("main.rs");
        for (n, _, _) in health::FIXES {
            assert!(src.contains(&format!("(\"{n}\", ")) || src.contains(&format!("name == \"{n}\"")), "discovery fix {n} is listed but does nothing");
        }
    }

    #[test]
    fn tab_completion_knows_every_command() {
        // The ISO build compiles from a copy that holds only the crates and
        // their data, without iso/: there is nothing to compare there (the
        // Check run and the upgrade build compile in the whole tree).
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../iso/airootfs/usr/share/bash-completion/completions/discovery");
        let Ok(script) = std::fs::read_to_string(file) else { return };
        let list = |name: &str| -> Vec<String> {
            let line = script.lines().find(|l| l.trim_start().starts_with(&format!("local {name}=\""))).unwrap_or_else(|| panic!("no list called {name}"));
            line.split('"').nth(1).unwrap().split_whitespace().map(String::from).collect()
        };
        let sorted = |mut v: Vec<String>| {
            v.sort();
            v
        };
        assert_eq!(sorted(list("commands")), sorted(COMMANDS.iter().map(|c| c.to_string()).collect()));
        assert_eq!(sorted(list("fixes")), sorted(health::FIXES.iter().map(|f| f.0.to_string()).collect()));
        assert_eq!(sorted(list("designs")), sorted(discovery_core::unlock::DESIGNS.iter().map(|d| d.0.to_string()).collect()));
        // Every word offered first really is a command (not the "not something discovery knows" answer).
        for c in COMMANDS {
            assert_eq!(closest_command(c), Some(*c));
        }
    }
}

// ------------------------------------------------------------------ other drives (build 5.32)

/// `discovery drives`: other drives of files inside the computer, opened in
/// the home folder at startup. `open NAME` / `close NAME` switch one.
/// The offline library (Kiwix files): what there is, and newer editions.
fn library_cmd(args: &[String], rest: &[String]) -> Result<u8> {
    use discovery_core::library;
    match rest.first().map(|s| s.as_str()) {
        None | Some("list") => {
            let zims = library::newest_only(&library::find_all());
            if zims.is_empty() {
                println!("No offline copies (Kiwix .zim files) were found in Kiwix, Downloads or on other drives.");
                return Ok(0);
            }
            let st = library::State::load(Path::new(library::STATE));
            for z in &zims {
                let size = std::fs::metadata(&z.path).map(|m| util::human_size(m.len())).unwrap_or_default();
                println!("{:<20} edition {}  {:>8}  {}", library::friendly(&z.prefix), z.date, size, z.path.display());
                if let Some(rd) = z.path.parent().and_then(|d| std::fs::read_dir(d).ok()) {
                    for e in rd.flatten() {
                        let n = e.file_name().to_string_lossy().to_string();
                        if n.starts_with(&format!("{}_", z.prefix)) && n.ends_with(".zim.part") {
                            let have = e.metadata().map(|m| util::human_size(m.len())).unwrap_or_default();
                            println!("{:<20} newer edition downloading: {have} so far", "");
                        }
                    }
                }
            }
            for new in st.replace.values() {
                println!("Ready, and swapped in once Kiwix is closed: {new}");
            }
            if st.last_check > 0 {
                println!("Last looked for newer editions: {}", util::fmt_time(st.last_check, "%-d %b %Y %H:%M", true));
            }
            let ai = library::ai_ready(zims.len());
            println!("Local AI can look things up in them: {}", if ai { "yes (the Offline library tool in the chat page)" } else { "no (needs Local AI)" });
            Ok(0)
        }
        Some("update") => as_root(args, || {
            let _lock = Lock::take(Path::new("/run/discovery/library.lock"))?;
            let quiet = rest.iter().any(|a| a == "--background");
            if !quiet && discovery_core::policy::on_metered_connection() && !discovery_core::policy::hotspot_updates(Path::new("/")) {
                // Editions are many GB: said, not silently skipped (5.78).
                println!("On a phone hotspot or metered connection: newer editions are left for ordinary Wi-Fi.");
            }
            // Many GB, by itself, and the charger is pulled out: this ends here
            // (and the download with it, one service). What came so far stays,
            // and the next look carries on.
            let _watch = (quiet && !policy::on_battery()).then(|| {
                policy::when_unplugged(|| {
                    println!("On battery now: the rest of the offline copies waits for the charger.");
                    std::process::exit(0)
                })
            });
            let r = library::update(Path::new(library::STATE), true)?;
            if !quiet {
                println!("Offline copies looked at: {}", r.checked);
                for f in &r.replaced {
                    println!("Updated: {f}");
                }
                for f in &r.waiting {
                    println!("Ready, swapped in once Kiwix is closed: {f}");
                }
                for p in &r.problems {
                    println!("Not yet: {p}");
                }
                if r.newer.is_empty() && r.replaced.is_empty() && r.problems.is_empty() {
                    println!("Everything is the newest edition (or this computer is on a phone hotspot; see 'discovery hotspot-updates').");
                }
            }
            Ok(0)
        }),
        Some(other) => bail!("'{other}' is not a library command: 'discovery library' lists, 'discovery library update' looks for newer editions now"),
    }
}

fn drives_cmd(args: &[String], rest: &[String]) -> Result<u8> {
    use discovery_core::drives;
    let tab_read = std::fs::read_to_string("/etc/fstab");
    let tab = tab_read.as_deref().unwrap_or_default().to_string();
    let found = drives::settle_names(drives::find(&drives::lsblk(), &[]), &tab);
    let pick = |name: &str| -> Result<drives::DataDrive> {
        drives::pick(&found, name)
            .cloned()
            .ok_or_else(|| util::Error(format!("no drive called '{name}' was found. 'discovery drives' lists them")))
    };
    match (rest.first().map(|s| s.as_str()), rest.get(1)) {
        (None | Some("list"), _) => {
            if found.is_empty() {
                println!("No other drive of files was found inside this computer.");
                println!("(USB drives and drives with a system on them are opened from Files instead.)");
                return Ok(0);
            }
            println!("Other drives inside this computer:");
            for d in &found {
                let at = drives::opened_at(&tab, d);
                let label = if d.label.is_empty() { d.name.clone() } else { d.label.clone() };
                match at {
                    Some(p) => println!("  {label} ({}, {}): opens at startup in {p}", util::human_size(d.size), d.fstype),
                    None => println!("  {label} ({}, {}): opened by hand in Files. To open it at startup: discovery drives open {}", util::human_size(d.size), d.fstype, shell_word(&d.name)),
                }
            }
            Ok(0)
        }
        (Some("open"), Some(name)) => {
            let d = pick(name)?;
            as_root(args, || {
                // A list that could not be read (damaged, or not plain text) is
                // never written back: it would then hold this one line only.
                if let Err(e) = &tab_read {
                    bail!("/etc/fstab could not be read ({e}), so nothing was changed");
                }
                // By a line of Discovery's or one the owner wrote: never a second line for one drive.
                if let Some(at) = drives::opened_at(&tab, &d) {
                    println!("{} already opens at startup ({at}).", d.name);
                    return Ok(0);
                }
                let Some(user) = calling_user() else { bail!("run this as yourself (it asks for your password), not as root") };
                let entry = util::run_ok(&["getent", "passwd", &user])?;
                let f: Vec<&str> = entry.trim().split(':').collect();
                let (uid, gid, home) = match (f.get(2).and_then(|x| x.parse::<u32>().ok()), f.get(3).and_then(|x| x.parse::<u32>().ok()), f.get(5)) {
                    (Some(u), Some(g), Some(h)) => (u, g, h.to_string()),
                    _ => bail!("your account could not be read"),
                };
                let at = drives::mount_point(&d);
                let dir = Path::new(&at);
                std::fs::create_dir_all(dir)?;
                folder_in_waiting_update(&at);
                let new = drives::with_line(&tab, &d.uuid, &drives::fstab_line(&d, uid, gid));
                util::write_atomic(Path::new("/etc/fstab"), new.as_bytes(), 0o644)?;
                let _ = util::run(&["systemctl", "daemon-reload"]);
                // Already open somewhere else (Files opens drives under /run/media): close that first.
                let _ = util::run(&["umount", &d.node]);
                let opened = util::run(&["mount", &at]).map(|o| o.code == 0).unwrap_or(false);
                let link = Path::new(&home).join(&d.name);
                if !link.exists() && std::fs::symlink_metadata(&link).is_err() && std::os::unix::fs::symlink(&at, &link).is_ok() {
                    let _ = util::run(&["chown", "-h", &format!("{uid}:{gid}"), util::path_str(&link)]);
                }
                // A folder of that name that was already in the home folder is left as it is.
                let linked = std::fs::read_link(&link).map(|t| t == dir).unwrap_or(false);
                if opened && linked {
                    println!("{} is open at {at} (and in your Home folder as {}). It opens at every startup.", d.name, d.name);
                } else if opened {
                    println!("{} is open at {at}. It opens at every startup.", d.name);
                } else {
                    println!("{} will open at {at} from the next startup (it could not be opened now).", d.name);
                }
                Ok(0)
            })
        }
        (Some("close"), Some(name)) => {
            let d = pick(name)?;
            as_root(args, || {
                // Only Discovery's own line, and the place that line names.
                let Some(at) = drives::ours_at(&tab, &d.uuid) else {
                    if drives::opened_at(&tab, &d).is_some() {
                        bail!("{} is opened by a line you added yourself in /etc/fstab; change it there", d.name);
                    }
                    println!("{} is not opened at startup.", d.name);
                    return Ok(0);
                };
                // The list first: if it cannot be written, nothing has changed.
                let new = drives::without(&tab, &d.uuid);
                util::write_atomic(Path::new("/etc/fstab"), new.as_bytes(), 0o644)?;
                let _ = util::run(&["umount", &at]);
                let _ = util::run(&["systemctl", "daemon-reload"]);
                // The link in the home folder, only when it is ours.
                if let Some(user) = calling_user() {
                    if let Some(home) = util::run_ok(&["getent", "passwd", &user]).ok().and_then(|e| e.trim().split(':').nth(5).map(str::to_string)) {
                        let link = Path::new(&home).join(Path::new(&at).file_name().unwrap_or_default());
                        if std::fs::read_link(&link).map(|t| t == Path::new(&at)).unwrap_or(false) {
                            let _ = std::fs::remove_file(&link);
                        }
                    }
                }
                println!("{} no longer opens at startup. Its files are untouched; open it from Files when you need it.", d.name);
                Ok(0)
            })
        }
        _ => {
            println!("discovery drives               list the other drives inside this computer");
            println!("discovery drives open NAME     open one in your Home folder at every startup");
            println!("discovery drives close NAME    stop opening it at startup (its files stay)");
            Ok(2)
        }
    }
}

fn shell_word(s: &str) -> String {
    if s.chars().all(|c| c.is_alphanumeric() || "._-".contains(c)) { s.to_string() } else { format!("'{s}'") }
}

/// Re-run through sudo when a command needs administrator rights.
fn as_root(args: &[String], f: impl FnOnce() -> Result<u8>) -> Result<u8> {
    if util::is_root() {
        let l = Layout::from_env();
        let _ = util::log_to(&l.logdir.join("discovery.log"));
        // Administrator commands may change system files: unlock them for as
        // long as this runs, then lock them again.
        let _rw = readonly::Unlocked::take();
        return f();
    }
    if window::on() {
        return window::become_admin(args);
    }
    let exe = std::env::current_exe()?;
    // sudo only ever takes an administrator's own password. Anyone else is
    // asked for an administrator's by the desktop, as Ground Control does it.
    // (pkexec's own prompt, without a desktop, refuses even the right one.)
    let mut argv: Vec<&str> = if administrator() {
        vec!["sudo", util::path_str(&exe)]
    } else if std::env::var_os("WAYLAND_DISPLAY").is_some() && util::have("pkexec") {
        println!("This needs an administrator of this computer. A window asks for their password.");
        vec!["pkexec", "--disable-internal-agent", "--keep-cwd", util::path_str(&exe)]
    } else {
        bail!("this needs an administrator of this computer: sign in as one, or use Ground Control, which asks for their password");
    };
    argv.extend(args.iter().map(|s| s.as_str()));
    Ok(child_code(util::run_tty(&argv, &[])?))
}

/// Is the person running this an administrator (in the group "wheel")? Yes
/// when that can't be told, so that sudo has its say.
fn administrator() -> bool {
    util::run(&["id", "-nG"]).ok().filter(|o| !o.out.trim().is_empty()).is_none_or(|o| o.out.split_whitespace().any(|g| g == "wheel"))
}

/// A command's exit code as our own. One that was stopped from outside
/// (killed, or out of memory) has no code, -1 here: that is a failure, and
/// must never read as 0, "all went well".
fn child_code(code: i32) -> u8 {
    u8::try_from(code).unwrap_or(1)
}

fn internal(l: &Layout, f: impl FnOnce() -> Result<u8>) -> Result<u8> {
    if !util::is_root() {
        bail!("this is run by the system and needs administrator rights");
    }
    let _ = util::log_to(&l.logdir.join("discovery.log"));
    let _rw = readonly::Unlocked::take();
    f()
}

fn day_words(d: Day) -> String {
    util::fmt_time(d.to_days() * 86_400 + 43_200, "%-d %b %Y", false)
}

// ------------------------------------------------------------------ status

fn status(l: &Layout) -> Result<u8> {
    if deploy::booted_id().is_err() {
        println!("This is not an installed DiscoveryOS (for example, it is running from the USB stick).");
        return Ok(0);
    }
    if !util::is_root() && !layout::scratch_mode() && !util::is_mountpoint(&l.top) {
        // Reading the list of versions needs the whole drive mounted, which needs root.
        return as_root(&["status".to_string()], || status(l));
    }
    let (versions, st) = deploy::status(l)?;
    println!("DiscoveryOS\n");
    for v in &versions {
        let kept = v.kept.as_deref().map(|p| format!("   kept: {p}")).unwrap_or_default();
        let label = if v.running {
            "Running now"
        } else if v.waiting {
            "Ready"
        } else if v.failed {
            "Did not start"
        } else if v.unproven {
            "Not started yet"
        } else {
            "Earlier"
        };
        let pin = v.pin.map(|d| format!("packages from {}", day_words(d))).unwrap_or_default();
        let next = if v.next && !v.running { "   starts at the next restart" } else { "" };
        println!("  {:<16} {:<20} {}{}{}   [{}]", label, deploy::id_when(&v.id), pin, next, kept, v.id);
    }
    println!();
    if st.staged.is_some() {
        println!("An update is ready. Restart the computer to start using it.");
    } else if let Some(i) = discovery_core::news::waiting(l).first() {
        // Arch's news asks for a step by hand (news.rs).
        println!("Newer packages are waiting for your OK, because of news from Arch Linux: {}", i.title);
        if !i.link.is_empty() {
            println!("  {}", i.link);
        }
        if let Some(r) = discovery_core::news::waiting_days(l).and_then(discovery_core::news::reminder) {
            println!("{r}");
        }
        println!("To update anyway: sudo discovery update --anyway");
    } else if let Some(c) = &st.chosen {
        if !versions.iter().any(|v| v.running && &v.id == c) {
            println!("At the next restart the computer goes back to the version from {}.", deploy::id_when(c));
        }
    }
    // Only while it still matters: once a newer version runs, an update that
    // did not start long ago is history (the record itself is never emptied).
    let running = versions.iter().find(|v| v.running).map(|v| v.id.as_str()).unwrap_or("");
    if st.failed.iter().any(|id| id.as_str() > running) {
        println!("An earlier update did not start properly, so the computer kept using the version before it.");
    }
    let earlier = versions.iter().filter(|v| !v.running && !v.waiting && !v.failed).count();
    if earlier > 0 {
        println!("Up to five versions are kept, plus any marked 'kept'. 'discovery back' returns to the one before this;");
        println!("'discovery back 2' to the one before that, and 'discovery back NAME-IN-BRACKETS' to any other.");
    }
    Ok(0)
}

// ------------------------------------------------------------------ update

fn update(l: &Layout, rest: &[String]) -> Result<u8> {
    let mut o = UpdateOpts { date: DateChoice::Delayed, interactive: false, force: false, overlay: None, files_only: false, anyway: false };
    let mut cancel = false;
    let mut background = false;
    let mut lines = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--latest" => o.date = DateChoice::Latest,
            "--ask" => o.interactive = true,
            // With --add, when the package archive does not answer (upgrade.sh).
            "--files-only" => o.files_only = true,
            "--force" => o.force = true,
            // Past a note in Arch's news that an update needs a step by hand
            // (news.rs). Ground Control's "Update anyway" passes it too.
            "--anyway" => o.anyway = true,
            "--cancel" => cancel = true,
            "--background" => background = true,
            // Ground Control reads the progress from these lines.
            "--progress-lines" => lines = true,
            "--date" => {
                i += 1;
                let d = rest.get(i).and_then(|s| Day::parse(s));
                o.date = DateChoice::On(d.ok_or("--date needs a day such as 2026-12-01")?);
            }
            "--add" => {
                i += 1;
                let p = rest.get(i).map(PathBuf::from).ok_or("--add needs a file")?;
                if !p.is_file() {
                    bail!("{} was not found", p.display());
                }
                o.overlay = Some(p);
            }
            other => bail!("'{other}' is not an option of 'discovery update'. Try: discovery help"),
        }
        i += 1;
    }
    // Another Discovery task may be at work: the clean-up a few minutes after
    // a start (short), or the weekly update in the background (long). A
    // person waits out the short one; the long one is named for what it is
    // instead of "could not be prepared" (build 5.48). The weekly run itself
    // waits out a short task too (nobody is waiting for it), and otherwise
    // looks again in a few hours rather than losing its week.
    let _lock = match Lock::take_wait(&l.lock_file(), if background { 120 } else { 15 }) {
        Ok(lock) => lock,
        Err(e) => {
            if background {
                util::log("background update skipped: another DiscoveryOS task holds the lock");
                println!("Skipped: another DiscoveryOS task is running. It is tried again in a few hours.");
                return Ok(75);
            }
            let weekly = util::run(&["systemctl", "is-active", "discovery-auto-update.service"]).map(|o| o.out.trim() == "activating").unwrap_or(false);
            if weekly && !cancel {
                eprintln!("An update is already being prepared in the background. It will say when it is ready; there is nothing else to do.");
                return Ok(75);
            }
            return Err(e);
        }
    };
    if cancel {
        match deploy::cancel_staged(l)? {
            Some(id) => println!("The waiting update ({}) was removed. Nothing else changed.", deploy::id_when(&id)),
            None => println!("No update was waiting."),
        }
        return Ok(0);
    }
    if background {
        // The weekly run never goes past Arch's news by itself, whatever it was handed.
        o.anyway = false;
        // The weekly run: quiet, and only when it will not cost battery or mobile data.
        if let Some(why) = policy::background_blocker(Path::new("/")) {
            util::log(&format!("background update skipped: {why}"));
            println!("Skipped: {why}. It is tried again in a few hours.");
            // 75 ("try again later"): the service waits three hours and runs
            // once more, so a week's update is not lost to one bad moment.
            return Ok(75);
        }
        if State::load(l).staged.is_some() {
            println!("An update is already waiting for a restart.");
            return Ok(0);
        }
        // "Go back" was chosen and waits for its restart. An update prepared
        // now would be made from the version being left, and would start in
        // place of the one gone back to. After the restart it is made from
        // that one.
        if deploy::going_back(l) {
            util::log("background update skipped: a go back is waiting for a restart");
            println!("Skipped: the computer goes back to another version at the next restart. It is tried again in a few hours.");
            return Ok(75);
        }
        // Offline at this moment (just woken from sleep, the Wi-Fi still
        // connecting): like on battery, look again in a few hours instead of
        // giving up on this week's update.
        let day = match deploy::pick_day(o.date) {
            Ok(day) => day,
            Err(e) => {
                util::log(&format!("background update skipped: {e}"));
                println!("Skipped: the package archive could not be reached. It is tried again in a few hours.");
                return Ok(75);
            }
        };
        // After an update that did not start, wait for newer packages rather
        // than preparing the same ones again. 'discovery update' by hand still does.
        if let Some(bad) = deploy::last_failed_pin(&State::load(l)) {
            if day <= bad {
                let why = format!("waiting for packages newer than {}, which did not start", day_words(bad));
                util::log(&format!("background update skipped: {why}"));
                println!("Skipped: {why}.");
                return Ok(0);
            }
        }
    }
    // A newer DiscoveryOS build prepared by an upgrade and not restarted into
    // yet: an update by hand used to take its place without a word (it is
    // made from the running system), and the restart then brought the old
    // build again (5.56). The upgrade already holds the packages of its day.
    if !background && o.overlay.is_none() {
        let _ = deploy::ensure_top(l);
        let running = discovery_core::release::Release::load().version;
        if let Some(b) = deploy::waiting_build(l).filter(|b| discovery_core::release::newer(b, &running)) {
            println!("DiscoveryOS {b} is waiting for a restart, and it came with the updates of its day.");
            println!("Restart to start using it; updating carries on from there. Nothing was changed.");
            if !lines {
                println!("(To drop it instead: sudo discovery update --cancel)");
            }
            return Ok(0);
        }
    }
    // An upgrade's strip of sky runs from the build that is running to the new one.
    if let Some(tar) = o.overlay.as_ref().filter(|_| !lines && !background) {
        let from = discovery_core::release::Release::load().version;
        let to = util::run(&["tar", "-xOf", util::path_str(tar), "usr/share/discovery/release.json"]).ok().and_then(|o| discovery_core::release::Release::parse(&o.out)).map(|r| r.version).unwrap_or_default();
        progress::set_journey(&from, &to);
    }
    let fancy = if lines { progress::start_lines() } else { !background && progress::start(if o.overlay.is_some() { "Upgrade" } else { "Update" }) };
    if !fancy || (!lines && unsafe { libc::isatty(1) } != 1) {
        println!("DiscoveryOS update\n");
    }
    // A computer that falls asleep half-way cuts the download off (5.148).
    let _awake = (!background).then(|| util::KeepAwake::new("DiscoveryOS", "Preparing an update"));
    let mut say = |m: &str| progress::step(m);
    let retried = l.run.join("background-update-retried");
    let result = match deploy::stage_update(l, &o, &mut say) {
        Ok(r) => r,
        Err(e) => {
            progress::finish(false);
            // The weekly run, cut short by a connection that dropped or a lid
            // closed mid-download: once more in three hours (answer 75),
            // instead of losing the week (5.56). A failure that repeats ends there.
            if background && policy::retry_once(&retried, util::now_unix()) {
                util::log(&format!("background update did not finish ({e}); it is tried once more in a few hours"));
                println!("Not finished: {e}\nIt is tried once more in a few hours.");
                return Ok(75);
            }
            return Err(e);
        }
    };
    if background {
        let _ = std::fs::remove_file(&retried);
        // Arch's news asks for a step by hand: the weekly update never goes
        // past that by itself. It waits; the desktop notice (discovery
        // notify) and Ground Control's Updates page say so, and it looks
        // again next week. Not answer 75: three hours change nothing here.
        if let Staged::Held { news, .. } = &result {
            let titles = news.iter().map(|i| i.title.as_str()).collect::<Vec<_>>().join("; ");
            util::log(&format!("background update waiting: Arch's news says a step by hand may be needed ({titles})"));
            println!("Waiting: Arch's news says this update may need a step by hand ({titles}).");
            println!("Ground Control's Updates page shows it and can update anyway.");
            return Ok(0);
        }
    }

    // Apps from Flathub are separate from the system and update right away.
    // They are named as people know them ("Zen"), not by their IDs.
    if util::have("flatpak") && !layout::scratch_mode() && !background {
        progress::step("Updating apps from Flathub");
        let pending = util::run(&["flatpak", "remote-ls", "--updates", "--system", "--columns=name,ref"]).map(|o| o.out).unwrap_or_default();
        let words = app_update_words(&pending);
        if words.is_empty() {
            progress::within(1.0, "All apps are up to date");
            if !fancy {
                println!("All apps are up to date.");
            }
        } else {
            progress::within(0.0, &words);
            if !fancy {
                println!("Updating {words}.");
            }
            // Quietly: flatpak's own lines are IDs, and as root it adds a note about
            // XDG_DATA_DIRS that does not apply to the desktop.
            let o = util::run(&["env", "XDG_DATA_DIRS=/var/lib/flatpak/exports/share:/usr/local/share:/usr/share", "flatpak", "update", "--system", "--noninteractive"]);
            if !matches!(&o, Ok(o) if o.code == 0) {
                util::log(&format!("apps were not all updated: {}", o.map(|o| o.err.trim().to_string()).unwrap_or_else(|e| e.to_string())));
                println!("Not every app could be updated. The rest is tried again with the next update.");
            }
        }
    }
    progress::finish(true);

    match result {
        Staged::UpToDate(day) => {
            flair::shine(&format!("\nThe system is up to date (packages from {}).", day_words(day)));
            println!("Updates arrive three days after they are published. 'discovery update --latest' skips the wait.");
        }
        Staged::Ready { from, to, .. } => {
            flair::shine(&format!("\nUpdate ready: packages from {} replace those from {}.", day_words(to), day_words(from)));
            println!("Restart the computer to start using it. Until then nothing has changed.");
            println!("If the new version has trouble starting, the computer returns to this one by itself.");
            // An upgrade that left the packages where they were (news.rs).
            let held = discovery_core::news::waiting(l);
            if o.overlay.is_some() && !held.is_empty() {
                println!("\nThe packages stay as they are for now, because of news from Arch Linux:");
                print_news(&held);
                println!("After restarting, 'sudo discovery update --anyway' (or Ground Control's Updates page) brings them.");
            }
        }
        Staged::Held { news, .. } => {
            flair::shine("\nNewer packages are waiting for your OK.");
            println!("Arch Linux, where DiscoveryOS's packages come from, says this update may need a step done by hand:");
            print_news(&news);
            println!("Nothing was changed, and the computer keeps working as it is.");
            println!("To update anyway: sudo discovery update --anyway");
            println!("If the new version has trouble starting, the computer returns to this one by itself.");
        }
    }
    Ok(0)
}

/// Notes from Arch's news, each with its day and where to read it.
fn print_news(news: &[discovery_core::news::Item]) {
    println!();
    for i in news {
        match i.published() {
            Some(d) => println!("  {} ({})", i.title, day_words(d)),
            None => println!("  {}", i.title),
        }
        if !i.link.is_empty() {
            println!("  {}", i.link);
        }
        println!();
    }
}

/// What 'flatpak remote-ls --updates --columns=name,ref' lists, in plain
/// words: "Zen, Firefox and app support files". Runtimes, locales and other
/// non-app parts are only counted as support files.
fn app_update_words(listing: &str) -> String {
    let mut apps: Vec<String> = Vec::new();
    let mut support = false;
    for line in listing.lines() {
        let (name, r) = line.split_once('\t').unwrap_or(("", line.trim()));
        let r = r.trim();
        if r.is_empty() {
            continue;
        }
        if r.starts_with("app/") {
            let id = r.split('/').nth(1).unwrap_or(r);
            let name = name.trim();
            let shown = if name.is_empty() { id.rsplit('.').next().unwrap_or(id).to_string() } else { name.to_string() };
            if !apps.contains(&shown) {
                apps.push(shown);
            }
        } else {
            support = true;
        }
    }
    if support {
        apps.push("app support files".into());
    }
    match apps.len() {
        0 => String::new(),
        1 => apps.remove(0),
        n => format!("{} and {}", apps[..n - 1].join(", "), apps[n - 1]),
    }
}

/// How long something asked for by a person waits for another task to finish.
/// The tidy-up after a start holds the lock for a few seconds, and going back
/// or undoing just then used to be turned away.
const WAIT: u64 = 15;

fn back(l: &Layout, rest: &[String]) -> Result<u8> {
    let _lock = Lock::take_wait(&l.lock_file(), WAIT)?;
    // A small number counts versions back; anything else is a version's name.
    let named = match rest.first().map(|s| s.as_str()) {
        Some(n) if n.len() <= 2 && n.parse::<usize>().is_ok() => {
            let n: usize = n.parse().unwrap_or(1);
            deploy::ensure_top(l)?;
            let earlier = deploy::earlier_good(l, &deploy::booted_id()?);
            match earlier.get(n.wrapping_sub(1)) {
                Some(id) => Some(id.clone()),
                None => bail!("there are only {} earlier versions to go back to", earlier.len()),
            }
        }
        Some(name) => Some(name.to_string()),
        None => None,
    };
    window::doing("choosing the version the next restart starts");
    let target = deploy::go_back(l, named.as_deref())?;
    window::result();
    println!("At the next restart the computer goes back to the version from {}.", deploy::id_when(&target));
    println!("Your files in your home folder are not affected.");
    Ok(0)
}

// ------------------------------------------------------------------ undo, added, reset

/// Say what a new system version being prepared is at. In a terminal the line
/// itself; in Ground Control it is one of the steps there will be. What is
/// not one of them (another install being waited for) is told beside the step.
fn prepare_say(removing: bool) -> impl FnMut(&str) {
    let mut steps = vec![("Making a copy", "making a copy of the system")];
    if removing {
        steps.push(("Removing what was added", "removing what was added"));
    }
    steps.push(("Building the startup image", "building the startup image (about a minute)"));
    steps.push(("Checking the new version", "checking the new version"));
    if secure::keys_exist() {
        steps.push(("Signing the startup image", "signing the startup image for Secure Boot"));
    }
    if window::on() {
        window::doing("getting ready");
    }
    move |m: &str| {
        if !window::on() {
            println!("\x1b[1m{m}\x1b[0m");
        } else if let Some(i) = steps.iter().position(|s| m.starts_with(s.0)) {
            window::step(i + 1, steps.len(), steps[i].1);
        } else {
            window::detail(m);
        }
    }
}

fn undo_cmd(l: &Layout, rest: &[String]) -> Result<u8> {
    let _lock = Lock::take_wait(&l.lock_file(), WAIT)?;
    let points = undo::available(l)?;
    let first = rest.first().map(|s| s.as_str());
    if first == Some("--list") || (first.is_none() && points.is_empty()) {
        if points.is_empty() {
            println!("Nothing to undo. A copy is kept each time a system program is installed or removed.");
            return Ok(0);
        }
        println!("Changes that can be undone, newest first:\n");
        for (n, p) in points.iter().enumerate() {
            println!("  {:>2}. {}   {}", n + 1, util::fmt_time(p.time, "%a %-d %b, %H:%M", true), p.what);
        }
        println!("\n'discovery undo' returns to how the system was before number 1; 'discovery undo 2' before number 2.");
        return Ok(0);
    }
    let nth = match first {
        Some(n) => n.parse::<usize>().map_err(|_| format!("'{n}' is not a number. Try: discovery undo --list"))?,
        None => 1,
    };
    hint!("DiscoveryOS undo\n");
    let (p, _) = undo::stage(l, nth, &mut prepare_say(false))?;
    window::result();
    println!("\nReady. At the next restart the system is as it was before: {}", p.what);
    if window::on() {
        println!("Until you restart nothing has changed. \u{201c}Don't use it\u{201d} on the Updates page calls it off, and \u{201c}Go back a version\u{201d} returns to the system as it is now.");
    } else {
        println!("Until you restart nothing has changed, and 'discovery update --cancel' calls it off.");
        println!("The system as it is now stays available with 'discovery back'.");
    }
    Ok(0)
}

// ------------------------------------------------------------------ room on the drive

/// The home folder of the person behind sudo or pkexec.
fn calling_home() -> Option<PathBuf> {
    let user = calling_user()?;
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    passwd.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() > 5 && f[0] == user).then(|| PathBuf::from(f[5]))
    })
}

fn tell_everyone(unit: &str, urgent: bool, icon: &str, title: &str, body: &str) {
    setup::in_each_session(unit, &["notify-send", "-a", "DiscoveryOS", "-i", icon, "-u", if urgent { "critical" } else { "normal" }, title, body]);
}

/// Every ten minutes (discovery-space.timer): look after the reserve and say
/// so when room runs low. Reads only; nothing is unlocked for it.
fn space_check(l: &Layout) -> Result<u8> {
    if !util::is_root() {
        bail!("this is run by the system and needs administrator rights");
    }
    if deploy::booted_id().is_err() {
        return Ok(0);
    }
    let _ = util::log_to(&l.logdir.join("discovery.log"));
    let Some((mut free, total)) = space::free_and_total(&l.state) else {
        return Ok(0);
    };
    let has = space::reserve_file(l).exists();
    match space::reserve_step(free, has) {
        space::ReserveStep::Release => {
            if space::release_reserve(l) {
                util::log(&format!("space: the drive was full ({} free); the reserve was let go", util::human_size(free)));
                tell_everyone(
                    "discovery-space-reserve",
                    true,
                    "drive-harddisk",
                    "The drive was full",
                    "Discovery let go of its 1 GB reserve so the computer keeps working. Free up space now: Ground Control \u{203a} Fix a problem \u{203a} Free up space.",
                );
                free = space::free_and_total(&l.state).map(|x| x.0).unwrap_or(free);
            }
        }
        space::ReserveStep::Make => {
            if let Err(e) = space::make_reserve(l) {
                util::log(&format!("space: the reserve could not be set aside: {e}"));
            }
        }
        space::ReserveStep::Keep => {}
    }
    // Say it once each time things get tighter (and again after a restart).
    let marker = l.run.join("space-level");
    let before = space::Level::from_word(&util::read_opt(&marker).unwrap_or_default());
    let now = space::level(free, total);
    if now > before {
        let left = util::human_size(free);
        match now {
            space::Level::Full => tell_everyone(
                "discovery-space-note",
                true,
                "drive-harddisk",
                "The drive is almost full",
                &format!("{left} left. Free up space now: Ground Control \u{203a} Fix a problem \u{203a} Free up space."),
            ),
            _ => tell_everyone(
                "discovery-space-note",
                false,
                "drive-harddisk",
                "The drive is getting full",
                &format!("{left} left. Ground Control \u{203a} Fix a problem \u{203a} Free up space clears what is safe to clear."),
            ),
        }
    }
    if now != before {
        let _ = std::fs::create_dir_all(&l.run);
        let _ = std::fs::write(&marker, now.word());
    }
    Ok(0)
}

/// `discovery space`: how much room there is and what can be cleared.
/// `discovery space free`: clear it.
fn space_cmd(l: &Layout, rest: &[String]) -> Result<u8> {
    let free_it = rest.first().map(|s| s.as_str()) == Some("free");
    let yes = rest.iter().any(|a| a == "--yes" || a == "-y");
    let with_trash = rest.iter().any(|a| a == "--trash");
    if let Some(other) = rest.iter().find(|a| !matches!(a.as_str(), "free" | "--yes" | "-y" | "--trash")) {
        bail!("'{other}' is not a space option. Try: discovery space, or: discovery space free [--trash]");
    }
    window::doing("looking at what can be cleared");
    let trash = calling_home().map(|h| h.join(".local/share/Trash")).filter(|t| t.is_dir());
    let (free, total) = space::free_and_total(&l.state).unwrap_or((0, 0));
    println!("Room on the system drive: {} free of {}", util::human_size(free), util::human_size(total));
    let reserve = space::reserve_size(l);
    if reserve > 0 {
        println!("(plus {} held in reserve, which is let go by itself if the drive ever fills up)", util::human_size(reserve));
    }
    let items = space::items(trash.as_deref());
    println!("\nWhat can be cleared safely:\n");
    // Ground Control has no way to ask for the wastebasket, so it isn't offered there.
    for i in items.iter().filter(|i| !window::on() || with_trash || i.key != "trash") {
        let size = match i.bytes {
            Some(b) => util::human_size(b),
            None => "?".to_string(),
        };
        println!("  {:>9}   {}", size, i.title);
    }
    println!("\nYour files, apps and settings are never touched, and earlier copies of your files (file history) make room by themselves when the drive is nearly full.");
    if !free_it {
        println!("\nClear them with: discovery space free   (add --trash to empty the wastebasket too)");
        if let Some(h) = calling_home() {
            println!("To see what takes the most room in your home folder: du -xhd1 {} | sort -h | tail", h.display());
        }
        return Ok(0);
    }
    if !yes && !yes_no("\nClear these now?", "Clear them", "Leave them")? {
        println!("Nothing changed.");
        return Ok(0);
    }
    println!();
    // Old system versions first (the same tidy-up as 'discovery cleanup').
    // The lock is held to the end: an update being prepared meanwhile would
    // have the packages it just downloaded cleared from under it.
    let todo: Vec<&space::Item> = items.iter().filter(|i| i.key != "versions" && (i.key != "trash" || with_trash)).collect();
    let steps = todo.len() + 1;
    window::step(1, steps, "clearing old system versions");
    let lock = Lock::take_wait(&l.lock_file(), WAIT);
    match &lock {
        Ok(_) => match deploy::ensure_top(l).and_then(|_| deploy::prune(l, KEEP_OTHERS)) {
            Ok(removed) => println!("  System versions removed: {}", removed.len()),
            Err(e) => println!("  System versions: skipped ({e})"),
        },
        Err(e) => println!("  System versions: skipped ({e})"),
    }
    let mut problems = 0;
    let mut not_cleared: Vec<String> = Vec::new();
    for (n, i) in todo.into_iter().enumerate() {
        window::step(n + 2, steps, &format!("clearing {}", i.short()));
        if i.key == "packages" && lock.is_err() {
            println!("  {}: skipped (an update is using them)", i.title);
            continue;
        }
        // Apps that are being installed now need what they just downloaded
        // and what is being built. Setting up apps waits while this is cleared.
        let setting_up = matches!(i.key, "packages" | "aur").then(|| Lock::take(&l.run.join("setup.lock")));
        if matches!(setting_up, Some(Err(_))) || (i.key == "packages" && discovery_core::pkg::busy()) {
            println!("  {}: skipped (apps are being installed; try again when that is done)", i.title);
            continue;
        }
        let title = i.title.trim_end_matches(" (only with --trash)");
        let c = space::clear(i.key, trash.as_deref());
        match (c.bytes, &c.problem) {
            (Some(b), None) => println!("  {title}: {} cleared", util::human_size(b)),
            (None, None) => println!("  {title}: done"),
            (Some(b), Some(why)) if b > 0 => println!("  {title}: {} cleared, but {why}", util::human_size(b)),
            (_, Some(why)) => println!("  {title}: not cleared ({why})"),
        }
        if let Some(why) = &c.problem {
            problems += 1;
            not_cleared.push(format!("{} ({why})", i.short()));
        }
    }
    window::result();
    let after = space::free_and_total(&l.state).map(|x| x.0).unwrap_or(free);
    println!("\nFree now: {} ({} more than before).", util::human_size(after), util::human_size(after.saturating_sub(free)));
    if lock.is_err() && window::on() {
        println!("Old system versions and downloaded packages were left alone: an update is using them.");
    }
    if problems > 0 {
        println!("Some of it could not be cleared; the details are in /var/log/discovery/discovery.log. The rest was cleared as usual.");
    }
    util::log(&format!("space: cleared ({problems} with problems); free went from {} to {}", util::human_size(free), util::human_size(after)));
    // The notice may come again if it fills up again, and the health check is brought up to date.
    let _ = std::fs::remove_file(l.run.join("space-level"));
    if let Ok(checks) = doctor_checks(l) {
        let _ = Report { when: util::now_unix(), checks }.save(l);
    }
    if problems > 0 && window::on() {
        bail!("not everything could be cleared: {}. The rest was, and {} is free now.", not_cleared.join(", "), util::human_size(after));
    }
    Ok(if problems > 0 { 1 } else { 0 })
}

// ------------------------------------------------------------------ backup to another drive

fn backup_status(l: &Layout) {
    let now = util::now_unix();
    match backup::load(l) {
        None => {
            println!("No backup drive is chosen. Earlier copies of your files (file history) are on this drive only,");
            println!("so they would be lost together with it.");
            println!("\nPlug in a USB or second drive and type: discovery backup choose");
        }
        Some(c) => {
            let state = if backup::present(&c.uuid) {
                " (plugged in)"
            } else if backup::plugged_in(&c) {
                " (plugged in, locked)"
            } else {
                " (not plugged in)"
            };
            println!("Backup drive: {}{state}", c.name());
            if !c.luks_uuid.is_empty() {
                if backup::has_key(l, &c.luks_uuid) {
                    println!("Password:     remembered on this computer, so it unlocks, backs up and locks again by itself");
                } else {
                    println!("Password:     asked each time (Back up now)");
                }
            }
            if c.last_ok > 0 {
                println!("Last backup:  {} ({})", backup::ago(c.last_ok, now), util::fmt_time(c.last_ok, "%a %-d %b, %H:%M", true));
            } else {
                println!("Last backup:  none yet");
            }
            if !c.last_note.is_empty() {
                println!("              {}", c.last_note);
            }
            if !c.last_error.is_empty() && c.last_try > c.last_ok {
                println!("Last try:     {} did not work: {}", util::fmt_time(c.last_try, "%a %-d %b, %H:%M", true), c.last_error);
            }
            if let Ok(h) = home_dir() {
                println!("Your folders: {} (other drives never)", backup::Choice::for_home(&h).words());
            }
            if !c.skip.is_empty() {
                println!("Left out:     {}", c.skip.iter().map(|s| format!("/home/{s}")).collect::<Vec<_>>().join(", "));
            }
            println!("\nA backup runs by itself about once a day while the drive is plugged in.");
            println!("  discovery backup now          Back up now");
            println!("  discovery backup folders      Which of your folders go on the drive");
            println!("  discovery backup skip FOLDER  Leave a folder out (unskip puts it back)");
            println!("  discovery backup choose       Use another drive");
            println!("  discovery backup off          Stop backing up (the copies on the drive stay)");
            if !c.luks_uuid.is_empty() && backup::has_key(l, &c.luks_uuid) {
                println!("  discovery backup forget-password  Ask for the drive's password each time instead");
            }
            println!("\nTo get a file back, open the drive in Files: {}/{}/", backup::FOLDER, c.folder_name());
        }
    }
}

fn backup_choose(l: &Layout, want: Option<&str>) -> Result<u8> {
    let system = discovery_core::careful::system_drives(&l.esp);
    window::doing("looking for drives");
    let found = backup::drives(&system);
    if found.is_empty() {
        if window::on() {
            bail!("no drive to back up to was found. Plug in a USB or second drive and try again. A drive with nothing on it yet needs formatting first (COSMIC Disks).");
        }
        println!("No drive to back up to was found. Plug in a USB or second drive and try again.");
        println!("A drive with nothing on it yet needs formatting first (COSMIC Disks).");
        return Ok(1);
    }
    let pick = match want {
        Some(w) => found.iter().position(|d| d.uuid == w || d.label == w || d.path == w).or_else(|| found.iter().position(|d| d.partlabel == w)).or_else(|| w.parse::<usize>().ok().filter(|n| *n >= 1 && *n <= found.len()).map(|n| n - 1)).ok_or_else(|| format!("no drive called '{w}' was found. Try: discovery backup choose"))?,
        None => {
            let names: Vec<String> = found.iter().map(|d| format!("{}{}", d.title(), if d.locked && !d.closed { ", has its own lock" } else { "" })).collect();
            let picked = if window::on() {
                window::pick("Which drive should your files be copied to?", &names)
            } else {
                println!("Drives a backup can go to:\n");
                for (n, name) in names.iter().enumerate() {
                    println!("  {}. {name}", n + 1);
                }
                read_line("\nType a number and press Enter (q to leave): ").trim().parse::<usize>().ok().filter(|n| *n >= 1 && *n <= found.len()).map(|n| n - 1)
            };
            match picked {
                Some(n) => n,
                None => {
                    println!("Nothing changed.");
                    return Ok(0);
                }
            }
        }
    };
    let mut d = found[pick].clone();
    // A locked drive: its password, once, to see what is inside.
    let mut password: Option<String> = None;
    if d.closed {
        hint!("\n{} is locked. Type its password once to open it.", d.name());
        for left in (0..3).rev() {
            let p = read_password(&format!("Password for {}: ", d.name()));
            window::doing(&format!("opening {}", d.name()));
            match backup::unlock(&d.luks_uuid, &backup::Secret::Password(&p)) {
                Ok(()) => {
                    password = Some(p);
                    break;
                }
                Err(e) if left > 0 && e.to_string().contains("did not open") => println!("That password did not open it. Try again."),
                Err(e) => return Err(e),
            }
        }
        let inside = (0..20).find_map(|_| {
            let f = backup::drives(&system).into_iter().find(|x| x.luks_uuid == d.luks_uuid && !x.closed);
            if f.is_none() {
                std::thread::sleep(Duration::from_millis(500));
            }
            f
        });
        backup::relock();
        match inside {
            Some(x) => d = x,
            None => bail!("{} opened, but no file system that can hold a backup is inside. Format it first (COSMIC Disks)", d.name()),
        }
    }
    let old = backup::load(l);
    if let Some(o) = old.as_ref().filter(|o| !o.luks_uuid.is_empty() && o.luks_uuid != d.luks_uuid) {
        backup::forget_key(l, &o.luks_uuid);
    }
    let mut c = old.clone().filter(|c| c.uuid == d.uuid).unwrap_or_default();
    c.uuid = d.uuid.clone();
    c.label = d.name();
    c.fstype = d.fstype.clone();
    c.skip = old.map(|c| c.skip).unwrap_or_default();
    c.luks_uuid = d.luks_uuid.clone();
    backup::save(l, &c)?;
    println!("\nBackups go to {} from now on: about once a day while it is plugged in, into the folder \"{}\". Nothing else on the drive is touched.", c.name(), backup::FOLDER);
    if !c.luks_uuid.is_empty() && !backup::has_key(l, &c.luks_uuid) && can_ask() {
        offer_remember(l, &c, password.as_deref());
    }
    if !d.locked {
        println!("This drive has no lock of its own, so anyone holding it can read the copy. Keep it somewhere safe.");
    }
    if !backup::posix(&d.fstype) {
        println!("It is formatted for sharing with other systems ({}): the files are copied, but not who may open them{}.", d.fstype, if d.fstype == "vfat" { ", and files over 4 GB do not fit" } else { "" });
    }
    if window::on() {
        println!("\nThe first backup copies everything and can take a while.");
        if yes_no("Make the first backup now?", "Back up now", "Later")? {
            return backup_now(l, true);
        }
    } else {
        println!("\nThe first backup copies everything and can take a while. Start it now with: discovery backup now");
    }
    Ok(0)
}

/// Offer to remember a locked drive's password on this computer, so backups
/// unlock it by themselves. `known`: the password, when it was just typed.
fn offer_remember(l: &Layout, c: &backup::Config, known: Option<&str>) {
    let yes = if window::on() {
        window::confirm(&format!("Remember the password on this computer? Then {} unlocks, backs up and locks again by itself whenever it is plugged in. (The key stays on this computer only.)", c.name()), "Remember it", "Ask me each time")
    } else {
        println!("\nRemember the password on this computer? Then {} unlocks, backs up and locks", c.name());
        println!("again by itself whenever it is plugged in. (The key stays on this computer only.)");
        !read_line("Remember it? [Y/n] ").to_lowercase().starts_with('n')
    };
    if !yes {
        println!("Fine: Back up now will ask for it each time.");
        return;
    }
    let typed;
    let p = match known {
        Some(p) => p,
        None => {
            typed = read_password(&format!("Password for {}: ", c.name()));
            &typed
        }
    };
    match backup::remember(l, &c.luks_uuid, p) {
        Ok(()) => println!("Remembered. Plug it in and it backs up and locks again by itself."),
        Err(e) => println!("It could not be remembered ({e}). Back up now will ask for it instead."),
    }
}

/// What is still to come back from the backup this computer was set up from
/// (bringback.rs). Run hourly and when a drive is plugged in; does nothing
/// unless the drive is there.
fn bring_back_auto(l: &Layout, plugged: bool) -> Result<u8> {
    use discovery_core::bringback::{self, End};
    if !util::is_root() {
        bail!("this is run by the system and needs administrator rights");
    }
    let _ = util::log_to(&l.logdir.join("discovery.log"));
    let Some(job) = bringback::pending(l) else { return Ok(0) };
    if deploy::booted_id().is_err() || bringback::busy(l) || backup::busy(l) {
        return Ok(0);
    }
    if plugged {
        // The desktop opens the drive itself first, as with a backup.
        let signed_in = std::fs::read_dir("/run/user").is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().parse::<u32>().is_ok_and(|u| (1000..60000).contains(&u))));
        std::thread::sleep(Duration::from_secs(if signed_in { 20 } else { 3 }));
    }
    if !bringback::plugged_in(&job.pick) || bringback::needs_password(l, &job.pick) {
        return Ok(0);
    }
    match bring_back(l, &job, &mut |_, _| ()) {
        Ok(End::Done(j)) => {
            let (title, body) = back_words(&j);
            tell_everyone("discovery-bring-back-note", false, "drive-removable-media", title, &body);
        }
        Ok(_) => {}
        // Tried again by itself; the person is told by 'discovery notify'.
        Err(e) => util::log(&format!("bring back: stopped: {e}")),
    }
    Ok(0)
}

fn bring_back(l: &Layout, job: &discovery_core::bringback::Job, say: &mut dyn FnMut(u64, u64)) -> Result<discovery_core::bringback::End> {
    use discovery_core::bringback;
    let Some((home, uid, gid)) = bringback::home_of(Path::new("/"), &job.user) else {
        // That account was removed since: nobody waits for the files.
        util::log(&format!("bring back: there is no account {} any more", job.user));
        bringback::finish(l, job.clone())?;
        return Ok(bringback::End::Later);
    };
    let to = bringback::To { home: &home, skel: Path::new("/etc/skel"), uid, gid, in_use: true };
    bringback::carry_on(l, &discovery_core::careful::system_drives(&l.esp), &to, &|| false, say)
}

fn back_words(j: &discovery_core::bringback::Job) -> (&'static str, String) {
    let left = j.left_words();
    let keep = "To keep backing up, open Ground Control \u{203a} Back up your files.";
    if j.lost {
        ("The backup is gone from the drive", format!("The rest of your files could not be brought back: the backup is no longer on {}.", j.drive_name()))
    } else if left.is_empty() {
        ("Your files are back", format!("Everything has been copied from {}. {keep}", j.drive_name()))
    } else if j.left.iter().any(|x| x.no_room) {
        ("Your files are back", format!("There was no room for {left}. The copy on {} stays there. {keep}", j.drive_name()))
    } else {
        ("Your files are back", format!("Some files in {left} were not copied. What is on {} stays there. {keep}", j.drive_name()))
    }
}

/// `discovery backup bring-back`: carry on now, with the drive's password if
/// it takes one.
fn bring_back_now(l: &Layout) -> Result<u8> {
    use discovery_core::bringback::{self, End};
    let Some(job) = bringback::pending(l) else {
        println!("No files are waiting to come back from a backup.");
        return Ok(0);
    };
    let name = job.drive_name();
    if !bringback::plugged_in(&job.pick) {
        bail!("some of your files are still on {name}. Plug it in, and they come back by themselves");
    }
    if bringback::needs_password(l, &job.pick) {
        for left in (0..3).rev() {
            match bringback::take_password(l, &job.pick, &read_password(&format!("{name} is locked. Its password: "))) {
                Ok(()) => break,
                Err(e) if left > 0 && e.to_string().contains("did not open") => println!("That password did not open it. Try again."),
                Err(e) => return Err(e),
            }
        }
    }
    hint!("Bringing the rest of your files back from {name}. You can keep using the computer.");
    let (mut last, mut told) = (101, 101);
    let end = bring_back(l, &job, &mut |n, of| {
        let p = (n.saturating_mul(100) / of.max(1)) as u32;
        if p / 10 != last / 10 {
            last = p;
            hint!("{p} %");
        }
        if window::on() && p != told {
            told = p;
            window::within(p as f64 / 100.0);
        }
    })?;
    match end {
        End::Done(j) => {
            let (title, body) = back_words(&j);
            window::result();
            flair::shine(&format!("\n{title}."));
            println!("{body}");
            Ok(0)
        }
        End::Unplugged => bail!("{name} was unplugged. Plug it in again and the rest comes back by itself"),
        End::Later => Ok(0),
    }
}

fn backup_now(l: &Layout, interactive: bool) -> Result<u8> {
    let Some(mut c) = backup::load(l) else {
        bail!("no backup drive is chosen yet. Choose one in Ground Control \u{203a} Back up your files, or with: discovery backup choose");
    };
    // First what is still to come back from that drive, then the backup.
    if interactive && discovery_core::bringback::waits_on(l, &c.uuid) {
        window::doing("bringing the rest of your files back first");
        let code = bring_back_now(l)?;
        if code != 0 || discovery_core::bringback::waits_on(l, &c.uuid) {
            return Ok(code);
        }
        println!();
    }
    let system = discovery_core::careful::system_drives(&l.esp);
    let mut password: Option<String> = None;
    if interactive && backup::needs_password(l, &c) {
        for left in (0..3).rev() {
            let p = read_password(&format!("{} is locked. Its password: ", c.name()));
            match backup::check(&c.luks_uuid, &backup::Secret::Password(&p)) {
                Ok(()) => {
                    password = Some(p);
                    break;
                }
                Err(e) if left > 0 && e.to_string().contains("did not open") => println!("That password did not open it. Try again."),
                Err(e) => return Err(e),
            }
        }
    }
    if interactive {
        window::doing(&format!("backing up your files to {}", c.name()));
        hint!("Backing up your files to {}. You can keep using the computer.\n", c.name());
    }
    // The first one can take hours, with nobody at the computer: it used to
    // fall asleep halfway. (One that runs by itself never holds off sleep.)
    let awake = interactive.then(|| util::KeepAwake::new("DiscoveryOS", "Backing up your files"));
    let ended = backup::run(l, &mut c, &system, interactive, password.as_deref());
    drop(awake);
    match ended {
        Ok(o) => {
            util::log(&format!("backup: finished to {} ({})", c.name(), o.folder));
            // A later failure is news again (5.52).
            let _ = std::fs::remove_file(l.run.join("backup-failure-noted"));
            if interactive {
                window::result();
                flair::shine(&format!("\nDone. The copy is on the drive in: {}", o.folder));
                if !o.note.is_empty() {
                    println!("{}", o.note);
                }
                if o.unplug_ok {
                    println!("{}The drive can be unplugged.", if password.is_some() || backup::has_key(l, &c.luks_uuid) { "It is locked again. " } else { "" });
                }
                if !c.luks_uuid.is_empty() && !backup::has_key(l, &c.luks_uuid) && can_ask() {
                    offer_remember(l, &c, password.as_deref());
                }
            } else {
                let mut body = format!("Your files were copied to {}.", c.name());
                if o.unplug_ok {
                    body.push_str(if c.luks_uuid.is_empty() { " It can be unplugged." } else { " It is locked again and can be unplugged." });
                }
                if !o.note.is_empty() {
                    body.push(' ');
                    body.push_str(&o.note);
                }
                tell_everyone("discovery-backup-note", false, "drive-removable-media", "Backup finished", &body);
            }
            Ok(0)
        }
        Err(e) => {
            util::log(&format!("backup: failed: {e}"));
            if interactive {
                return Err(e);
            }
            // Say it once per start, not every hour.
            let marker = l.run.join("backup-failure-noted");
            if !marker.exists() {
                tell_everyone("discovery-backup-note", false, "drive-removable-media", "The backup did not work", &format!("{e}. It is tried again by itself. Ground Control \u{203a} Back up your files shows more."));
                let _ = std::fs::write(&marker, b"");
            }
            Ok(1)
        }
    }
}

/// `discovery backup folders [add F | remove F | everything | default]`.
fn backup_folders(rest: &[String]) -> Result<u8> {
    if util::is_root() && std::env::var_os("SUDO_USER").is_some() {
        bail!("run this without sudo: it changes your own choice");
    }
    let h = home_dir()?;
    // Ground Control changes the same file: one after the other.
    let _turn = if rest.is_empty() { None } else { Some(discovery_core::localai_mend::turn(&backup::Choice::file(&h).with_extension("lock"))?) };
    let mut c = backup::Choice::for_home(&h);
    let cwd = std::env::current_dir().unwrap_or_else(|_| h.clone());
    let named = |p: &str| -> Result<String> {
        let abs = discovery_core::careful::tidy(p, &cwd);
        let rel = Path::new(&abs).strip_prefix(&h).map(|r| r.to_string_lossy().to_string()).unwrap_or_else(|_| p.to_string());
        backup::clean_folder(&rel).ok_or_else(|| format!("'{p}' is not a folder in your home folder").into())
    };
    match rest.first().map(|s| s.as_str()) {
        None => {
            println!("Copied to the backup drive: {}.", c.words());
            println!("Other drives are never copied, even when a link to one is in your home folder.\n");
            println!("  discovery backup folders add FOLDER     Add a folder (Videos, Projects/site, ~/Notes)");
            println!("  discovery backup folders remove FOLDER  Take one out");
            println!("  discovery backup folders everything     Your whole home folder (caches left out)");
            println!("  discovery backup folders default        Documents, Pictures and Music");
            return Ok(0);
        }
        Some("add") | Some("remove") if rest.len() < 2 => bail!("name a folder, for example: discovery backup folders add Videos"),
        // Everything is copied: naming one folder must not quietly leave the
        // rest out of the next backup.
        Some("add") if c.everything => {
            for p in &rest[1..] {
                named(p)?;
            }
            println!("Your whole home folder is copied already, so nothing was changed.");
            println!("To copy only some folders instead: discovery backup folders default, then add the others.");
            return Ok(0);
        }
        Some("remove") if c.everything => {
            named(&rest[1])?;
            bail!("your whole home folder is copied, so nothing was changed. To leave a folder out of it: discovery backup skip {}", shell_word(&rest[1]));
        }
        Some("add") => {
            for p in &rest[1..] {
                let f = named(p)?;
                if !c.folders.contains(&f) {
                    c.folders.push(f);
                }
            }
            c.everything = false;
        }
        Some("remove") => {
            for p in &rest[1..] {
                let f = named(p)?;
                c.folders.retain(|x| x != &f);
            }
            c.everything = false;
        }
        Some("everything") => c.everything = true,
        Some("default") => c = backup::Choice::default(),
        Some(o) => bail!("'{o}' is not a folders option. Try: discovery backup folders"),
    }
    c.save(&h)?;
    println!("From the next backup on: {}.", c.words());
    Ok(0)
}

/// `discovery backup`: a copy of your files on a USB or second drive.
fn backup_cmd(l: &Layout, args: &[String], rest: &[String]) -> Result<u8> {
    match rest.first().map(|s| s.as_str()) {
        None | Some("status") => {
            backup_status(l);
            Ok(0)
        }
        // Run hourly and when a drive is plugged in. Reads and copies only;
        // no system files are unlocked for it.
        Some("--auto") => {
            if !util::is_root() {
                bail!("this is run by the system and needs administrator rights");
            }
            let _ = util::log_to(&l.logdir.join("discovery.log"));
            if deploy::booted_id().is_err() {
                return Ok(0);
            }
            let Some(c) = backup::load(l) else { return Ok(0) };
            // Not due yet (most of the day), or the backup drive is not here:
            // leave. Before 5.52 every hourly look and every drive plugged in
            // waited 20 seconds first.
            if !backup::due(&c, util::now_unix()) {
                return Ok(0);
            }
            let plugged = rest.iter().any(|a| a == "--plugged");
            if !backup::plugged_in(&c) {
                // The parts of one drive show up a moment apart, and this may
                // have been started for the first of them: one more look.
                if plugged {
                    std::thread::sleep(Duration::from_secs(3));
                }
                if !backup::plugged_in(&c) {
                    return Ok(0);
                }
            }
            if plugged {
                // Give the desktop a moment to open the drive itself first.
                std::thread::sleep(Duration::from_secs(20));
            }
            if !backup::plugged_in(&c) {
                return Ok(0);
            }
            // The files of this computer come back from that drive first.
            if discovery_core::bringback::waits_on(l, &c.uuid) {
                return Ok(0);
            }
            // Back up now is already copying (it may take hours the first
            // time): leave it to finish. Before 5.52 this look tried too, was
            // turned away and said "The backup did not work".
            if backup::busy(l) {
                return Ok(0);
            }
            if backup::needs_password(l, &c) {
                // Say it once per plug-in, not every hour: the note file
                // holds which plug-in it was said for. (Before 5.52 the hourly
                // look counted as a plug-in, so the note came back every hour
                // for as long as the locked drive stayed in.)
                let marker = l.run.join("backup-locked-noted");
                let mark = backup::plug_mark(&c.luks_uuid);
                if util::read_opt(&marker).map(|m| m.trim() != mark).unwrap_or(true) {
                    tell_everyone("discovery-backup-note", false, "drive-removable-media", "Backup drive is locked", &format!("{} is plugged in but locked, so no backup was made. Ground Control \u{203a} Back up your files \u{203a} Back up now asks for its password (and can remember it).", c.name()));
                    // No mark (the drive could not be read): nothing is
                    // written, or an empty note would match every time.
                    if !mark.is_empty() {
                        let _ = std::fs::create_dir_all(&l.run);
                        let _ = std::fs::write(&marker, &mark);
                    }
                }
                return Ok(0);
            }
            backup_now(l, false)
        }
        Some("bring-back") => match rest.get(1).map(|s| s.as_str()) {
            Some("--auto") => bring_back_auto(l, rest.iter().any(|a| a == "--plugged")),
            _ => as_root(args, || bring_back_now(l)),
        },
        Some("choose") | Some("to") => as_root(args, || backup_choose(l, rest.get(1).map(|s| s.as_str()))),
        Some("now") => {
            // Ctrl-C stops the copy. This one waits for the one with
            // administrator rights, which unmounts and locks the drive first.
            let _stay = (!util::is_root()).then(util::Unstopped::hold);
            as_root(args, || backup_now(l, true))
        }
        Some("off") => as_root(args, || {
            window::doing("turning backups off");
            match backup::load(l) {
                Some(c) => {
                    if !c.luks_uuid.is_empty() {
                        backup::forget_key(l, &c.luks_uuid);
                    }
                    backup::forget(l);
                    println!("Backups to {} are off. The copies already on the drive stay there.", c.name());
                }
                None => println!("No backup drive was chosen. Nothing changed."),
            }
            Ok(0)
        }),
        // Each account's own choice, in its own settings: no password (5.67).
        Some("folders") => backup_folders(&rest[1..]),
        Some("forget-password") => as_root(args, || {
            match backup::load(l).filter(|c| !c.luks_uuid.is_empty()) {
                Some(c) if backup::forget_key(l, &c.luks_uuid) => println!("Forgotten. Back up now asks for the password of {} each time.", c.name()),
                _ => println!("No drive password is remembered on this computer. Nothing changed."),
            }
            Ok(0)
        }),
        Some("remember-password") => as_root(args, || {
            let Some(c) = backup::load(l).filter(|c| !c.luks_uuid.is_empty()) else {
                bail!("the backup drive has no lock of its own, so there is no password to remember");
            };
            if !backup::plugged_in(&c) {
                bail!("plug {} in first", c.name());
            }
            offer_remember(l, &c, None);
            Ok(0)
        }),
        Some(w @ ("skip" | "unskip")) => {
            // Worked out before sudo changes anything about where we are.
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
            let entries: Vec<String> = rest[1..].iter().filter_map(|p| backup::skip_entry(p, &cwd)).collect();
            if entries.is_empty() {
                bail!("name a folder in your home to leave out, for example: discovery backup skip ~/Videos/raw");
            }
            let w = w.to_string();
            as_root(args, || {
                let Some(mut c) = backup::load(l) else {
                    bail!("no backup drive is chosen yet. Try: discovery backup choose");
                };
                for e in &entries {
                    c.skip.retain(|s| s != e);
                    if w == "skip" {
                        c.skip.push(e.clone());
                    }
                    println!("/home/{e} is {} from now on.", if w == "skip" { "left out of backups" } else { "backed up again" });
                }
                backup::save(l, &c)?;
                Ok(0)
            })
        }
        Some(other) => bail!("'{other}' is not a backup option. Try: discovery backup"),
    }
}

// ------------------------------------------------------------------ drive health

/// Run daily by discovery-scrub.timer: once a month, on mains power, read
/// everything on the drive and compare it with its checksums.
fn scrub_cmd(l: &Layout, rest: &[String]) -> Result<u8> {
    if !util::is_root() {
        let mut a = vec!["scrub".to_string()];
        a.extend(rest.iter().cloned());
        return as_root(&a, || scrub_cmd(l, rest));
    }
    let _ = util::log_to(&l.logdir.join("discovery.log"));
    if deploy::booted_id().is_err() {
        return Ok(0);
    }
    if rest.first().map(|s| s.as_str()) == Some("--if-due") {
        if !drivehealth::scrub_due(drivehealth::last_scrub(l).as_ref(), util::now_unix()) || policy::on_battery() {
            return Ok(0);
        }
    } else {
        println!("Reading everything on the drive and checking it. This can take a while; the computer stays usable.");
    }
    // The charger pulled out in the middle: the rest waits for the next day
    // (it carries on from there), instead of hours of reading on battery.
    let by_itself = rest.first().map(|s| s.as_str()) == Some("--if-due");
    let _watch = by_itself.then(|| policy::when_unplugged(|| drivehealth::scrub_stop("/")));
    let s = drivehealth::scrub(l, "/")?;
    util::log(&format!("scrub: finished={} corrected={} uncorrectable={}", s.finished, s.corrected, s.uncorrectable));
    if s.uncorrectable > 0 || s.reported_uncorrectable {
        tell_everyone(
            "discovery-drive-note",
            true,
            "drive-harddisk",
            "Damaged files were found on the drive",
            "Ground Control \u{203a} health check says what to do. Copy what matters to another drive soon.",
        );
    }
    if let Some(c) = drivehealth::scrub_check(&s) {
        println!("{}", c.title);
        if !c.detail.is_empty() && c.level != Level::Good {
            println!("{}", c.detail);
        }
    }
    Ok(0)
}

/// Asked by the terminal (the functions in /usr/share/discovery/bashrc)
/// before dd, mkfs, rm -r and the like run: 0 lets the command run, 1 stops
/// it and says why. Any doubt lets it run. It never runs anything itself.
fn careful_cmd(l: &Layout, rest: &[String]) -> Result<u8> {
    use discovery_core::careful;
    let argv: &[String] = if rest.first().map(|s| s.as_str()) == Some("--") { &rest[1..] } else { rest };
    if argv.is_empty() || deploy::booted_id().is_err() {
        return Ok(0);
    }
    let drives = careful::system_drives(&l.esp);
    let home = std::env::var("HOME").unwrap_or_default();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let entries: Vec<String> = if home.is_empty() {
        Vec::new()
    } else {
        std::fs::read_dir(&home).map(|d| d.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| !n.starts_with('.')).collect()).unwrap_or_default()
    };
    let real = |d: &str| std::fs::canonicalize(d).ok().map(|p| p.to_string_lossy().to_string());
    let scene = careful::Scene { drives: &drives, home: &home, cwd: &cwd, home_entries: &entries, real_dev: &real };
    match careful::verdict(argv, &scene) {
        None => Ok(0),
        Some(why) => {
            eprintln!("\x1b[1mDiscoveryOS stopped this before it ran.\x1b[0m");
            eprintln!("  {why}.");
            if argv.iter().any(|w| w.is_empty() || w.contains(char::is_whitespace)) {
                eprintln!("If that is what you mean, type the line again with the word 'really' in front.");
            } else {
                eprintln!("If that is what you mean, put the word 'really' in front of the whole line:");
                eprintln!("  really {}", argv.join(" "));
            }
            Ok(1)
        }
    }
}

/// `discovery undo settings`: put settings in /etc back as they were at an
/// earlier start. Works when sudo itself is what broke (asks through the
/// desktop's own administrator prompt instead).
fn settings_undo(l: &Layout, args: &[String], rest: &[String]) -> Result<u8> {
    if !util::is_root() && !window::on() {
        let said = util::run(&["sudo", "-n", "true"]).map(|o| format!("{}{}", o.out, o.err)).unwrap_or_default();
        if settings::sudo_is_broken(&said) && util::have("pkexec") {
            println!("sudo's own settings are broken, so the desktop's administrator prompt is used instead.\n");
            let exe = std::env::current_exe()?;
            let mut argv: Vec<&str> = vec!["pkexec", util::path_str(&exe)];
            argv.extend(args.iter().map(|s| s.as_str()));
            return Ok(child_code(util::run_tty(&argv, &[])?));
        }
    }
    as_root(args, || settings_undo_root(l, rest))
}

fn settings_undo_root(l: &Layout, rest: &[String]) -> Result<u8> {
    let booted = deploy::booted_id()?;
    let (mut list_only, mut yes, mut nth, mut version, mut only): (bool, bool, Option<usize>, Option<String>, Vec<String>) = (false, false, None, None, Vec::new());
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--list" => list_only = true,
            "--yes" | "-y" => yes = true,
            "--version" => version = Some(it.next().ok_or("--version needs the name of a system version (the one in brackets in 'discovery')")?.clone()),
            "-h" | "--help" => {
                println!("discovery undo settings            Compare the settings (/etc) with the last good start and put differences back");
                println!("discovery undo settings --list     The earlier starts that can be gone back to");
                println!("discovery undo settings 2          Use the second one on that list");
                println!("discovery undo settings FILE…      Put back only these, for example: discovery undo settings fstab sudoers");
                println!("discovery undo settings --version NAME   Repair the settings of another system version (one that no longer starts)");
                return Ok(0);
            }
            n if n.parse::<usize>().is_ok() => nth = n.parse().ok(),
            f => only.push(f.trim_start_matches("/etc/").trim_start_matches('/').trim_end_matches('/').to_string()),
        }
    }
    window::doing("comparing your settings with the last good start");
    // The settings of the running version, or of another one on this drive.
    let ver = version.clone().unwrap_or_else(|| booted.clone());
    let live: PathBuf = if ver == booted {
        PathBuf::from("/etc")
    } else {
        deploy::ensure_top(l)?;
        let p = l.version_root(&ver).join("etc");
        if !deploy::valid_id(&ver) || !p.is_dir() {
            bail!("there is no system version called '{ver}'. 'discovery' lists them, with the names in brackets");
        }
        p
    };
    let copies = settings::list(l, &ver);
    if copies.is_empty() {
        println!("No earlier settings are kept yet. A copy of each start is offered once the computer has been running well for about ten minutes.");
        return Ok(0);
    }
    let diffs: Vec<Vec<settings::Change>> = copies.iter().map(|c| settings::changes(&c.etc(), &live)).collect();
    if list_only {
        println!("Settings (/etc) kept from earlier starts, newest first:\n");
        for (n, c) in copies.iter().enumerate() {
            let d = diffs[n].len();
            println!("  {:>2}. {:<52} {}", n + 1, c.label(), match d {
                0 => "same as now".to_string(),
                1 => "1 differs from now".to_string(),
                _ => format!("{d} differ from now"),
            });
        }
        println!("\n'discovery undo settings' compares with the newest start that differs; 'discovery undo settings 2' with number 2.");
        return Ok(0);
    }
    let pick = match nth {
        Some(n) if n >= 1 && n <= copies.len() => n - 1,
        Some(n) => bail!("there is no number {n}. Try: discovery undo settings --list"),
        // By default an earlier start, never the copy an earlier undo left
        // behind (or two undos in a row would cancel each other out).
        None => match (0..copies.len()).find(|n| copies[*n].why.is_empty() && !diffs[*n].is_empty()) {
            Some(n) => n,
            None => {
                println!("The settings are the same as at the last good start. Nothing to put back.");
                if !window::on() && copies.iter().any(|c| !c.why.is_empty()) {
                    println!("To take back an earlier undo instead: discovery undo settings --list");
                }
                return Ok(0);
            }
        },
    };
    let (copy, mut found) = (&copies[pick], diffs[pick].clone());
    if !only.is_empty() {
        // A folder name stands for everything in it.
        found.retain(|c| only.iter().any(|o| &c.rel == o || c.rel.starts_with(&format!("{o}/"))));
    }
    if found.is_empty() {
        println!("Nothing differs from {}.", copy.label());
        return Ok(0);
    }
    if !window::on() {
        println!("Settings now, compared with {}:\n", copy.label());
        for (n, c) in found.iter().enumerate() {
            println!("  {:>3}. {}  /etc/{}", n + 1, c.word(), c.rel);
        }
        println!("\n'changed' and 'removed' go back to how they were; 'new' was added since and is taken away.");
    }
    let chosen: Vec<String> = if yes {
        found.iter().map(|c| c.rel.clone()).collect()
    } else if window::on() {
        let names: Vec<String> = found.iter().map(|c| format!("/etc/{} ({})", c.rel, c.word())).collect();
        let text = format!("These settings differ from {}. Ticked ones go back: \u{201c}changed\u{201d} and \u{201c}removed\u{201d} to how they were, and \u{201c}new\u{201d} ones are taken away.", copy.label());
        match window::pick_many(&text, &names, "Put these back").filter(|v| !v.is_empty()) {
            Some(v) => v.into_iter().map(|n| found[n].rel.clone()).collect(),
            None => {
                println!("Nothing changed.");
                return Ok(0);
            }
        }
    } else {
        // Only a real Enter means "all of these": Ctrl-D, or no keyboard at
        // all (a script without --yes), leaves everything as it is.
        let Some(a) = read_answer("\nPress Enter to put all of these back, type numbers for only some (for example: 1 3), or q to leave everything as it is: ") else {
            println!("\nNothing changed.");
            return Ok(0);
        };
        let a = a.trim();
        if a.eq_ignore_ascii_case("q") || a.eq_ignore_ascii_case("n") || a.eq_ignore_ascii_case("no") {
            println!("Nothing changed.");
            return Ok(0);
        }
        if a.is_empty() || a.eq_ignore_ascii_case("y") || a.eq_ignore_ascii_case("yes") || a.eq_ignore_ascii_case("all") {
            found.iter().map(|c| c.rel.clone()).collect()
        } else {
            let mut v = Vec::new();
            for w in a.split(|c: char| c == ' ' || c == ',').filter(|w| !w.is_empty()) {
                match w.parse::<usize>() {
                    Ok(n) if n >= 1 && n <= found.len() => v.push(found[n - 1].rel.clone()),
                    _ => bail!("'{w}' is not a number on the list. Nothing changed"),
                }
            }
            v
        }
    };
    window::doing("putting the settings back");
    let (done, failed) = settings::put_back(l, &ver, copy, &live, Some(&chosen))?;
    println!();
    for c in &done {
        println!("  put back  /etc/{}", c.rel);
    }
    for (c, e) in &failed {
        println!("  \x1b[31mnot done\x1b[0m  /etc/{}: {e}", c.rel);
    }
    util::log(&format!("undo settings: put back {} of {} (version {ver}, copy from {})", done.len(), done.len() + failed.len(), copy.time));
    if !failed.is_empty() && window::on() {
        let which: Vec<String> = failed.iter().map(|(c, e)| format!("/etc/{} ({e})", c.rel)).collect();
        bail!("{} of {} settings could not be put back: {}. The others were.", failed.len(), done.len() + failed.len(), which.join(", "));
    }
    window::result();
    println!("\n{} put back. The settings as they were just now are kept too{}.", done.len(), if window::on() { "" } else { " ('discovery undo settings --list')" });
    if ver == booted {
        println!("Some settings are only read when the computer starts, so restart to be sure they are in use.");
    } else {
        println!("That system version uses them the next time it starts.");
    }
    Ok(if failed.is_empty() { 0 } else { 1 })
}

fn pin_cmd(l: &Layout, rest: &[String]) -> Result<u8> {
    let _lock = Lock::take_wait(&l.lock_file(), WAIT)?;
    let booted = deploy::booted_id()?;
    let label = rest.join(" ");
    if label.starts_with('-') {
        bail!("a name can't start with '-', so nothing was done. Try: discovery pin NAME");
    }
    deploy::pin(l, &booted, "manual", label.trim())?;
    println!("The version running now ({}) is kept until you unpin it.", deploy::id_when(&booted));
    println!("'discovery' lists it; 'discovery unpin' releases it.");
    Ok(0)
}

fn unpin_cmd(l: &Layout, rest: &[String]) -> Result<u8> {
    let _lock = Lock::take_wait(&l.lock_file(), WAIT)?;
    deploy::ensure_top(l)?;
    let st = State::load(l);
    let Some(which) = rest.first() else {
        if st.pins.is_empty() {
            println!("No versions are pinned.");
            return Ok(0);
        }
        println!("Pinned versions:\n");
        for (n, p) in st.pins.iter().enumerate() {
            println!("  {:>2}. {:<22} {}", n + 1, p.title(), deploy::id_when(&p.id));
        }
        println!("\nTo release one: discovery unpin NUMBER. It is then cleaned up like any other old version.");
        println!("The Original is the system as installed; it is worth keeping.");
        return Ok(0);
    };
    let n: usize = which.parse().map_err(|_| format!("'{which}' is not a number. 'discovery unpin' lists them."))?;
    let Some(p) = st.pins.get(n.wrapping_sub(1)) else { bail!("there are only {} pinned versions", st.pins.len()) };
    let p = deploy::unpin(l, &p.id.clone())?;
    println!("{} ({}) is no longer kept for good.", p.title(), deploy::id_when(&p.id));
    Ok(0)
}

/// Packages installed on purpose, as the package manager records them.
fn explicit_packages() -> Result<Vec<String>> {
    let text = match std::env::var_os("DISCOVERY_EXPLICIT") {
        Some(f) => std::fs::read_to_string(f)?,
        None => util::run_ok(&["pacman", "-Qqe"])?,
    };
    Ok(text.split_whitespace().map(|s| s.to_string()).collect())
}

/// What was added on top of the system as installed. None when this
/// computer has no record of what it started with.
fn added_packages(l: &Layout) -> Result<Option<Vec<String>>> {
    let Some(base) = util::read_opt(&l.state.join("base-packages")) else { return Ok(None) };
    let base: std::collections::HashSet<&str> = base.split_whitespace().collect();
    Ok(Some(explicit_packages()?.into_iter().filter(|p| !base.contains(p.as_str())).collect()))
}

/// A name from a setup list that may be handed to the package manager. One
/// that starts with a hyphen is not a package but an option for it
/// ("--noconfirm", "-dd"), which a list from somewhere else must not carry.
fn package_name_ok(name: &str) -> bool {
    !name.starts_with('-') && name.chars().all(|ch| ch.is_ascii_alphanumeric() || "-_.+@".contains(ch))
}

fn installed_app_ids() -> Vec<String> {
    util::run(&["flatpak", "list", "--system", "--app", "--columns=application"])
        .map(|o| o.out.split_whitespace().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

fn added(l: &Layout, rest: &[String]) -> Result<u8> {
    let c = Catalog::load();
    match (rest.first().map(|s| s.as_str()), rest.get(1)) {
        (Some("--use"), Some(file)) => {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{file} could not be read: {e}"))?;
            let mut app_ids = Vec::new();
            let mut packages: Vec<String> = Vec::new();
            for line in text.lines() {
                if let Some(code) = line.strip_prefix("apps:") {
                    app_ids = c.read_setup_code(code.trim()).ok_or("the apps code in that file is not valid")?;
                } else if let Some(list) = line.strip_prefix("packages:") {
                    packages = list.split_whitespace().map(|s| s.to_string()).collect();
                }
            }
            if !packages.iter().all(|p| package_name_ok(p)) {
                bail!("that file has a package name that does not look like one; nothing was changed");
            }
            if !app_ids.is_empty() {
                setup::edit_queue(l, |q| {
                    if q.user.is_empty() {
                        q.user = calling_user().unwrap_or_default();
                    }
                    let mut add = c.queue(&q.user, &app_ids, &[]);
                    add.jobs.retain(|j| !j.id.starts_with("always/"));
                    q.merge(add);
                    Ok(())
                })?;
                start_setup();
                println!("{} apps were added to the download list ('discovery apps' shows progress).", app_ids.len());
            }
            if !packages.is_empty() {
                println!("Installing {} packages", packages.len());
                let mut argv = vec!["pacman", "-S", "--needed"];
                argv.extend(packages.iter().map(|s| s.as_str()));
                let code = discovery_core::pkg::run_tty(&argv)?;
                if code != 0 {
                    bail!("the package manager did not finish (it returned {code})");
                }
            }
            Ok(0)
        }
        (Some("--export"), Some(file)) => {
            let mut packages = added_packages(l)?.ok_or("this computer has no record of what it started with, so the list cannot be made")?;
            let lines = |argv: &[&str]| -> Vec<String> { util::run(argv).map(|o| o.out.split_whitespace().map(|s| s.to_string()).collect()).unwrap_or_default() };
            // Apps that install as packages (Solaar, the Keyboard Configurator)
            // travel in the apps code like the rest, so they are set up fully.
            let apps = c.apps_present(&installed_app_ids(), &lines(&["pacman", "-Qq"]));
            // Packages built on this computer (from the AUR) are not in the
            // package list another computer installs from, and one such name
            // makes the package manager refuse the whole list there.
            let built_here = lines(&["pacman", "-Qqm"]);
            packages.retain(|p| !built_here.contains(p));
            let text = format!(
                "# DiscoveryOS setup list. Use it on another computer with: discovery added --use THIS-FILE\napps: {}\npackages: {}\n",
                c.setup_code(&apps),
                packages.join(" ")
            );
            std::fs::write(file, text).map_err(|e| format!("{file} could not be written: {e}"))?;
            if let (Ok(uid), Ok(gid)) = (std::env::var("SUDO_UID"), std::env::var("SUDO_GID")) {
                let _ = util::run(&["chown", &format!("{uid}:{gid}"), file]);
            }
            println!("Saved to {file}.");
            Ok(0)
        }
        (None, _) => {
            match added_packages(l)? {
                None => println!("This computer has no record of what it started with."),
                Some(p) if p.is_empty() => println!("Nothing has been added with pacman since DiscoveryOS was installed."),
                Some(p) => {
                    println!("Added with pacman since DiscoveryOS was installed ({}):\n", p.len());
                    for name in &p {
                        println!("  {name}");
                    }
                    println!("\n'discovery reset' prepares a system without these. Apps from the app store are separate and stay.");
                }
            }
            Ok(0)
        }
        _ => bail!("try: discovery added, discovery added --export FILE, or discovery added --use FILE"),
    }
}

fn reset(l: &Layout) -> Result<u8> {
    let _lock = Lock::take_wait(&l.lock_file(), WAIT)?;
    let packages = added_packages(l)?.ok_or("this computer has no record of what it started with, so it cannot be reset this way")?;
    hint!("DiscoveryOS reset\n");
    println!("This prepares a new system version without the {} packages added since installation,", packages.len());
    println!("including their settings. Your home folder and app-store apps are not touched, and the");
    println!("system as it is now stays {}.\n", if window::on() { "on this computer to go back to" } else { "available with 'discovery back'" });
    if window::on() {
        if !window::confirm("Prepare the system as it was installed?", "Reset", "Leave it as it is") {
            println!("Nothing was changed.");
            return Ok(0);
        }
    } else if std::env::var_os("DISCOVERY_YES").is_none() {
        print!("Type reset and press Enter to go ahead: ");
        use std::io::Write;
        std::io::stdout().flush()?;
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        if line.trim() != "reset" {
            println!("Nothing was changed.");
            return Ok(0);
        }
    }
    let mut say = prepare_say(!packages.is_empty());
    deploy::stage_reset(l, packages, &mut say)?;
    window::result();
    println!("\nReady. Restart the computer to start using it. Until then nothing has changed.");
    Ok(0)
}

// ------------------------------------------------------------------ switches

fn unit_is(question: &str, unit: &str, answer: &str) -> bool {
    util::run(&["systemctl", question, unit]).map(|o| o.out.trim() == answer).unwrap_or(false)
}

/// A setting that is simply on or off.
fn switch(args: &[String], rest: &[String], name: &str, set: impl FnOnce(bool) -> Result<()>, get: impl FnOnce() -> Option<bool>) -> Result<u8> {
    let on = match rest.first().map(|s| s.as_str()) {
        None => {
            match get() {
                Some(true) => println!("{name}: on"),
                Some(false) => println!("{name}: off"),
                None => println!("{name}: not available on this computer"),
            }
            return Ok(0);
        }
        Some("on") => true,
        Some("off") => false,
        Some(other) => bail!("'{other}' is neither on nor off"),
    };
    as_root(args, || {
        set(on)?;
        println!("{name}: {}", if on { "on" } else { "off" });
        Ok(0)
    })
}

fn charge_limits() -> Option<discovery_core::charge::Limits> {
    discovery_core::charge::Charging::here().get()
}

/// The same for somebody who may not speak to the battery's chip: through the
/// service COSMIC's battery menu asks. It says "yy 70 80".
fn charge_limits_asked() -> Option<discovery_core::charge::Limits> {
    // Not through util::run: a computer without a limit says so, and that is no failure to tell anybody about.
    let o = std::process::Command::new("busctl")
        .args(["--system", "--timeout=5", "call", "com.system76.PowerDaemon", "/com/system76/PowerDaemon", "com.system76.PowerDaemon", "GetChargeThresholds"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let out = String::from_utf8_lossy(&o.stdout);
    let mut n = out.split_whitespace().filter_map(|w| w.parse::<u8>().ok());
    Some((n.next()?, n.next()?))
}

fn set_scheduler(on: bool) -> Result<()> {
    if !Path::new("/usr/lib/systemd/system/scx_loader.service").exists() {
        bail!("the scheduler is not installed on this computer");
    }
    util::run_ok(&["systemctl", if on { "enable" } else { "disable" }, "--now", "scx_loader.service"]).map(|_| ())
}

/// The health check's line about Power Saver on battery. Off is how a game
/// handheld comes (5.32), so there it is nothing to look at. Ground Control
/// has no switch for it, so the note brings the button.
fn power_saver_check(on: bool, handheld: bool) -> Check {
    if on {
        Check::good("Power Saver switches on by itself on battery")
    } else if handheld {
        Check::good("Power Saver on battery is off, as it comes on a game handheld")
    } else {
        Check::note("Power Saver on battery is off", "Turning it back on makes the battery last longer.").with_fix("power-saver")
    }
}

fn set_power_saver(on: bool) -> Result<()> {
    policy::set_power_saver_auto(Path::new("/"), on)?;
    if on {
        // Takes effect now if the computer is already on battery.
        let _ = util::run(&["systemctl", "--no-block", "start", "discovery-power.service"]);
    }
    Ok(())
}

// ------------------------------------------------------------------ power report (build 5.12)

fn sys(path: &Path, name: &str) -> Option<String> {
    util::read_opt(&path.join(name)).map(|s| s.trim().to_string())
}

/// CPU time (user + system, in clock ticks) of every process, by pid.
fn cpu_ticks() -> Vec<(u32, u64)> {
    let Ok(rd) = std::fs::read_dir("/proc") else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
            // The name is in brackets and may hold spaces: count fields after the last ')'.
            let f: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
            Some((pid, f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?))
        })
        .collect()
}

/// A program's name as a person would know it.
fn friendly_name(pid: u32) -> String {
    let comm = util::read_opt(Path::new(&format!("/proc/{pid}/comm"))).unwrap_or_default().trim().to_string();
    let cmd = util::read_opt(Path::new(&format!("/proc/{pid}/cmdline"))).unwrap_or_default();
    let browser = if cmd.contains("zen") { "Zen" } else if cmd.contains("firefox") { "Firefox" } else { "the browser" };
    match comm.as_str() {
        "Isolated Web Co" | "Web Content" => format!("a tab in {browser}"),
        "WebExtensions" => format!("extensions in {browser}"),
        "RDD Process" | "Utility Process" => format!("video or sound in {browser}"),
        "" => format!("process {pid}"),
        _ => comm,
    }
}

/// One line about the last sleep, from the key=value record the sleep hook writes.
fn sleep_words(t: &str) -> Option<String> {
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')?.trim().parse::<i64>().ok());
    let secs = get("seconds").filter(|s| *s >= 60)?;
    let (h, m) = (secs / 3600, secs % 3600 / 60);
    let mut line = format!("Last sleep: {}", if h > 0 { format!("{h}h {m:02}m") } else { format!("{m} min") });
    if let Some(deep) = get("deep_us") {
        let pct = (deep as f64 / 1e6 / secs as f64 * 100.0).clamp(0.0, 100.0);
        line += &format!(", {pct:.0}% of it in the deepest power state");
        if pct < 50.0 {
            line += &format!(" (low: something kept the computer partly awake; a USB device or a busy app is the usual cause)");
        }
    }
    if let Some(reason) = t.lines().find_map(|l| l.strip_prefix("battery=")) {
        line += match reason {
            "changed" => ", the batteries changed, so usage couldn't be measured",
            "charging" => ", the battery was charging, so usage couldn't be measured",
            _ => ", battery readings unavailable",
        };
    } else if let Some(uwh) = get("used_uwh").filter(|u| *u >= 0) {
        line += &format!(", {:.1} Wh used ({:.2} W)", uwh as f64 / 1e6, uwh as f64 / 1e6 / (secs as f64 / 3600.0));
    }
    Some(line)
}

fn power_report() -> Result<u8> {
    use std::collections::HashMap;
    let before: HashMap<u32, u64> = cpu_ticks().into_iter().collect();
    let started = std::time::Instant::now();
    println!("DiscoveryOS power check (watching for 3 seconds)\n");

    // Battery and charger.
    let bat = policy::batteries_at(Path::new("/sys/class/power_supply"));
    let on_battery = policy::on_battery();
    match &bat {
        Some(b) => {
            let pct = b.percent.map(|p| p.to_string()).unwrap_or_else(|| "?".into());
            if on_battery {
                let mut line = format!("  On battery, {pct}%");
                if let Some(w) = b.watts.filter(|w| *w > 0.1) {
                    line += &format!(", using {w:.1} W");
                    if let Some(wh) = b.left {
                        let h = wh / w;
                        line += &format!(" (about {}h {:02}m left at this rate)", h as u64, ((h.fract()) * 60.0) as u64);
                    }
                }
                println!("{line}");
            } else {
                println!("  Plugged in, battery at {pct}%");
            }
        }
        None => println!("  No battery: this computer runs on mains power"),
    }

    // Power profile and the automatic switch.
    let profile = util::run(&["powerprofilesctl", "get"]).ok().filter(|o| o.code == 0).map(|o| o.out.trim().to_string());
    let profile_words = |p: &str| match p {
        "power-saver" => "Power Saver",
        "balanced" => "Balanced",
        "performance" => "Performance",
        _ => "unknown",
    };
    match profile.as_deref() {
        Some(p) => println!("  Power profile: {}", profile_words(p)),
        None => println!("  Power profile: not available (power-profiles-daemon is not running)"),
    }
    if bat.is_some() {
        println!(
            "  Power Saver on battery: {}",
            if policy::power_saver_auto(Path::new("/")) { "on (switches by itself when unplugged)" } else { "off (turn on with: discovery power-saver on)" }
        );
    }
    if let Some(ops) = util::read_opt(Path::new("/sys/kernel/sched_ext/root/ops")).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        println!("  CPU scheduler: {ops}");
    } else if on_battery && unit_is("is-enabled", "scx_loader.service", "enabled") {
        println!("  CPU scheduler: the kernel's own (LAVD wakes the processor more often, so it rests on battery)");
    }
    if let Some(l) = bat.as_ref().and_then(|_| charge_limits_asked()).filter(|l| l.1 < 100) {
        println!("  Charging stops at {}%", l.1);
    }

    // Screen.
    if let Ok(rd) = std::fs::read_dir("/sys/class/backlight") {
        if let Some(d) = rd.flatten().next().map(|e| e.path()) {
            let (b, m) = (sys(&d, "brightness").and_then(|v| v.parse::<f64>().ok()), sys(&d, "max_brightness").and_then(|v| v.parse::<f64>().ok()));
            if let (Some(b), Some(m)) = (b, m.filter(|m| *m > 0.0)) {
                let pct = (b / m * 100.0).round();
                println!("  Screen brightness: {pct}%{}", if on_battery && pct > 60.0 { "  (the screen is the biggest user of power: lowering it helps most)" } else { "" });
            }
        }
    }

    // Memory.
    if let Some(mi) = util::read_opt(Path::new("/proc/meminfo")) {
        let kb = |k: &str| mi.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<f64>().ok());
        if let (Some(t), Some(a)) = (kb("MemTotal:"), kb("MemAvailable:")) {
            let mut line = format!("  Memory: {:.1} of {:.1} GB in use", (t - a) / 1048576.0, t / 1048576.0);
            if let (Some(st), Some(sf)) = (kb("SwapTotal:"), kb("SwapFree:")) {
                if st - sf > 1024.0 {
                    line += &format!(", {:.1} GB more compressed in memory", (st - sf) / 1048576.0);
                }
            }
            println!("{line}");
        }
    }

    // Sound keeps the audio chip awake while anything is playing, even silence.
    let mut playing = false;
    if let Ok(cards) = std::fs::read_dir("/proc/asound") {
        for c in cards.flatten().filter(|c| c.file_name().to_string_lossy().starts_with("card")) {
            for pcm in std::fs::read_dir(c.path()).into_iter().flatten().flatten() {
                for sub in std::fs::read_dir(pcm.path()).into_iter().flatten().flatten() {
                    if sys(&sub.path(), "status").map(|s| s.contains("RUNNING")).unwrap_or(false) {
                        playing = true;
                    }
                }
            }
        }
    }
    if playing {
        println!("  Sound: something is playing or recording, so the sound chip stays awake");
    }
    let dma = util::run(&["journalctl", "-k", "-b", "-q", "-o", "cat", "--grep", "dma error"]).map(|o| o.out.lines().count()).unwrap_or(0);
    if dma > 0 {
        println!("  Sound driver: {dma} \"dma error\" {} since startup (a known kernel issue; harmless unless sound crackles)", if dma == 1 { "message" } else { "messages" });
    }

    // A start that ended asleep (5.30): the laptop hung in sleep.
    if let Some(tail) = util::run(&["journalctl", "-b", "-1", "-n", "80", "-q", "-o", "cat", "--no-pager"]).ok().filter(|o| o.code == 0) {
        if health::missed_wake(&tail.out) && !battery_ran_out_asleep(&Layout::from_env()) {
            if policy::has_battery() {
                println!("  The last start ended while asleep: the computer didn't wake up. Fix it with: sudo discovery fix sleep");
            } else {
                println!("  The last start ended while asleep (its power was cut, or it didn't wake up). If it didn't wake up: sudo discovery fix sleep");
            }
        }
    }
    // The last sleep (written by /usr/lib/systemd/system-sleep/discovery-power, build 5.20).
    if let Some(t) = util::read_opt(Path::new("/var/lib/discovery/last-sleep")) {
        if let Some(line) = sleep_words(&t) {
            println!("  {line}");
        }
    }

    // Video in Zen plays on the graphics chip only with its runtime's codecs.
    if util::have("flatpak") {
        if let Some(rt) = util::run(&["flatpak", "info", "--system", "--show-runtime", "app.zen_browser.zen"]).ok().filter(|o| o.code == 0).map(|o| o.out.trim().to_string()) {
            if let Some(branch) = rt.strip_prefix("org.freedesktop.Platform/").and_then(|r| r.rsplit('/').next()) {
                let codecs = format!("org.freedesktop.Platform.codecs-extra//{branch}-extra");
                let have = util::run(&["flatpak", "info", "--system", &codecs]).map(|o| o.code == 0).unwrap_or(false);
                if !have {
                    println!("  Zen's video codecs are missing, so some videos are decoded by the processor.");
                    println!("    They are added by the next app update on mains power, or now: sudo flatpak install flathub {codecs}");
                }
            }
        }
    }

    // What keeps the computer from going to sleep by itself.
    if let Ok(o) = util::run(&["busctl", "--system", "--json=short", "--timeout=5", "call", "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "ListInhibitors"]) {
        for (who, why) in policy::kept_awake(&o.out) {
            println!("  Kept from sleeping by itself: {who}{}", if why.is_empty() { String::new() } else { format!(" ({why})") });
        }
    }

    // Busiest programs.
    let waited = std::time::Duration::from_secs(3).saturating_sub(started.elapsed());
    std::thread::sleep(waited);
    let secs = started.elapsed().as_secs_f64();
    let hz = util::run(&["getconf", "CLK_TCK"]).ok().and_then(|o| o.out.trim().parse::<f64>().ok()).unwrap_or(100.0);
    let mut busy: HashMap<String, f64> = HashMap::new();
    for (pid, t) in cpu_ticks() {
        let used = t.saturating_sub(*before.get(&pid).unwrap_or(&t)) as f64 / hz / secs * 100.0;
        if used >= 1.0 {
            *busy.entry(friendly_name(pid)).or_default() += used;
        }
    }
    let mut busy: Vec<_> = busy.into_iter().collect();
    busy.sort_by(|a, b| b.1.total_cmp(&a.1));
    println!();
    if busy.is_empty() {
        println!("  Nothing is keeping the processor busy.");
    } else {
        println!("  Busiest right now (100% = one processor core):");
        for (name, pct) in busy.iter().take(6) {
            println!("    {pct:>5.0}%  {name}");
        }
        if busy.iter().any(|(n, p)| n.starts_with("a tab in") && *p >= 15.0) {
            println!("\n  A busy browser tab is often a page that keeps animating or polling. Closing it,");
            println!("  or reloading it, usually brings the processor back to rest.");
        }
    }
    Ok(0)
}

/// What fprintd-enroll says, for people: "Enroll result: enroll-stage-passed"
/// is a touch that worked. None: nothing worth showing.
fn finger_words(line: &str, touches: &mut u32) -> Option<String> {
    let l = line.trim();
    if l.starts_with("Enrolling ") {
        return Some("Put your right index finger on the reader now.".into());
    }
    Some(match l.strip_prefix("Enroll result: ")? {
        "enroll-stage-passed" => {
            *touches += 1;
            format!("Good, that was touch {touches}. Lift your finger and touch the reader again.")
        }
        "enroll-completed" => "Your finger is recorded.".into(),
        "enroll-retry-scan" => "That touch was not clear. Try again.".into(),
        "enroll-swipe-too-short" => "That was too short. Swipe a little slower.".into(),
        "enroll-finger-not-centered" => "Put your finger in the middle of the reader.".into(),
        "enroll-remove-and-retry" => "Lift your finger, then touch the reader again.".into(),
        "enroll-duplicate" => "This finger is already recorded.".into(),
        "enroll-data-full" => "The reader has no room for another finger.".into(),
        "enroll-disconnected" => "The reader was disconnected.".into(),
        _ => "The finger could not be recorded.".into(),
    })
}

fn fingerprint(args: &[String], rest: &[String]) -> Result<u8> {
    let root = Path::new("/");
    let is_on = || policy::FINGER_SERVICES.iter().any(|s| util::read_opt(&root.join("etc/pam.d").join(s)).map(|t| policy::fingerprint_is_on(&t)).unwrap_or(false));
    let on = match rest.first().map(|s| s.as_str()) {
        None => {
            println!("Fingerprint sign-in: {}", if is_on() { "on" } else { "off" });
            println!("Turn it on with: discovery fingerprint on");
            return Ok(0);
        }
        Some("on") => true,
        Some("off") => false,
        Some(other) => bail!("'{other}' is neither on nor off"),
    };
    if on && !util::is_root() {
        // Recording the finger is done as the person, before asking for administrator rights.
        if !util::have("fprintd-enroll") {
            bail!("fingerprint support is not installed on this computer");
        }
        let have = util::run(&["fprintd-list", &std::env::var("USER").unwrap_or_default()]).map(|o| o.out.contains("#")).unwrap_or(false);
        if !have {
            hint!("First, record a fingerprint. Touch the reader each time it asks.\n");
            window::doing("recording your finger");
            let code = if window::on() {
                let mut touches = 0;
                util::run_lines(&["fprintd-enroll"], &[], |l| {
                    if let Some(t) = finger_words(l, &mut touches) {
                        window::detail(&t);
                    }
                })?
            } else {
                util::run_tty(&["fprintd-enroll"], &[])?
            };
            if code != 0 {
                bail!("no fingerprint was recorded (is there a reader in this computer?). Nothing was changed.");
            }
        }
    }
    as_root(args, || {
        window::doing(if on { "turning fingerprint sign-in on" } else { "turning fingerprint sign-in off" });
        let changed = policy::set_fingerprint(root, on)?;
        window::result();
        if on {
            println!("Fingerprint sign-in is on for: {}.", changed.join(", "));
            println!("Each prompt waits up to ten seconds for a finger, then asks for the password as before.");
            println!("The drive unlock at startup still needs the password.{}", if window::on() { "" } else { " Turn this off with: discovery fingerprint off" });
        } else {
            println!("Fingerprint sign-in is off.");
        }
        Ok(0)
    })
}

/// Build 5.2: computers that sign in once move to Discovery's own sign-in
/// rules, so the desktop counts as a desktop and the lock button works.
/// Only once those rules are in place; otherwise nothing changes.
fn upgrade_sign_in_once() {
    if !Path::new("/").join(policy::ONCE_SERVICE_FILE).is_file() {
        return;
    }
    let file = Path::new("/").join(policy::GREETER_FILE);
    let Some(new) = util::read_opt(&file).and_then(|t| policy::greeter_upgraded(&t)) else { return };
    match util::write_atomic(&file, new.as_bytes(), 0o644) {
        Ok(()) => util::log("sign-in once now registers the desktop as a Wayland session (the lock button works)"),
        Err(e) => util::log(&format!("could not update the sign-in settings: {e}")),
    }
}

/// discovery fix desktop-session: sign in through Discovery's rules again.
fn fix_desktop_session() -> Result<u8> {
    if !Path::new("/").join(policy::ONCE_SERVICE_FILE).is_file() {
        bail!("Discovery's sign-in rules ({}) are missing; an upgrade brings them back", policy::ONCE_SERVICE_FILE);
    }
    let file = Path::new("/").join(policy::GREETER_FILE);
    let text = std::fs::read_to_string(&file).map_err(|_| "the sign-in screen's settings were not found on this computer")?;
    match policy::greeter_upgraded(&text) {
        Some(new) => {
            util::write_atomic(&file, new.as_bytes(), 0o644)?;
            println!("Done. Restart the computer; the desktop then counts as a desktop and Lock Screen works.");
        }
        None if policy::signs_in_automatically(&text).is_some() => {
            println!("The sign-in settings are already right. Restart the computer once; if Lock Screen still does nothing, run 'discovery doctor' again.");
        }
        None => println!("You sign in at the sign-in screen, which registers the desktop properly. Signing out and in again fixes it."),
    }
    Ok(0)
}

fn sign_in_once(args: &[String], rest: &[String]) -> Result<u8> {
    let file = Path::new("/").join(policy::GREETER_FILE);
    let text = std::fs::read_to_string(&file).map_err(|_| "the sign-in screen's settings were not found on this computer")?;
    let now = policy::signs_in_automatically(&text);
    let on = match rest.first().map(|s| s.as_str()) {
        None => {
            match now {
                Some(u) => println!("Signing in once: on ({u} goes straight to the desktop after the drive is unlocked)"),
                None => println!("Signing in once: off (you unlock the drive, then sign in)"),
            }
            return Ok(0);
        }
        Some("on") => true,
        Some("off") => false,
        Some(other) => bail!("'{other}' is neither on nor off"),
    };
    as_root(args, || {
        let user = calling_user();
        if on {
            let Some(user) = user.as_deref() else { bail!("run this from your own account, not as root") };
            // greetd uses these rules for the sign-in screen too; without them nothing would start.
            if !Path::new("/").join(policy::ONCE_SERVICE_FILE).is_file() || !Path::new("/etc/pam.d/greetd").is_file() {
                bail!("the sign-in rules this needs ({}) are missing, so nothing was changed. An upgrade brings them back", policy::ONCE_SERVICE_FILE);
            }
            let locked = std::fs::read_to_string("/etc/kernel/cmdline").map(|c| c.contains("rd.luks.name=")).unwrap_or(false);
            if !locked {
                bail!("the drive of this computer is not locked, so this would let anyone in without any password. Nothing was changed.");
            }
            util::write_atomic(&file, policy::greeter_with_auto_sign_in(&text, Some(user)).as_bytes(), 0o644)?;
            println!("On. After the drive is unlocked, {user} goes straight to the desktop. The lock screen still asks for the password.");
        } else {
            util::write_atomic(&file, policy::greeter_with_auto_sign_in(&text, None).as_bytes(), 0o644)?;
            println!("Off. You unlock the drive, then sign in.");
        }
        println!("It takes effect at the next restart.");
        Ok(0)
    })
}

fn secureboot(l: &Layout) -> Result<u8> {
    hint!("DiscoveryOS Secure Boot\n");
    if !Path::new("/sys/firmware/efi/efivars").is_dir() {
        bail!("this computer did not start in UEFI mode, so Secure Boot is not available");
    }
    if !util::have("sbctl") {
        bail!("the Secure Boot tool is missing. Install it with: sudo pacman -S sbctl");
    }
    deploy::ensure_top(l)?;
    deploy::ensure_esp(l)?;
    let on = secure::secure_boot_on() == Some(true);
    if secure::keys_exist() && secure::setup_mode() != Some(true) {
        // Already set up: make sure nothing unsigned has crept in.
        window::doing("signing the startup files");
        let n = secure::sign_everything(l)?;
        println!("This computer's keys are in place and {n} startup files are signed.");
        if on {
            println!("Secure Boot is on.");
        } else {
            println!("Secure Boot itself is switched off in the firmware. Restart, open the firmware settings,");
            println!("and turn Secure Boot on. Nothing else needs doing.");
            if window::on() {
                let _ = std::fs::remove_file(l.state.join("wish-secureboot"));
                return firmware_settings();
            }
        }
        let _ = std::fs::remove_file(l.state.join("wish-secureboot"));
        return Ok(0);
    }
    if secure::setup_mode() != Some(true) && window::on() {
        println!("Secure Boot makes the computer start only a system that carries its own signature. The firmware (what runs before DiscoveryOS starts) has to accept this computer's keys first, and that is done in its settings:");
        println!("1. The computer restarts into the firmware settings.");
        println!("2. On the Secure Boot page, choose \u{201c}Erase all Secure Boot keys\u{201d}, \u{201c}Reset to setup mode\u{201d} or whatever comes closest. Save and leave.");
        println!("3. Back in DiscoveryOS, open Ground Control \u{203a} Settings and press Set up beside Secure Boot once more. It does the rest.");
        println!("If Windows is on this computer too and its drive is encrypted (BitLocker), find its recovery key first: Windows asks for it once after this.");
        return firmware_settings();
    }
    if secure::setup_mode() != Some(true) {
        println!("The firmware has to be put in \"setup mode\" first, so that it accepts this computer's own keys:\n");
        println!("  1. Restart and open the firmware settings (often F2, Del or F12 while it starts;");
        println!("     or run: systemctl reboot --firmware-setup).");
        println!("  2. Find the Secure Boot page and choose the option called \"Erase all Secure Boot keys\",");
        println!("     \"Reset to setup mode\" or similar. Save and start DiscoveryOS again.");
        println!("  3. Run this command again: discovery secureboot\n");
        println!("Nothing was changed.");
        return Ok(1);
    }
    let new_keys = !secure::keys_exist();
    let of = if new_keys { 3 } else { 2 };
    let mut say = |m: &str| {
        if !window::on() {
            println!("\x1b[1m{m}\x1b[0m");
        } else if m.starts_with("Creating") {
            window::step(1, of, "creating this computer's Secure Boot keys");
        } else if m.starts_with("Signing") {
            window::step(of - 1, of, "signing the startup files");
        } else {
            window::step(of, of, "giving the keys to the firmware");
        }
    };
    let n = secure::enroll(l, &mut say)?;
    window::result();
    let _ = std::fs::remove_file(l.state.join("wish-secureboot"));
    flair::shine(&format!("\nDone: {n} startup files are signed, and every update will sign its own from now on."));
    println!("Restart the computer. Most firmware turns Secure Boot on by itself after this; if {}", if window::on() { "Ground Control \u{203a} Settings" } else { "'discovery doctor'" });
    println!("still says it is off, turn it on in the firmware settings.");
    println!("\nGood to know:");
    println!("  - A firmware (BIOS) update can erase the keys. If the computer then refuses to start DiscoveryOS,");
    println!("    turn Secure Boot off in the firmware, start, and {}.", if window::on() { "press Set up again" } else { "run 'discovery secureboot' again" });
    println!("  - The DiscoveryOS USB stick is not signed with these keys: turn Secure Boot off to start from it.");
    println!("  - A firmware password stops someone simply switching Secure Boot off.");
    Ok(0)
}

/// Ground Control's offer to restart straight into the firmware settings.
fn firmware_settings() -> Result<u8> {
    if !window::confirm("Restart into the firmware settings now? Save your work first.", "Restart now", "Not now") {
        println!("Nothing was changed.");
        return Ok(0);
    }
    if util::run(&["systemctl", "reboot", "--firmware-setup"])?.code != 0 {
        bail!("this computer cannot open its firmware settings by itself. Restart it and press F2, Del or F12 again and again while it starts");
    }
    println!("Restarting\u{2026}");
    Ok(0)
}

fn ask_secret(prompt: &str) -> Result<String> {
    if window::on() {
        return Ok(window::secret(prompt).unwrap_or_else(|| cancelled()));
    }
    let o = util::run(&["systemd-ask-password", "--timeout=0", prompt])?;
    if o.code != 0 {
        bail!("nothing was typed");
    }
    Ok(o.out.trim_end_matches('\n').to_string())
}

fn pin_unlock(l: &Layout, rest: &[String]) -> Result<u8> {
    let cl_path = Path::new("/etc/kernel/cmdline");
    let Ok(cmdline) = std::fs::read_to_string(cl_path) else { bail!("PIN unlock is for an installed DiscoveryOS (this system's startup settings were not found)") };
    let Some(device) = secure::locked_device(&cmdline) else { bail!("the drive of this computer is not locked, so there is nothing to unlock with a PIN") };
    let is_on = cmdline.contains("tpm2-device=auto");
    let on = match rest.first().map(|s| s.as_str()) {
        None => {
            println!("PIN unlock: {}", if is_on { "on" } else { "off" });
            return Ok(0);
        }
        Some("on") => true,
        Some("off") => false,
        Some(other) => bail!("'{other}' is neither on nor off"),
    };
    let _lock = Lock::take_wait(&l.lock_file(), WAIT)?;
    if State::load(l).staged.is_some() {
        bail!("an update is waiting for a restart. Restart first, then run this again.");
    }
    if on {
        if !secure::tpm_present() {
            bail!("this computer has no security chip (TPM 2.0), so PIN unlock is not available");
        }
        if secure::secure_boot_on() != Some(true) {
            bail!("PIN unlock relies on Secure Boot, which is off. Turn it on first in Ground Control \u{203a} Settings (or with 'discovery secureboot'), restart, then do this again.");
        }
        println!("The PIN is a second, shorter way to unlock the drive at startup. The security chip limits");
        println!("wrong guesses. Your password keeps working, and is asked for if the chip ever refuses.\n");
        let password = ask_secret("Your current drive password:")?;
        let pin = ask_secret("New PIN (6 or more digits or letters):")?;
        if pin.chars().count() < 6 {
            bail!("the PIN needs at least 6 characters. Nothing was changed.");
        }
        if pin != ask_secret("The PIN again:")? {
            bail!("the two PINs were not the same. Nothing was changed.");
        }
        window::step(1, 2, "giving the PIN to the security chip");
        secure::enroll_pin(&device, &password, &pin)?;
    } else {
        window::step(1, 2, "taking the PIN out of the security chip");
        secure::remove_pin(&device)?;
    }
    util::write_atomic(cl_path, bootcfg::set_luks_option(&cmdline, "tpm2-device=auto", on)?.as_bytes(), 0o644)?;
    hint!("Rebuilding the startup image");
    window::step(2, 2, "rebuilding the startup image (about a minute)");
    if util::run_tty(&["mkinitcpio", "-P"], &[])? != 0 {
        // Put the settings back; the drive keeps both ways of unlocking, which is harmless.
        util::write_atomic(cl_path, cmdline.as_bytes(), 0o644)?;
        bail!("the startup image could not be rebuilt, so startup was left as it was");
    }
    let _ = std::fs::remove_file(l.state.join("wish-pin"));
    window::result();
    println!("\nPIN unlock is {}. It takes effect at the next restart.", if on { "on" } else { "off" });
    Ok(0)
}

fn cleanup(l: &Layout, rest: &[String]) -> Result<u8> {
    let after_boot = rest.first().map(|s| s.as_str()) == Some("--after-boot");
    // The tidy-up ten minutes after a start runs once per start. When an
    // update was busy at that moment (Update now pressed soon after signing
    // in, or the weekly one catching up) it gave up, and this start was never
    // noted as a good one: no tidy-up, no settings copy for 'undo settings',
    // an older recovery entry. It now waits for the update (5.53).
    let _lock = if after_boot { Lock::take_wait(&l.lock_file(), 3600)? } else { Lock::take_wait(&l.lock_file(), WAIT)? };
    if after_boot {
        upgrade_sign_in_once();
        // Only tidy up once the running version has proven itself.
        let booted = deploy::booted_id()?;
        let unproven = deploy::entries(l).iter().any(|e| e.id == booted && e.tries_left.is_some());
        if unproven {
            return Ok(0);
        }
        deploy::after_good_boot(l)?;
        // This start's copy of the settings may be offered by 'undo settings' now.
        let versions: Vec<String> = std::fs::read_dir(l.sys_dir()).map(|d| d.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default();
        settings::start_was_good(l, &booted, &versions);
        discovery_core::appdrive::clear_leftovers(l);
        if let Err(e) = deploy::mend_images(l) {
            util::log(&format!("a damaged startup image could not be put back: {e}"));
        }
        // Recovery in the startup menu starts the version that just proved itself.
        if let Err(e) = recovery::write_entry(l) {
            util::log(&format!("could not write the recovery entry: {e}"));
        }
        return Ok(0);
    }
    deploy::ensure_top(l)?;
    let removed = deploy::prune(l, KEEP_OTHERS)?;
    if removed.is_empty() {
        println!("Nothing to remove.");
    }
    for id in removed {
        println!("Removed the version from {}.", deploy::id_when(&id));
    }
    Ok(0)
}

fn finalize(l: &Layout) -> Result<u8> {
    // At shutdown another Discovery task (the clean-up ten minutes after a
    // start, a background update) may still hold the lock for the moment it
    // takes systemd to stop it. Giving up at once postponed the switch to
    // the next shutdown; waiting a little lets it happen now (build 5.48).
    let _lock = Lock::take_wait(&l.lock_file(), 30)?;
    match deploy::finalize(l) {
        Ok(Some(id)) => {
            deploy::clear_switch_failures(l);
            util::log(&format!("update {id} will start at the next boot"));
            Ok(0)
        }
        Ok(None) => Ok(0),
        Err(e) => {
            // Still waiting: it is tried again at the next shutdown. An
            // update that fails the same way at three shutdowns in a row is
            // set aside, so that package changes work again and the weekly
            // update can prepare a fresh one, and the health check says why
            // (build 5.48; before, it was tried for good without a word).
            if let Some(id) = State::load(l).staged {
                let why = e.to_string();
                let n = deploy::note_switch_failure(l, &id, &why);
                util::log(&format!("update {id} could not be switched to (shutdown {n} of {}): {why}", deploy::SWITCH_TRIES));
                if n >= deploy::SWITCH_TRIES {
                    match deploy::cancel_staged(l) {
                        Ok(_) => {
                            deploy::mark_switch_set_aside(l, &id, &why);
                            util::log(&format!("update {id} was set aside; the next weekly update prepares a fresh one"));
                        }
                        Err(e2) => util::log(&format!("update {id} could not be set aside: {e2}")),
                    }
                }
            }
            Err(e)
        }
    }
}

fn publish(l: &Layout) -> Result<u8> {
    if let Some(p) = deploy::publish_in_place(l)? {
        println!("DiscoveryOS: startup image updated ({})", p.display());
    }
    Ok(0)
}

/// What the package manager was asked to do, for the undo list.
fn parent_command() -> String {
    let ppid = std::os::unix::process::parent_id();
    let raw = std::fs::read(format!("/proc/{ppid}/cmdline")).unwrap_or_default();
    let words: Vec<String> = raw.split(|b| *b == 0).filter(|w| !w.is_empty()).map(|w| String::from_utf8_lossy(w).to_string()).collect();
    let text = words.join(" ");
    let text = text.rsplit('/').next().map(|t| t.to_string()).filter(|t| t.starts_with("pacman")).unwrap_or(text);
    if text.is_empty() { "a package change".to_string() } else { text.chars().take(160).collect() }
}

/// Package-manager hook. Before a change: refuse it while an update waits,
/// otherwise take a copy of the system so the change can be undone. After
/// a change (--after): note how the package manager left the settings.
fn guard(l: &Layout, rest: &[String]) -> Result<u8> {
    if std::env::var_os("DISCOVERY_STAGING").is_some() || std::env::var_os("DISCOVERY_INSTALLING").is_some() {
        return Ok(0);
    }
    if deploy::booted_id().is_err() {
        return Ok(0);
    }
    if rest.first().map(|s| s.as_str()) == Some("--after") {
        if let Err(e) = undo::after_change(l) {
            util::log(&format!("undo: could not note the settings after the change: {e}"));
        }
        return Ok(0);
    }
    if deploy::being_prepared(l) {
        eprintln!();
        eprintln!("An update is being prepared right now. Packages installed meanwhile would be missing after the next restart.");
        eprintln!("Restart when the update is ready, then try again.");
        eprintln!();
        return Ok(1);
    }
    if State::load(l).staged.is_some() {
        eprintln!();
        eprintln!("A new system version is waiting for a restart. Packages installed now would be missing after it.");
        eprintln!("Restart first, or run 'discovery update --cancel' to drop the waiting version.");
        eprintln!();
        return Ok(1);
    }
    // The version being left goes away, with what is put into it now.
    if deploy::going_back(l) {
        eprintln!();
        eprintln!("The computer goes back to an earlier version at the next restart. Packages installed now would be missing after it.");
        eprintln!("Restart first, then try again.");
        eprintln!();
        return Ok(1);
    }
    // The copy is a convenience: failing to take it never blocks the change.
    let what = std::env::var("DISCOVERY_WHAT").unwrap_or_else(|_| parent_command());
    match undo::take(l, &what) {
        Ok(_) => eprintln!("DiscoveryOS: saved a copy of the system first ('discovery undo' returns to it)."),
        Err(e) => {
            util::log(&format!("undo: no copy was taken before '{what}': {e}"));
            eprintln!("DiscoveryOS: could not save an undo copy ({e}). Continuing.");
        }
    }
    Ok(0)
}

// ------------------------------------------------------------------ boot check

fn unit_prop(unit: &str, prop: &str) -> String {
    util::run(&["systemctl", "show", "-p", prop, "--value", unit]).map(|o| o.out.trim().to_string()).unwrap_or_default()
}

/// Decide whether this start counts as good. A failure leaves the boot
/// loader's attempt counter running, so a broken update is abandoned after
/// three tries and the previous version starts instead.
fn health(l: &Layout) -> Result<u8> {
    let code = started_well()?;
    if code == 0 {
        return Ok(0);
    }
    // The screen is dark now and nobody can sign in, so restart without
    // being asked: the next try, or the version before when the tries are
    // used up (5.144). Not with someone signed in, and not when there is no
    // other version to end up on.
    let signed_in = std::fs::read_dir("/run/systemd/sessions")
        .map(|d| d.flatten().any(|f| util::read_opt(&f.path()).is_some_and(|t| person_session(&t))))
        .unwrap_or(false);
    let booted = deploy::booted_id().unwrap_or_default();
    if signed_in || !restart_helps(&deploy::entries(l), &booted) {
        return Ok(code);
    }
    util::log("health: this version did not start properly; restarting by itself");
    let _ = std::fs::write("/dev/tty0", "\r\n\r\n  The sign-in screen of this new version did not start.\r\n  Restarting. If it keeps happening, the version you had before comes back by itself.\r\n");
    std::thread::sleep(Duration::from_secs(8));
    util::run_ok(&["systemctl", "--no-block", "reboot"])?;
    Ok(code)
}

/// Whether a session file of systemd-logind is a person's (not the sign-in
/// screen's own, and not a background one).
fn person_session(text: &str) -> bool {
    text.lines().any(|l| l == "CLASS=user" || l == "CLASS=user-early")
}

/// Whether restarting leads away from a version that does not start: its
/// tries are still being counted, and a version that counts as good is there.
fn restart_helps(entries: &[deploy::Entry], booted: &str) -> bool {
    entries.iter().any(|e| e.id == booted && e.tries_left.is_some()) && entries.iter().any(|e| e.id != booted && !e.staged && e.tries_left.is_none())
}

/// The open sessions of people who signed in on the screen: their names here
/// and when they began. Not those of a terminal or from another computer.
fn desktops_open(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter_map(|f| {
            let t = util::read_opt(&f.path())?;
            let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).unwrap_or_default().trim_matches('"').to_string();
            // (The sign-in screen's own place, whatever name it signs people in
            // under: Arch's says "login", as a text screen's does.)
            let screen = get("SEAT=") == "seat0" && get("VTNR=") == "1" && get("REMOTE=") != "1";
            (person_session(&t) && screen && get("STATE=") != "closing").then(|| format!("{} {}", f.file_name().to_string_lossy(), get("REALTIME=")))
        })
        .collect()
}

/// What the sign-ins on a version nobody has worked in yet say about it.
#[derive(Default)]
struct Desks {
    /// Open now, and since which second.
    open: std::collections::BTreeMap<String, u64>,
    /// When a desktop was gone again within a minute.
    short: Vec<u64>,
}

impl Desks {
    /// True: a desktop stayed, this version is good. False: three in a row
    /// were gone within a minute, all of them in the last ten.
    fn look(&mut self, now: u64, open: &[String]) -> Option<bool> {
        let gone: Vec<String> = self.open.keys().filter(|k| !open.contains(k)).cloned().collect();
        for k in gone {
            if now - self.open.remove(&k).unwrap_or(now) < 60 {
                self.short.push(now);
            } else {
                self.short.clear();
            }
        }
        for k in open {
            self.open.entry(k.clone()).or_insert(now);
        }
        if self.open.values().any(|since| now - since >= 180) {
            return Some(true);
        }
        self.short.retain(|t| now - t < 600);
        (self.short.len() >= 3).then_some(false)
    }
}

/// An update whose sign-in screen works but whose desktop is gone the moment
/// someone signs in counted as good, and nothing led out of it but the menu
/// at the start of the computer, which nobody knows about (5.179). Until a
/// desktop has stayed for three minutes in this version, this watches; after
/// three that fell shut it writes the version off, as the boot loader does
/// with one that does not start, and restarts into the one before.
fn desk_watch(l: &Layout) -> Result<u8> {
    let booted = deploy::booted_id()?;
    let good = l.state_file().with_file_name("desk-good");
    let mut known: Vec<String> = util::read_opt(&good).unwrap_or_default().lines().map(String::from).collect();
    if known.contains(&booted) {
        return Ok(0);
    }
    let mut desks = Desks::default();
    let begun = std::time::Instant::now();
    loop {
        match desks.look(begun.elapsed().as_secs(), &desktops_open(Path::new("/run/systemd/sessions"))) {
            Some(true) => {
                known.push(booted);
                let from = known.len().saturating_sub(20);
                util::write_atomic(&good, (known[from..].join("\n") + "\n").as_bytes(), 0o644)?;
                return Ok(0);
            }
            Some(false) => break,
            None => std::thread::sleep(Duration::from_secs(2)),
        }
    }
    // Switching off also ends desktops.
    if util::run(&["systemctl", "is-system-running"]).is_ok_and(|o| o.out.trim() == "stopping") {
        return Ok(0);
    }
    let _ = util::log_to(&l.logdir.join("discovery.log"));
    deploy::ensure_top(l)?;
    deploy::ensure_esp(l)?;
    let _rw = readonly::Unlocked::take();
    if !deploy::write_off(l, &booted)? {
        util::log("desktop: it fell shut three times in a row, but there is no earlier version to go back to");
        return Ok(0);
    }
    util::log("desktop: it fell shut three times in a row in a new version; restarting into the one before");
    util::run_ok(&["systemctl", "--no-block", "reboot"])?;
    Ok(0)
}

/// Seconds a new version's sign-in screen may take to appear, on the slowest
/// of computers (the unit's own limit is longer).
const SIGN_IN_WAIT: u64 = 180;

fn started_well() -> Result<u8> {
    let target = util::run(&["systemctl", "get-default"]).map(|o| o.out.trim().to_string()).unwrap_or_default();
    let dm = "display-manager.service";
    // Only a target that was actually read and is not the desktop counts as
    // "no desktop expected"; a query that failed is checked like a desktop.
    if !target.is_empty() && target != "graphical.target" {
        return Ok(0); // no desktop expected; reaching this point is good enough
    }
    if unit_prop(dm, "LoadState") != "loaded" {
        eprintln!("discovery health: a desktop is expected but there is no sign-in screen");
        return Ok(1);
    }
    // This begins early and does not wait for the sign-in screen's turn to
    // come (5.179): with something before it that never ends, its turn never
    // came, this check never ran, and the screen went on saying "Starting".
    let begun = std::time::Instant::now();
    loop {
        let now = unit_prop(dm, "ActiveState");
        if now == "active" {
            break;
        }
        if now == "failed" || begun.elapsed() >= Duration::from_secs(SIGN_IN_WAIT) {
            eprintln!("discovery health: the sign-in screen did not start");
            return Ok(1);
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    let restarts = unit_prop(dm, "NRestarts");
    std::thread::sleep(Duration::from_secs(20));
    if unit_prop(dm, "ActiveState") != "active" || unit_prop(dm, "NRestarts") != restarts {
        eprintln!("discovery health: the sign-in screen keeps restarting");
        return Ok(1);
    }
    Ok(0)
}

// ------------------------------------------------------------------ file history

fn home_path(arg: &str) -> Result<PathBuf> {
    let p = Path::new(arg);
    let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir()?.join(p) };
    // Remove "." and ".." without touching the disk (the file may no longer exist).
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    if !out.starts_with("/home") {
        bail!("file history covers your home folder only");
    }
    Ok(out)
}

/// The size shown beside an earlier copy. Most documents are well under a
/// megabyte, and "0 MB" would read as a copy with nothing in it.
fn copy_size(is_dir: bool, bytes: u64) -> String {
    match bytes {
        _ if is_dir => "folder".to_string(),
        0 => "empty".to_string(),
        b if b < 1_000_000 => format!("{} KB", b.div_ceil(1000)),
        b => util::human_size(b),
    }
}

fn history(l: &Layout, rest: &[String]) -> Result<u8> {
    let Some(arg) = rest.first() else { bail!("which file? For example: discovery history Documents/notes.md") };
    let path = home_path(arg)?;
    let versions = homesnap::versions_of(l, &path)?;
    if versions.is_empty() {
        println!("No earlier copies of {} were found. Copies are taken every hour and kept for a week.", path.display());
        return Ok(0);
    }
    println!("Earlier copies of {}:\n", path.display());
    for (n, (t, p)) in versions.iter().enumerate() {
        let size = std::fs::metadata(p).map(|m| copy_size(m.is_dir(), m.len())).unwrap_or_default();
        println!("  {:>2}. {}   {}", n + 1, util::fmt_time(*t, "%a %-d %b, %H:%M", true), size);
    }
    println!("\nTo bring one back: discovery restore {arg}");
    Ok(0)
}

/// "Notes (from 2026-12-30 0412).md". A name can't be longer than 255 bytes,
/// so a very long one gives up its end, or it could never be brought back.
fn restored_name(stem: &str, stamp: &str, ext: &str) -> String {
    let more = format!(" (from {stamp}){ext}");
    let mut end = stem.len().min(255usize.saturating_sub(more.len()));
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{more}", stem[..end].trim_end())
}

#[test]
fn a_restored_copy_of_a_very_long_name_still_fits() {
    assert_eq!(restored_name("Notes", "2026-12-30 0412", ".md"), "Notes (from 2026-12-30 0412).md");
    let long = restored_name(&"\u{3042}".repeat(84), "2026-12-30 0412", ".md");
    assert!(long.len() <= 255 && long.starts_with('\u{3042}') && long.ends_with(" (from 2026-12-30 0412).md"), "{long}");
}

fn restore(l: &Layout, rest: &[String]) -> Result<u8> {
    let Some(arg) = rest.first() else { bail!("which file? For example: discovery restore Documents/notes.md") };
    let path = home_path(arg)?;
    let versions = homesnap::versions_of(l, &path)?;
    if versions.is_empty() {
        println!("No earlier copies of {} were found.", path.display());
        return Ok(1);
    }
    let pick = match rest.get(1).and_then(|s| s.parse::<usize>().ok()) {
        Some(n) => n,
        None => {
            let when: Vec<String> = versions.iter().map(|(t, _)| util::fmt_time(*t, "%a %-d %b, %H:%M", true)).collect();
            if window::on() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                match window::pick(&format!("Which copy of \u{201c}{name}\u{201d}? Newest first. It is put beside the one you have, never over it."), &when) {
                    Some(n) => return restore(l, &[arg.clone(), (n + 1).to_string()]),
                    None => {
                        println!("Nothing changed.");
                        return Ok(0);
                    }
                }
            }
            for (n, t) in when.iter().enumerate() {
                println!("  {:>2}. {t}", n + 1);
            }
            print!("\nWhich copy? Type its number and press Enter: ");
            use std::io::Write;
            std::io::stdout().flush()?;
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            line.trim().parse::<usize>().map_err(|_| "that was not a number; nothing was changed")?
        }
    };
    let Some((t, src)) = versions.get(pick.wrapping_sub(1)) else { bail!("there is no copy number {pick}") };
    // Never overwrite: the restored copy gets its own name next to the original.
    let stamp = util::fmt_time(*t, "%Y-%m-%d %H%M", true);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && src.is_file() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    let dest = path.with_file_name(restored_name(&stem, &stamp, &ext));
    // Restored with the rights of the home folder's owner (5.84), so a folder
    // on the way that is a link can't put the copy anywhere of root's.
    let top: PathBuf = path.components().take(3).collect();
    let (uid, gid) = util::folder_owner(&top).ok_or("that home folder may be changed by anyone; nothing was restored")?;
    let _as = util::AsUser::enter(uid, gid)?;
    if dest.exists() || std::fs::symlink_metadata(&dest).is_ok() {
        bail!("{} already exists", dest.display());
    }
    // The folder it was in may be gone too: it comes back first, owned as
    // the kept copy's folder is (5.78; before, the copy stopped with an error).
    if let (Some(to), Some(from)) = (dest.parent(), src.parent()) {
        let mut missing: Vec<(&Path, &Path)> = Vec::new();
        let (mut t, mut f) = (Some(to), Some(from));
        while let (Some(td), Some(fd)) = (t, f) {
            if td.exists() {
                break;
            }
            missing.push((td, fd));
            (t, f) = (td.parent(), fd.parent());
        }
        for (td, fd) in missing.into_iter().rev() {
            use std::os::unix::fs::MetadataExt;
            std::fs::create_dir(td)?;
            if let Ok(m) = std::fs::metadata(fd) {
                let _ = std::os::unix::fs::chown(td, Some(m.uid()), Some(m.gid()));
                let _ = std::fs::set_permissions(td, m.permissions());
            }
        }
    }
    // The earlier copies are only root's to read, so cp runs as root, but into
    // the folder opened just now as its owner, by that open folder: one the
    // owner does not own (a link to a system folder) is refused.
    let parent = dest.parent().ok_or("no folder to restore into")?;
    let dir = std::fs::File::open(parent)?;
    {
        use std::os::unix::fs::MetadataExt;
        if !dir.metadata()?.is_dir() || dir.metadata()?.uid() != uid {
            bail!("{} is not a folder of its owner's; nothing was restored", parent.display());
        }
    }
    drop(_as);
    use std::os::unix::io::AsRawFd;
    // SAFETY: the fd stays open (dir lives) until cp is done; cp inherits it.
    unsafe { libc::fcntl(dir.as_raw_fd(), libc::F_SETFD, 0) };
    window::doing(&format!("copying \u{201c}{name}\u{201d}"));
    let into = format!("/proc/self/fd/{}/{}", dir.as_raw_fd(), dest.file_name().and_then(|n| n.to_str()).ok_or("odd file name")?);
    let r = util::run_ok(&["cp", "-a", "--reflink=auto", "--no-target-directory", "--", util::path_str(src), &into]);
    if r.is_err() {
        // Half a copy (a full drive) would pass for the whole one later.
        let _ = util::run(&["rm", "-rf", "--one-file-system", "--", &into]);
    }
    drop(dir);
    r?;
    println!("Restored as {}", dest.display());
    Ok(0)
}

// ------------------------------------------------------------------ unlock screen

fn unlock_screen(l: &Layout, args: &[String], rest: &[String]) -> Result<u8> {
    let root = Path::new("/");
    let Some(want) = rest.first() else {
        let now = unlock::current(root).unwrap_or_default();
        println!("Unlock screen designs:\n");
        for (short, folder, about) in unlock::DESIGNS {
            if !unlock::is_ours(&root.join(unlock::THEMES_DIR).join(folder)) {
                continue;
            }
            let mark = if *folder == now { "in use" } else { "" };
            println!("  {:<9} {:<52} {}", short, about, mark);
        }
        println!("\nTo change it: discovery unlock-screen NAME   (takes effect at the next restart)");
        return Ok(0);
    };
    as_root(args, || {
        let before = unlock::current(root);
        let staged = State::load(l).staged;
        // Startup images built since 5.6 hold every design: a small file on the
        // boot partition picks one, so the change takes a second.
        let quick = unlock::image_can_switch(root) && util::is_mountpoint(&l.esp);
        if !quick && staged.is_some() {
            // A waiting update has its own startup image, made with the old design;
            // changing only this one would leave the setting and the screen apart.
            bail!("an update is waiting for a restart. Restart first, then pick the design again. Nothing was changed.");
        }
        unlock::set(root, want)?;
        if quick {
            // The waiting version (if any) follows the same file; its setting
            // is changed too, so its later rebuilds keep the design.
            if let Some(id) = &staged {
                if deploy::ensure_top(l).is_ok() {
                    let _ = unlock::set(&l.version_root(id), want);
                }
            }
            if let Err(e) = unlock::pick_at_startup(&l.esp, want) {
                if let Some(old) = before.as_deref().and_then(unlock::short_for) {
                    let _ = unlock::set(root, old);
                }
                bail!("the choice could not be saved on the boot partition ({e}), so the unlock screen was left as it was");
            }
            println!("Done. You will see the '{want}' design the next time the computer starts.");
            return Ok(0);
        }
        println!("Rebuilding the startup image with the '{want}' design");
        let code = util::run_tty(&["mkinitcpio", "-P"], &[])?;
        if code != 0 {
            // Put the old choice back so the setting matches what will actually start.
            if let Some(old) = before.as_deref().and_then(unlock::short_for) {
                let _ = unlock::set(root, old);
            }
            bail!("the startup image could not be rebuilt, so the unlock screen was left as it was");
        }
        // A file left from a quicker switch would otherwise override this choice.
        let _ = unlock::pick_at_startup(&l.esp, want);
        flair::shine("\nDone. You will see it the next time the computer starts.");
        Ok(0)
    })
}

// ------------------------------------------------------------------ apps set-up

/// Download what was just added now, and keep retrying every 10 minutes
/// until it is done (the timer stops itself after that).
fn start_setup() {
    let _ = util::run(&["systemctl", "start", "--no-block", "discovery-setup.service"]);
    let _ = util::run(&["systemctl", "start", "--no-block", "discovery-setup.timer"]);
}

fn apps(l: &Layout, args: &[String], rest: &[String]) -> Result<u8> {
    match rest.first().map(|s| s.as_str()) {
        Some("--run") => internal(l, || {
            let _lock = Lock::take(&l.run.join("setup.lock"))?;
            let mut s = setup::run_queue(l)?;
            // An app added in the moment the last one finished: the request
            // to start this job found it still running, and it is about to
            // say "done" and stop its timer. Look at the list once more, so
            // that app does not wait for the next restart (5.53).
            for _ in 0..3 {
                if s.state == "waiting" || setup::left_to_try(l) == 0 {
                    break;
                }
                s = setup::run_queue(l)?;
            }
            util::log(&format!("apps set-up: {} ({} of {})", s.state, s.done, s.total));
            // Nothing left that another try could finish: the retry timer stops,
            // so it doesn't wake the computer every 10 minutes (build 5.20).
            // Adding apps or 'discovery apps --retry' starts it again.
            if s.state != "waiting" {
                let _ = util::run(&["systemctl", "--no-block", "stop", "discovery-setup.timer"]);
            }
            Ok(0)
        }),
        Some("--retry") => as_root(args, || {
            if setup::queue_file(l).exists() {
                setup::edit_queue(l, |q| {
                    for j in q.jobs.iter_mut().filter(|j| !j.done) {
                        j.attempts = 0;
                        j.waits = 0;
                    }
                    Ok(())
                })?;
            }
            start_setup();
            println!("Trying again in the background. 'discovery apps' shows how it is going.");
            Ok(0)
        }),
        Some("--add") => as_root(args, || {
            // discovery apps --add app/vlc games/heroic ...
            let c = Catalog::load();
            let wanted: Vec<String> = rest[1..].to_vec();
            let app_ids: Vec<String> = wanted.iter().filter_map(|w| w.strip_prefix("app/")).map(|s| s.to_string()).collect();
            let part_ids: Vec<String> = wanted.iter().filter(|w| !w.starts_with("app/")).cloned().collect();
            // Every name must be known, or nothing is added: a typo is never
            // silently dropped.
            let unknown: Vec<&String> = wanted
                .iter()
                .filter(|w| {
                    let (a, p): (Vec<String>, Vec<String>) = match w.strip_prefix("app/") {
                        Some(id) => (vec![id.to_string()], vec![]),
                        None => (vec![], vec![w.to_string()]),
                    };
                    !c.queue("", &a, &p).jobs.iter().any(|j| !j.id.starts_with("always/"))
                })
                .collect();
            if wanted.is_empty() || !unknown.is_empty() {
                let names: Vec<&str> = unknown.iter().map(|s| s.as_str()).collect();
                bail!("not known: {}. Nothing was added. Names look like app/vlc or games/heroic.", if names.is_empty() { "(no names given)".to_string() } else { names.join(", ") });
            }
            setup::edit_queue(l, |q| {
                if q.user.is_empty() {
                    q.user = calling_user().unwrap_or_default();
                }
                let mut add = c.queue(&q.user, &app_ids, &part_ids);
                add.jobs.retain(|j| !j.id.starts_with("always/"));
                // Asked for by name: set up again even if it was set up once
                // before (an app removed in the app store since).
                q.merge_again(add);
                Ok(())
            })?;
            start_setup();
            println!("Added. They download in the background.");
            Ok(0)
        }),
        _ => {
            let Some(q) = Queue::load(&setup::queue_file(l)) else {
                println!("Nothing is waiting to be set up.");
                return Ok(0);
            };
            for j in &q.jobs {
                let mark = if j.done {
                    "ready"
                } else if j.attempts >= setup::MAX_ATTEMPTS {
                    "could not be set up"
                } else {
                    "waiting"
                };
                println!("  {:<34} {}", j.name, mark);
                if let (false, Some(e)) = (j.done, &j.error) {
                    println!("      {e}");
                }
            }
            if q.jobs.iter().any(|j| !j.done && j.attempts >= setup::MAX_ATTEMPTS) {
                println!("\nTo try the failed ones again: discovery apps --retry");
            } else if q.pending() > 0 {
                println!("\nThese download by themselves when the computer is online.");
            }
            Ok(0)
        }
    }
}

// ------------------------------------------------------------------ notifications

fn send_note(title: &str, body: &str) -> bool {
    util::run(&["notify-send", "-a", "DiscoveryOS", "-i", "system-software-update", title, body]).map(|o| o.code == 0).unwrap_or(false)
}

fn marker_path(key: &str) -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("discovery")
        .join(key.replace('/', "_"))
}

/// Zen's place in the panel once it is here, and the end of the place the
/// USB stick's Firefox had once that is gone (5.164, 5.177). Runs at sign-in
/// and when apps come or go (discovery-app-permissions.path).
fn panel_browser(home: &Path) {
    if discovery_core::icons::pin_zen_once_here(home, Path::new("/"), &marker_path("zen-pin-waits")) {
        discovery_core::icons::refresh_pins();
    }
    if !marker_exists("firefox-unpinned") && discovery_core::icons::unpin_gone_firefox(home, Path::new("/")) {
        set_marker("firefox-unpinned");
    }
}

fn marker_exists(key: &str) -> bool {
    marker_path(key).exists()
}
fn set_marker(key: &str) {
    let m = marker_path(key);
    if let Some(d) = m.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(m, b"");
}

/// Show a notice once. It only counts as shown when the desktop accepted it,
/// so a notice that could not be shown is tried again next time.
fn note_once(key: &str, title: &str, body: &str) {
    // None of them on the USB stick: "Discovery's own icons are on" came up
    // over the installer's Continue button (5.180).
    if on_live_stick() || marker_exists(key) {
        return;
    }
    if send_note(title, body) {
        set_marker(key);
    }
}

/// A short name for a longer text, for the markers of notices already shown.
fn marker_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// A short name for one set of apps to set up, so a later batch gets its own notices.
fn batch_key(l: &Layout) -> String {
    let mut ids: Vec<String> = Queue::load(&setup::queue_file(l)).map(|q| q.jobs.into_iter().map(|j| j.id).collect()).unwrap_or_default();
    ids.sort();
    marker_hash(&ids.join(" "))
}

/// The desktop notice for an update that waits on a note in Arch's news.
fn news_notice(i: &discovery_core::news::Item) -> (String, String) {
    let link = if i.link.is_empty() { String::new() } else { format!(" {}", i.link) };
    (
        "An update is waiting for your OK".to_string(),
        format!(
            "Arch Linux says it may need a step done by hand: \u{201c}{}\u{201d}.{link} Nothing has changed. Ground Control \u{203a} Updates can update anyway.",
            i.title
        ),
    )
}

/// Runs in the desktop session: tells the person about app set-up and updates.
fn notify(l: &Layout) -> Result<u8> {
    // Local AI's timers go on after a restart (5.135).
    if let Ok(home) = home_dir() {
        discovery_core::localai_extras::wake_timers(&home);
        // The jobs at set times keep their timer, also when their settings came from a backup.
        let _ = discovery_core::localai_schedule::set_timer(&home);
        // What waits in the drop folder is tried again (5.161).
        discovery_core::localai_drop::kick(&home);
    }
    // The rest of the files is on a drive that isn't plugged in: said once a
    // day for two weeks, then only the health check says it (5.153).
    if let Some(j) = discovery_core::bringback::pending(l).filter(|j| std::env::var("USER").is_ok_and(|u| u == j.user)) {
        let days = (util::now_unix() - j.started).max(0) / 86_400;
        let how = if !discovery_core::bringback::plugged_in(&j.pick) {
            Some(format!("Plug in {} and the rest comes back by itself.", j.drive_name()))
        } else if !j.pick.luks_uuid.is_empty() && !backup::present(&j.pick.uuid) && !discovery_core::bringback::busy(l) {
            Some(format!("{} is locked. Ground Control \u{203a} Fix a problem opens it with its password.", capital(&j.drive_name())))
        } else {
            None
        };
        if let (Some(how), true) = (how, days < 14) {
            note_once(&format!("bring-back-{}-{days}", j.started), "Some of your files are still on the backup drive", &how);
        }
    }
    // Android apps stay out of the app list unless picked (5.28).
    if util::have("waydroid") {
        if let Ok(home) = home_dir() {
            android::tidy_launchers(&home, Path::new("/usr/share/applications"));
        }
    }
    // Zen's shorter right-click menu, once per account (5.15). Tried again
    // until Zen has a profile; 'discovery zen-menu full' undoes it for good.
    if !marker_exists("zen-menu") {
        if let (Ok(home), Ok(block)) = (home_dir(), std::fs::read_to_string(discovery_core::zen::MENU_CSS)) {
            if !discovery_core::zen::profiles(&home).is_empty() && discovery_core::zen::set_short_menu(&home, true, &block).is_ok() {
                set_marker("zen-menu");
            }
        }
    }
    // Discovery's Zen settings into every Zen profile (5.26): Zen's Flatpak
    // does not always read the system defaults, and may make its own profile
    // instead of the one new accounts start with. Each setting goes in once
    // and never over one the person chose. Only for accounts that started
    // with them (the marker comes from skel), so upgraded computers keep
    // their own Zen look.
    if let (true, Ok(home)) = (marker_exists("zen-defaults"), home_dir()) {
        discovery_core::zen::apply_defaults(&home, Path::new(discovery_core::zen::DEFAULTS_JS));
    }
    // Zen's accent follows the desktop to Moonglass Selenite's periwinkle
    // (5.115; Skyglass's blue in 5.114) where it is still an earlier look's
    // as DiscoveryOS set it.
    if let (false, Ok(home)) = (marker_exists("zen-accent-moonglass"), home_dir()) {
        if discovery_core::zen::follow_look_accent(&home) {
            set_marker("zen-accent-moonglass");
            set_marker("zen-accent-skyglass");
        }
    }
    // After an upgrade that brought the Discovery icons, use them (once per account).
    if let Ok(home) = home_dir() {
        if discovery_core::icons::first_time_default(&home, Path::new("/")) {
            note_once("icons-discovery", "Discovery's own icons are on", "Prefer COSMIC's? Ground Control \u{203a} Personalization switches back.");
        }
        discovery_core::icons::cursor_first_time(&home, Path::new("/"));
        // Frostline (5.96): once per account, unless the person chose their
        // own colours. 'discovery look classic' goes back.
        if !marker_exists("look-frostline") {
            discovery_core::look::upgrade_once(&home, Path::new(discovery_core::look::SHARE));
            set_marker("look-frostline");
        }
        // Frostline for GTK apps and the terminal too (5.99), on accounts
        // that have the Frostline look.
        if !marker_exists("look-frostline-apps") {
            if discovery_core::look::is_frostline(&home) {
                let _ = discovery_core::look::apply_apps(&home, Path::new(discovery_core::look::FROSTLINE));
            }
            set_marker("look-frostline-apps");
        }
        // Northlight (5.101): once per account, for accounts still on Frostline
        // as shipped. 'discovery look frostline' goes back.
        let mut to_northlight = false;
        if !marker_exists("look-northlight") {
            to_northlight = discovery_core::look::northlight_once(&home, Path::new(discovery_core::look::NORTHLIGHT), Path::new(discovery_core::look::FROSTLINE));
            set_marker("look-northlight");
        }
        // Skyglass (5.114): once per account, for accounts still on Northlight
        // as shipped (a floating dock, a light violet edge on the focused
        // window). 'discovery look northlight' goes back.
        let mut to_skyglass = false;
        if !marker_exists("look-skyglass") {
            to_skyglass = discovery_core::look::skyglass_once(&home, Path::new(discovery_core::look::SKYGLASS), Path::new(discovery_core::look::NORTHLIGHT));
            set_marker("look-skyglass");
        }
        // Moonglass (5.115): once per account, for accounts still on Skyglass
        // as shipped (Selenite, the default palette, with the same floating
        // dock). 'discovery look skyglass' goes back. One note for whichever
        // move happened last.
        let mut to_moonglass = false;
        if !marker_exists("look-moonglass") {
            let selenite = Path::new(discovery_core::look::LOOKS).join("selenite");
            if discovery_core::look::moonglass_once(&home, &selenite, Path::new(discovery_core::look::SKYGLASS)) {
                to_moonglass = true;
            } else if to_skyglass {
                note_once("note-look-skyglass", "Your desktop has the new Skyglass look", "Prefer Northlight? Run: discovery look northlight");
            } else if to_northlight {
                note_once("note-look-northlight", "Your desktop has the new Northlight look", "Prefer Frostline? Run: discovery look frostline");
            }
            set_marker("look-moonglass");
        }
        // Duskfall (5.120): once per account, for accounts still on one of
        // Moonglass's palettes as shipped (or just moved there above). The
        // dock moves too while it is still Moonglass's. 'discovery look
        // selenite' (or moonstone, holo) goes back.
        if !marker_exists("look-duskfall") {
            if discovery_core::look::duskfall_once(&home, Path::new(discovery_core::look::SHARE), Path::new(discovery_core::look::LOOKS)) {
                note_once("note-look-duskfall", "Your desktop has the new Duskfall look", "Soft raised surfaces and quiet motion, here and in Ground Control. Prefer Moonglass? Run: discovery look selenite");
            } else if to_moonglass {
                note_once("note-look-moonglass", "Your desktop has the new Moonglass look", "Prefer Skyglass? Run: discovery look skyglass");
            }
            set_marker("look-duskfall");
        }
        // Duskfall 2.0 (5.121): once per account, rounder cards and an outlined
        // dock for accounts still on 5.120's Duskfall as shipped.
        if !marker_exists("look-duskfall-2") {
            discovery_core::look::duskfall_2_once(&home, Path::new(discovery_core::look::SHARE));
            set_marker("look-duskfall-2");
        }
        // The light theme in the dark one's font (5.172), once per account.
        if !marker_exists("look-light-font") {
            discovery_core::look::light_font_once(&home);
            set_marker("look-light-font");
        }
        panel_browser(&home);
        // Shorter app names ("Settings", not "COSMIC Settings"), kept in step
        // with the apps' own desktop files (5.26).
        let _ = discovery_core::names::apply_default(&home);
        // App permissions: new App Store apps ask first (5.47).
        let _ = discovery_core::perms::refresh(Path::new("/"), &home);
        // An icon set that is no longer here (Borealis after 5.19): back to Starlight.
        if discovery_core::icons::fix_missing(&home, Path::new("/")) {
            discovery_core::icons::refresh_desktop();
            note_once("icons-missing-519", "Your icons are Starlight again", "The icon set you used is no longer on this computer. Ground Control \u{203a} Personalization has the others, and can add one you download.");
        }
    }
    let st = State::load(l);
    if let Some(r) = deploy::rollback(l).filter(|r| !r.answered) {
        note_once(
            &format!("failed-{}", r.failed),
            "An update did not start, so your computer went back",
            "Nothing was lost. Ground Control shows what to do next.",
        );
        // Open Ground Control once for it, so the next step is right there.
        if !marker_exists(&format!("rollback-open-{}", r.failed)) {
            // On its own: what this service starts itself ends with it.
            let opened = discovery_core::notice::start(None, &["/usr/bin/ground-control"]);
            if opened {
                set_marker(&format!("rollback-open-{}", r.failed));
            }
        }
    }
    // An update that waits because Arch's news says a step by hand may be
    // needed (news.rs): said once for each note, with where to read it.
    if st.staged.is_none() {
        if let Some(i) = discovery_core::news::waiting(l).first() {
            let (title, body) = news_notice(i);
            let key = marker_hash(if i.link.is_empty() { &i.title } else { &i.link });
            note_once(&format!("news-{key}"), &title, &body);
            // A held update never goes ahead by itself: after two weeks, a
            // reminder every two weeks instead (news.rs).
            if let Some(days) = discovery_core::news::waiting_days(l) {
                if let Some(r) = discovery_core::news::reminder(days) {
                    note_once(&format!("news-{key}-wait-{}", days / 14), "An update is still waiting for your OK", &format!("{r} Ground Control \u{203a} Updates has the news and an Update anyway button."));
                }
            }
        }
    }
    match &st.staged {
        Some(id) => note_once(&format!("ready-{id}"), "An update is ready", "Restart when it suits you to start using it. Nothing changes until then."),
        None => {
            // Updates normally prepare themselves each week. Speak up only when
            // that has not happened for a while (for example on a phone hotspot).
            if let Some(pin) = deploy::read_pin(Path::new("/")) {
                let ready = Day::from_unix(util::now_unix()).minus(deploy::DELAY_DAYS);
                let week = ready.to_days().div_euclid(7);
                if ready.to_days() - pin.to_days() >= 14 {
                    note_once(
                        &format!("update-week-{week}"),
                        "No updates for two weeks",
                        "When you are online, open Ground Control and choose Updates. It works on any connection.",
                    );
                }
            }
        }
    }
    // Things chosen in the installer that can only be finished on the installed system.
    if l.state.join("wish-secureboot").exists() {
        note_once("wish-secureboot", "Finish turning on Secure Boot", "Open Ground Control \u{203a} Settings and press Set up beside Secure Boot.");
    }
    if l.state.join("wish-pin").exists() {
        note_once("wish-pin", "Finish setting up PIN unlock", "Once Secure Boot is on, switch on PIN unlock in Ground Control \u{203a} Settings.");
    }
    // "Add this printer?" (5.149): looks once and waits for the answer on its own.
    if !on_live_stick() {
        discovery_core::notice::start(Some("discovery-printer-notice"), &["/usr/bin/discovery", "printer-notice"]);
    }
    // Follow the app set-up until it settles (at most about two hours).
    let mut last = String::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(2 * 3600);
    while std::time::Instant::now() < deadline {
        let Some(s) = setup::Status::load(l) else { break };
        if s.state != last {
            let batch = batch_key(l);
            match s.state.as_str() {
                "working" if last.is_empty() || last == "waiting" => note_once(
                    &format!("setup-started-{batch}"),
                    "Setting up your apps",
                    "They download in the background. You can keep using the computer.",
                ),
                "done" => {
                    note_once(&format!("setup-done-{batch}"), "Your apps are ready", "Everything you picked has been installed.");
                    break;
                }
                "attention" => {
                    note_once(
                        &format!("setup-attention-{batch}-{}", s.failed.join("_").replace(' ', "")),
                        "Some apps are not set up yet",
                        // They are tried again by themselves (5.62); Ground
                        // Control's Home says why and has Try again.
                        &format!("{}. They are tried again by themselves. Ground Control's Home page says more.", s.failed.join(", ")),
                    );
                    break;
                }
                _ => {}
            }
            last = s.state.clone();
        }
        // While offline nothing changes quickly, so look less often.
        std::thread::sleep(Duration::from_secs(if s.state == "waiting" { 60 } else { 10 }));
    }
    Ok(0)
}

/// The live USB stick: nothing there is anyone's own.
fn on_live_stick() -> bool {
    Path::new("/run/archiso").exists()
}

/// Something crashed (discovery-crash.service): if it was an app this person
/// was using, offer a report. Silent about everything else.
fn crash_look() -> Result<u8> {
    use discovery_core::crash;
    let uid = unsafe { libc::getuid() };
    let started = util::now_unix();
    if util::is_root() || on_live_stick() || !crash::kept_for(Path::new(space::COREDUMPS), uid, started - 120) {
        return Ok(0);
    }
    let home = home_dir()?;
    let mut said = crash::Said::load(&home);
    let ask = || {
        let o = util::run(&[
            "journalctl", "-q", "--no-pager", "-a", "-o", "json", &format!("--output-fields={}", crash::FIELDS), "-n", "20", &format!("--since=@{}", started - 120),
            &format!("MESSAGE_ID={}", crash::MESSAGE_ID), &format!("COREDUMP_UID={uid}"),
        ]);
        crash::parse_journal(&o.map(|o| o.out).unwrap_or_default(), uid)
    };
    // The journal's line comes after the file, once systemd has read a large one through.
    let mut new = Vec::new();
    for wait in [2, 3, 5, 10, 20, 40] {
        std::thread::sleep(Duration::from_secs(wait));
        new = ask();
        new.retain(|c| c.at > said.seen);
        if !new.is_empty() {
            break;
        }
    }
    if new.is_empty() {
        return Ok(0);
    }
    // A moment for the rest of an app to go, and for others that went with it.
    std::thread::sleep(Duration::from_secs(3));
    new = ask();
    new.retain(|c| c.at > said.seen);
    said.seen = new.iter().map(|c| c.at).max().unwrap_or(said.seen);
    said.save(&home)?;
    // Signing out or shutting down: whatever stopped now was going to.
    let ending = |argv: &[&str]| util::run(argv).is_ok_and(|o| o.out.trim() == "stopping");
    if ending(&["systemctl", "--user", "is-system-running"]) || ending(&["systemctl", "is-system-running"]) {
        return Ok(0);
    }
    let apps = crash::apps(&crash::app_dirs(&home));
    let mut lost: Vec<(crash::Found, crash::Crash)> = Vec::new();
    for c in new {
        if let Some(f) = crash::which(&c, &apps).filter(|f| !lost.iter().any(|(l, _)| l.app.id == f.app.id)) {
            lost.push((f, c));
        }
    }
    if lost.len() > crash::AT_ONCE {
        return Ok(0);
    }
    for (f, c) in lost {
        if said.may(&f.app.id, util::now_unix()) && !f.still_there(&c) {
            crash::Facts::of(&f, &c).save(&home)?;
            // Refused while an earlier notice still waits: one at a time.
            if !discovery_core::notice::start(Some("discovery-crash-notice"), &["/usr/bin/discovery", "crash-notice"]) {
                crash::Facts::forget(&home);
            }
            break;
        }
    }
    Ok(0)
}

/// "GIMP closed unexpectedly", for two hours; pressing it opens Report a bug, filled in.
fn crash_notice() -> Result<u8> {
    use discovery_core::{crash, notice};
    let home = home_dir()?;
    let Some(facts) = crash::Facts::load(&home) else { return Ok(0) };
    crash::Facts::forget(&home);
    let count = |how: fn(&mut crash::Said, &str)| {
        let mut said = crash::Said::load(&home);
        how(&mut said, &facts.id);
        let _ = said.save(&home);
    };
    let body = "If it keeps happening, a report helps to get it fixed. Press here to make one.";
    let answer = notice::ask(&facts.icon, &facts.sentence(), body, "Report a bug", Duration::from_secs(2 * 3600), || count(|s, id| s.told(id, util::now_unix())));
    if answer == notice::Answer::Pressed {
        count(crash::Said::answered);
        facts.save(&home)?;
        notice::start(None, &["/usr/bin/ground-control", "--page", "crash"]);
    }
    Ok(0)
}

/// "Add this printer?" (printers.rs): once ever for each printer, and only
/// where no print window shows it by itself.
fn printer_notice() -> Result<u8> {
    use discovery_core::{notice, printers};
    if util::is_root() || on_live_stick() {
        return Ok(0);
    }
    let home = home_dir()?;
    let Some((offer, model)) = printers::look(&home) else { return Ok(0) };
    let body = format!("{} is on your network. Press here to add it, or close this to leave it.", notice::no_markup(&offer.title));
    let answer = notice::ask("printer", "Add this printer?", &body, "Add it", Duration::from_secs(12 * 3600), || printers::offered(&home, &offer));
    if answer == notice::Answer::Pressed {
        let (title, body) = if printers::add(&offer, &model) {
            ("The printer is ready", format!("Pick {} the next time you print.", notice::no_markup(&offer.title)))
        } else {
            ("The printer could not be added", "Print Settings can add it: press Add there.".to_string())
        };
        let _ = util::run(&["notify-send", "-a", "DiscoveryOS", "-i", "printer", "--", title, &body]);
    }
    Ok(0)
}

// ------------------------------------------------------------------ doctor

fn doctor(l: &Layout, rest: &[String]) -> Result<u8> {
    let save_only = rest.iter().any(|a| a == "--save");
    if !util::is_root() {
        if save_only {
            bail!("this is run by the system and needs administrator rights");
        }
        return as_root(&["doctor".to_string()], || doctor(l, &[]));
    }
    // A pacman run that stopped half-way never reaches its lock hook; the
    // regular check locks the system files again (never while pacman runs).
    readonly::relock();
    let checks = match doctor_checks(l) {
        Ok(c) => c,
        Err(e) => vec![Check::problem("The check could not finish", sentence(&e.to_string()))],
    };
    let report = Report { when: util::now_unix(), checks };
    if let Err(e) = report.save(l) {
        util::log(&format!("could not save the health check: {e}"));
    }
    if save_only {
        return Ok(0);
    }
    println!("DiscoveryOS check\n");
    let colour = flair::colour(1);
    // Read out like a pre-flight list: one line after another, quickly.
    let roll = flair::motion(1);
    for c in &report.checks {
        println!("  {} {}", health::mark(c.level, colour), c.title);
        if c.level != Level::Good && !c.detail.is_empty() {
            println!("       {}", c.detail);
        }
        if let Some(f) = &c.fix {
            println!("       Fix it with: discovery fix {f}");
        }
        if roll {
            std::thread::sleep(Duration::from_millis(14));
        }
    }
    println!();
    let problems = report.problems();
    if problems == 0 {
        flair::shine("Everything is in order. All systems go.");
    } else {
        let things = if problems == 1 { "1 thing needs".to_string() } else { format!("{problems} things need") };
        println!("{things} attention. Details are in {}/discovery.log", l.logdir.display());
    }
    Ok(if problems == 0 { 0 } else { 1 })
}

/// Every line of the health check, in plain words.
fn doctor_checks(l: &Layout) -> Result<Vec<Check>> {
    let mut out: Vec<Check> = Vec::new();
    let booted = deploy::booted_id()?;
    deploy::ensure_top(l)?;
    out.push(Check::good(format!("Running the system version from {}", deploy::id_when(&booted))));

    // Updates.
    let st = State::load(l);
    let pin = deploy::read_pin(&l.version_root(&booted));
    out.push(match pin {
        Some(d) => Check::good(format!("Packages are from {}", day_words(d))),
        None => Check::problem("The package date of this system is missing", "Updates cannot tell which packages to use. Ground Control \u{203a} Updates \u{203a} Check for updates writes it again."),
    });
    if let Some(s) = &st.staged {
        out.push(Check::note(format!("An update ({}) is ready", deploy::id_when(s)), "Restart the computer to start using it."));
    }
    if let Some((id, why)) = deploy::switch_set_aside(l) {
        out.push(Check::note(
            format!("The update from {} could not be switched on, so it was set aside", deploy::id_when(&id)),
            format!("Nothing was lost, and the next weekly update prepares a fresh one. What stopped it: {}", sentence(&why)),
        ));
    }
    if let Some(r) = deploy::rollback_of(&st, &deploy::entries(l), &booted).filter(|r| !r.answered) {
        out.push(Check::note(
            format!("The update from {} did not start, so the computer went back", deploy::id_when(&r.failed)),
            "Nothing was lost. Open Ground Control to choose what to do next (or: discovery failed-update).",
        ));
    }
    let timer = unit_is("is-active", "discovery-auto-update.timer", "active");
    let hotspot = policy::hotspot_updates(Path::new("/"));
    out.push(if !timer && unit_is("is-enabled", "discovery-auto-update.timer", "disabled") {
        // Switched off on purpose (Ground Control › Updates, or 'discovery
        // weekly-updates off'): a choice, not a fault. Before 5.53 this was a
        // red line that said restarting would put the schedule back.
        Check::note("Weekly background updates are switched off", "Updates happen when you start them in Ground Control \u{203a} Updates. The switch \"Prepare updates every week\" there turns them back on.")
    } else {
        Check::either(
            timer,
            format!("Updates are working: they prepare themselves each week{}", if hotspot { ", also over a phone hotspot" } else { ", except over a phone hotspot" }),
            "Weekly background updates are not scheduled",
            "Checking by hand in Ground Control \u{203a} Updates still works. Restarting usually puts the schedule back.",
        )
    });

    // App set-up, an update or a package change unlocks the files for as long
    // as it runs. That is expected, so it is not mentioned (5.42).
    // (5.54: also an update or upgrade started by hand, which holds the
    // system lock; the check itself never takes it.)
    let change_running = discovery_core::pkg::busy()
        || util::lock_held(&l.lock_file())
        || ["discovery-setup.service", "discovery-auto-update.service", "discovery-finalize.service", "discovery-flatpak-update.service"]
            .iter()
            .any(|u| unit_is("is-active", u, "activating")); // one-shot jobs are "activating" while they run
    // Read-only system files.
    if readonly::wanted() {
        out.push(if readonly::root_is_ro() || (readonly::held_here() && !readonly::unlocked_until_restart()) {
            Check::good("System files are read-only; only updates and pacman change them")
        } else if change_running && !readonly::unlocked_until_restart() {
            Check::good("System files open only while a change runs, then lock again")
        } else if readonly::unlocked_until_restart() {
            Check::note("System files are unlocked by hand until the next restart", "Restarting locks them again.")
        } else {
            Check::note("System files are writable right now", "A change may still be running. Restarting locks them again.")
        });
    }

    // The startup partition is locked too (build 5.28).
    if readonly::wanted() && util::is_mountpoint(&l.esp) && !readonly::unlocked_until_restart() {
        // A marker left behind by a firmware updater that is no longer running.
        if readonly::esp_holders().iter().any(|h| h == "fwupd") && !unit_is("is-active", "fwupd.service", "active") && !unit_is("is-active", "fwupd.service", "activating") {
            readonly::release_esp("fwupd");
        }
        out.push(if readonly::esp_is_ro() || readonly::held_here() {
            Check::good("The startup partition is locked against accidental changes")
        } else if !readonly::esp_holders().is_empty() {
            Check::good("The startup partition is open while the firmware updater runs")
        } else if change_running {
            Check::good("The startup partition opens only while a change runs, then locks again")
        } else {
            Check::note("The startup partition is writable right now", "It locks a little after the computer starts, once the start has been recorded. Restarting locks it again.")
        });
    }

    // AppArmor (build 5.1).
    if apparmor::wanted() && Path::new("/usr/bin/apparmor_parser").exists() {
        out.push(match apparmor::status() {
            Some(s) => Check::good(format!("AppArmor guards {} network service(s) and watches {} other programs", s.enforce, s.complain)),
            None => Check::note("AppArmor is installed but not on yet", "It turns on with the next update, in a new version the computer can go back from."),
        });
    }

    // The kernel safety settings (build 3, A3; checked since 5.100).
    let conf: String = health::SYSCTL_FILES.iter().filter_map(|f| util::read_opt(Path::new(f))).map(|t| t + "\n").collect();
    if !conf.is_empty() {
        out.push(health::sysctl_check(&health::sysctl_differences(&conf, &health::sysctl_now)));
    }

    // Starting up.
    let esp_ok = util::is_mountpoint(&l.esp);
    out.push(Check::either(esp_ok, "The startup partition is in place", "The startup partition is not mounted", format!("It belongs at {}. Restarting usually fixes this.", l.esp.display())));
    if esp_ok {
        let free = util::free_bytes(&l.esp).unwrap_or(0);
        if free <= (300 << 20) {
            out.push(Check::problem(format!("The startup partition is nearly full ({} free)", util::human_size(free)), "Versions that are no longer needed can go.").with_fix("old-versions"));
        }
    }
    let ents = deploy::entries(l);
    let ids = deploy::list_ids(l);
    if !ents.iter().any(|e| e.id == booted && !e.staged) {
        out.push(Check::problem("The running version has no startup image", "Use Repair mode on the USB stick to put the startup menu back."));
    }
    for id in &ids {
        if !ents.iter().any(|e| &e.id == id) {
            out.push(Check::note(format!("Version {} has no startup image", deploy::id_when(id)), "It cannot be started and only takes up room.").with_fix("old-versions"));
        }
    }
    for e in &ents {
        if !ids.contains(&e.id) {
            out.push(Check::note(format!("A startup image has no system version ({})", e.file.display()), "It cannot be started and only takes up room.").with_fix("old-versions"));
        }
        if e.failed() {
            out.push(Check::note(format!("The version from {} did not start, so it was set aside", deploy::id_when(&e.id)), "The computer went back to the version before it by itself. Nothing needs doing."));
        }
    }
    let loader = util::run(&["bootctl", "--esp-path", util::path_str(&l.esp), "is-installed"]).map(|o| o.code == 0).unwrap_or(false);
    out.push(Check::either(loader, "The boot loader is installed", "The boot loader is missing", "Use Repair mode on the USB stick to put it back."));
    if Path::new("/sys/firmware/efi/efivars").is_dir() && util::have("efibootmgr") {
        if let Ok(o) = util::run(&["efibootmgr"]) {
            if o.code == 0 && !in_firmware_menu(l, &o.out) {
                out.push(Check::problem("\"DiscoveryOS\" is missing from the computer's startup menu", "The computer may start something else, or need the drive picked by hand.").with_fix("boot-entry"));
            }
        }
    }
    if recovery::target_efi(l).is_some() {
        out.push(if recovery::entry_ok(l) {
            Check::good("Recovery is in the startup menu")
        } else if health::up_for() < 20 * 60 && !recovery::entry_file(l).exists() {
            // A new computer's first minutes (discovery-cleanup.timer).
            Check::good("Recovery joins the startup menu in a few minutes")
        } else {
            Check::note("Recovery is not in the startup menu yet", "It is added after the next good startup, or now with the fix.").with_fix("boot-entry")
        });
    }
    if let Some(dev) = health::system_device() {
        if let Some(id) = health::usb_id_of(&dev) {
            let conf = util::read_opt(&Path::new("/").join(health::USB_QUIRK_FILE)).unwrap_or_default();
            out.push(if health::quirk_covers(&conf, &id) {
                Check::good("The USB system drive uses plain storage mode, so starting up does not wait")
            } else {
                Check::problem("The system is on a USB drive that may make the unlock screen wait 30 seconds", "Plain USB storage mode avoids it.").with_fix("usb-wait")
            });
        }
    }
    match (secure::keys_exist(), secure::secure_boot_on()) {
        // No note: every new computer said "All good, with a note" for ever
        // over something that is a choice (5.177).
        (false, _) => out.push(Check {
            detail: "It stops a changed system from starting on this computer. Ground Control \u{203a} Settings \u{203a} Secure Boot takes you through it.".into(),
            ..Check::good("Secure Boot is not set up (optional)")
        }),
        (true, on) => {
            let bad = secure::unsigned(l);
            if !bad.is_empty() {
                out.push(Check::problem(format!("Secure Boot: {} startup files are not signed", bad.len()), "With Secure Boot on, the computer may refuse to start them.").with_fix("sign-startup"));
            }
            if secure::setup_mode() == Some(true) {
                out.push(Check::problem("The firmware lost this computer's Secure Boot keys", "Probably in a firmware update. Ground Control \u{203a} Settings \u{203a} Secure Boot gives them back."));
            } else {
                out.push(Check::either(on == Some(true), "Secure Boot is on", "Secure Boot is set up but off in the firmware", "Turn it on in the firmware settings."));
            }
        }
    }

    // Space and files.
    // The same numbers as 'discovery space' and the notices (5.53).
    out.push(match space::free_and_total(&l.top) {
        Some((free, total)) => health::room_check(free, total),
        None => health::room_check(util::free_bytes(&l.top).unwrap_or(0), u64::MAX),
    });
    // The drive itself (build 5.28): what it reports, the errors counted on
    // it, and the monthly read-through.
    let disks = discovery_core::careful::system_drives(&l.esp).disks;
    let smart = disks.first().map(|d| drivehealth::read_smart(d)).unwrap_or_default();
    // A second drive that is in the computer but did not open at startup.
    for (_, at, _) in drives_not_open() {
        let name = at.rsplit('/').next().unwrap_or("").to_string();
        out.push(
            Check::problem(
                format!("The drive \"{name}\" is in the computer but could not be opened"),
                "Its folder is empty until it opens; the files on it are untouched. This happens when a drive was not shut down cleanly, most often one that Windows used last. The fix checks the drive and opens it.",
            )
            .with_fix("drive-open"),
        );
    }
    let smart_line = drivehealth::smart_check(&smart);
    if let Some(c) = &smart_line {
        // Say it once when the drive starts failing, not only in the list.
        let marker = l.state.join("drive-failing-noted");
        if c.level == Level::Problem && !marker.exists() {
            tell_everyone("discovery-drive-note", true, "drive-harddisk", "The drive may be failing", &format!("{}. Copy what matters to another drive now.", c.title));
            let _ = std::fs::write(&marker, b"");
        } else if c.level != Level::Problem {
            let _ = std::fs::remove_file(&marker);
        }
    }
    out.extend(smart_line);
    let errs = util::run(&["btrfs", "device", "stats", "/"]).map(|o| drivehealth::btrfs_errors(&o.out)).unwrap_or(0);
    if errs > 0 {
        out.push(Check::problem(
            format!("The drive has made {errs} errors while reading or writing"),
            "A loose cable or adapter can cause this, and so can a failing drive. Copy what matters to another drive (Ground Control \u{203a} Back up your files). After fixing the cause, 'sudo btrfs device stats -z /' sets the count back to zero.",
        ));
    }
    out.extend(drivehealth::last_scrub(l).as_ref().and_then(drivehealth::scrub_check));
    let snap_list = homesnap::list(l);
    let snaps = snap_list.len();
    let newest = snap_list.last().map(|x| x.0).unwrap_or(0);
    let stale = snaps > 0 && util::now_unix() - newest > 2 * 86_400;
    out.push(health::history_check(
        snaps,
        newest,
        util::now_unix(),
        !stale || unit_is("is-active", "discovery-home-snapshot.timer", "active"),
        stale && homesnap::short_of_room(l),
        (stale || snaps == 0) && unit_is("is-failed", "discovery-home-snapshot.service", "failed"),
        health::up_for(),
    ));
    // Files that come back from an earlier computer's backup (5.153).
    if let Some(j) = discovery_core::bringback::pending(l) {
        let here = discovery_core::bringback::plugged_in(&j.pick);
        let c = Check::note(
            "Some of your files are still coming back from the backup",
            if discovery_core::bringback::busy(l) { "They are being copied now.".to_string() } else if here { "Leave the drive plugged in. The rest comes back by itself within the hour.".to_string() } else { format!("Plug in {} and the rest comes back by itself.", j.drive_name()) },
        );
        out.push(if here && !discovery_core::bringback::busy(l) { c.with_fix("bring-back") } else { c });
    } else if let Some(j) = discovery_core::bringback::record(l).filter(|j| !j.left.is_empty() && util::now_unix() - j.finished < 30 * 86_400) {
        out.push(Check::note(format!("{} stayed on the backup drive", capital(&j.left_words())), format!("{} Your backup folder on {} still has it.", if j.left.iter().any(|x| x.no_room) { "There was no room here." } else { "Some of it was not copied." }, j.drive_name())));
    }
    // A copy on another drive (build 5.28). No line at all when none is chosen.
    if let Some(c) = backup::load(l) {
        let now = util::now_unix();
        out.push(if c.last_ok == 0 {
            Check::note(format!("No backup on {} yet", c.name()), "Plug it in and the first copy starts by itself.")
        } else if now - c.last_ok > 14 * 86_400 {
            Check::note(format!("The last backup to {} was {}", c.name(), backup::ago(c.last_ok, now)), "Plug the drive in and a backup runs by itself.")
        } else {
            Check::good(format!("Your files were backed up to {} {}", c.name(), backup::ago(c.last_ok, now)))
        });
    } else if backup::lost(l) {
        out.push(Check::note("Backups have stopped", "The note of which drive they go to is damaged. Choose the drive again in Ground Control \u{203a} Back up your files. The copies on it are kept."));
    }
    let undo_n = undo::list(l).len();
    if undo_n > 0 {
        out.push(Check::good(format!("{undo_n} package changes can be undone")));
    }
    for p in &st.pins {
        let there = ids.contains(&p.id) && ents.iter().any(|e| e.id == p.id && !e.staged);
        out.push(Check::either(
            there,
            format!("The {} version from {} is in place", p.title(), deploy::id_when(&p.id)),
            format!("The {} version from {} is missing", p.title(), deploy::id_when(&p.id)),
            "It can no longer be started. 'discovery pin' keeps the version running now instead.",
        ));
    }

    // Services.
    for (unit, good, bad) in [
        ("NetworkManager.service", "Networking is running", "Networking is not running"),
        ("firewalld.service", "The firewall is on", "The firewall is not running"),
        ("discovery-finalize.service", "Updates can switch over at restart", "The service that switches to a new version at restart is not running"),
        ("discovery-home-snapshot.timer", "File history is scheduled", "File history is not scheduled"),
    ] {
        out.push(Check::either(unit_is("is-active", unit, "active"), good, bad, format!("Restarting usually fixes this ({unit}).")));
    }
    if util::have("flatpak") {
        out.push(if setup::has_flathub() {
            Check::good("Flathub is ready in the COSMIC Store")
        } else {
            Check::note("Flathub isn't set up yet", "It is added by itself the next time the computer is online, so the COSMIC Store can list its apps.")
        });
    }
    if policy::has_battery() {
        out.push(power_saver_check(policy::power_saver_auto(Path::new("/")), policy::is_handheld(Path::new("/sys/class/dmi/id"))));
    }
    if Path::new("/usr/lib/systemd/system/scx_loader.service").exists() {
        let ops = util::read_opt(Path::new("/sys/kernel/sched_ext/root/ops")).map(|s| s.trim().to_string()).unwrap_or_default();
        out.push(Check::good(if ops.is_empty() { "The kernel's own CPU scheduler is in use".to_string() } else { format!("The {ops} CPU scheduler keeps the desktop responsive") }));
    }
    // The desktop must be registered as a desktop, or Lock Screen does nothing (build 5.4).
    let wrong = health::desktops_registered_wrong(&logind_sessions(), &desktop_users());
    if !wrong.is_empty() {
        out.push(
            Check::problem(
                format!("The desktop of {} is registered as a text console", wrong.join(", ")),
                "So the Lock Screen button and automatic locking have nothing to lock (Super+Escape still works).",
            )
            .with_fix("desktop-session"),
        );
    }
    // Two Steams in the app drawer: the system one and a store copy.
    if Path::new("/usr/bin/steam").exists() {
        let (system, users) = health::steam_flatpaks(Path::new("/"));
        if system || !users.is_empty() {
            out.push(
                Check::note("Steam is installed twice", "The system Steam and a store copy of it both show in your apps. The fix removes the store copy and keeps its saved data.")
                    .with_fix("steam-twice"),
            );
        }
    }
    // A laptop that hung in sleep (5.30): the previous start ended asleep.
    // Only shown until the computer has slept and woken fine since.
    if let Some(tail) = util::run(&["journalctl", "-b", "-1", "-n", "80", "-q", "-o", "cat", "--no-pager"]).ok().filter(|o| o.code == 0) {
        if health::missed_wake(&tail.out) && !slept_fine_this_start() && !battery_ran_out_asleep(l) {
            out.push(health::missed_wake_check(policy::has_battery()));
        }
    }
    if android::microg_bundle_old(Path::new("/")) {
        out.push(
            Check::note("Android shows Google Play Store and Aurora apps", "They came with an older microG bundle. The fix swaps it for the small one, so only the app stores you picked show.")
                .with_fix("android-store"),
        );
    }
    if let Some(q) = Queue::load(&setup::queue_file(l)) {
        let bad = q.jobs.iter().filter(|j| !j.done && j.attempts >= setup::MAX_ATTEMPTS).count();
        // A damaged store stops every store app, so it gets its own Fix button (5.24).
        if q.jobs.iter().any(|j| !j.done && j.error.as_deref().is_some_and(|e| e == setup::STORE_DAMAGED || setup::flatpak_store_damaged(e))) {
            out.push(
                Check::problem("The app store's files are damaged", "Store apps can't be installed until they are repaired. The fix checks them, downloads damaged ones again, and retries your apps.")
                    .with_fix("app-store"),
            );
        }
        let done = q.jobs.iter().filter(|j| j.done).count();
        out.push(if bad > 0 {
            Check::problem(
                if bad == 1 { "1 app could not be set up".to_string() } else { format!("{bad} apps could not be set up") },
                "Ground Control's Home page lists them and says why. They are tried again by themselves; Try again does it now.",
            )
            .with_fix("apps")
        } else if done < q.jobs.len() {
            // Shown on the Home page with its progress bar; nothing to look at here.
            Check::good(format!("Apps are being set up ({done} of {})", q.jobs.len()))
        } else {
            Check::good(format!("All {} picked apps are set up", q.jobs.len()))
        });
    }
    Ok(out)
}

/// Every logind session: (user, class, type).
fn logind_sessions() -> Vec<health::Session> {
    let Ok(o) = util::run(&["loginctl", "list-sessions", "--no-legend"]) else { return Vec::new() };
    o.out
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter_map(|id| util::run(&["loginctl", "show-session", id, "-p", "Name", "-p", "Class", "-p", "Type"]).ok())
        .map(|o| {
            let get = |k: &str| o.out.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string();
            (get("Name="), get("Class="), get("Type="))
        })
        .collect()
}

/// Owners of a running desktop (the COSMIC compositor).
fn desktop_users() -> Vec<String> {
    util::run(&["ps", "-C", "cosmic-comp", "-o", "user="])
        .map(|o| o.out.lines().map(|l| l.trim().to_string()).filter(|u| !u.is_empty()).collect())
        .unwrap_or_default()
}

/// The person behind sudo or pkexec (Ground Control uses pkexec).
fn calling_user() -> Option<String> {
    if let Some(u) = std::env::var("SUDO_USER").ok().filter(|u| !u.is_empty() && u != "root") {
        return Some(u);
    }
    let uid = std::env::var("PKEXEC_UID").ok()?;
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    passwd.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() > 2 && f[2] == uid && f[0] != "root").then(|| f[0].to_string())
    })
}

/// The previous start ended asleep, and this one began on an empty battery:
/// it ran out, it did not hang. Judged in the first minutes of a start and
/// remembered for the rest of it (a note in /run), since the battery fills
/// up again afterwards.
fn battery_ran_out_asleep(l: &Layout) -> bool {
    let marker = l.run.join("sleep-ended-flat");
    if marker.exists() {
        return true;
    }
    let uptime = util::read_opt(Path::new("/proc/uptime")).and_then(|u| u.split('.').next().and_then(|s| s.trim().parse::<u64>().ok())).unwrap_or(u64::MAX);
    if health::start_began_flat(uptime, policy::battery_percent()) {
        let _ = std::fs::create_dir_all(&l.run);
        let _ = std::fs::write(&marker, b"");
        return true;
    }
    false
}

/// True when this start has already slept and woken up again.
fn slept_fine_this_start() -> bool {
    util::run(&["journalctl", "-b", "0", "-q", "-o", "cat", "--no-pager", "--grep", "returned from sleep|System resumed"])
        .map(|o| o.code == 0 && !o.out.trim().is_empty())
        .unwrap_or(false)
}

/// The computer's maker, model and firmware (BIOS) version, as the firmware names them.
fn firmware_ids() -> (String, String, String) {
    let id = |f: &str| util::read_opt(&Path::new("/sys/class/dmi/id").join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
    (id("sys_vendor"), id("product_name"), id("bios_version"))
}

// ------------------------------------------------------------------ fixes

/// Text folded at `width` letters a line, each line starting with `indent`.
fn folded(text: &str, indent: &str, width: usize) -> String {
    let (mut out, mut line) = (String::new(), String::new());
    for w in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + w.chars().count() > width {
            out.push_str(&format!("{indent}{line}\n"));
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(w);
    }
    if !line.is_empty() {
        out.push_str(&format!("{indent}{line}\n"));
    }
    out
}

fn fix_cmd(l: &Layout, args: &[String], rest: &[String]) -> Result<u8> {
    let Some(name) = rest.first().map(|s| s.as_str()) else {
        println!("Fixes for known problems ('discovery doctor' says when one applies):\n");
        // Each on its own lines: the names differ in length and the
        // explanations are long, so one line each ran off the window (5.50).
        for (n, what, _) in health::FIXES {
            print!("  discovery fix {n}\n{}", folded(what, "      ", 72));
        }
        return Ok(0);
    };
    if health::fix_about(name).is_none() {
        bail!("'{name}' is not a fix discovery knows. Try: discovery fix");
    }
    let undo = rest.iter().any(|a| a == "--undo");
    if undo {
        window::doing("undoing the fix");
    } else {
        fix_step(name, 1);
    }
    // Mice belong to the signed-in account: Solaar runs as you, not as root.
    if name == "mouse" {
        return fix_mouse();
    }
    // Steam's tools are in your own folders, so this one runs as you as well.
    if name == "steam" {
        return steam_tools(true);
    }
    as_root(args, || {
        let code = match (name, undo) {
            ("usb-wait", false) => fix_usb_wait(l)?,
            ("usb-wait", true) => {
                let f = Path::new("/").join(health::USB_QUIRK_FILE);
                if let Some(before) = util::read_opt(&f) {
                    let _lock = startup_image_lock(l)?;
                    std::fs::remove_file(&f)?;
                    println!("Removed {}. Rebuilding the startup image", f.display());
                    if util::run_tty(&["mkinitcpio", "-P"], &[])? != 0 {
                        util::write_atomic(&f, before.as_bytes(), 0o644)?;
                        bail!("the startup image could not be rebuilt, so the setting was left as it was");
                    }
                    flair::shine("\nUndone. It takes effect at the next restart.");
                } else {
                    println!("The USB setting was not there. Nothing changed.");
                }
                0
            }
            ("boot-entry", _) => fix_boot_entry(l)?,
            ("drive-names", undo) => fix_drive_names(undo)?,
            ("desktop-session", _) => fix_desktop_session()?,
            ("steam-twice", undo) => fix_steam_twice(undo)?,
            ("app-store", _) => fix_app_store(l)?,
            ("apps", _) => fix_apps(l)?,
            ("old-versions", _) => cleanup(l, &[])?,
            ("sign-startup", _) => {
                deploy::ensure_top(l)?;
                deploy::ensure_esp(l)?;
                let n = secure::sign_everything(l)?;
                window::result();
                println!("{n} startup files are signed.");
                0
            }
            ("power-saver", undo) => {
                set_power_saver(!undo)?;
                window::result();
                println!("Power Saver on battery is {}.", if undo { "off" } else { "on" });
                0
            }
            ("bring-back", _) => bring_back_now(l)?,
            ("drive-open", _) => fix_drive_open()?,
            ("android-store", _) => fix_android_store()?,
            ("sleep", undo) => fix_sleep(undo)?,
            _ => 2,
        };
        // Show the result in Ground Control straight away.
        if !undo {
            fix_step(name, health::fix_steps(name).len());
        }
        if let Ok(checks) = doctor_checks(l) {
            let _ = Report { when: util::now_unix(), checks }.save(l);
        }
        Ok(code)
    })
}

/// Tell Ground Control which step a fix is at (health::fix_steps has them).
fn fix_step(name: &str, n: usize) {
    let steps = health::fix_steps(name);
    if let Some(words) = steps.get(n.wrapping_sub(1)) {
        window::step(n, steps.len(), words);
    }
}

/// A laptop that doesn't wake from sleep (5.30). Two steps, both safe: stop
/// Discovery's own idle power for internal chips (91-discovery-pci-pm.rules,
/// from the next restart), and fetch a firmware (BIOS) update when there is
/// one, since hangs in sleep are most often fixed by the maker's firmware.
fn fix_sleep(undo: bool) -> Result<u8> {
    // Each line it says is something to know: all of it is the outcome.
    window::result();
    let over = Path::new("/").join(health::PCI_PM_OFF);
    let is_ours = std::fs::read_link(&over).map(|t| t == Path::new("/dev/null")).unwrap_or(false);
    if undo {
        if is_ours {
            std::fs::remove_file(&over)?;
            println!("Idle power for internal chips is back on from the next restart.");
        } else {
            println!("Idle power for internal chips was not turned off. Nothing changed.");
        }
        return Ok(0);
    }
    let (vendor, product, bios) = firmware_ids();
    if !product.is_empty() {
        println!("This computer: {vendor} {product}, firmware (BIOS) {}", if bios.is_empty() { "version unknown" } else { &bios });
    }
    if is_ours {
        println!("Idle power for internal chips: already off.");
    } else if over.exists() {
        println!("Idle power for internal chips: {} is your own file, so it was left alone.", over.display());
    } else {
        if let Some(dir) = over.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::os::unix::fs::symlink("/dev/null", &over)?;
        println!("Idle power for internal chips: off from the next restart (it saved little power; the kernel's own power saving stays).");
    }

    let mut fetched = false;
    if !util::have("fwupdmgr") {
        println!("Firmware updates: the firmware updater (fwupd) is not installed, so this step was skipped.");
    } else if policy::on_battery() {
        println!("Firmware updates: plug in the charger, then do this again to look for one.");
    } else {
        hint!("Looking for a firmware (BIOS) update\u{2026}");
        fix_step("sleep", 2);
        // An updater started before 5.30 may still see the startup partition
        // read-only; restarting it opens the partition first (discovery-fwupd-hold).
        let _ = util::run(&["systemctl", "try-restart", "fwupd.service"]);
        let _ = util::run(&["fwupdmgr", "refresh", "--force"]);
        match util::run(&["fwupdmgr", "update", "-y", "--no-reboot-check"]) {
            Ok(o) if o.code == 0 => {
                fetched = true;
                println!("A firmware update was fetched. Keep the charger plugged in and restart: it installs while the computer starts.");
            }
            Ok(o) if o.code == 2 => println!("Firmware updates: none waiting, the firmware is up to date as far as the maker's update service knows."),
            Ok(o) => {
                let why = o.out.lines().chain(o.err.lines()).map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("no reason given").to_string();
                println!("Firmware updates: the updater stopped ({why}).");
            }
            Err(e) => println!("Firmware updates: the updater could not run ({e})."),
        }
    }
    if !fetched && health::sleep_firmware_old(&vendor, &product, &bios) {
        println!("\nThis firmware ({bios}) is known to hang in sleep on Linux; 03.04 or later fixes it for most owners.");
        println!("If no update came, get it from Framework's support site (BIOS and drivers) or ask their support.");
    }
    println!("\nRestart for the change to take effect.");
    hint!("To undo the idle power part: sudo discovery fix sleep --undo");
    Ok(0)
}

/// Steam's copies of Proton and its runtime that it can no longer read go
/// aside, so it downloads fresh ones (5.58, discovery_core::steam). By hand
/// (`discovery fix steam`) it closes Steam first and says what it did; in
/// the background it waits for Steam to be closed and says nothing.
fn steam_tools(by_hand: bool) -> Result<u8> {
    use discovery_core::steam;
    if util::is_root() {
        bail!("run it as yourself, without sudo: discovery fix steam");
    }
    let home = home_dir()?;
    let uid = unsafe { libc::getuid() };
    if steam::running(uid) {
        if !by_hand {
            return Ok(0);
        }
        hint!("Closing Steam\u{2026}");
        let _ = std::process::Command::new("steam").arg("-shutdown").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
        for _ in 0..60 {
            if !steam::running(uid) {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        if steam::running(uid) {
            bail!("Steam is still open. Quit it (Steam menu \u{203a} Exit) and try again");
        }
    }
    if by_hand {
        fix_step("steam", 2);
        window::result();
    }
    let r = steam::tidy(&home)?;
    if !by_hand {
        // The service's lines go to the journal.
        if !r.set_aside.is_empty() {
            println!("Set aside Steam tools it could not read: {}", r.set_aside.join(", "));
        }
        if r.removed > 0 {
            println!("Removed {} old Steam tool copies that Steam has replaced", r.removed);
        }
    } else {
        if r.set_aside.is_empty() {
            println!("Steam has no Proton or runtime copies it can't read. Nothing changed.");
        } else {
            println!("Set aside: {}.\nOpen Steam and start a game: Steam downloads fresh copies first.", r.set_aside.join(", "));
        }
        if r.removed > 0 {
            println!("Removed {} old copies that Steam has replaced.", r.removed);
        }
    }
    Ok(0)
}

fn fix_mouse() -> Result<u8> {
    use discovery_core::mouse;
    if unsafe { libc::geteuid() } == 0 {
        bail!("run it as yourself, without sudo: discovery fix mouse");
    }
    let said = mouse::reconnect_nameless(true);
    if said.is_empty() {
        println!("No Bluetooth mouse is missing its ids.");
    }
    for l in &said {
        println!("{l}");
    }
    if !mouse::solaar_installed() {
        println!("Solaar isn't installed, so there are no mouse buttons to put back.");
        return Ok(0);
    }
    fix_step("mouse", 2);
    mouse::restart_solaar(false)?;
    println!("Solaar started over, hidden.");
    fix_step("mouse", 3);
    // Divert the buttons again, now that Solaar can reach the mouse.
    std::thread::sleep(std::time::Duration::from_secs(3));
    let home = home_dir()?;
    let found = mouse::find();
    let now: Vec<mouse::Model> = found.mice.iter().map(|(m, _)| *m).collect();
    let c = mouse::current(&home, &now);
    if c.mice.keys().any(|m| m.solaar()) {
        println!("{}", mouse::apply_solaar(&home, &c, &found)?);
    }
    Ok(0)
}

/// Before a setting that lives in the startup image is changed. A waiting
/// version has its own image, built already with the setting as it was: after
/// the restart the setting would say one thing and the start do another
/// (5.165; PIN unlock has asked for the restart first all along).
fn startup_image_lock(l: &Layout) -> Result<Lock> {
    let lock = Lock::take_wait(&l.lock_file(), WAIT)?;
    if State::load(l).staged.is_some() {
        bail!("an update is waiting for a restart. Restart first, then do this again. Nothing was changed.");
    }
    Ok(lock)
}

fn fix_usb_wait(l: &Layout) -> Result<u8> {
    let dev = health::system_device().ok_or("the system drive could not be found")?;
    let Some(id) = health::usb_id_of(&dev) else {
        println!("The system drive ({dev}) is not connected over USB, so this fix does not apply. Nothing changed.");
        return Ok(0);
    };
    let file = Path::new("/").join(health::USB_QUIRK_FILE);
    let before = util::read_opt(&file);
    if before.as_deref().map(|c| health::quirk_covers(c, &id)).unwrap_or(false) {
        println!("The USB drive ({id}) already uses plain storage mode. Nothing changed.");
        return Ok(0);
    }
    let _lock = startup_image_lock(l)?;
    util::write_atomic(&file, health::usb_quirk_conf(&id, "'discovery fix usb-wait'").as_bytes(), 0o644)?;
    println!("USB drive {id}: plain storage mode. Rebuilding the startup image (about a minute)");
    fix_step("usb-wait", 2);
    if util::run_tty(&["mkinitcpio", "-P"], &[])? != 0 {
        match before {
            Some(b) => util::write_atomic(&file, b.as_bytes(), 0o644)?,
            None => std::fs::remove_file(&file)?,
        }
        bail!("the startup image could not be rebuilt, so the setting was taken back out");
    }
    window::result();
    flair::shine("\nDone. At the next restart the unlock screen should answer within a few seconds.");
    hint!("To undo: sudo discovery fix usb-wait --undo");
    Ok(0)
}

/// Remove the store copy of Steam (or put it back with --undo). Its data in
/// ~/.var/app is left alone, as flatpak does without --delete-data.
/// Repair Flatpak's store of downloaded files and try failed apps again (5.24).
fn fix_android_store() -> Result<u8> {
    if !android::microg_bundle_old(Path::new("/")) {
        println!("Android already has the small microG bundle. Nothing changed.");
        return Ok(0);
    }
    hint!("Swapping microG for its small bundle. Android restarts while this runs (a minute or two)");
    window::detail("Android restarts while this runs.");
    setup::microg_to_minimal()?;
    // Their drawer entries go too (Waydroid only adds, it never tidies).
    if let Ok(rd) = std::fs::read_dir("/home") {
        for e in rd.flatten() {
            for id in ["com.android.vending", "com.aurora.adroid", "com.aurora.services"] {
                let _ = std::fs::remove_file(e.path().join(format!(".local/share/applications/waydroid.{id}.desktop")));
            }
        }
    }
    setup::kick_android_pending();
    flair::shine("\nDone. Google Play Store, Aurora Droid and Aurora Services are gone from your apps; microG stays.");
    Ok(0)
}

// ------------------------------------------------------------------ android

fn android_cmd(args: &[String], rest: &[String]) -> Result<u8> {
    let root = Path::new("/");
    match rest.first().map(|s| s.as_str()) {
        None | Some("folders") => {
            let me = std::env::var("USER").unwrap_or_default();
            let mine: Vec<_> = android::load(root).into_iter().filter(|s| s.user == me).collect();
            if mine.is_empty() {
                println!("No folders are shared with Android. Share one with: discovery android share FOLDER");
            } else {
                println!("Folders Android can see (in its Files app, under {}):", android::SHARE_DIR);
                for s in mine {
                    println!("  {}  →  {}/{}", s.path.display(), android::SHARE_DIR, android::name_in_android(&s.path));
                }
            }
            println!("\nPhone-chip apps: {}", android::arm_layer(root).map(|l| format!("on ({l})")).unwrap_or_else(|| "off".into()));
            println!("Stops by itself when no app is open: {}", if android::autostop(root) { "on" } else { "off" });
            if android::microg_bundle_old(root) {
                println!("\nAndroid has the old microG bundle (Play Store and Aurora icons). 'sudo discovery fix android-store' swaps it.");
            }
            Ok(0)
        }
        Some(verb @ ("share" | "unshare")) => {
            let Some(folder) = rest.get(1) else { bail!("Which folder? For example: discovery android {verb} ~/Documents") };
            // Make the path whole before sudo, which keeps the folder we are in.
            // A shared folder that was deleted since can still be taken out (5.50).
            let abs = match std::fs::canonicalize(folder) {
                Ok(p) => p,
                Err(_) if verb == "unshare" => std::path::absolute(folder).map_err(|_| util::Error(format!("{folder} is not a folder here")))?,
                Err(_) => bail!("{folder} is not a folder here"),
            };
            let mut again: Vec<String> = vec!["android".into(), verb.into(), abs.to_string_lossy().to_string()];
            again.extend(rest.iter().skip(2).cloned());
            let _ = args;
            as_root(&again, || {
                let Some(user) = calling_user() else { bail!("run this from your own account (with sudo), not as root") };
                let Some((_, _, home)) = android::account(root, &user) else { bail!("there is no account called {user}") };
                let mut list = android::load(root);
                if verb == "unshare" {
                    let Some(i) = list.iter().position(|s| s.user == user && s.path == abs) else {
                        println!("{} was not shared with Android. Nothing changed.", abs.display());
                        return Ok(0);
                    };
                    let sh = list.remove(i);
                    android::unmount(&sh)?;
                    android::save(root, &list)?;
                    println!("Android can no longer see {}. The folder itself is untouched.", abs.display());
                    return Ok(0);
                }
                if !abs.is_dir() {
                    bail!("{} is not a folder", abs.display());
                }
                android::check_folder(&home, &abs).map_err(util::Error)?;
                if let Some(sh) = list.iter().find(|s| s.user == user && s.path == abs) {
                    // Put back if it dropped out since (nothing happens when it works).
                    android::mount(sh)?;
                    println!("{} is already shared with Android.", abs.display());
                    return Ok(0);
                }
                let name = android::name_in_android(&abs);
                if list.iter().any(|s| s.user == user && android::name_in_android(&s.path) == name) {
                    bail!("another folder called {name} is already shared. Stop sharing that one first, or rename one of them");
                }
                // The helper that shares a folder (bindfs) is not among the
                // system's own packages: it is built from the AUR the first
                // time a folder is shared (5.62; until then it was asked for
                // with pacman, which never has it).
                if !util::have("bindfs") {
                    println!("Getting the folder-sharing helper (once; a few minutes, needs the internet)");
                    if let Err(e) = setup::aur_host("bindfs") {
                        util::log(&format!("bindfs: {e}"));
                        bail!("the folder-sharing helper could not be set up just now (is the computer online?). Nothing was changed; try again later");
                    }
                }
                let sh = android::Share { user: user.clone(), path: abs.clone() };
                android::mount(&sh)?;
                list.push(sh.clone());
                // Never shared without being on the list (a full drive): it
                // could be seen in Android but not taken out again.
                if let Err(e) = android::save(root, &list) {
                    let _ = android::unmount(&sh);
                    return Err(e);
                }
                let _ = util::run(&["systemctl", "enable", android::SERVICE]);
                println!("Shared. In Android it is {}/{} (Files app). If Android is open, close it and open it again to see it.", android::SHARE_DIR, name);
                Ok(0)
            })
        }
        Some("arm") => {
            let (on, other) = match rest.get(1).map(|s| s.as_str()) {
                Some("on") => (true, false),
                Some("other") => (true, true),
                Some("off") => (false, false),
                _ => {
                    println!("Phone-chip apps: {}", android::arm_layer(root).map(|l| format!("on ({l})")).unwrap_or_else(|| "off".into()));
                    println!("Change with: discovery android arm on|off|other ('other' tries the second translation layer)");
                    return Ok(0);
                }
            };
            as_root(args, || {
                println!("Android restarts while this runs (a minute or two)");
                setup::stop_android();
                setup::android_arm(on, other)?;
                println!("{}", match android::arm_layer(root) {
                    Some(l) => format!("Done. Apps made only for phone chips can be installed now ({l})."),
                    None => "Done. The translation layer for phone apps is out.".into(),
                });
                Ok(0)
            })
        }
        Some("clipboard") => {
            let now = android::clipboard_on();
            let on = match rest.get(1).map(|s| s.as_str()) {
                Some("on") => true,
                Some("off") => false,
                _ => {
                    println!("Copy and paste between Android and the desktop: {}", if now { "on" } else { "off" });
                    return Ok(0);
                }
            };
            as_root(args, || {
                let code = if on {
                    discovery_core::pkg::run_tty(&["pacman", "-S", "--needed", "--noconfirm", android::CLIPBOARD_PACKAGES[0], android::CLIPBOARD_PACKAGES[1]])?
                } else if util::run(&["pacman", "-Q", "python-pyclip"]).map(|o| o.code == 0).unwrap_or(false) {
                    discovery_core::pkg::run_tty(&["pacman", "-R", "--noconfirm", "python-pyclip"])?
                } else {
                    0
                };
                if code != 0 {
                    bail!("the change could not be made (pacman returned {code})");
                }
                setup::stop_android();
                println!("{} It takes effect the next time Android starts.", if on { "Copy and paste between Android and the desktop is on." } else { "Copy and paste between Android and the desktop is off." });
                Ok(0)
            })
        }
        Some("autostop") => match rest.get(1).map(|s| s.as_str()) {
            Some(v @ ("on" | "off")) => {
                let on = v == "on";
                as_root(args, || {
                    let f = root.join(android::AUTOSTOP_OFF);
                    if on {
                        let _ = std::fs::remove_file(&f);
                        println!("Android stops by itself {} minutes after its last app closes.", android::AUTOSTOP_MINUTES);
                    } else {
                        if let Some(d) = f.parent() {
                            std::fs::create_dir_all(d)?;
                        }
                        util::write_atomic(&f, b"Android keeps running until it is stopped (discovery android autostop on).\n", 0o644)?;
                        println!("Android keeps running until you stop it.");
                    }
                    Ok(0)
                })
            }
            _ => {
                println!("Android stops by itself when no app is open: {}", if android::autostop(root) { "on" } else { "off" });
                Ok(0)
            }
        },
        Some("windows") => match rest.get(1).map(|s| s.as_str()) {
            Some(v @ ("own" | "full")) => {
                let on = v == "own";
                as_root(args, || {
                    setup::stop_android();
                    setup::android_own_windows(on)?;
                    println!("{}", if on { "Android apps open in their own windows." } else { "Android apps open inside Android's full screen." });
                    Ok(0)
                })
            }
            _ => {
                let own = util::read_opt(Path::new("/var/lib/waydroid/waydroid.cfg")).is_some_and(|c| android::own_windows(&c));
                println!("Android apps open {}. Change with: discovery android windows own|full", if own { "in their own windows" } else { "inside Android's full screen" });
                Ok(0)
            }
        },
        // Every two minutes while Android may be running (discovery-android-idle.timer).
        Some("idle-check") => {
            if !util::is_root() {
                bail!("this is run by the system and needs administrator rights");
            }
            let since = root.join(android::IDLE_SINCE);
            // Asking Waydroid starts Python: only while one of its programs runs (5.46).
            if !android::autostop(root) || !android::running() {
                let _ = std::fs::remove_file(&since);
                return Ok(0);
            }
            let dump = util::run_env(&["waydroid", "shell"], &[], Some(b"dumpsys activity activities\n")).ok().filter(|o| o.code == 0).map(|o| o.out).unwrap_or_default();
            if dump.trim().is_empty() || !android::is_idle(&dump) {
                let _ = std::fs::remove_file(&since);
                return Ok(0);
            }
            let now = util::now_unix();
            match util::read_opt(&since).and_then(|t| t.trim().parse::<i64>().ok()) {
                Some(t) if t > now => {
                    util::write_atomic(&since, now.to_string().as_bytes(), 0o644)?;
                }
                Some(t) if now.saturating_sub(t) >= android::AUTOSTOP_MINUTES * 60 => {
                    util::log("android: no Android app open for a while, stopping Android");
                    setup::stop_android();
                    let _ = std::fs::remove_file(&since);
                }
                Some(_) => {}
                None => {
                    if let Some(d) = since.parent() {
                        std::fs::create_dir_all(d)?;
                    }
                    util::write_atomic(&since, now.to_string().as_bytes(), 0o644)?;
                }
            }
            Ok(0)
        }
        // Which Android apps are in the app list (yours to pick, 5.28).
        Some("apps") => {
            let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
            android::tidy_launchers(&home, Path::new("/usr/share/applications"));
            let list = android::launchers(&home, Path::new("/usr/share/applications"));
            if list.is_empty() {
                println!("No Android apps yet.");
            }
            for (file, name, shown) in list {
                println!("  {} {:<32} {}", if shown { "shown " } else { "hidden" }, name, file);
            }
            println!("\nShow one in your app list: discovery android show FILE (hide FILE hides it again)");
            Ok(0)
        }
        Some(v @ ("show" | "hide")) => {
            let Some(file) = rest.get(1) else { bail!("Which app? 'discovery android apps' lists them") };
            if file.contains('/') || !file.ends_with(".desktop") {
                bail!("give the file name 'discovery android apps' shows, such as waydroid.org.fdroid.fdroid.desktop");
            }
            let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
            android::set_shown(&home, file, v == "show")?;
            Ok(0)
        }
        // When the applications folder changes (discovery-android-launchers.path).
        Some("tidy") => {
            let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
            android::tidy_launchers(&home, Path::new("/usr/share/applications"));
            Ok(0)
        }
        Some("start") => {
            let _ = std::process::Command::new("waydroid").args(["session", "start"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
            println!("Android is starting.");
            Ok(0)
        }
        Some("stop") => {
            let _ = util::run(&["waydroid", "session", "stop"]);
            println!("Android stopped.");
            Ok(0)
        }
        Some("open") => {
            let _ = std::process::Command::new("waydroid").args(["show-full-ui"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
            Ok(0)
        }
        Some("remove") => {
            let Some(pkg) = rest.get(1) else { bail!("Which app? Give its package name, such as com.kilonotes") };
            if !pkg.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
                bail!("'{pkg}' is not an Android app name");
            }
            if util::run(&["waydroid", "app", "remove", pkg])?.code != 0 {
                bail!("{pkg} could not be removed. Is Android running? ('discovery android start')");
            }
            let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
            let _ = android::set_shown(&home, &format!("waydroid.{pkg}.desktop"), false);
            println!("Removed {pkg} from Android.");
            Ok(0)
        }
        Some("reset") => {
            if !rest.iter().any(|a| a == "--yes") {
                println!("This removes every Android app and its data, and starts Android over. Shared folders and your files are not touched.");
                println!("To go ahead: discovery android reset --yes");
                return Ok(0);
            }
            as_root(args, || {
                let Some(user) = calling_user() else { bail!("run this from your own account (with sudo), not as root") };
                let Some((_, _, home)) = android::account(root, &user) else { bail!("there is no account called {user}") };
                setup::stop_android();
                let _ = util::run(&["waydroid", "container", "stop"]);
                // Shared folders first, so nothing of yours can be reached from Android's storage.
                for sh in android::load(root).iter().filter(|s| s.user == user) {
                    android::unmount(sh)?;
                    if util::is_mountpoint(&android::target(&home, &sh.path)) {
                        bail!("{} is still shared and could not be taken out; nothing was removed", sh.path.display());
                    }
                }
                let data = home.join(".local/share/waydroid/data");
                if data.exists() {
                    util::run_ok(&["rm", "-rf", "--one-file-system", util::path_str(&data)])?;
                }
                if let Ok(rd) = std::fs::read_dir(home.join(".local/share/applications")) {
                    for e in rd.flatten() {
                        let f = e.file_name().to_string_lossy().to_string();
                        if f.starts_with("waydroid.") && f.ends_with(".desktop") {
                            let _ = std::fs::remove_file(e.path());
                        }
                    }
                }
                // The app stores picked when installing go in again.
                let _ = std::fs::remove_file(home.join(".local/state/discovery/android-apps-installed"));
                let _ = util::run(&["systemctl", "restart", "waydroid-container.service"]);
                println!("Android is reset. Open it again to start over; the app stores you picked go back in, and shared folders come back after the next restart.");
                Ok(0)
            })
        }
        // At start-up (discovery-android-shares.service).
        Some("mount-all") => {
            if !util::is_root() {
                bail!("this is run by the system and needs administrator rights");
            }
            for sh in android::load(root) {
                if let Err(e) = android::mount(&sh) {
                    util::log(&format!("android: {e}"));
                }
            }
            Ok(0)
        }
        Some(other) => bail!("'discovery android {other}' is not a command. Try: discovery android (and 'discovery help' for the rest)"),
    }
}

fn fix_app_store(l: &Layout) -> Result<u8> {
    hint!("Checking the app store's downloaded files (this can take a few minutes)");
    if util::run_tty(&["flatpak", "repair", "--system"], &[])? != 0 {
        bail!("the app store's files could not be repaired ('flatpak repair --system' failed)");
    }
    hint!("\nDownloading again anything that was thrown away");
    fix_step("app-store", 2);
    let all_updated = util::run_tty(&["flatpak", "update", "--system", "--noninteractive", "-y"], &[])? == 0;
    window::result();
    fix_step("app-store", 3);
    if !all_updated {
        println!("Some store apps could not be updated (is the computer online?). Carrying on.");
    }
    if setup::queue_file(l).exists() {
        setup::edit_queue(l, |q| {
            for j in q.jobs.iter_mut().filter(|j| !j.done) {
                j.attempts = 0;
            }
            Ok(())
        })?;
        start_setup();
        println!("\nRepaired. Apps that could not be set up are being tried again in the background.");
    } else {
        println!("\nRepaired.");
    }
    Ok(0)
}

/// Try the apps that could not be set up again (5.42). A package lock left
/// behind by a stopped install is cleared first, but only when no install
/// is running.
fn fix_apps(l: &Layout) -> Result<u8> {
    let lock = discovery_core::pkg::db_lock();
    if lock.exists() && !discovery_core::pkg::pacman_running() {
        println!("Clearing a lock left behind by an install that was stopped.");
        discovery_core::pkg::wait_free(&mut |m| println!("{m}\u{2026}"))?;
    }
    fix_step("apps", 2);
    window::result();
    let mut n = 0;
    if setup::queue_file(l).exists() {
        setup::edit_queue(l, |q| {
            for j in q.jobs.iter_mut().filter(|j| !j.done) {
                if j.attempts >= setup::MAX_ATTEMPTS {
                    n += 1;
                }
                j.attempts = 0;
                j.waits = 0;
            }
            Ok(())
        })?;
        start_setup();
    }
    println!("{}", if n == 0 { "Nothing had failed. Apps still waiting carry on in the background.".to_string() } else { format!("Trying {n} again in the background. Ground Control shows how it is going.") });
    Ok(0)
}

/// Drives DiscoveryOS opens at startup that are plugged in but not open.
fn drives_not_open() -> Vec<(String, String, String)> {
    let tab = util::read_opt(Path::new("/etc/fstab")).unwrap_or_default();
    discovery_core::drives::not_open(&tab, &|uuid| Path::new("/dev/disk/by-uuid").join(uuid).exists(), &|at| util::run(&["mountpoint", "-q", at]).map(|o| o.code == 0).unwrap_or(true))
}

/// Open a second drive that did not open at startup (5.62). First simply
/// tried again; then the drive's own check is run in its careful mode (it
/// only clears the "in use" mark Windows leaves, or replays an unfinished
/// write, and never deletes files), and it is tried once more.
fn fix_drive_open() -> Result<u8> {
    let list = drives_not_open();
    if list.is_empty() {
        println!("Every drive is open. Nothing to do.");
        return Ok(0);
    }
    let mut left = 0;
    for (uuid, at, kind) in list {
        let name = at.rsplit('/').next().unwrap_or("").to_string();
        let dev = format!("/dev/disk/by-uuid/{uuid}");
        let _ = std::fs::create_dir_all(&at);
        let open = |at: &str| util::run(&["mount", at]).map(|o| o.code == 0).unwrap_or(false);
        if !open(&at) {
            println!("Checking the drive \"{name}\"");
            match kind.as_str() {
                "ntfs3" | "ntfs" => {
                    // Arch moved it out of ntfs-3g into a package of its own.
                    if !util::have("ntfsfix") {
                        let _ = discovery_core::pkg::run(&["pacman", "-S", "--needed", "--noconfirm", "ntfsprogs"]);
                    }
                    let _ = util::run(&["ntfsfix", "-d", &dev]);
                }
                "ext4" => {
                    let _ = util::run(&["e2fsck", "-p", &dev]);
                }
                "exfat" => {
                    let _ = util::run(&["fsck.exfat", "-p", &dev]);
                }
                _ => {}
            }
            if !open(&at) {
                left += 1;
                eprintln!("The drive \"{name}\" still could not be opened.");
                continue;
            }
        }
        println!("The drive \"{name}\" is open again.");
    }
    if left > 0 {
        bail!("a drive still could not be opened. Its files were not changed. If Windows used it last, it may need Windows to shut it down fully; otherwise the drive may be failing (Ground Control \u{203a} Help and guide)");
    }
    Ok(0)
}

fn fix_steam_twice(undo: bool) -> Result<u8> {
    let id = health::STEAM_FLATPAK;
    if undo {
        if util::run_tty(&["flatpak", "install", "-y", "--noninteractive", "--system", "flathub", id], &[])? != 0 {
            bail!("the store copy of Steam could not be installed again (is the computer online?)");
        }
        println!("\nThe store copy of Steam is back.");
        return Ok(0);
    }
    let (system, users) = health::steam_flatpaks(Path::new("/"));
    if !system && users.is_empty() {
        println!("There is no store copy of Steam. Nothing changed.");
        return Ok(0);
    }
    if system && util::run_tty(&["flatpak", "uninstall", "-y", "--noninteractive", "--system", id], &[])? != 0 {
        bail!("the store copy of Steam could not be removed");
    }
    for u in &users {
        if util::run_tty(&["runuser", "-u", u, "--", "flatpak", "uninstall", "-y", "--noninteractive", "--user", id], &[])? != 0 {
            bail!("the store copy of Steam for {u} could not be removed");
        }
    }
    flair::shine("\nDone. One Steam is left: the system one. Games installed through the store copy are still in");
    println!("~/.var/app/com.valvesoftware.Steam/.local/share/Steam: add that folder in Steam's Settings, Storage, to keep playing them.");
    Ok(0)
}

/// Give an existing install the drive names new installs get. Only the names
/// change; nothing that starts the computer looks at them.
fn fix_drive_names(undo: bool) -> Result<u8> {
    let (fs_label, luks_label) = if undo { ("discovery", "discovery-locked") } else { (layout::FS_LABEL, layout::LUKS_LABEL) };
    let part = health::system_device().ok_or("the system drive could not be found")?;
    let field = |dev: &str, tag: &str| util::run(&["blkid", "-s", tag, "-o", "value", dev]).map(|o| o.out.trim().to_string()).unwrap_or_default();
    let mut changed = 0;
    if field(&part, "TYPE") == "crypto_LUKS" && field(&part, "LABEL") != luks_label {
        util::run_ok(&["cryptsetup", "config", "--label", luks_label, &part]).map_err(|e| format!("the drive lock could not be renamed: {e}"))?;
        println!("The drive lock on {part} is now called \"{luks_label}\".");
        changed += 1;
    }
    let current = util::run(&["btrfs", "filesystem", "label", "/"]).map(|o| o.out.trim().to_string()).unwrap_or_default();
    if current != fs_label {
        util::run_ok(&["btrfs", "filesystem", "label", "/", fs_label]).map_err(|e| format!("the system drive could not be renamed: {e}"))?;
        println!("The system drive is now called \"{fs_label}\".");
        changed += 1;
    }
    if changed == 0 {
        println!("The drive already has those names. Nothing changed.");
    } else if !undo {
        println!("\nRepair mode on a USB stick from build 4.2 or later finds it under the new name.\nTo undo: sudo discovery fix drive-names --undo");
    }
    Ok(0)
}

/// Whether the computer's own startup menu starts this installation.
fn in_firmware_menu(l: &Layout, efibootmgr_out: &str) -> bool {
    bootentry::device_of(&l.esp).ok().and_then(|dev| bootentry::present(&dev)).unwrap_or_else(|| has_boot_entry(efibootmgr_out))
}

fn fix_boot_entry(l: &Layout) -> Result<u8> {
    if !Path::new("/sys/firmware/efi/efivars").is_dir() {
        bail!("this computer was not started in UEFI mode, so its startup menu cannot be changed from here");
    }
    let recovery = recovery::write_entry(l);
    match &recovery {
        Ok(true) => println!("\"DiscoveryOS: Recovery\" is in the startup menu again."),
        Ok(false) => {}
        Err(e) => println!("The recovery entry could not be written: {e}"),
    }
    fix_step("boot-entry", 2);
    // What did not work is said beside what did.
    let outcome = || {
        window::result();
        if let (Err(e), true) = (&recovery, window::on()) {
            println!("The recovery entry could not be written: {e}");
        }
    };
    if util::run(&["efibootmgr"]).map(|o| in_firmware_menu(l, &o.out)).unwrap_or(false) {
        outcome();
        println!("\"DiscoveryOS\" is already in the computer's startup menu. Nothing else to do.");
        return Ok(0);
    }
    let esp = format!("--esp-path={}", l.esp.display());
    if secure::keys_exist() {
        // bootctl installs the signed copies of the boot loader when they are there.
        secure::sign_loader_copies(Path::new("/"));
    }
    let code = util::run_tty(&["bootctl", &esp, "--no-variables", "install"], &[])?;
    if code != 0 {
        bail!("the boot loader could not be put back (bootctl returned {code}). Use Repair mode on the USB stick");
    }
    if let Err(e) = bootentry::device_of(&l.esp).and_then(|dev| bootentry::add(&dev)) {
        bail!("the startup menu entry could not be added: {e}. Pick the drive in the firmware's startup menu once, or use Repair mode on the USB stick");
    }
    outcome();
    println!("\n\"DiscoveryOS\" is back in the computer's startup menu.");
    Ok(0)
}

// ------------------------------------------------------------------ recovery

const RECOVERY_MENU: &[&str] = &[
    "Start the desktop as usual",
    "Go back to the version before this one",
    "Undo the last package change",
    "Put settings back as they were at an earlier start",
    "Check this computer",
    "Repair the startup menu",
    "Sign in at a command line",
    "Restart",
    "Power off",
];

/// The recovery menu. Started by the system when "DiscoveryOS: Recovery" was
/// picked in the startup menu (--if-picked), or by hand.
fn recovery_cmd(l: &Layout, args: &[String], rest: &[String]) -> Result<u8> {
    let first = rest.first().map(|s| s.as_str());
    match first {
        // Early in startup: open the menu in place of the sign-in screen.
        Some("--if-picked") => internal(l, || {
            // Once per startup: "Start the desktop" must not bring the menu back.
            let shown = Path::new("/run/discovery/recovery-shown");
            if recovery::picked() && !shown.exists() {
                let _ = std::fs::create_dir_all("/run/discovery");
                std::fs::write(shown, b"")?;
                util::log("recovery was picked in the startup menu");
                util::run_ok(&["systemctl", "--no-block", "isolate", "discovery-recovery.target"])?;
            }
            Ok(0)
        }),
        Some("--restart") => as_root(args, || {
            let _ = recovery::write_entry(l);
            if !recovery::entry_ok(l) {
                bail!("the recovery entry is not in the startup menu yet. Try: sudo discovery fix boot-entry");
            }
            if !rest.iter().any(|a| a == "--yes") && !yes_no("Restart now into the recovery menu? Save your work first.", "Restart now", "Not now")? {
                println!("Nothing changed.");
                return Ok(0);
            }
            window::doing("restarting into the recovery menu");
            util::run_ok(&["bootctl", "set-oneshot", recovery::ENTRY_NAME])?;
            util::run_ok(&["systemctl", "reboot"])?;
            Ok(0)
        }),
        // In place of systemd's emergency shell (5.87): starting stopped part
        // way, after the drive was unlocked. Say so plainly, then the menu.
        Some("--emergency") => as_root(args, || {
            util::log("starting stopped part way: the recovery menu opened in place of the emergency shell");
            println!("\n  DiscoveryOS could not finish starting.");
            let failed = util::run(&["systemctl", "--failed", "--plain", "--no-legend", "--no-pager"]).map(|o| o.out).unwrap_or_default();
            let names: Vec<&str> = failed.lines().filter_map(|l| l.split_whitespace().next()).take(5).collect();
            if !names.is_empty() {
                println!("  What stopped: {}", names.join(", "));
            }
            // An update on its first starts: with nobody there, or nobody who
            // knows what to pick, its tries run out by themselves and the
            // version before comes back (5.179).
            if let (Ok(booted), Ok(())) = (deploy::booted_id(), deploy::ensure_esp(l)) {
                if restart_helps(&deploy::entries(l), &booted) {
                    use std::io::Write;
                    print!("  This version is new: the computer restarts by itself in a minute, and after\n  three tries the version you had before comes back. Press Enter for a menu: ");
                    std::io::stdout().flush()?;
                    if !a_key_within(60) {
                        util::log("nobody answered: restarting");
                        util::run_ok(&["systemctl", "--no-block", "reboot"])?;
                        // Ending here would start the menu's stand-in meanwhile.
                        std::thread::sleep(Duration::from_secs(60));
                        return Ok(0);
                    }
                }
            }
            println!("  Try 1 first. If it keeps stopping here, 2 goes back to the version before.");
            recovery_menu(l)
        }),
        Some(other) => bail!("'{other}' is not a recovery option. Try: discovery recovery"),
        None => as_root(args, || recovery_menu(l)),
    }
}

fn capital(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// `yes` and `no` are what the buttons say in Ground Control.
fn yes_no(question: &str, yes: &str, no: &str) -> Result<bool> {
    use std::io::Write;
    if window::on() {
        return Ok(window::confirm(question, yes, no));
    }
    print!("{question} [y/N] ");
    std::io::stdout().flush()?;
    let mut a = String::new();
    std::io::stdin().read_line(&mut a)?;
    Ok(matches!(a.trim(), "y" | "Y" | "yes" | "Yes"))
}

/// Whether the recovery menu ends when its input does (Ctrl-D), the
/// `ends`-th time in a row.
fn recovery_menu_ends(nothing_behind: bool, ends: u32) -> bool {
    !nothing_behind || ends >= 20
}

/// Enter was pressed within so many seconds (and is taken). A keyboard that
/// is not there is one that nobody presses.
fn a_key_within(secs: u64) -> bool {
    let until = std::time::Instant::now() + Duration::from_secs(secs);
    let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
        // SAFETY: one pollfd that lives on the stack.
        let n = unsafe { libc::poll(&mut p, 1, left.as_millis() as i32) };
        if n > 0 && p.revents & libc::POLLIN != 0 {
            let mut a = String::new();
            return std::io::stdin().read_line(&mut a).is_ok_and(|n| n > 0);
        }
        if n != 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    false
}

fn recovery_menu(_l: &Layout) -> Result<u8> {
    use std::io::Write;
    let exe = std::env::current_exe()?;
    let me = util::path_str(&exe).to_string();
    let at_startup = !unit_is("is-active", "graphical.target", "active");
    // Started by the system in place of the sign-in screen, there is nothing
    // behind this menu: when it ended, the screen stayed dark until the power
    // button was held. So there Ctrl-C (pressed to stop a step that takes
    // long) stops that step only, and Ctrl-D or q ask again. Opened by hand,
    // all three leave it as before.
    let nothing_behind = at_startup && std::os::unix::process::parent_id() == 1;
    if nothing_behind {
        // SAFETY: the handler only stores a number. The steps get Ctrl-C as always.
        unsafe { libc::signal(libc::SIGINT, note_a_stop as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
    let mut ends = 0;
    loop {
        let r = discovery_core::release::Release::load();
        let version = deploy::booted_id().map(|id| deploy::id_when(&id)).unwrap_or_default();
        println!("\n  DiscoveryOS {} recovery", r.version);
        if !version.is_empty() {
            println!("  Running the system version from {version}\n");
        }
        for (n, item) in RECOVERY_MENU.iter().enumerate() {
            if n == 0 && !at_startup {
                continue;
            }
            println!("   {}. {}", n + 1, item);
        }
        print!("\n  Type a number and press Enter{}: ", if at_startup { "" } else { " (q to leave)" });
        std::io::stdout().flush()?;
        let mut a = String::new();
        if std::io::stdin().read_line(&mut a)? == 0 {
            // (A keyboard that is really gone ends every read at once: then it does end.)
            ends += 1;
            if recovery_menu_ends(nothing_behind, ends) {
                return Ok(0);
            }
            println!();
            continue;
        }
        ends = 0;
        println!();
        let step = |argv: &[&str]| {
            if let Err(e) = util::run_tty(argv, &[]) {
                println!("That did not work: {e}");
            }
        };
        match a.trim() {
            "1" if at_startup => match util::run_ok(&["systemctl", "--no-block", "isolate", "graphical.target"]) {
                Ok(_) => return Ok(0),
                // Said here, with the menu still there to pick something else from.
                Err(e) => println!("The desktop could not be started: {e}"),
            },
            "q" if nothing_behind => println!("Type one of the numbers shown."),
            "1" | "q" => return Ok(0),
            "2" => step(&[&me, "back"]),
            "3" => step(&[&me, "undo"]),
            "4" => step(&[&me, "undo", "settings"]),
            "5" => step(&[&me, "doctor"]),
            "6" => step(&[&me, "fix", "boot-entry"]),
            "7" => {
                println!("Sign in with your own name and password. Type 'exit' to come back to this menu.\n");
                step(&["/bin/login"]);
            }
            "8" => step(&["systemctl", "reboot"]),
            "9" => step(&["systemctl", "poweroff"]),
            "" => {}
            _ => println!("Type one of the numbers shown."),
        }
    }
}

// ------------------------------------------------------------------ AppArmor

fn apparmor_cmd(args: &[String], rest: &[String]) -> Result<u8> {
    match rest.first().map(|s| s.as_str()) {
        // Run by apparmor.service at a start: 1 when AppArmor has to load its profiles itself.
        Some("--start") => Ok(u8::from(!apparmor::start())),
        // Run by discovery-apparmor.service after AppArmor loads its profiles.
        Some("--apply") => {
            if let Err(e) = apparmor::apply() {
                util::log(&format!("apparmor: {e}"));
            }
            Ok(0)
        }
        Some("on") => as_root(args, || {
            apparmor::set(true)?;
            if apparmor::kernel_on() {
                println!("AppArmor is on: network services are guarded, other programs are only watched.");
            } else {
                println!("AppArmor turns on with the next update ('sudo discovery update' does it now).");
            }
            Ok(0)
        }),
        Some("off") => as_root(args, || {
            apparmor::set(false)?;
            println!("AppArmor is off: no program is guarded or watched. Turn it back on with: sudo discovery apparmor on");
            Ok(0)
        }),
        None => {
            match (apparmor::wanted(), apparmor::status()) {
                (false, _) => println!("Off (turn it on with: sudo discovery apparmor on)."),
                (true, Some(s)) if util::is_root() => println!("On: {} network service(s) guarded, {} other programs watched (they are never blocked).", s.enforce, s.complain),
                (true, Some(_)) => println!("On: network services are guarded, other programs are only watched. 'sudo discovery apparmor' counts them."),
                (true, None) => println!("Not on yet: it turns on with the next update ('sudo discovery update' does it now)."),
            }
            Ok(0)
        }
        Some(other) => bail!("'{other}' is not an AppArmor option. Try: discovery apparmor on or off"),
    }
}

// ------------------------------------------------------------------ read-only system files

fn read_only_cmd(l: &Layout, args: &[String], rest: &[String]) -> Result<u8> {
    match rest.first().map(|s| s.as_str()) {
        // Run by the system and by pacman's hooks.
        Some("--at-boot") => {
            // Before the sign-in screen starts, and while /etc can be written.
            upgrade_sign_in_once();
            if let Err(e) = readonly::at_boot() {
                util::log(&format!("read-only: {e}"));
            }
            Ok(0)
        }
        Some("--unlock-for-pacman") => {
            if let Err(e) = readonly::unlock_for_pacman() {
                eprintln!("DiscoveryOS: {e}");
                return Ok(1);
            }
            Ok(0)
        }
        Some("--relock") => {
            // Run by pacman's lock hook, while pacman still holds its lock.
            readonly::relock_after_pacman();
            Ok(0)
        }
        Some("--relock-startup") => {
            // pacman's very last hook (after Secure Boot signing has written its files).
            readonly::relock_esp_after_pacman();
            Ok(0)
        }
        Some(w @ ("--hold-startup" | "--release-startup")) => {
            // Run by discovery-fwupd-hold.service (5.30): the firmware updater writes its
            // files to the startup partition, so it stays open while it runs.
            if !util::is_root() {
                bail!("this is run by the system and needs administrator rights");
            }
            let name = rest.get(1).map(|s| s.as_str()).unwrap_or("");
            if w == "--hold-startup" {
                readonly::hold_esp(name)?;
            } else {
                readonly::release_esp(name);
            }
            Ok(0)
        }
        Some("--run") => {
            // A command typed in a terminal that writes to the system files or
            // the startup partition (sbctl, bootctl, mkinitcpio, locale-gen …):
            // the terminal asked first, so open both for as long as it runs,
            // with an undo copy taken before (build 5.31).
            if !util::is_root() {
                bail!("this needs administrator rights: sudo discovery read-only --run COMMAND");
            }
            let mut cmd: &[String] = &rest[1..];
            if cmd.first().map(|s| s.as_str()) == Some("--") {
                cmd = &cmd[1..];
            }
            let Some((prog, args)) = cmd.split_first() else {
                bail!("which command? For example: sudo discovery read-only --run sbctl sign-all");
            };
            next_version_misses_it(l);
            match undo::take(l, &format!("ran {prog} by hand")) {
                Ok(_) => eprintln!("DiscoveryOS: saved a copy of the system first ('discovery undo' returns to it)."),
                Err(e) => eprintln!("DiscoveryOS: could not save an undo copy ({e}). Continuing."),
            }
            let hold = readonly::Unlocked::take();
            // Ctrl-C stops the command, not this: stopped together with it,
            // nothing locked the files again until the next health check.
            let (status, stop) = sitting_out_a_stop(|| std::process::Command::new(prog).args(args).status());
            drop(hold);
            match status {
                Ok(s) => Ok(match (s.code(), stop) {
                    (Some(code), _) => code.clamp(0, 255) as u8,
                    (None, Some(sig)) => 128 + sig as u8,
                    (None, None) => 1,
                }),
                Err(e) => {
                    eprintln!("{prog}: {e}");
                    Ok(127)
                }
            }
        }
        Some("--lock-startup") => {
            // Once per start, after the start was recorded as good.
            if util::is_root() {
                readonly::settle_esp();
            }
            Ok(0)
        }
        Some("on") => as_root(args, || {
            readonly::set(true)?;
            println!("System files are read-only again. Updates and pacman unlock them by themselves when they need to.");
            Ok(0)
        }),
        Some("off") => as_root(args, || {
            readonly::set(false)?;
            println!("System files stay writable. Turn it back on with: sudo discovery read-only on");
            Ok(0)
        }),
        Some("unlock") => as_root(args, || {
            // Changes made by hand are not tracked, so keep a copy to go back to first.
            match undo::take(l, "unlocked system files by hand") {
                Ok(_) => println!("Saved a copy of the system first ('discovery undo' returns to it)."),
                Err(e) => println!("Could not save an undo copy ({e}). Continuing."),
            }
            next_version_misses_it(l);
            readonly::unlock_until_restart()?;
            // A running firmware updater keeps the view of the drives it
            // started with; restart it so it sees the open partition (5.30).
            let _ = util::run(&["systemctl", "try-restart", "fwupd.service"]);
            println!("System files and the startup partition are writable until the next restart.");
            Ok(0)
        }),
        None => {
            if !readonly::wanted() {
                println!("Off: system files are writable (turn it on with: sudo discovery read-only on).");
            } else if readonly::root_is_ro() {
                println!("On: system files are read-only. Updates and pacman unlock them by themselves.");
                println!(
                    "The startup partition is {}.",
                    if readonly::esp_is_ro() {
                        "locked too"
                    } else if !readonly::esp_holders().is_empty() {
                        "writable while the firmware updater runs"
                    } else {
                        "writable right now (it locks once this start has been recorded)"
                    }
                );
                println!("To change them by hand until the next restart: sudo discovery read-only unlock");
            } else if readonly::unlocked_until_restart() {
                println!("Unlocked by hand until the next restart.");
            } else {
                println!("On, but writable right now (a change is running, or locking did not work; the next restart locks them).");
            }
            Ok(0)
        }
        Some(other) => bail!("'{other}' is not a read-only option. Try: discovery read-only on, off or unlock"),
    }
}

/// The version that starts next is there already, so what is done by hand to
/// this one's system files is not in it (a language made with locale-gen was
/// gone after the restart).
fn next_version_misses_it(l: &Layout) {
    let next = if State::load(l).staged.is_some() {
        "An update is waiting for a restart. It was prepared before this, so changes made to the system files now won't be in it"
    } else if deploy::going_back(l) {
        "The computer goes back to an earlier version at the next restart. Changes made to the system files now won't be in it"
    } else {
        return;
    };
    eprintln!("DiscoveryOS: {next}: make them again after the restart.");
}

// ------------------------------------------------------------------ firmware

/// `discovery firmware update` (build 5.31, also Ground Control › Updates):
/// firmware updates, with the startup partition held open for them (they put
/// their files there and finish during the next restart).
fn firmware_update() -> Result<u8> {
    if !util::have("fwupdmgr") {
        bail!("the firmware updater (fwupd) is not installed");
    }
    if policy::on_battery() {
        bail!("Plug in the charger first: firmware is only updated on mains power.");
    }
    // The hold is tied to this command: closing the window half-way no
    // longer leaves the startup partition open until the next restart.
    readonly::hold_esp_while_running("firmware")?;
    // A firmware updater started while the startup partition was locked
    // still sees it locked, so it starts over now that it is open.
    let _ = util::run(&["systemctl", "try-restart", "fwupd.service"]);
    let _ = util::run(&["fwupdmgr", "refresh", "--force"]);
    let r = util::run_tty(&["fwupdmgr", "update", "-y", "--no-reboot-check", "--no-unreported-check"], &[]);
    readonly::release_esp("firmware");
    match r? {
        0 => {
            println!("Firmware update installed. It finishes during the next restart: keep the charger in and let the computer restart by itself, even if the screen stays dark for a few minutes.");
            Ok(0)
        }
        2 => {
            println!("No firmware updates: this computer's firmware is up to date.");
            Ok(0)
        }
        code => bail!("The firmware update did not finish (fwupdmgr returned {code}). Nothing was changed. 'fwupdmgr get-updates' shows what is waiting."),
    }
}

// ------------------------------------------------------------------ rollback

fn rollback_cmd(l: &Layout, args: &[String], rest: &[String]) -> Result<u8> {
    match rest.first().map(|s| s.as_str()) {
        Some("--ok") => as_root(args, || {
            // Never at the same time as an update being prepared (both save the state).
            let _lock = Lock::take_wait(&l.lock_file(), 60)?;
            match deploy::answer_rollback(l)? {
                Some(id) => println!("Noted. You stay on this version; the update from {} is not prepared again.", deploy::id_when(&id)),
                None => println!("No update has failed to start. Nothing to do."),
            }
            Ok(0)
        }),
        Some("--report") => {
            let file = match rest.get(1) {
                Some(f) => PathBuf::from(f),
                // With the other reports to send, not loose in the home folder (5.50).
                None => {
                    let dir = discovery_core::bug::reports_dir(&home_dir()?);
                    std::fs::create_dir_all(&dir)?;
                    dir.join(format!("startup-report-{}.txt", util::fmt_time(util::now_unix(), "%Y-%m-%d_%H-%M", true)))
                }
            };
            rollback_report(l, &file)?;
            println!("{}", file.display());
            Ok(0)
        }
        None => {
            let Some(r) = deploy::rollback(l) else {
                println!("No update has failed to start. The computer is on the newest version it has.");
                return Ok(0);
            };
            println!("The update from {} did not start properly, so the computer went back to the", deploy::id_when(&r.failed));
            println!("version from {}. Nothing was lost: files, apps and settings are as they were.\n", deploy::id_when(&r.running));
            println!("What to do next:");
            println!("  Keep using this version (recommended)   sudo discovery failed-update --ok");
            println!("      Next week's update brings newer packages, which usually fix it.");
            println!("  Try the update again                    discovery update");
            println!("  Save a report to share                  discovery failed-update --report");
            Ok(0)
        }
        Some(other) => bail!("'{other}' is not an option here. Try: discovery failed-update"),
    }
}

/// What someone helping needs: the versions, and the warnings from the
/// starts that did not work.
fn rollback_report(l: &Layout, file: &Path) -> Result<()> {
    let mut text = String::new();
    let r = discovery_core::release::Release::load();
    text.push_str(&format!("DiscoveryOS build {}\n", r.title()));
    match deploy::rollback(l) {
        Some(rb) => text.push_str(&format!("Did not start: {}\nRunning now: {}\n", rb.failed, rb.running)),
        None => text.push_str("No failed update recorded.\n"),
    }
    let run = |argv: &[&str]| util::run(argv).map(|o| format!("{}{}", o.out, o.err)).unwrap_or_else(|e| format!("({e})\n"));
    text.push_str("\n== startup entries\n");
    for e in deploy::entries(l) {
        text.push_str(&format!("{}\n", e.file.display()));
    }
    text.push_str("\n== recent starts\n");
    text.push_str(&run(&["journalctl", "--list-boots", "--no-pager", "-q"]));
    for b in ["-1", "-2", "-3"] {
        text.push_str(&format!("\n== warnings and errors, start {b}\n"));
        text.push_str(&run(&["journalctl", "-b", b, "-p", "warning", "--no-pager", "-q", "-n", "400"]));
    }
    util::write_atomic(file, text.as_bytes(), 0o600)
}

// ------------------------------------------------------------------ upgrade

/// Bring a new DiscoveryOS build into a new system version. With no file,
/// the newest signed release on GitHub is used, or the newest upgrade file in
/// Downloads when GitHub has nothing newer or cannot be reached.
///   --online   only GitHub     --offline  only the Downloads file
///   --check    only say whether a newer build is on GitHub
///   --unsigned install a file that carries no DiscoveryOS signature (one you
///              built yourself); asks you to type "install" first
fn upgrade_cmd(rest: &[String]) -> Result<u8> {
    if window::on() {
        return upgrade_in_window(rest);
    }
    if util::is_root() {
        bail!("run this as yourself, without sudo. It asks for your password when it needs it.");
    }
    let has = |f: &str| rest.iter().any(|a| a == f);
    // Options for upgrade.sh (the rest are this command's own).
    let pass: Vec<String> = rest.iter().filter(|a| a.starts_with("--") && !matches!(a.as_str(), "--online" | "--offline" | "--check" | "--unsigned")).cloned().collect();
    let unsigned = has("--unsigned");
    let current = discovery_core::release::Release::load().version;
    if has("--check") {
        let l = discovery_core::online::latest()?;
        if discovery_core::release::newer(&l.version, &current) {
            println!("DiscoveryOS {} is on GitHub (this computer has {current}). Install it with: discovery upgrade", l.version);
        } else {
            println!("This computer has the newest DiscoveryOS ({current}).");
        }
        return Ok(0);
    }
    if let Some(f) = rest.iter().find(|a| !a.starts_with("--")) {
        return upgrade_from_file(&PathBuf::from(f), &pass, true, if unsigned { Trust::AskIfUnsigned } else { Trust::Check });
    }
    let local = newest_download();
    let local_v = local.as_ref().and_then(|p| discovery_core::release::upgrade_file_version(&p.file_name()?.to_string_lossy()));
    if !has("--offline") {
        match discovery_core::online::latest() {
            Ok(l) if discovery_core::release::newer(&l.version, &current) => {
                // A downloaded file of the same build or newer needs no download.
                let file_wins = !has("--online") && local_v.as_ref().map(|v| !discovery_core::release::newer(&l.version, v)).unwrap_or(false);
                if !file_wins {
                    return upgrade_online(&l, &pass);
                }
                // Only a file signed by DiscoveryOS may stand in for GitHub's
                // build. Any web page can put a file in Downloads, named like
                // a newer build: that one is passed over (and never run), and
                // the signed build from GitHub is installed instead.
                if !unsigned {
                    let file = local.clone().unwrap_or_default();
                    return match upgrade_from_file(&file, &pass, true, Trust::CheckNewer) {
                        Err(e) if e.to_string().starts_with(NOT_SIGNED) || e.to_string().starts_with(NOT_NEWER) => {
                            println!("Passed over {}: it is not a newer build signed by DiscoveryOS, so nothing in it was run.\nInstalling DiscoveryOS {} from GitHub instead.\n", file.display(), l.version);
                            upgrade_online(&l, &pass)
                        }
                        r => r,
                    };
                }
            }
            Ok(l) => {
                let file_newer = local_v.as_ref().map(|v| discovery_core::release::newer(v, &current)).unwrap_or(false);
                if has("--online") || !file_newer {
                    println!("This computer has the newest DiscoveryOS ({current}; GitHub's newest is {}).", l.version);
                    return Ok(0);
                }
            }
            Err(e) => {
                if has("--online") || local.is_none() {
                    bail!("{e}. To upgrade without GitHub, download the upgrade file (discovery-upgrade-build….tar.gz) into Downloads and run discovery upgrade again");
                }
                println!("GitHub: {e}. Using the upgrade file in your Downloads folder instead.\n");
            }
        }
    }
    let file = local.ok_or("no upgrade was found in your Downloads folder (a file named discovery-upgrade-build….tar.gz). Download it first, or give its place: discovery upgrade FILE")?;
    upgrade_from_file(&file, &pass, true, if unsigned { Trust::AskIfUnsigned } else { Trust::Check })
}

/// Ground Control's "Upgrade now" (5.142): `discovery --window upgrade [FILE]`.
/// The password is asked for once, at the start, and everything after that
/// happens as the administrator in a folder only the administrator can open:
/// the download, the signature check, the unpacking and the upgrade itself.
/// No other program running in the account can swap a file between the check
/// and the moment it is used.
fn upgrade_in_window(rest: &[String]) -> Result<u8> {
    if !util::is_root() {
        let mut args = vec!["upgrade".to_string()];
        args.extend_from_slice(rest);
        return window::become_admin(&args);
    }
    let l = Layout::from_env();
    let _ = util::log_to(&l.logdir.join("discovery.log"));
    let _one = Lock::take(&l.run.join("upgrade.lock"))?;
    // What an upgrade cut short by a power cut left behind.
    if let Ok(rd) = std::fs::read_dir(&l.state) {
        for e in rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("upgrade.") && e.file_type().is_ok_and(|t| t.is_dir())) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    let current = discovery_core::release::Release::load().version;
    let admin = vec!["--admin".to_string()];
    progress::start_lines();
    println!("@part 0 40");
    if let Some(file) = rest.iter().find(|a| !a.starts_with("--")).map(PathBuf::from) {
        match take_in(&file).and_then(|(dir, copy)| {
            let r = upgrade_from_file(&copy, &admin, false, Trust::CheckNewer);
            let _ = std::fs::remove_dir_all(&dir);
            r
        }) {
            Ok(0) => {
                // Gone from Downloads like after an upgrade in a terminal,
                // with the rights of whoever it belongs to.
                if let Some((uid, gid)) = file.parent().and_then(util::folder_owner) {
                    if let Ok(_as) = util::AsUser::enter(uid, gid) {
                        let _ = std::fs::remove_file(&file);
                    }
                }
                return Ok(0);
            }
            // Any web page can put a file with that name in Downloads.
            Err(e) if e.to_string().starts_with(NOT_SIGNED) || e.to_string().starts_with(NOT_NEWER) => {
                util::log(&format!("upgrade: passed over {}: {e}", file.display()));
                println!("The downloaded file was passed over: it is not a newer build signed by DiscoveryOS, so nothing in it was run.");
            }
            r => return r,
        }
    }
    let newest = discovery_core::online::latest()?;
    if !discovery_core::release::newer(&newest.version, &current) {
        println!("This computer has the newest DiscoveryOS ({current}).");
        return Ok(0);
    }
    upgrade_online(&newest, &admin)
}

/// A downloaded upgrade file, and the signed list beside it, copied to where
/// only the administrator can reach them.
fn take_in(file: &Path) -> Result<(PathBuf, PathBuf)> {
    if !std::fs::symlink_metadata(file).is_ok_and(|m| m.is_file()) {
        bail!("{} was not found", file.display());
    }
    let dir = scratch("upgrade")?;
    let copy = dir.join(file.file_name().ok_or("odd file name")?);
    if let Err(e) = std::fs::copy(file, &copy) {
        let _ = std::fs::remove_dir_all(&dir);
        bail!("the upgrade file could not be read ({e})");
    }
    for n in ["SHA256SUMS", "SHA256SUMS.minisig"] {
        let f = file.with_file_name(n);
        if std::fs::symlink_metadata(&f).is_ok_and(|m| m.is_file()) {
            let _ = std::fs::copy(&f, dir.join(n));
        }
    }
    Ok((dir, copy))
}

/// A new folder only this account can open, for a download or what is in it.
/// The administrator's is not in /tmp, where every account has a hand.
fn scratch(what: &str) -> Result<PathBuf> {
    let at = if util::is_root() { Layout::from_env().state.join("upgrade.XXXXXX") } else { PathBuf::from(format!("/tmp/discovery-{what}.XXXXXX")) };
    Ok(PathBuf::from(util::run_ok(&["mktemp", "-d", util::path_str(&at)])?.trim()))
}

/// The start of the refusal for a signed file that is not a newer build.
const NOT_NEWER: &str = "this upgrade file is not newer";

/// The start of the refusal for an upgrade file without a DiscoveryOS signature.
const NOT_SIGNED: &str = "this upgrade file is not signed by DiscoveryOS";

/// How far an upgrade file is trusted before its upgrade.sh runs (5.84).
#[derive(Clone, Copy, PartialEq)]
enum Trust {
    /// Checked already (downloaded from GitHub against the signed list).
    Checked,
    /// Must carry a DiscoveryOS signature, or it is refused.
    Check,
    /// The same, and what was signed must be a newer build: the file's name
    /// is anyone's to choose, and an old signed build brings its old flaws.
    CheckNewer,
    /// --unsigned: without a signature, the person types "install" to go ahead.
    AskIfUnsigned,
}

/// Download, check and install the newest signed release from GitHub.
fn upgrade_online(l: &discovery_core::online::Latest, pass: &[String]) -> Result<u8> {
    let _awake = util::KeepAwake::new("DiscoveryOS", "Downloading an upgrade");
    let work = scratch("download")?;
    // On a terminal the download has a screen of its own: the build on its
    // way here from GitHub. Elsewhere it is said in plain lines.
    progress::set_journey("GitHub", "this computer");
    let screen = flair::is_tty(1) && progress::start(&format!("Fetching build {}", l.version));
    let fetched = discovery_core::online::download_checked(l, &work);
    if window::on() {
        progress::finish(fetched.is_ok());
    }
    if screen {
        progress::finish(fetched.is_ok());
        if fetched.is_ok() {
            println!("\nDiscoveryOS {} is here, signed by DiscoveryOS and whole.", l.version);
        }
    }
    let r = fetched.and_then(|file| upgrade_from_file(&file, pass, false, Trust::Checked));
    let _ = std::fs::remove_dir_all(&work);
    r
}

/// The upgrade.sh of an unpacked upgrade: in a real folder of `work`. A file
/// can also hold a link in the folder's place. What it leads to would be
/// checked and then run where any program in the account can still change it.
fn script_in(work: &Path) -> Option<PathBuf> {
    std::fs::read_dir(work)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path().join("upgrade.sh"))
        .find(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
}

/// Install an upgrade file. `remove_after`: delete it once it is installed
/// (a file from Downloads; a file from GitHub sits in a folder that goes anyway).
fn upgrade_from_file(file: &Path, pass: &[String], remove_after: bool, trust: Trust) -> Result<u8> {
    if !file.is_file() {
        bail!("{} was not found", file.display());
    }
    // A build fetched a moment ago sits in a scratch folder nobody needs to know.
    if remove_after {
        println!("Upgrade file: {}\n", file.display());
    }
    let work = scratch("upgrade")?;
    let mut lists_beside: Vec<PathBuf> = Vec::new();
    let _awake = util::KeepAwake::new("DiscoveryOS", "Installing an upgrade");
    let (result, stop) = sitting_out_a_stop(|| -> Result<u8> {
        util::run_ok(&["tar", "--no-same-owner", "--no-same-permissions", "-xf", util::path_str(file), "-C", util::path_str(&work)]).map_err(|_| "the file could not be unpacked. It may be incomplete: download it again")?;
        let script = script_in(&work).ok_or("this file is not a DiscoveryOS upgrade (it has no upgrade.sh)")?;
        let dir = script.parent().unwrap().to_path_buf();
        // No shell: the folder's name comes from inside the file.
        let sums_ok = dir.join("SHA256SUMS").is_file()
            && std::process::Command::new("sha256sum").args(["--quiet", "-c", "SHA256SUMS"]).current_dir(&dir).status().map(|s| s.success()).unwrap_or(false);
        if !sums_ok {
            bail!("the upgrade is damaged (its checksums do not match). Download it again");
        }
        // Nothing in a downloaded file runs (upgrade.sh asks for admin
        // rights) until it is known to come from DiscoveryOS (5.84).
        if trust != Trust::Checked {
            let unpacked = work.join(".signed-list");
            std::fs::create_dir_all(&unpacked)?;
            match discovery_core::online::check_upgrade_file(file, &dir, &unpacked) {
                Ok(s) => {
                    let current = discovery_core::release::Release::load().version;
                    if trust == Trust::CheckNewer && !discovery_core::release::newer(s.version(), &current) {
                        bail!("{NOT_NEWER} than this computer's DiscoveryOS (it is {}, this is {current}), so it was not installed", s.version());
                    }
                    println!("Signed by DiscoveryOS (build {}).\n", s.version());
                    if let discovery_core::online::Signed::Beside(_, lists) = s {
                        lists_beside = lists;
                    }
                }
                Err(e) if trust == Trust::AskIfUnsigned => {
                    println!("This upgrade file is not signed by DiscoveryOS ({e}).");
                    println!("Install it only if you made it yourself. Type install to go ahead, anything else to stop:");
                    let mut answer = String::new();
                    let _ = std::io::stdin().read_line(&mut answer);
                    if answer.trim() != "install" {
                        println!("Stopped. Nothing was changed.");
                        return Ok(10);
                    }
                }
                Err(e) => bail!(
                    "{NOT_SIGNED}, so it was not installed and nothing was changed ({e}). Get the upgrade with discovery upgrade (from GitHub), or put the release's SHA256SUMS and SHA256SUMS.minisig next to the file and try again"
                ),
            }
        }
        if window::on() {
            progress::finish(true);
            println!("@part 40 96"); // the script finishes after the last of its steps
        }
        let mut argv = vec!["bash", util::path_str(&script)];
        argv.extend(pass.iter().map(|s| s.as_str()));
        Ok(child_code(util::run_live(&argv, &[])?))
    });
    let _ = std::fs::remove_dir_all(&work);
    // Stopped with Ctrl-C (or its window was closed) before the upgrade was
    // done: nothing more to say, and the exit status a shell expects for it.
    if let (Some(sig), false) = (stop, matches!(result, Ok(0))) {
        return Ok(128 + sig as u8);
    }
    let code = result?;
    // 10: the person answered "no" (upgrade.sh, build 5.15 on). Nothing was
    // changed and the download is kept for later.
    if code == 10 {
        return Ok(0);
    }
    if code == 0 && remove_after && !pass.iter().any(|a| a == "--dry-run" || a == "--keep") {
        match std::fs::remove_file(file) {
            Ok(()) => {
                for l in &lists_beside {
                    let _ = std::fs::remove_file(l);
                }
                println!("\nThe downloaded file was removed (it is no longer needed).")
            }
            Err(e) => println!("\nThe downloaded file could not be removed ({e}); delete it by hand: {}", file.display()),
        }
    }
    Ok(code)
}

static STOP_ASKED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

extern "C" fn note_a_stop(sig: libc::c_int) {
    STOP_ASKED.store(sig, std::sync::atomic::Ordering::SeqCst);
}

/// Ctrl-C, or the terminal window closed, while a program this one started
/// owns the terminal (the upgrade's script, a command run with the system
/// files unlocked). Both reach that program as well, and it stops by itself.
/// This one used to stop at the same instant, before it could tidy up: the
/// unpacked upgrade stayed in /tmp, which is memory, until the next restart,
/// and the system files stayed unlocked until the next health check. While
/// `f` runs, the two are only noted here, so whatever follows `f` still
/// happens. Gives `f`'s answer and which of the two arrived, if any. The
/// programs `f` starts get them exactly as before.
fn sitting_out_a_stop<T>(f: impl FnOnce() -> T) -> (T, Option<libc::c_int>) {
    use std::sync::atomic::Ordering;
    let sigs = [libc::SIGINT, libc::SIGHUP];
    STOP_ASKED.store(0, Ordering::SeqCst);
    // SAFETY: the handler only stores a number, which is safe at any moment.
    let old = sigs.map(|s| unsafe { libc::signal(s, note_a_stop as extern "C" fn(libc::c_int) as libc::sighandler_t) });
    for (s, o) in sigs.iter().zip(old) {
        // One that someone chose to ignore (nohup) stays ignored, for the script too.
        if o == libc::SIG_IGN {
            unsafe { libc::signal(*s, libc::SIG_IGN) };
        }
    }
    let answer = f();
    for (s, o) in sigs.iter().zip(old) {
        if o != libc::SIG_ERR {
            unsafe { libc::signal(*s, o) };
        }
    }
    let sig = STOP_ASKED.swap(0, Ordering::SeqCst);
    (answer, (sig != 0).then_some(sig))
}

fn newest_download() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let dirs = discovery_core::release::download_dirs(&home);
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            // Complete files only: a browser's half-finished ".part" download is skipped.
            if !(name.starts_with("discovery-upgrade-") && (name.ends_with(".tar.gz") || name.ends_with(".tar"))) {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let Ok(m) = meta.modified() else { continue };
            if best.as_ref().map(|(t, _)| m > *t).unwrap_or(true) {
                best = Some((m, e.path()));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// `discovery app-open APP -- COMMAND…`: what an App Store app's desktop file
/// runs while the app still has questions (5.47). Asks them in a small window
/// first, then opens the app with COMMAND. Closing the window without
/// answering opens nothing; anything else that goes wrong opens the app as it
/// would have opened without this.
fn app_open(rest: &[String]) -> Result<u8> {
    use discovery_core::perms;
    use std::os::unix::process::CommandExt;
    let id = rest.first().cloned().unwrap_or_default();
    let mut argv: Vec<String> = match rest.iter().position(|a| a == "--") {
        Some(i) => rest[i + 1..].to_vec(),
        None => Vec::new(),
    };
    if argv.is_empty() {
        argv = vec!["/usr/bin/flatpak".into(), "run".into(), id.clone()];
    }
    if let (true, Ok(home)) = (perms::valid_id(&id), home_dir()) {
        let root = Path::new("/");
        let graphical = std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some();
        let run_dir = util::runtime_dir();
        // Opened twice quickly: one window, the second waits for its answers.
        let lock = util::Lock::take_wait(&run_dir.join(format!("discovery-ask-{id}.lock")), 600).ok();
        if graphical && perms::questions(root, &home, &id).is_some() {
            match std::process::Command::new("discovery-installer").args(["--ask-permissions", &id]).status().ok().and_then(|s| s.code()) {
                Some(3) => return Ok(0),
                Some(0) => {}
                other => util::log(&format!("app-open {id}: the question window ended with {other:?}; opening as usual")),
            }
        }
        drop(lock);
        argv = perms::launch_args(&home, &id, &argv);
    }
    let err = std::process::Command::new(&argv[0]).args(&argv[1..]).exec();
    bail!("{} could not be opened: {err}", argv[0])
}

/// `discovery permissions [list | APP | APP WHAT allow|deny | refresh]`.
fn permissions_cmd(rest: &[String]) -> Result<u8> {
    use discovery_core::perms::{self, Kind};
    let home = home_dir()?;
    let root = Path::new("/");
    let words: Vec<&str> = rest.iter().map(|s| s.as_str()).collect();
    let find = |name: &str| -> Result<perms::AppView> {
        let all = perms::list(root, &home);
        let n = name.to_lowercase();
        let hits: Vec<_> = all.iter().filter(|a| a.id.to_lowercase() == n || a.name.to_lowercase() == n).cloned().collect();
        let hits = if hits.is_empty() { all.iter().filter(|a| a.name.to_lowercase().contains(&n) || a.id.to_lowercase().contains(&n)).cloned().collect() } else { hits };
        match hits.as_slice() {
            [one] => Ok(one.clone()),
            [] => bail!("no App Store app called '{name}' asks for anything ('discovery permissions' lists them)"),
            many => bail!("'{name}' could be {}: use its full name", many.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")),
        }
    };
    match words.as_slice() {
        [] | ["list"] => {
            let _ = perms::refresh(root, &home);
            let all = perms::list(root, &home);
            if all.is_empty() {
                println!("No App Store app asks for the internet, camera, microphone or your files.");
                return Ok(0);
            }
            println!("What App Store apps may use (change: discovery permissions APP camera off):\n");
            for a in &all {
                println!("  {:<24} {}", a.name, perms::summary(a));
            }
            Ok(0)
        }
        ["refresh"] => {
            panel_browser(&home);
            let r = perms::refresh(root, &home)?;
            for id in &r.asking {
                util::log(&format!("permissions: {id} asks first"));
            }
            Ok(0)
        }
        ["apply-sound"] => {
            perms::apply_sound_rules_from(&home, true);
            Ok(0)
        }
        [app] => {
            let a = find(app)?;
            println!("{} ({})", a.name, a.id);
            for k in a.wants.kinds() {
                let what = match k {
                    Kind::Net => "Internet".to_string(),
                    Kind::Camera => "Camera".into(),
                    Kind::Mic => "Microphone".into(),
                    Kind::Files => format!("Files: {}", perms::files_now(&a.wants, &a.answers)),
                };
                let state = match (k, a.answers.get(k)) {
                    (_, None) => "asks the next time it opens",
                    (Kind::Files, Some(false)) => "only files you pick",
                    (_, Some(false)) => "not allowed",
                    (_, Some(true)) => "allowed",
                };
                println!("  {what:<40} {state}");
            }
            if a.wants.has(Kind::Files) {
                println!("\nFolder by folder (discovery permissions {} folder FOLDER change|see|off):", app);
                for g in perms::file_groups(&a.wants, &a.answers) {
                    println!("  {:<40} {}", g.label, g.mode.label().to_lowercase());
                }
            }
            Ok(0)
        }
        [app, what, choice] => {
            let a = find(app)?;
            let Some(k) = Kind::from_word(what) else { bail!("'{what}' is not one of: internet, camera, microphone, files") };
            if !a.wants.has(k) {
                bail!("{} doesn't ask for the {}", a.name, k.word());
            }
            let allow = match choice.to_lowercase().as_str() {
                "allow" | "on" | "yes" => true,
                "deny" | "off" | "no" | "pick" => false,
                other => bail!("'{other}' is neither allow nor deny"),
            };
            perms::answer(root, &home, &a.id, &[(k, allow)])?;
            println!("{}: {} {}. It applies the next time {} opens.", a.name, k.word(), if allow { "allowed" } else if k == Kind::Files { "limited to files you pick" } else { "not allowed" }, a.name);
            Ok(0)
        }
        [app, "folder", folder, choice] => {
            let a = find(app)?;
            if !a.wants.has(Kind::Files) {
                bail!("{} doesn't ask for your files: it only opens the ones you pick", a.name);
            }
            let Some(mode) = perms::Mode::from_word(choice) else { bail!("'{choice}' is not one of: change, see, off") };
            // A folder from its list by name ("Downloads"), or any folder of yours by its path.
            let groups = perms::file_groups(&a.wants, &a.answers);
            let entries = match groups.iter().find(|g| g.label.to_lowercase() == folder.to_lowercase()) {
                Some(g) => g.entries.clone(),
                None => {
                    let p = Path::new(folder);
                    let p = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir()?.join(p) };
                    if !p.is_dir() {
                        bail!("'{folder}' is neither a folder nor one of: {}", groups.iter().map(|g| g.label.as_str()).collect::<Vec<_>>().join(", "));
                    }
                    vec![perms::folder_entry(&home, &p)?]
                }
            };
            perms::set_folders(root, &home, &a.id, &entries, mode)?;
            println!("{}: {} is now '{}'. It applies the next time {} opens.", a.name, folder, mode.label().to_lowercase(), a.name);
            Ok(0)
        }
        _ => bail!("usage: discovery permissions [APP [internet|camera|microphone|files allow|deny]] or APP folder FOLDER change|see|off"),
    }
}

fn home_dir() -> Result<PathBuf> {
    match std::env::var_os("HOME") {
        Some(h) if !h.is_empty() => Ok(PathBuf::from(h)),
        _ => bail!("your home folder could not be found"),
    }
}

// ---------------------------------------------------------------- the Claude helpers

fn stdin_is_tty() -> bool {
    unsafe { libc::isatty(0) == 1 }
}

/// A question closed without an answer, in Ground Control: it stops there.
/// Only used before anything has been changed.
fn cancelled() -> ! {
    println!("Nothing was changed.");
    std::process::exit(window::CANCELLED)
}

/// Someone is there to answer: at a terminal, or in Ground Control.
fn can_ask() -> bool {
    window::on() || stdin_is_tty()
}

/// Read a line without showing it on screen (for the key).
fn read_secret(prompt: &str) -> String {
    read_hidden(prompt).trim().to_string()
}

/// A drive password: hidden, and kept exactly as typed apart from the Enter.
fn read_password(prompt: &str) -> String {
    if window::on() {
        return window::secret(prompt).unwrap_or_else(|| cancelled());
    }
    read_hidden(prompt).trim_end_matches(['\n', '\r']).to_string()
}

/// Nothing typed is shown, but every letter adds a dot (5.75): a prompt that
/// did not move at all looked as if the keyboard had stopped working.
fn read_hidden(prompt: &str) -> String {
    discovery_core::flair::read_masked(prompt)
}

fn read_line(prompt: &str) -> String {
    read_answer(prompt).unwrap_or_default()
}

/// Like `read_line`, but None when nothing could be read at all (Ctrl-D, or
/// no keyboard), so that it is not taken for a bare Enter.
fn read_answer(prompt: &str) -> Option<String> {
    use std::io::Write as _;
    eprint!("{prompt}");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    answer_from(std::io::stdin().read_line(&mut line), &line)
}

fn answer_from(read: std::io::Result<usize>, line: &str) -> Option<String> {
    matches!(read, Ok(n) if n > 0).then(|| line.trim().to_string())
}

/// Print an answer, with the command lines picked out in colour.
fn print_answer(text: &str) {
    let colour = flair::colour(1);
    for line in text.lines() {
        let cmd = (line.starts_with("  ") || line.starts_with('\t')) && !line.trim().is_empty();
        if colour && cmd {
            println!("\x1b[38;2;134;220;203m{line}\x1b[0m");
        } else {
            println!("{line}");
        }
    }
}

fn ask_cmd(rest: &[String]) -> Result<u8> {
    let home = home_dir()?;
    match rest.first().map(|s| s.as_str()) {
        Some("setup") => return ask_setup(&home, &rest[1..]),
        Some("status") => return ask_status(&home),
        _ => {}
    }
    let mut kind = claude::Kind::Ask;
    let mut local = false;
    let mut want_last = false;
    let mut words: Vec<&str> = Vec::new();
    let mut more = false;
    for (i, a) in rest.iter().enumerate() {
        match a.as_str() {
            "--think" => kind = claude::Kind::Think,
            "--local" => local = true,
            "--last" => want_last = true,
            "--explain" => kind = claude::Kind::Explain,
            "more" if i == 0 => more = true,
            "-h" | "--help" => {
                println!("discovery ask \"QUESTION\"     ask about this computer (Claude or Local AI)");
                println!("COMMAND | discovery ask      explain what a command printed");
                println!("discovery ask --last         why did the last command fail?");
                println!("discovery ask --think ...    the strongest model, for a hard question");
                println!("discovery ask --local ...    Local AI only; nothing leaves the laptop");
                println!("discovery ask more ...       a follow-up to the last answer");
                println!("discovery ask setup          your key, the monthly limit, who answers");
                println!("discovery ask status         what is set up, and this month's spending");
                println!("It never runs anything: you copy and run any command it suggests.");
                return Ok(0);
            }
            w => words.push(w),
        }
    }
    let mut question = words.join(" ");
    let mut attached = String::new();
    if !stdin_is_tty() {
        let mut buf = Vec::new();
        let _ = std::io::Read::read_to_end(&mut std::io::Read::take(std::io::stdin(), 4 << 20), &mut buf);
        attached = String::from_utf8_lossy(&buf).trim().to_string();
    }
    if want_last {
        let cmd = std::env::var("DISCOVERY_LAST_CMD").unwrap_or_default();
        let status = std::env::var("DISCOVERY_LAST_STATUS").unwrap_or_default();
        if cmd.trim().is_empty() {
            println!("The last command isn't known here. Open a new terminal window (so it picks up this build's");
            println!("settings) and try again, or pipe the command's output in:  COMMAND 2>&1 | discovery ask");
            return Ok(1);
        }
        // The command goes out with the name, home folder and any key or
        // password in it replaced (5.78), like piped-in output.
        let cmd = claude::tidy(cmd.trim(), &home);
        let mut q = format!("I ran this command and it {}:\n  {}\n", if status == "0" || status.is_empty() { "didn't do what I expected" } else { "failed" }, cmd.trim());
        if !status.is_empty() && status != "0" {
            q.push_str(&format!("Its exit status was {status}.\n"));
        }
        q.push_str("The terminal's output isn't available to you. Explain the likely reasons and what to try, and if it would help, tell me to run it again piped into `discovery ask` like: COMMAND 2>&1 | discovery ask\n");
        if !question.is_empty() {
            q.push_str(&format!("\n{question}"));
        }
        question = q;
    }
    if question.trim().is_empty() && attached.is_empty() {
        if !claude::available(&home) {
            println!("No Claude key yet. Add one with:  discovery ask setup");
            return Ok(1);
        }
        println!("Ask a question:  discovery ask \"why is my battery draining?\"");
        println!("Or pipe in something confusing:  pacman -Syu 2>&1 | discovery ask");
        return Ok(1);
    }
    let mut text = String::new();
    if !attached.is_empty() {
        let clipped = claude::clip(&claude::tidy(&attached, &home));
        text = if kind == claude::Kind::Explain {
            format!("Here is the log:\n<log>\n{clipped}\n</log>")
        } else {
            format!("This is what a command printed in my terminal:\n<output>\n{clipped}\n</output>\n\n{}", if question.trim().is_empty() { "What does this mean, and do I need to do anything?" } else { question.as_str() })
        };
        if kind == claude::Kind::Explain && !question.trim().is_empty() {
            text = format!("{question}\n\n{text}");
        }
    } else {
        text.push_str(&question);
    }
    let q = if more {
        match claude::follow_up(&home, text.trim()) {
            Some(mut q) => {
                if kind == claude::Kind::Think {
                    q.kind = kind;
                }
                q.local |= local;
                q
            }
            None => {
                println!("There is no earlier answer to follow up. Ask a new question:  discovery ask \"...\"");
                return Ok(1);
            }
        }
    } else {
        claude::Question { kind, turns: vec![claude::Turn { user: true, text }], local, pick: None }
    };
    // Gone again before the answer or an error is printed.
    let waiting = flair::Spinner::start(&["Thinking", "Reading the star charts", "Listening for an answer", "Plotting a course"]);
    let answered = claude::answer(&home, &q, HELP);
    waiting.stop();
    match answered {
        Ok(a) => {
            print_answer(&a.text);
            let s = claude::Settings::load(&home);
            let mut foot = a.by.clone();
            if !a.local {
                foot.push_str(&format!(" \u{b7} {}", claude::money(a.cost)));
                if let Some(u) = &a.usage {
                    foot.push_str(&format!(" \u{b7} {}", claude::month_words(u, s.limit())));
                }
            }
            foot.push_str(" \u{b7} follow up: discovery ask more \"...\"");
            let (dim, off) = if flair::colour(2) { ("\x1b[2m", "\x1b[0m") } else { ("", "") };
            if let Some(n) = &a.note {
                eprintln!("\n{dim}{n}{off}");
            }
            eprintln!("{dim}{foot}{off}");
            Ok(0)
        }
        Err(e) => {
            eprintln!("{}", sentence(&e.0));
            Ok(1)
        }
    }
}

/// `discovery bug`: only there when an AI is set up (Claude key or Local AI with a model).
/// `discovery report`: a plain summary of this computer's hardware, shown
/// and saved in Downloads/discovery-reports (build 5.100). Needs no password,
/// and works on the USB stick before installing. `--open` also opens the
/// saved file (the installer's Welcome screen uses it).
fn report_cmd(rest: &[String]) -> Result<u8> {
    let mut open = false;
    for a in rest {
        match a.as_str() {
            "--open" => open = true,
            "-h" | "--help" => {
                println!("discovery report          A plain summary of this computer's hardware, saved in Downloads/discovery-reports");
                println!("discovery report --open   The same, and open the saved file");
                return Ok(0);
            }
            other => bail!("'{other}' is not a choice here. Use: discovery report (or --open)"),
        }
    }
    // With sudo, HOME is root's own: the report is for the person who asked,
    // in their Downloads (hwreport saves it there with their rights).
    let behind = calling_user().filter(|_| util::is_root());
    let theirs = behind.and_then(|u| util::run_ok(&["getent", "passwd", &u]).ok()).and_then(|e| e.trim().split(':').nth(5).filter(|h| h.starts_with('/')).map(PathBuf::from));
    let home = match theirs {
        Some(h) => h,
        None => home_dir()?,
    };
    if flair::is_tty(2) {
        eprintln!("{}Looking at this computer\u{2026}{}", if flair::colour(2) { "\x1b[2m" } else { "" }, if flair::colour(2) { "\x1b[0m" } else { "" });
    }
    let made = discovery_core::hwreport::make(&home)?;
    println!("{}", if flair::colour(1) { &made.coloured } else { &made.text });
    println!("Saved in {}", made.path.display());
    println!("Nothing personal is in it (names, serial numbers and addresses are left out), so it can be sent when asking for help.");
    // Never a desktop app started as root.
    if open && !util::is_root() {
        let _ = std::process::Command::new("xdg-open").arg(&made.path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    }
    Ok(0)
}

fn bug_cmd(rest: &[String]) -> Result<u8> {
    use discovery_core::bug;
    let home = home_dir()?;
    if !claude::ai_set_up(&home) {
        // Not offered at all without an AI: the same answer as any unknown word.
        eprintln!("'bug' is not something discovery knows. Try: discovery help");
        return Ok(2);
    }
    if rest.first().map(|s| s.as_str()) == Some("list") {
        let l = bug::list(&home);
        if l.is_empty() {
            println!("No bug reports yet. Make one with: discovery bug \"what went wrong\"");
        }
        for r in &l {
            let fixed = r.fixed_in.as_ref().map(|v| format!("  (fixed in {v})")).unwrap_or_default();
            println!("{:02}  {}  {}{}", r.number, r.when, r.title, fixed);
        }
        if !l.is_empty() {
            println!("\nReports are kept in {} (and copied to {} when made).", bug::bugs_dir(&home).display(), bug::reports_dir(&home).display());
        }
        return Ok(0);
    }
    let (mut use_ai, mut want_last, mut shot, mut yes) = (true, false, false, false);
    let mut words = Vec::new();
    for a in rest {
        match a.as_str() {
            "--no-ai" | "--no-claude" => use_ai = false,
            "--last" => want_last = true,
            "--screenshot" => shot = true,
            "--yes" | "-y" => yes = true,
            "-h" | "--help" => {
                print!("{}", discovery_core::HELP_BUG);
                return Ok(0);
            }
            w => words.push(w.to_string()),
        }
    }
    let mut sentence = words.join(" ");
    if sentence.trim().is_empty() {
        if !stdin_is_tty() {
            bail!("say what went wrong: discovery bug \"the Wi-Fi drops after sleep\"");
        }
        println!("What went wrong? One sentence is enough.");
        print!("> ");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        sentence = line.trim().to_string();
        if sentence.is_empty() {
            return Ok(1);
        }
    }
    let last = if want_last {
        let cmd = std::env::var("DISCOVERY_LAST_CMD").unwrap_or_default();
        if cmd.trim().is_empty() {
            println!("The last command isn't known here (open a new terminal window so it picks up this build's settings).");
            None
        } else {
            Some((cmd.trim().to_string(), std::env::var("DISCOVERY_LAST_STATUS").unwrap_or_default()))
        }
    } else {
        None
    };
    let screenshot = if shot {
        println!("Taking a screenshot in 3 seconds...");
        let s = bug::screenshot(3);
        if s.is_none() {
            println!("The screenshot didn't work; the report goes ahead without it.");
        }
        s
    } else {
        None
    };
    let tty = unsafe { libc::isatty(2) } == 1;
    if tty {
        eprintln!("\x1b[2mGathering and cleaning the logs{}\u{2026}\x1b[0m", if use_ai { ", then writing the report" } else { "" });
    }
    let made = bug::make(&home, &sentence, last, use_ai, screenshot)?;
    // Show the write-up (not the logs) in the terminal.
    let summary = made.text.split("\n## Cleaned logs").next().unwrap_or("");
    println!("\n{}", summary.trim_end());
    if let Some(n) = &made.note {
        eprintln!("\n{n}");
    }
    if stdin_is_tty() && !yes {
        print!("\nKeep this report? [Y/n] ");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        let mut a = String::new();
        let _ = std::io::stdin().read_line(&mut a);
        if a.trim().eq_ignore_ascii_case("n") || a.trim().eq_ignore_ascii_case("no") {
            let _ = std::fs::remove_file(&made.path);
            let _ = std::fs::remove_file(&made.copy);
            for s in &made.shots {
                let _ = std::fs::remove_file(s);
            }
            println!("Thrown away.");
            return Ok(0);
        }
    }
    println!("\nSaved: {}", made.copy.display());
    println!("Drop that file into the DiscoveryOS project to get it fixed.");
    Ok(0)
}

/// `discovery mic` (5.108): which microphone apps hear, anything wrong
/// with it, and a five-second listen with a level meter.
/// The login keyring, where Brave and other apps keep the key to their saved
/// passwords (5.111). It opens with the password typed at sign-in.
fn keyring_cmd(rest: &[String]) -> Result<u8> {
    use discovery_core::keyring;
    match rest.first().map(|s| s.as_str()) {
        // Run by the sign-in rules when signing in once (etc/pam.d/discovery-sign-in-once).
        Some("sign-in-once") => {
            keyring_sign_in_once();
            Ok(0)
        }
        // The same, inside: as the person, the password on standard input.
        Some("unlock-from-stdin") => {
            let mut pw = Vec::new();
            std::io::Read::read_to_end(&mut std::io::stdin().lock(), &mut pw)?;
            let run = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })));
            let r = keyring::unlock(&run.join("keyring/control"), &pw, Duration::from_secs(8));
            keyring::wipe(&mut pw);
            Ok(match r? {
                keyring::RESULT_OK => 0,
                keyring::RESULT_DENIED => 2,
                _ => 1,
            })
        }
        Some("reset") => {
            if util::is_root() {
                bail!("Run this as yourself, not with sudo: it resets your own keyring");
            }
            let dir = keyring::folder(&home_dir()?);
            if !dir.exists() {
                println!("You have no keyring yet. The next time you sign in with your password, one is made that opens with it.");
                return Ok(0);
            }
            let aside = dir.with_file_name(format!("keyrings.before-reset-{}", util::fmt_time(util::now_unix(), "%Y%m%d-%H%M%S", true)));
            std::fs::rename(&dir, &aside)?;
            println!("Your old keyrings were moved to {} (nothing was deleted).", aside.display());
            println!("Now restart the computer. When you sign in, a new login keyring is made with your password and opens by itself from then on.");
            println!("Brave keeps passwords it saved earlier; if it asks you to sign in to some sites again, that is the old keyring's part.");
            Ok(0)
        }
        Some(other) => bail!("'{other}' is not a choice here. Use: discovery keyring, or discovery keyring reset"),
        None => {
            let wired: Vec<&str> = keyring::PAM_FILES
                .iter()
                .copied()
                .filter(|f| util::read_opt(&Path::new("/etc/pam.d").join(f)).is_some_and(|t| keyring::pam_opens_keyring(&t)))
                .collect();
            if wired.is_empty() {
                println!("Signing in does not open the keyring yet. An upgrade to 5.111 or later sets that up.");
            } else {
                println!("Signing in with your password opens your login keyring, so Brave and other apps don't ask for one.");
            }
            let dir = keyring::folder(&home_dir()?);
            if dir.join("login.keyring").exists() {
                println!("Your login keyring is there. If an app still asks for a keyring password at every start, the keyring has an older password: run 'discovery keyring reset', then restart.");
            } else {
                println!("You have no login keyring yet: the next time you sign in, one is made with your password.");
            }
            Ok(0)
        }
    }
}

/// Signing in once types no password: open the login keyring with the one
/// that unlocked the drive. Never fails the sign-in and says nothing.
fn keyring_sign_in_once() {
    use discovery_core::keyring;
    use std::os::unix::process::CommandExt;
    if std::env::var("PAM_TYPE").as_deref() != Ok("open_session") || !util::is_root() {
        return;
    }
    let Ok(user) = std::env::var("PAM_USER") else { return };
    let Some(mut pw) = keyring::drive_password() else { return };
    let (uid, gid) = match std::ffi::CString::new(user.as_str()) {
        Ok(c) => {
            let p = unsafe { libc::getpwnam(c.as_ptr()) };
            if p.is_null() {
                keyring::wipe(&mut pw);
                return;
            }
            unsafe { ((*p).pw_uid, (*p).pw_gid) }
        }
        Err(_) => return,
    };
    if uid == 0 {
        keyring::wipe(&mut pw);
        return;
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/discovery"));
    let child = std::process::Command::new(exe)
        .args(["keyring", "unlock-from-stdin"])
        .env_clear()
        .env("PATH", "/usr/bin")
        .env("XDG_RUNTIME_DIR", format!("/run/user/{uid}"))
        .uid(uid)
        .gid(gid)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Ok(mut c) = child {
        if let Some(mut i) = c.stdin.take() {
            let _ = std::io::Write::write_all(&mut i, &pw);
        }
        let _ = c.wait();
    }
    keyring::wipe(&mut pw);
}

/// Jellyfin on a TV without a router (tv.rs). Runs as the person: the hotspot
/// is theirs, and no password is asked for.
fn tv_cmd(rest: &[String]) -> Result<u8> {
    use discovery_core::tv::{self, Jellyfin};
    use discovery_core::tv_services as services;
    let me = std::env::var("SUDO_USER").or_else(|_| std::env::var("USER")).ok().filter(|u| !u.is_empty() && u != "root");
    let me = me.as_deref();
    let word = rest.first().map(|s| s.as_str());
    let more = rest.get(1..).unwrap_or_default().join(" ");
    let st = match (word, more.as_str()) {
        (None | Some("status"), "") => tv::state(),
        (Some("on"), "") => tv::on(me, |s| println!("{s}\u{2026}"))?,
        (Some("off"), "") => {
            tv::off()?;
            println!("The Wi-Fi for the TV is off.");
            return Ok(0);
        }
        // Started by the hotspot itself.
        (Some("watch"), m) if m.parse::<u64>().is_ok() => {
            tv::watch(m.parse().unwrap_or(60))?;
            return Ok(0);
        }
        (Some("name"), n) if !n.is_empty() => {
            tv::change(me, Some(n), None, None)?;
            tv::state()
        }
        (Some("password"), p) if !p.is_empty() => {
            tv::change(me, None, Some(p), None)?;
            tv::state()
        }
        (Some("band"), b @ ("older" | "faster")) => {
            tv::change(me, None, None, Some(b == "older"))?;
            tv::state()
        }
        (Some("services"), "") => {
            let all = services::list();
            for s in &all {
                let how = match (s.on, s.running) {
                    (true, true) => s.address(),
                    (true, false) => format!("{}, not running now", s.address()),
                    _ => format!("blocked; switch it on with: sudo discovery tv allow {}", s.port),
                };
                println!("{} (port {}): {how}", s.name, s.port);
            }
            if all.is_empty() {
                println!("Nothing with a page of its own runs on this computer.");
            }
            println!("Start page for phones and tablets: {}", services::start_page());
            return Ok(0);
        }
        (Some(w @ ("allow" | "block")), m) if !m.is_empty() => {
            let (port, name) = m.split_once(' ').unwrap_or((m, ""));
            let Ok(port) = port.parse::<u16>() else { bail!("Say its port, the number at the end of its address: discovery tv {w} 13378") };
            if w == "allow" {
                let found = if name.is_empty() { services::list().into_iter().find(|s| s.port == port).map(|s| s.name) } else { Some(name.into()) };
                services::set(port, Some(&found.unwrap_or_default()))?;
                println!("Phones and tablets on the TV hotspot can open it at {}", services::address(port));
            } else {
                services::set(port, None)?;
                println!("Port {port} is blocked on the TV hotspot again.");
            }
            return Ok(0);
        }
        _ => bail!("Use: discovery tv, discovery tv on, discovery tv off, discovery tv name NAME, discovery tv password PASSWORD, discovery tv band older|faster, discovery tv services, discovery tv allow PORT NAME, or discovery tv block PORT"),
    };
    println!("Wi-Fi for the TV: {}", if st.on { "on" } else { "off" });
    if let Some(h) = &st.hotspot {
        println!("  Wi-Fi name:  {}", h.name);
        println!("  Password:    {}", h.password);
        println!("  Start page for a phone or tablet: {}", services::start_page());
        println!("  In the TV's Jellyfin app, if it isn't found by itself: {}", tv::typed_address());
        if st.kiwix {
            println!("  Kiwix, in a phone's or tablet's browser: {}", tv::kiwix_address());
        }
    }
    println!(
        "Jellyfin: {}",
        match &st.jellyfin {
            Jellyfin::Running(n) => format!("running ({n})"),
            Jellyfin::Stopped => "not running; it is started with the Wi-Fi".into(),
            Jellyfin::Missing => "not on this computer".into(),
        }
    );
    if st.on {
        println!(
            "On it now: {}",
            match (st.watching, st.devices) {
                (true, _) => "a TV has Jellyfin open".into(),
                (_, 0) => "nothing yet".into(),
                (_, 1) => "one device".into(),
                (_, n) => format!("{n} devices"),
            }
        );
    } else if let Some(p) = st.problem() {
        println!("{}", p.say());
        return Ok(1);
    } else if let Some(w) = st.radio.as_ref().and_then(|r| r.on_wifi.as_ref()) {
        println!("While it is on, this computer leaves the Wi-Fi \"{w}\". It joins again afterwards.");
    }
    Ok(0)
}

fn mic_cmd(rest: &[String]) -> Result<u8> {
    use discovery_core::mic;
    let Some(st) = mic::state() else {
        println!("The sound server isn't answering, so no microphone can be read. Signing out and in again restarts it.");
        return Ok(1);
    };
    match rest.first().map(|s| s.as_str()) {
        Some("use") => {
            let pick = rest.get(1).and_then(|n| n.parse::<usize>().ok()).and_then(|n| st.mics.get(n.wrapping_sub(1)));
            let Some(m) = pick else { bail!("Say which one by its number from 'discovery mic', e.g. discovery mic use 2") };
            mic::use_mic(&m.name)?;
            println!("Every app and website now uses {}, also after a restart. Reload a website that was already open.", m.description);
            return Ok(0);
        }
        Some("fix") => {
            let Some(p) = st.problem() else {
                println!("Nothing looks wrong with the microphone settings.");
                return Ok(0);
            };
            if !p.fixable() {
                println!("{}", p.say());
                return Ok(1);
            }
            mic::fix(&st, &p)?;
            println!("Fixed: {}", p.say());
            return Ok(0);
        }
        Some(other) if other != "test" => bail!("'{other}' is not a choice here. Use: discovery mic, discovery mic fix, or discovery mic use NUMBER"),
        _ => {}
    }
    println!("Microphones:");
    for (i, m) in st.mics.iter().enumerate() {
        let mark = if m.name == st.default { "*" } else { " " };
        let how = if m.muted { "muted".to_string() } else { format!("{}%", m.volume) };
        let plug = if m.unplugged { ", nothing plugged in" } else { "" };
        println!(" {mark}{}. {} ({how}{plug})", i + 1, m.description);
    }
    if st.current().is_none() {
        println!("  Apps record from: {}", if st.default.is_empty() { "nothing" } else { &st.default });
    }
    if let Some(p) = st.problem() {
        println!("\n{}", p.say());
        if p.fixable() {
            println!("'discovery mic fix' puts that right.");
        }
        if matches!(p, mic::Problem::NoMic) {
            return Ok(1);
        }
    }
    println!("\nListening to every microphone for 5 seconds. Say something...");
    let found = mic::listen_all(&st.mics, 5, &|_, _| {});
    for (i, (m, (h, peak))) in st.mics.iter().zip(&found).enumerate() {
        let words = match h {
            mic::Heard::Fine => "heard you clearly",
            mic::Heard::Quiet => "heard you, but quietly",
            mic::Heard::Faint => "heard only the faintest sound",
            mic::Heard::Silence => "only silence",
            mic::Heard::Nothing => "couldn't be opened",
        };
        let mark = if m.name == st.default { "*" } else { " " };
        println!(" {mark}{}. {:<44} {:>3}%  {words}", i + 1, m.description, (peak * 100.0).round() as u32);
    }
    let now = st.mics.iter().position(|m| m.name == st.default);
    if let Some(b) = mic::better(&st, &found) {
        println!("\nApps use a microphone that doesn't hear you well, but {} does.", st.mics[b].description);
        println!("Use it for every app and website: discovery mic use {}", b + 1);
        return Ok(1);
    }
    match now.and_then(|i| found.get(i)) {
        Some((h, _)) => {
            println!("\nThe one in use (*): {}", h.say());
            Ok(if *h == mic::Heard::Fine { 0 } else { 1 })
        }
        None => Ok(1),
    }
}

/// `discovery dictate`: start or stop dictation (Super + H, or a mouse
/// button). `start` and `stop` are a hold-to-talk button going down and
/// coming up (5.112); `status` says what dictation is doing; `setup` gets the
/// newest Handy and its speech model (5.135).
fn dictate(args: &[String], rest: &[String]) -> Result<u8> {
    use discovery_core::dictate::{self, Event};
    if rest.first().map(String::as_str) == Some("setup") {
        // "--quiet": the daily app updates, for a newer Handy only.
        // Those touch nothing of the system's own, so it stays read-only.
        if rest.iter().any(|a| a == "--quiet") {
            if discovery_core::setup::dictation_again("", true)? {
                println!("Dictation (Handy) was updated.");
            }
            return Ok(0);
        }
        return as_root(args, || {
            let user = calling_user().unwrap_or_default();
            println!("Setting up dictation. With its speech model this can be a download of about 850 MB...");
            discovery_core::setup::dictation_again(&user, false)?;
            println!("Dictation is ready: press Super + H, speak, and press it again. Your words are typed where the cursor is.");
            Ok(0)
        });
    }
    let ev = match rest.first().map(|s| s.as_str()) {
        None | Some("toggle") => Event::Tap,
        Some("start") => Event::Press,
        Some("stop") => Event::Release,
        // Left behind by each order, to see it through (5.135).
        Some("refresh") => return dictate::refresh(),
        Some("guard") => return dictate::guard_run(rest.get(1).and_then(|t| t.parse().ok()).unwrap_or(0)),
        Some("status") => {
            print!("{}", dictate::status());
            return Ok(0);
        }
        Some(other) => bail!("'{other}' is not something dictation does. Use: discovery dictate [start|stop|status|setup]"),
    };
    dictate::run(ev, stdin_is_tty())
}

// ---------------------------------------------------------------- mouse buttons

/// `discovery mouse`: what the extra buttons of an MX Master 3 or 4 (Solaar)
/// and a Pebble (keyd) do. Ground Control › Settings › Mouse buttons is the
/// same, with pictures.
fn mouse_cmd(args: &[String], rest: &[String]) -> Result<u8> {
    use discovery_core::mouse::{self, Action, Model};
    let found = mouse::find();
    let words: Vec<String> = rest.iter().map(|s| s.to_lowercase()).collect();
    match words.first().map(String::as_str) {
        // As root, from Ground Control or 'discovery mouse set pebble ...'.
        Some("keyd") => {
            let want = rest[1..].join(" ");
            let a = Action::from_conf(&want).or_else(|| mouse::normalize(&want).map(Action::Keys));
            let Some(a) = a else { bail!("give default, dictate or a key combo such as Ctrl+Super+Down") };
            as_root(args, || {
                println!("{}", mouse::apply_keyd(&a, &found)?);
                Ok(0)
            })
        }
        None => {
            let home = home_dir()?;
            let now: Vec<Model> = found.mice.iter().map(|(m, _)| *m).collect();
            let c = mouse::current(&home, &now);
            if c.mice.is_empty() {
                println!("No MX Master 3, MX Master 4 or Pebble found. Turn the mouse on and try again.");
                return Ok(0);
            }
            for (m, buttons) in &c.mice {
                let on = if now.contains(m) { "" } else { " (not connected)" };
                println!("{}{on}", m.name());
                for b in m.buttons() {
                    let a = buttons.get(b.id).cloned().unwrap_or(Action::Default);
                    let shown = match &a {
                        Action::Gestures(g) => format!("gestures: {}", g.iter().zip(mouse::DIRECTIONS).map(|(a, d)| format!("{d} {}", a.label())).collect::<Vec<_>>().join(", ")),
                        a => a.label(),
                    };
                    println!("  {:<18} {:<9} {shown}", b.name, b.id);
                }
            }
            println!("\nChange one: discovery mouse set MOUSE BUTTON default|dictate|dictate-hold|KEYS");
            println!("  for example: discovery mouse set mx3 back Ctrl+Insert   (mice: mx3, mx4, pebble)");
            println!("Undo the last change: discovery mouse undo");
            Ok(0)
        }
        Some("set") => {
            let home = home_dir()?;
            let (Some(m), Some(btn), Some(_)) = (rest.get(1).and_then(|m| Model::from_id(m)), rest.get(2), rest.get(3)) else {
                bail!("use: discovery mouse set mx3|mx4|pebble BUTTON default|dictate|dictate-hold|KEYS")
            };
            let Some(b) = m.button(&btn.to_lowercase()) else {
                bail!("the {} has these buttons: {}", m.name(), m.buttons().iter().map(|b| b.id).collect::<Vec<_>>().join(", "))
            };
            let want = rest[3..].join(" ");
            let a = Action::from_conf(&want).or_else(|| mouse::normalize(&want).map(Action::Keys));
            let Some(a) = a else { bail!("'{want}' is not default, dictate, dictate-hold or a key combo such as Ctrl+Super+Down") };
            let now: Vec<Model> = found.mice.iter().map(|(m, _)| *m).collect();
            let mut c = mouse::current(&home, &now);
            c.add(m);
            c.set(m, b.id, a.clone());
            c.save(&home)?;
            mouse_apply(&home, &c, m, &found)
        }
        // Solaar starts over (udev after a receiver or mouse appears, after
        // sleep, and Reconnect mice in Ground Control).
        Some("restart") => {
            let quiet = words.iter().any(|w| w == "--quiet");
            // "--after 2" (the automatic starts): wait for a burst of
            // devices to finish arriving, and skip it when Solaar has been
            // started over in the meantime anyway.
            let since = match words.iter().position(|w| w == "--after").and_then(|i| words.get(i + 1)).and_then(|n| n.parse::<u64>().ok()) {
                Some(secs) => {
                    let seen = std::time::SystemTime::now();
                    std::thread::sleep(Duration::from_secs(secs.min(30)));
                    // After every wake from sleep this runs on every computer. With
                    // no Logitech mouse or receiver connected there is nothing for
                    // Solaar to pick up again, so it is not started over for nothing
                    // (5.51); one that connects later starts this again by itself.
                    if !mouse::logitech_connected() {
                        return Ok(0);
                    }
                    Some(seen)
                }
                None => None,
            };
            match mouse::restart_solaar_since(words.iter().any(|w| w == "--if-missing"), since) {
                Ok(()) => {
                    if !quiet {
                        println!("Solaar started over, hidden.");
                    }
                    Ok(0)
                }
                Err(e) if quiet => {
                    eprintln!("{}", e.0);
                    Ok(0)
                }
                Err(e) => Err(e),
            }
        }
        // Started at sign-in by discovery-mice-watch.service: starts Solaar
        // over when a Logitech mouse comes back over Bluetooth (5.30).
        // From 5.77 it also keeps Solaar running and set up (a mouse that
        // was asleep when Solaar started was otherwise missed).
        Some("watch") => {
            let home = home_dir()?;
            // Rules an earlier version wrote in a way that didn't work well
            // (hold to talk, media keys, the MX Master 3S) are brought up to date.
            if let Err(e) = mouse::update_rules(&home) {
                eprintln!("mouse: {}", e.0);
            }
            std::thread::spawn(move || mouse::keep_solaar_ready(home));
            mouse::watch_bluetooth()?;
            Ok(0)
        }
        Some("apply") => {
            let home = home_dir()?;
            let now: Vec<Model> = found.mice.iter().map(|(m, _)| *m).collect();
            let c = mouse::current(&home, &now);
            c.save(&home)?;
            println!("{}", mouse::apply_solaar(&home, &c, &found)?);
            Ok(0)
        }
        Some("undo") => {
            let home = home_dir()?;
            let Some(before) = mouse::previous(&home) else { bail!("there is nothing to undo yet") };
            let now = mouse::Conf::load(&home).unwrap_or_default();
            before.save(&home)?;
            println!("{}", mouse::apply_solaar(&home, &before, &found)?);
            if before.get(Model::Pebble, "middle") != now.get(Model::Pebble, "middle") {
                return mouse_apply(&home, &before, Model::Pebble, &found);
            }
            Ok(0)
        }
        Some(other) => bail!("'{other}' is not a mouse command. Try: discovery mouse"),
    }
}

/// Use the saved settings for one mouse: Solaar for MX mice, keyd (as root) for the Pebble.
fn mouse_apply(home: &Path, c: &discovery_core::mouse::Conf, m: discovery_core::mouse::Model, found: &discovery_core::mouse::Found) -> Result<u8> {
    use discovery_core::mouse::{self, Model};
    if m != Model::Pebble {
        println!("{}", mouse::apply_solaar(home, c, found)?);
        return Ok(0);
    }
    let a = c.get(Model::Pebble, "middle").to_conf();
    let mut args = vec!["mouse".to_string(), "keyd".to_string()];
    args.extend(a.split_whitespace().map(String::from));
    if util::is_root() {
        println!("{}", mouse::apply_keyd(&c.get(Model::Pebble, "middle"), found)?);
        return Ok(0);
    }
    as_root(&args, || unreachable!())
}

/// Start an error with a capital letter, as a sentence.
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn ask_status(home: &Path) -> Result<u8> {
    let s = claude::Settings::load(home);
    let u = claude::Usage::load(home);
    println!("Claude key: {}", if claude::has_key(home) { "added (kept in ~/.config/discovery/claude.key, readable only by you)" } else { "none (discovery ask setup adds one)" });
    println!("Who answers: {}", s.who().words());
    println!("Spent: {} ({} questions)", claude::month_words(&u, s.limit()), u.asked);
    println!("Models: {} for Explain this, {} for questions, {} with --think", s.name(&s.model(claude::Kind::Explain)), s.name(&s.model(claude::Kind::Ask)), s.name(&s.model(claude::Kind::Think)));
    println!("To use newer models, change the names in ~/.config/discovery/claude.json, for example:");
    println!("  {{ \"models\": {{ \"ask\": \"{}\" }} }}", s.model(claude::Kind::Ask));
    Ok(0)
}

fn ask_setup(home: &Path, rest: &[String]) -> Result<u8> {
    let flag = rest.first().map(|s| s.as_str());
    match flag {
        Some("--remove") => {
            claude::remove_key(home)?;
            println!("The Claude key is removed from this laptop. The helpers are hidden again.");
            return Ok(0);
        }
        Some("--key") => {
            // The key comes in on standard input, never on the command line.
            let k = read_secret("Paste your Claude API key (it shows as dots): ");
            claude::save_key(home, &k)?;
            println!("Saved, readable only by you.");
            return Ok(0);
        }
        Some("--limit") => {
            let d: f64 = rest.get(1).and_then(|v| v.trim_start_matches('$').parse().ok()).filter(|d: &f64| d.is_finite()).ok_or_else(|| util::Error("give a number of dollars, such as: discovery ask setup --limit 10 (0 for none)".into()))?;
            claude::set_setting(home, "monthly_limit", serde_json::json!(d.max(0.0)))?;
            println!("{}", if d > 0.0 { format!("Claude stops answering after ${d} in a month.") } else { "No monthly limit.".into() });
            return Ok(0);
        }
        Some("--who") => {
            let w = rest.get(1).and_then(|v| claude::Who::parse(v)).ok_or_else(|| util::Error("choose claude, local or battery".into()))?;
            claude::set_setting(home, "who", serde_json::json!(w.key()))?;
            println!("Who answers: {}.", w.words());
            return Ok(0);
        }
        _ => {}
    }
    if !stdin_is_tty() {
        bail!("run this in a terminal, or use: discovery ask setup --key | --remove | --limit N | --who claude|local|battery");
    }
    println!("Claude helpers set-up\n");
    println!("The helpers use your own Claude API key (from the Claude Console, under API keys). API");
    println!("credit is separate from a Claude chat plan, and you pay per question: about 1\u{a2} each.");
    println!("The key stays in ~/.config/discovery/claude.key, readable only by you, and goes only to");
    println!("Anthropic. It is never in an ISO, a source zip or an upgrade.\n");
    if claude::has_key(home) {
        let a = read_line("A key is already added. Keep it [Enter], replace it [r] or remove it [x]? ");
        match a.to_lowercase().as_str() {
            "x" => {
                claude::remove_key(home)?;
                println!("Removed. The helpers are hidden again.");
                return Ok(0);
            }
            "r" => {
                let k = read_secret("Paste the new key (it shows as dots): ");
                claude::save_key(home, &k)?;
                println!("Saved.");
            }
            _ => {}
        }
    } else {
        let k = read_secret("Paste your Claude API key (it shows as dots), or press Enter to skip: ");
        if k.is_empty() {
            println!("No key added. Local AI can still answer if you choose it below.");
        } else {
            claude::save_key(home, &k)?;
            println!("Saved, readable only by you.");
        }
    }
    let s = claude::Settings::load(home);
    let lim = read_line(&format!("\nMonthly limit in dollars [{}] (0 for none): ", s.limit()));
    if let Some(d) = lim.trim_start_matches('$').replace(',', ".").parse::<f64>().ok().filter(|d| d.is_finite()) {
        claude::set_setting(home, "monthly_limit", serde_json::json!(d.max(0.0)))?;
    }
    println!("\nWho answers?\n  1  Always Claude\n  2  Always Local AI (nothing leaves the laptop)\n  3  Local AI when plugged in, Claude on battery");
    let w = read_line(&format!("Choose 1, 2 or 3 [{}]: ", match s.who() { claude::Who::Claude => 1, claude::Who::Local => 2, claude::Who::Battery => 3 }));
    let who = match w.as_str() {
        "1" => Some(claude::Who::Claude),
        "2" => Some(claude::Who::Local),
        "3" => Some(claude::Who::Battery),
        _ => None,
    };
    if let Some(w) = who {
        claude::set_setting(home, "who", serde_json::json!(w.key()))?;
    }
    flair::shine("\nDone. Try:  discovery ask \"what does discovery back do?\"");
    Ok(0)
}

// ---------------------------------------------------------------- the launcher's "ask ..."

/// A plugin for the COSMIC launcher (pop-launcher's JSON lines on stdin and stdout).
/// It asks only when Enter is pressed, never while typing.
fn copy_hint(line: &str, cmds: &[String]) -> &'static str {
    if cmds.iter().any(|c| line.trim_start_matches("$ ") == c) { "Enter copies this command" } else { "" }
}

fn launcher_ask() -> Result<u8> {
    use serde_json::{json, Value};
    use std::io::{BufRead, Write as _};
    let home = home_dir()?;
    let out = std::io::stdout();
    let send = |v: Value| {
        let mut o = out.lock();
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    };
    let row = |id: u32, name: &str, desc: &str, icon: &str| json!({"Append": {"id": id, "name": name, "description": desc, "icon": {"Name": icon}}});
    // The question being typed, and the answer to the last question asked.
    let mut typed = String::new();
    let mut answered: Option<(String, Vec<String>, Vec<String>)> = None;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        if req == json!("Exit") {
            break;
        }
        if let Some(q) = req.get("Search").and_then(|q| q.as_str()) {
            let q = q.trim_start();
            typed = q.strip_prefix("ask").unwrap_or(q).trim().to_string();
            if !claude::available(&home) {
                send(row(0, "Set up an AI helper in Ground Control", "AI helpers page, or in a terminal: discovery ask setup", "dialog-information"));
            } else if let Some((_, lines, cmds)) = answered.as_ref().filter(|a| a.0 == typed) {
                for (i, l) in lines.iter().take(4).enumerate() {
                    send(row(10 + i as u32, l, copy_hint(l, cmds), "dialog-information"));
                }
                send(row(1, "Open full answer", "In Ground Control, where you can ask a follow-up", "go-next"));
            } else if typed.is_empty() {
                send(row(0, "Ask about this computer", "Type your question after \"ask\", then press Enter", "dialog-question"));
            } else {
                send(row(0, &format!("Ask: {typed}"), "Press Enter to ask", "dialog-question"));
            }
            send(json!("Finished"));
        } else if let Some(id) = req.get("Activate").and_then(|i| i.as_u64()) {
            if !claude::available(&home) {
                let _ = std::process::Command::new("ground-control").args(["--page", "ai"]).spawn();
                send(json!("Close"));
                continue;
            }
            match id {
                0 if !typed.is_empty() => {
                    send(json!("Clear"));
                    send(row(2, "Asking\u{2026}", &typed, "content-loading"));
                    send(json!("Finished"));
                    let q = claude::Question { kind: claude::Kind::Ask, turns: vec![claude::Turn { user: true, text: format!("{typed}\n\n(Asked from the app launcher, which shows only four short lines: keep the answer to four short lines or fewer, with any command on its own line.)") }], local: false, pick: None };
                    let mut failed = false;
                    let (lines, cmds) = match claude::answer(&home, &q, HELP) {
                        Ok(a) => {
                            let lines: Vec<String> = a.text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
                            (lines, claude::commands_in(&a.text))
                        }
                        Err(e) => {
                            failed = true;
                            (vec![sentence(&e.0)], Vec::new())
                        }
                    };
                    send(json!("Clear"));
                    for (i, l) in lines.iter().take(4).enumerate() {
                        send(row(10 + i as u32, l, copy_hint(l, &cmds), "dialog-information"));
                    }
                    send(row(1, "Open full answer", "In Ground Control, where you can ask a follow-up", "go-next"));
                    send(json!("Finished"));
                    // What went wrong (offline, say) is not the answer: the same
                    // question can be asked again (5.147).
                    answered = (!failed).then(|| (typed.clone(), lines, cmds));
                }
                1 => {
                    let _ = std::process::Command::new("ground-control").args(["--page", "ai"]).spawn();
                    send(json!("Close"));
                }
                n if n >= 10 => {
                    // Copy a command line (or any line) to the clipboard.
                    if let Some((_, lines, _)) = &answered {
                        if let Some(l) = lines.get((n - 10) as usize) {
                            if let Ok(mut c) = std::process::Command::new("wl-copy").args(["--type", "text/plain"]).stdin(std::process::Stdio::piped()).spawn() {
                                if let Some(mut i) = c.stdin.take() {
                                    let _ = i.write_all(l.trim_start_matches("$ ").as_bytes());
                                }
                                let _ = c.wait();
                            }
                            send(json!("Close"));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(0)
}

/// Messages from the person's phone: `run` is what the service does, the
/// rest is Settings › Phone for the command line.
fn ai_phone(home: &Path, rest: &[String]) -> Result<u8> {
    use discovery_core::localai_phone as phone;
    let on = || {
        if phone::running(home) {
            return Ok(());
        }
        bail!("Messages from your phone are switched off. Turn them on in Local AI \u{203a} Settings \u{203a} Phone.")
    };
    match rest.get(1).map(String::as_str).unwrap_or("status") {
        "run" => {
            if let Err(e) = phone::run(home) {
                eprintln!("{e}");
                return Ok(1);
            }
        }
        "link" => {
            on()?;
            let old = phone::state(home).link;
            phone::new_link(home)?;
            for _ in 0..60 {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let s = phone::state(home);
                if let Some(l) = s.link.filter(|l| old.as_ref() != Some(l)) {
                    if let Some(q) = discovery_core::qr::encode(&l.address) {
                        println!("{}", q.terminal());
                    }
                    println!("{}\n\nIn SimpleX Chat on your phone: tap the pencil (new chat), then choose to scan or paste a link.\nIt works once, for 15 minutes.", l.address);
                    return Ok(0);
                }
                if !s.error.is_empty() {
                    bail!("{}", s.error);
                }
            }
            bail!("No code came. Check the internet connection and try again.");
        }
        "remove" => {
            on()?;
            let s = phone::state(home);
            let Some(name) = rest.get(2) else { bail!("say which phone: discovery ai phone remove NAME") };
            let Some(p) = s.phones.iter().find(|p| p.name.eq_ignore_ascii_case(name)) else { bail!("no phone called {name} is linked") };
            phone::remove(home, p.id)?;
            println!("{} can't write to Local AI any more.", p.name);
        }
        "status" => {
            let s = phone::state(home);
            println!("Messages from your phone are {}.", if phone::running(home) { "on" } else { "off" });
            for p in &s.phones {
                println!("  {} (linked {})", p.name, util::fmt_time(p.since, "%-d %B %Y", true));
            }
            if !s.error.is_empty() {
                println!("{}", s.error);
            }
        }
        _ => bail!("use: discovery ai phone status, link or remove NAME"),
    }
    Ok(0)
}

/// The account behind sudo or pkexec, as numbers.
fn calling_ids() -> Option<(u32, u32)> {
    let e = util::run_ok(&["getent", "passwd", &calling_user()?]).ok()?;
    let f: Vec<&str> = e.trim().split(':').collect();
    Some((f.get(2)?.parse().ok()?, f.get(3)?.parse().ok()?))
}

/// `discovery ai models move FOLDER`: Local AI's Settings › Models does this
/// too, with --app: progress as lines to read, and it stops when the app goes.
fn models_move(args: &[String], rest: &[String]) -> Result<u8> {
    use discovery_core::localai_place as place;
    use std::sync::atomic::{AtomicBool, Ordering};
    if rest.get(1).is_some_and(|w| w == "tidy") {
        return as_root(args, || {
            if !place::tidy() {
                bail!("some of the old copies aren't in the new folder, so they were left alone");
            }
            println!("The old copies are gone.");
            Ok(0)
        });
    }
    let app = rest.iter().any(|a| a == "--app");
    let Some(dir) = rest.get(2).filter(|d| !d.starts_with("--")) else { bail!("say which folder: discovery ai models move /mnt/big/AI-models") };
    let home = if util::is_root() { calling_home() } else { home_dir().ok() }.unwrap_or_else(|| PathBuf::from("/root"));
    if !app {
        let l = place::look(&home, Path::new(dir)).map_err(|e| util::Error(e.trim_end_matches('.').to_string()))?;
        println!("{}", l.reinstall.words());
    }
    let code = as_root(args, || {
        // One at a time.
        let lock = std::fs::File::create("/run/discovery-ai-models.lock")?;
        // SAFETY: a lock on a file that stays open while this runs.
        if unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&lock), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            bail!("the models are being moved already");
        }
        let dir = models_drive_at_startup(Path::new(dir))?;
        let l = place::look(&home, &dir).map_err(util::Error)?;
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        if app {
            // The window holds the other end: it says stop, or it is gone.
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut b = [0u8; 16];
                let _ = std::io::Read::read(&mut std::io::stdin(), &mut b);
                stop.store(true, Ordering::Relaxed);
            });
        }
        let (mut last, mut told) = (std::time::Instant::now(), String::new());
        let (n, lost) = place::change(&l.engine, true, calling_ids(), &stop, &mut |done, total, what| {
            if told != what || last.elapsed().as_millis() >= 400 {
                (last, told) = (std::time::Instant::now(), what.to_string());
                if app {
                    println!("@ {done} {total} {what}");
                } else {
                    print!("\r{what}: {} of {}      ", util::human_size(done), util::human_size(total));
                }
                let _ = std::io::Write::flush(&mut std::io::stdout());
            }
        })
        .map_err(|e| util::Error(e.trim_end_matches('.').to_string()))?;
        if app {
            if !lost.is_empty() {
                println!("! {}", lost.join(", "));
            }
            println!("= {}", l.engine.display());
        } else {
            println!("\nLocal AI's models are in {} now ({n}). New ones are downloaded there too.", place::shown(&l.engine).display());
            if !lost.is_empty() {
                println!("Damaged on the old drive, so left out: {}. Get it again.", lost.join(", "));
            }
        }
        Ok(0)
    })?;
    // The voices and picture makers are the person's own files.
    if code == 0 && !app && !util::is_root() {
        if let Err(e) = place::move_extras(&home, &place::shown(&place::now())) {
            println!("{e}");
        }
    }
    Ok(code)
}

/// A folder on a drive that Files opened (under /run/media, only for one
/// person and only after they clicked it): that drive opens at every startup
/// from now on, at /mnt/NAME, and the folder is there. Any other stays as it is.
fn models_drive_at_startup(dir: &Path) -> Result<PathBuf> {
    use discovery_core::{drives, localai_place as place};
    let dir = dir.canonicalize().map_err(|_| util::Error("that folder isn't there any more".into()))?;
    if !dir.starts_with("/run/media") && !dir.starts_with("/media") {
        return Ok(dir);
    }
    let Some(d) = place::drive_of(&dir).filter(|d| !d.uuid.is_empty()) else { bail!("that folder's drive couldn't be read") };
    let rel = dir.strip_prefix(&d.at).unwrap_or(Path::new("")).to_path_buf();
    let tab = std::fs::read_to_string("/etc/fstab").map_err(|e| util::Error(format!("/etc/fstab could not be read ({e}), so nothing was changed")))?;
    let size = util::avail_and_total(&d.at).map(|x| x.1).unwrap_or(0);
    let fstype = if matches!(d.fstype.as_str(), "ntfs3" | "fuseblk") { "ntfs".to_string() } else { d.fstype.clone() };
    let drive = drives::DataDrive { uuid: d.uuid.clone(), fstype, label: d.label.clone(), size, disk: String::new(), node: d.node.clone(), name: drives::folder_name(&d.label, size) };
    let at = match drives::opened_at(&tab, &drive) {
        Some(at) => at,
        None => {
            let Some((uid, gid)) = calling_ids() else { bail!("run this as yourself (it asks for your password), not as root") };
            let drive = drives::with_free_name(drive, &tab);
            let at = drives::mount_point(&drive);
            std::fs::create_dir_all(&at)?;
            folder_in_waiting_update(&at);
            util::write_atomic(Path::new("/etc/fstab"), drives::with_line(&tab, &drive.uuid, &drives::fstab_line(&drive, uid, gid)).as_bytes(), 0o644)?;
            let _ = util::run(&["systemctl", "daemon-reload"]);
            at
        }
    };
    if !util::is_mountpoint(Path::new(&at)) {
        // Closed where Files had it; when something there is in use, it is
        // open in both places until the next startup.
        let _ = util::run(&["umount", util::path_str(&d.at)]);
        util::run_ok(&["mount", &at])?;
    }
    let there = Path::new(&at).join(rel);
    if !there.is_dir() {
        bail!("the drive couldn't be opened at {at}");
    }
    Ok(there)
}

/// An update that is waiting for a restart was copied before this folder
/// existed, and system files are read-only once it runs: make the folder in
/// that copy too, or a drive might not open there.
fn folder_in_waiting_update(at: &str) {
    let l = Layout::from_env();
    if let Some(id) = State::load(&l).staged {
        if deploy::ensure_top(&l).is_ok() && l.version_root(&id).is_dir() {
            let _ = std::fs::create_dir_all(l.version_root(&id).join(at.trim_start_matches('/')));
        }
    }
}

/// Forge's kits without Local AI's window: `discovery ai kit [NAME get|remove]`.
fn ai_kit(home: &Path, rest: &[String]) -> Result<u8> {
    use discovery_core::localai_addons as addons;
    let word = |i: usize| rest.get(i).map(|s| s.as_str());
    let name = word(1).unwrap_or("rust");
    let Some(a) = addons::kit(name) else { bail!("there is no kit called {name}: the kits are {}", addons::KITS.join(", ")) };
    match word(2) {
        None => {
            let (left, takes) = (addons::left(home, &a), util::human_size(a.takes.max(a.bytes())));
            if addons::ready(home, a.key) {
                println!("{}: ready, in {} (about {takes})", a.name, addons::dir(home, a.key).display());
            } else if left == 0 {
                println!("{}: downloaded, not made ready yet: discovery ai kit {name} get", a.name);
            } else {
                println!("{}: not here. {} to download, about {takes} on the drive: discovery ai kit {name} get", a.name, util::human_size(left));
            }
        }
        Some("get") => {
            if let Some(t) = a.terms.filter(|_| addons::left(home, &a) > 0) {
                println!("{t}\n");
                if !yes_no("Do you agree?", "Agree", "Not now")? {
                    bail!("nothing was downloaded");
                }
            }
            let mut said = u64::MAX;
            addons::install(home, &a, &std::sync::atomic::AtomicBool::new(false), &mut |done, all| {
                let pct = done * 100 / all.max(1);
                if pct != said {
                    said = pct;
                    if pct < 100 {
                        println!("  {pct}% of {}", util::human_size(all));
                    } else {
                        println!("Making it ready: this computer builds a first app with it. That can take some minutes, once.");
                    }
                }
            })
            .map_err(util::Error)?;
            println!("{}: ready.", a.name);
        }
        Some("remove") => {
            addons::remove(home, a.key);
            println!("{}: removed.", a.name);
        }
        _ => bail!("use: discovery ai kit {name}, discovery ai kit {name} get, or discovery ai kit {name} remove"),
    }
    Ok(0)
}

fn ai_cmd(args: &[String], rest: &[String]) -> Result<u8> {
    use discovery_core::ai::{self, Settings};
    // Local AI is Ollama plus DiscoveryOS's own chat app (5.83); Open WebUI only where it was set up before.
    let webui = Path::new("/var/lib/discovery-ai/bin/open-webui").exists();
    let installed = ai::installed(Path::new("/"));
    let word = rest.first().map(|s| s.as_str()).unwrap_or("status");
    // Where models are kept belongs to the whole computer, so it needs administrator rights.
    if word == "models" {
        use discovery_core::localai_place as place;
        let Some(dir) = rest.get(1) else {
            let f = place::look_in(&place::now());
            println!("Local AI's models are in {} ({}, {}).", place::shown(&f.dir).display(), if f.models.len() == 1 { "1 model".into() } else { format!("{} models", f.models.len()) }, util::human_size(f.bytes));
            println!("To move them: discovery ai models move FOLDER");
            if let Some(w) = place::missing() {
                println!("{w}");
            }
            return Ok(0);
        };
        if matches!(dir.as_str(), "move" | "tidy") {
            return models_move(args, rest);
        }
        // Local AI: a paused download that isn't wanted any more.
        if dir == "drop" {
            return as_root(args, || {
                place::drop_pieces(&place::now(), &rest[2..]);
                Ok(0)
            });
        }
        // Before the engine starts, as its own account (discovery-keep-downloads.conf).
        if dir == "mend" {
            place::mend_downloads(&std::env::var_os("OLLAMA_MODELS").map(PathBuf::from).unwrap_or_else(place::now));
            return Ok(0);
        }
        if dir == "get" {
            let Some(id) = rest.get(2) else { bail!("say which model: discovery ai models get qwen3:4b") };
            let (tty, mut last) = (unsafe { libc::isatty(1) } == 1, std::time::Instant::now() - std::time::Duration::from_secs(1));
            discovery_core::localai::pull(id, &std::sync::atomic::AtomicBool::new(false), &mut |done, total| {
                if last.elapsed().as_millis() >= 400 {
                    last = std::time::Instant::now();
                    if tty { print!("\r{} of {}      ", util::human_size(done), util::human_size(total)) } else { println!("@ {done} {total}") }
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                }
            })
            .map_err(|e| util::Error(e.trim_end_matches('.').to_string()))?;
            println!("{}{id} is ready.", if tty { "\n" } else { "" });
            return Ok(0);
        }
        if !dir.starts_with('/') || dir.contains("..") || dir.chars().any(|c| c.is_control() || c == '"' || c == '\\' || c == '$' || c == '%') {
            bail!("give the full path of the folder, starting with /");
        }
        // The folder is handed to the AI service's own account, so it must
        // be a folder of its own, never a system folder or a whole home.
        let norm = dir.trim_end_matches('/');
        let top = ["", "/home", "/etc", "/usr", "/var", "/efi", "/root", "/boot", "/mnt", "/run", "/tmp", "/opt", "/srv", "/var/lib"];
        if top.contains(&norm) || (norm.starts_with("/home/") && norm.matches('/').count() == 2) {
            bail!("choose a folder just for the models (for example {norm}/AI-models), not {dir} itself");
        }
        return as_root(args, || {
            // Looked at as the administrator: the models' own folder may be closed to you.
            if let Some(why) = ai::models_folder_refused(Path::new(norm)) {
                bail!("{why}");
            }
            if let Some(p) = place::waits_for_drive(Path::new(norm)) {
                bail!("the drive that belongs at {} isn't connected. Connect it first", p.display());
            }
            std::fs::create_dir_all(dir)?;
            let (n, _) = place::change(Path::new(norm), false, calling_ids(), &std::sync::atomic::AtomicBool::new(false), &mut |_, _, _| {}).map_err(util::Error)?;
            println!("Models are now kept in {dir}{}. Models downloaded earlier stay where they were; to take them along, use: discovery ai models move FOLDER", if n > 0 { format!(" ({n} are there)") } else { String::new() });
            Ok(0)
        });
    }
    // Ready-made tool servers (5.126) run with uv (Python) or npm (Node).
    if word == "tool-helper" {
        let pkg = match rest.get(1).map(|s| s.as_str()) {
            Some("uv") => "uv",
            Some("npm") => "npm",
            // Proton Mail's Bridge, for Local AI's check-ins (5.130).
            Some("bridge") => "protonmail-bridge",
            // GitHub's own sign-in, for saving private apps' code (Forge).
            Some("gh") => "github-cli",
            _ => bail!("say which: discovery ai tool-helper uv (or npm, bridge or gh)"),
        };
        return as_root(args, || {
            let code = discovery_core::pkg::run_tty(&["pacman", "-S", "--needed", "--noconfirm", pkg])?;
            if code != 0 {
                bail!("{pkg} could not be installed (pacman returned {code})");
            }
            if pkg == "protonmail-bridge" {
                println!("Proton Mail Bridge is installed. Open it from your apps, sign in with your Proton account, then copy its Bridge password into Local AI \u{203a} Settings \u{203a} Check-ins.");
            } else {
                println!("{pkg} is ready: Local AI's tool servers that use it can start now.");
            }
            Ok(0)
        });
    }
    // Reading scans and photos of pages (5.122) needs tesseract, a system package.
    if word == "scans" {
        return as_root(args, || {
            let code = discovery_core::pkg::run_tty(&["pacman", "-S", "--needed", "--noconfirm", "tesseract", "tesseract-data-eng"])?;
            if code != 0 {
                bail!("the reader for scans could not be installed (pacman returned {code})");
            }
            println!("Local AI can now read scans and photos of pages in your shared folders. They are read at its next update.");
            Ok(0)
        });
    }
    if util::is_root() {
        bail!("run this as yourself, without sudo: it changes the settings of your own account");
    }
    let home = home_dir()?;
    let own = home.join(".config/discovery/ai.json");
    // Ground Control and Local AI change the same file: one after the other.
    let _turn = if ["share", "unshare", "never", "edit"].contains(&word) { Some(discovery_core::localai_mend::turn(&own.with_extension("lock"))?) } else { None };
    let mut s = Settings::for_user(&home);
    let units = ["discovery-ai-files.service", "discovery-ai-webui.service"];
    match word {
        // The night timer (discovery-ai-jobs.timer) does Local AI's overnight jobs.
        // The meaning search over the shared folders (5.122): bring it up to
        // date (the night timer and Local AI run this), or say how it is.
        // A speed check you start yourself (5.125): DiscoveryOS's settings
        // against Ollama's own, on one model, with the same fixed question.
        // Super + Escape: stop Local AI using the computer, at once.
        "stop" => {
            discovery_core::localai_computer::stop_now();
            Ok(0)
        }
        "speed" => {
            use discovery_core::localai as la;
            let model = match rest.get(1) {
                Some(m) => m.clone(),
                None => la::models(&home, &la::load_prefs(&home)).into_iter().filter(|m| !m.online).max_by_key(|m| m.bytes).map(|m| m.id).ok_or_else(|| util::Error("there's no local model yet".into()))?,
            };
            println!("Timing {model} with one fixed question, twice each way. Each way loads the model again, so this takes a few minutes.");
            let ways = [("Ollama's own settings", serde_json::json!({})), ("DiscoveryOS's settings", la::run_options(&model))];
            let mut texts = Vec::new();
            for (name, o) in ways {
                let _ = la::timed_answer(&model, o.clone()).map_err(util::Error)?;
                let t = la::timed_answer(&model, o).map_err(util::Error)?;
                println!("  {name}: reads {:.0} words a second, writes {:.1} words a second", t.read_per_sec * 0.75, t.write_per_sec * 0.75);
                texts.push(t.text);
            }
            let card = Path::new("/etc/systemd/system/ollama.service.d/discovery-speed.conf").exists();
            println!("  Graphics card setting (no staging copy): {}", if card { "on" } else { "off (only used with Vulkan)" });
            println!("  Same answer both ways: {}", if texts[0] == texts[1] { "yes, word for word" } else { "no (a tiny difference in rounding can change a word; the quality is the same)" });
            Ok(0)
        }
        "index" => {
            use discovery_core::localai_index as ix;
            let flags: Vec<&str> = rest[1..].iter().map(|s| s.as_str()).collect();
            if flags.contains(&"forget") {
                ix::forget(&home);
                println!("The search over your files was cleared. It is made again at the next update.");
                return Ok(0);
            }
            if flags.first() == Some(&"find") {
                let q = flags[1..].join(" ");
                let hits = ix::search(&home, &q, 6, &std::sync::atomic::AtomicBool::new(false)).map_err(|e| discovery_core::util::Error(e.trim_end_matches('.').to_string()))?;
                for h in hits {
                    let page = if h.page > 0 { format!(", page {}", h.page) } else { String::new() };
                    println!("{}{page}  ({:.2})\n  {}\n", h.path, h.score, discovery_core::library::clip(&h.text, 200).0);
                }
                return Ok(0);
            }
            if flags.contains(&"status") {
                let st = ix::status(&home);
                if st.running {
                    let p = st.progress.unwrap_or_default();
                    if p.state == "getting" {
                        println!("Getting the search model: {}%.", p.done);
                    } else {
                        println!("Reading your shared folders: {} of {} files.", p.done, p.total);
                    }
                } else if st.updated == 0 {
                    println!("Your files haven't been read for the search yet. Start it with: discovery ai index --get");
                } else {
                    println!("{} files in your shared folders, {} with words in them ({} passages). Last brought up to date {}.", st.files, st.with_text, st.passages, util::run(&["date", "-d", &format!("@{}", st.updated), "+%a %-d %b %H:%M"]).map(|o| o.out.trim().to_string()).unwrap_or_default());
                }
                if !st.model {
                    println!("The search model ({}) isn't downloaded (about {} GB).", ix::MODEL, ix::MODEL_GB);
                }
                if !st.scans {
                    println!("Scans and photos of pages are skipped; to read them: sudo discovery ai scans");
                }
                return Ok(0);
            }
            let quiet = flags.contains(&"--quiet");
            let get = flags.contains(&"--get");
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let mut last: Option<usize> = None;
            // By itself, and the charger is pulled out: what was read is kept,
            // and the rest waits for the charger.
            let _watch = (quiet && !policy::on_battery()).then(|| {
                let stop = stop.clone();
                policy::when_unplugged(move || stop.store(true, std::sync::atomic::Ordering::Relaxed))
            });
            if quiet {
                // Started by the timer or by Local AI: the engine may still be starting.
                discovery_core::localai::wait_for_ollama(120);
            }
            let r = ix::update(&home, get, &stop, &mut |p| {
                if !quiet && (last.is_none() || p.done >= last.unwrap_or(0) + 50 || p.state != "reading") {
                    last = Some(p.done);
                    if p.state == "getting" {
                        println!("Getting the search model\u{2026}");
                    } else if p.state == "reading" {
                        println!("Reading {} of {} files\u{2026}", p.done, p.total);
                    }
                }
            });
            return match r {
                Ok(n) => {
                    if !quiet {
                        println!("Done: {n} file{} read anew.", if n == 1 { "" } else { "s" });
                    }
                    Ok(0)
                }
                Err(e) => bail!("{}", e.trim_end_matches('.')),
            };
        }
        // The helper that checks in (5.128): mail and calendars, then the
        // Today list (the every-three-hours timer runs this).
        // Skills (5.132): list them, or add a skill folder.
        "skills" | "skill" => {
            use discovery_core::localai_skills as sk;
            if rest.get(1).map(|s| s.as_str()) == Some("add") {
                let Some(dir) = rest.get(2) else {
                    eprintln!("Usage: discovery ai skills add FOLDER (a folder with a SKILL.md)");
                    return Ok(2);
                };
                return match sk::add_folder(&home, std::path::Path::new(dir)) {
                    Ok(k) => {
                        println!("Added the skill {}.", k.name);
                        Ok(0)
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        Ok(1)
                    }
                };
            }
            let prefs = discovery_core::localai::load_prefs(&home);
            let all = sk::all(&home);
            if all.is_empty() {
                println!("No skills yet. Make one in Local AI \u{203a} Settings \u{203a} Skills.");
            }
            for k in all {
                let off = if prefs.skills_off.contains(&k.name) { " (off)" } else { "" };
                let from = if k.builtin { " [came with DiscoveryOS]" } else { "" };
                println!("{}{off}{from}\n  {}", k.name, k.description);
            }
            Ok(0)
        }
        "checkin" | "today" => {
            use discovery_core::localai_today as td;
            let quiet = rest.iter().any(|a| a == "--quiet");
            if word == "checkin" {
                // By itself: a model's work is not worth the last of a battery.
                if quiet && policy::battery_is_low() {
                    return Ok(0);
                }
                if !td::account(&home).set_up() {
                    if !quiet {
                        println!("Nothing to check yet: connect your mail or a calendar in Local AI \u{203a} Settings \u{203a} Check-ins.");
                    }
                    return Ok(0);
                }
                let look = || {
                    let f = td::check_in(&home, !rest.iter().any(|a| a == "--no-model"));
                    if let Some((title, body)) = td::notice(&f) {
                        discovery_core::localai_extras::notify(&title, &body);
                    }
                    f
                };
                let mut f = look();
                // The timer often fires the moment the computer wakes, before
                // it is online: look again soon, not in three hours (5.148).
                for secs in if quiet { &[30, 120][..] } else { &[] } {
                    if !f.only_unreached() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_secs(*secs));
                    f = look();
                }
                if !quiet {
                    println!("{} new email{}, {} on the calendar today and tomorrow, {} new thing{} for Today.", f.new_mail, if f.new_mail == 1 { "" } else { "s" }, f.events, f.new_items.len(), if f.new_items.len() == 1 { "" } else { "s" });
                }
                for e in &f.errors {
                    eprintln!("{e}");
                }
                return Ok(0);
            }
            let t = td::load(&home);
            let now = util::now_unix();
            for i in t.open() {
                println!("\u{2022} {}{}{}", i.title, if i.from.is_empty() { String::new() } else { format!(" ({})", i.from) }, if i.draft.is_some() { ": a reply is ready" } else { "" });
            }
            for e in &t.events {
                println!("  {}: {}", td::when_words(e, now), e.title);
            }
            if t.checked > 0 {
                println!("Last checked {}.", util::fmt_time(t.checked, "%-I:%M %p", true));
            }
            return Ok(0);
        }
        // Jobs at set times (5.151): list them, or do what is due (the timer runs this).
        "schedule" | "schedules" => {
            use discovery_core::localai_schedule as plan;
            if rest.get(1).map(|s| s.as_str()) == Some("run") {
                let (n, all_done) = plan::run_due(&home);
                println!("{n} scheduled job{} done.", if n == 1 { "" } else { "s" });
                // The timer's service is started again in a while when one still waits.
                return Ok(if all_done { 0 } else { 1 });
            }
            let list = plan::all(&home);
            if list.is_empty() {
                println!("No jobs are set. Ask in Local AI (\"every Friday at 5 PM, write my weekly review\") or open its Settings \u{203a} Schedules.");
            }
            for s in list {
                println!("{}: {}\n  {}", s.title, s.when.words(), plan::state(&s, util::now_unix()));
            }
            Ok(0)
        }
        // The drop folder (5.161): what is in it, on, off, or do it (its service runs this).
        "drop" => {
            use discovery_core::localai_drop as drop;
            match rest.get(1).map(|s| s.as_str()) {
                Some("run") => {
                    let n = drop::run(&home);
                    println!("{n} from the drop folder done.");
                }
                Some(w @ ("on" | "off")) => {
                    drop::switch(&home, w == "on").map_err(discovery_core::util::Error)?;
                    println!("{}", if w == "on" { format!("Put a file into {} and it is done by itself.", drop::folder(&home).display()) } else { "The drop folder is off. What is in it stays.".into() });
                }
                Some(w) => bail!("discovery ai drop: {w} isn't something it does. Use on, off or nothing."),
                None => {
                    println!("The drop folder ({}) is {}.", drop::folder(&home).display(), if drop::is_on(&home) { "on" } else { "off. Switch it on with: discovery ai drop on" });
                    if let Some(n) = drop::now() {
                        println!("Working on {}: {}", n.name, n.words);
                    }
                    for e in drop::entries(&home) {
                        println!("{}: {}\n  {}", e.name, e.words, e.place.display());
                    }
                }
            }
            Ok(0)
        }
        // The book maker (5.162): PDFs into EPUBs, each beside its PDF.
        "book" => {
            use discovery_core::localai_book as book;
            if rest.len() < 2 {
                bail!("say which: discovery ai book FILE.pdf");
            }
            let mut failed = 0;
            for f in &rest[1..] {
                let pdf = Path::new(f.as_str());
                let to = discovery_core::localai_tools::unique(&pdf.with_extension("epub"));
                let tty = stdin_is_tty();
                match book::make(pdf, &to, &std::sync::atomic::AtomicBool::new(false), &mut |w| if tty { eprint!("\r\x1b[K{w}") }) {
                    Ok(b) => println!("{}{}\n  {}", if tty { "\r\x1b[K" } else { "" }, to.display(), b.words()),
                    Err(e) => {
                        failed += 1;
                        eprintln!("{}{f}: {e}", if tty { "\r\x1b[K" } else { "" });
                    }
                }
            }
            Ok(if failed == 0 { 0 } else { 1 })
        }
        "phone" => ai_phone(&home, rest),
        "kit" => ai_kit(&home, rest),
        // What a timer runs once it has rung.
        "rang" => {
            if let Some(id) = rest.get(1) {
                discovery_core::localai_extras::rang(&home, id);
            }
            Ok(0)
        }
        // What discovery-ai-awake.service runs until tonight's jobs start.
        "jobs" if rest.get(1).is_some_and(|w| w == "stay-up") => {
            discovery_core::localai_night::stay_up(&home);
            Ok(0)
        }
        "jobs" => {
            let n = discovery_core::localai_extras::run_jobs(&home);
            println!("{n} overnight job{} done.", if n == 1 { "" } else { "s" });
            return Ok(0);
        }
        "status" | "folders" => {
            if !installed {
                println!("The Local AI extra is not installed. Add it with: discovery apps --add ai/local ai/voice");
                return Ok(0);
            }
            let running = util::run(&["systemctl", "is-active", "ollama.service"]).map(|o| o.out.trim() == "active").unwrap_or(false);
            println!("Local AI is {}.", if running { "ready. Open Local AI from your apps (or type local-ai)" } else { "installed but its engine isn't running. Restart the computer, or: sudo systemctl start ollama" });
            if webui {
                let on = util::run(&["systemctl", "--user", "is-active", units[1]]).map(|o| o.out.trim() == "active").unwrap_or(false);
                if on {
                    println!("The older chat page (Open WebUI) is at http://localhost:{}. Switch it off with: discovery ai webui off", ai::WEBUI_PORT);
                } else {
                    println!("The older chat page (Open WebUI) is switched off. To use it again: discovery ai webui on");
                }
            }
            let zims = discovery_core::library::newest_only(&discovery_core::library::find_in(&discovery_core::library::ai_places(&home))).len();
            if discovery_core::library::ai_ready(zims) {
                println!("It can look things up in your offline library ({zims} Kiwix files).");
            }
            if !s.files {
                println!("The assistant has no access to your files.");
            } else {
                println!("The assistant may look in:");
                for f in &s.folders {
                    println!("  {f}  ({})", if s.can_edit(f) { "read and edit" } else { "only read" });
                }
                for f in &s.never {
                    println!("  never: {f}");
                }
            }
            Ok(0)
        }
        "on" | "off" => {
            if !installed {
                bail!("the Local AI extra is not installed");
            }
            let verb = if word == "on" { "enable" } else { "disable" };
            // The older chat page stays as it is when Local AI is switched on
            // (5.94: it no longer starts by itself), and stops with it.
            if webui && word == "off" {
                util::run_ok(&["systemctl", "--user", verb, "--now", units[0], units[1], "discovery-ai-library.service"])?;
            } else {
                util::run_ok(&["systemctl", "--user", verb, "--now", "discovery-ai-library.service"])?;
            }
            println!("{}", if word == "on" { "Local AI is on. Open it from your apps." } else { "Local AI's background helpers are stopped for your account." });
            Ok(0)
        }
        // Open WebUI, the chat page from before 5.83: off by default from 5.94,
        // since Local AI's own app does what it did with far less memory.
        "webui" => {
            if !webui {
                bail!("the older chat page (Open WebUI) isn't on this computer; Local AI's own app is in your apps");
            }
            match rest.get(1).map(|s| s.as_str()) {
                Some("on") => {
                    // Masked by hand earlier (the command given before 5.94), it couldn't start.
                    let _ = util::run(&["systemctl", "--user", "unmask", units[0], units[1]]);
                    util::run_ok(&["systemctl", "--user", "enable", "--now", units[0], units[1], "discovery-ai-library.service"])?;
                    println!("The older chat page is on: http://localhost:{}. It starts at each sign-in until: discovery ai webui off", ai::WEBUI_PORT);
                }
                Some("off") => {
                    util::run_ok(&["systemctl", "--user", "disable", "--now", units[0], units[1]])?;
                    println!("The older chat page is off and won't start by itself. Local AI's own app is in your apps.");
                }
                _ => bail!("say on or off: discovery ai webui off"),
            }
            Ok(0)
        }
        "share" | "unshare" | "never" => {
            let Some(f) = rest.get(1).map(|f| f.trim_end_matches('/').to_string()).filter(|f| !f.is_empty() && !f.contains("..")) else {
                bail!("say which folder, for example: discovery ai {word} Projects");
            };
            // "." and the like count from the home folder: all of it, not the
            // folder the terminal happens to be in.
            if word != "unshare" && ai::holds_home(&home, &f) {
                bail!("choose a folder inside your home folder, not all of it. Names count from your home folder, for example: discovery ai {word} Documents/Notes");
            }
            // One folder under two spellings (Documents, ~/Documents) is one folder.
            let same = |x: &String| ai::same_folder(&home, x, &f);
            let shared_before = s.folders.iter().any(same);
            if word != "share" {
                s.folders.retain(|x| !same(x));
            }
            s.never.retain(|x| !same(x));
            // A folder inside one that stays shared is still reachable through
            // it, so "unshare" then means "never" (said plainly below).
            let covered = word == "unshare" && ai::covered_by(&s.folders, &home, &f).is_some();
            if covered {
                s.never.push(f.clone());
            }
            match word {
                "share" => {
                    // Already shared: it keeps its place and its read-or-edit choice.
                    if !shared_before {
                        s.folders.push(f.clone());
                    }
                    s.files = true;
                    println!("The assistant may now look in {f}.");
                }
                "never" => {
                    s.never.push(f.clone());
                    println!("The assistant will never look in {f}.");
                }
                _ if covered => println!("The assistant can no longer look in {f}. (The folder around it is still shared, so {f} is now on the never list.)"),
                _ => println!("The assistant can no longer look in {f}."),
            }
            std::fs::create_dir_all(own.parent().unwrap())?;
            s.save(&own)?;
            // A name typed from inside another folder points somewhere else
            // than meant; a "never" that protects nothing must not pass unnoticed.
            if word != "unshare" && !home.join(&f).exists() {
                println!("Note: there is nothing called {f} in your home folder. Names count from your home folder (for example Documents/Notes); a full path works too.");
            }
            Ok(0)
        }
        "edit" => {
            // `edit on|off` for every shared folder, `edit on|off FOLDER` for one (5.69).
            let on = match rest.get(1).map(|s| s.as_str()) {
                Some("on") => true,
                Some("off") => false,
                _ => bail!("use: discovery ai edit on|off   (every shared folder)   or   discovery ai edit on|off FOLDER"),
            };
            let before = !s.editable().is_empty();
            let typed = rest.get(2).map(|f| f.trim_end_matches('/'));
            // Off for a folder inside one it may change files in would change
            // nothing: it reaches the folder through the one around it.
            if let (false, Some(f)) = (on, typed) {
                if let Some(around) = ai::covered_by(&s.editable(), &home, f) {
                    bail!("{f} is inside {around}, where the assistant may change files. To stop that: discovery ai edit off {around}. To keep it out of {f} altogether: discovery ai never {f}");
                }
            }
            // The folder by the name it was shared under (Documents for ~/Documents).
            let folder = match typed {
                Some(f) => match s.folders.iter().find(|x| ai::same_folder(&home, x, f)) {
                    Some(shared) => Some(shared.clone()),
                    None => bail!("{f} is not shared with the assistant. Share it first: discovery ai share {f}"),
                },
                None => None,
            };
            match &folder {
                Some(f) => s.set_edit(f, on),
                None => s.set_edit_all(on),
            }
            std::fs::create_dir_all(own.parent().unwrap())?;
            s.save(&own)?;
            // The chat page learns whether it may change files when it starts.
            if before != !s.editable().is_empty() {
                let _ = util::run(&["systemctl", "--user", "try-restart", units[0], units[1]]);
            }
            let kept = " Earlier contents are kept in ~/.local/share/discovery/ai-changes.";
            match (folder, on) {
                (Some(f), true) => println!("The assistant may now change files in {f}.{kept}"),
                (Some(f), false) => println!("The assistant may only read files in {f} now."),
                (None, true) => println!("The assistant may now change files in the shared folders.{kept}"),
                (None, false) => println!("The assistant may only read files now."),
            }
            Ok(0)
        }
        _ => bail!("unknown choice. See: discovery help"),
    }
}

/// Find Windows among the firmware's startup entries: "Boot0003* Windows Boot Manager ..."
fn windows_entry(efibootmgr: &str) -> Option<String> {
    efibootmgr.lines().find_map(|l| {
        let rest = l.strip_prefix("Boot")?;
        let (num, name) = rest.split_once(|c: char| c == '*' || c == ' ')?;
        (num.len() == 4 && num.chars().all(|c| c.is_ascii_hexdigit()) && name.to_lowercase().contains("windows")).then(|| num.to_string())
    })
}

fn windows() -> Result<u8> {
    let list = util::run_ok(&["efibootmgr"]).map_err(|_| "this computer's startup entries could not be read")?;
    let Some(num) = windows_entry(&list) else {
        bail!("Windows was not found in this computer's startup menu. Pick it from the firmware's own startup menu instead (often F12, F11 or Esc while the computer starts).");
    };
    util::run_ok(&["efibootmgr", "--bootnext", &num]).map_err(|_| "the firmware would not take the change")?;
    println!("Restarting into Windows. The next start after that goes back to DiscoveryOS.");
    util::run_ok(&["systemctl", "reboot"])?;
    Ok(0)
}

#[cfg(test)]
mod extras_tests {
    use super::windows_entry;

    #[test]
    fn finds_windows() {
        let out = "BootCurrent: 0001\nTimeout: 0 seconds\nBootOrder: 0001,0003,2001\nBoot0001* DiscoveryOS\tHD(5,GPT,...)/File(\\EFI\\systemd\\systemd-bootx64.efi)\nBoot0003* Windows Boot Manager\tHD(1,GPT,...)/File(\\EFI\\Microsoft\\Boot\\bootmgfw.efi)\nBoot2001* EFI USB Device\tRC\n";
        assert_eq!(windows_entry(out), Some("0003".to_string()));
        assert_eq!(windows_entry("Boot0001* DiscoveryOS\nBootOrder: 0001\n"), None);
    }
}

#[cfg(test)]
mod exit_code_tests {
    use super::*;

    #[test]
    fn a_command_that_was_killed_is_not_a_success() {
        assert_eq!(child_code(0), 0);
        assert_eq!(child_code(1), 1);
        assert_eq!(child_code(75), 75, "'try again later' is passed on");
        assert_eq!(child_code(255), 255);
        assert_eq!(child_code(-1), 1, "ended by a signal");
        assert_eq!(child_code(256), 1);
    }

    #[test]
    fn a_version_that_does_not_start_restarts_only_towards_a_good_one() {
        let e = |id: &str, tries_left, staged| deploy::Entry { id: id.into(), file: PathBuf::new(), tries_left, staged };
        assert!(restart_helps(&[e("1", None, false), e("2", Some(2), false)], "2"));
        assert!(!restart_helps(&[e("2", Some(2), false)], "2"), "nothing to go back to");
        assert!(!restart_helps(&[e("1", Some(0), false), e("2", Some(2), false)], "2"), "the other one failed too");
        assert!(!restart_helps(&[e("1", None, false), e("2", None, false)], "2"), "it has started well before");
        assert!(!restart_helps(&[e("3", None, true), e("2", Some(1), false)], "2"), "an update that waits is not a way back");
        assert!(person_session("UID=1000\nCLASS=user\nSEAT=seat0\n"));
        assert!(!person_session("UID=967\nCLASS=greeter\n") && !person_session("CLASS=manager\n"));
    }

    #[test]
    fn three_desktops_that_fall_shut_speak_against_a_version() {
        let (none, a, b): (&[String], _, _) = (&[], ["1 5".to_string()], ["2 9".to_string()]);
        let mut d = Desks::default();
        for t in [10, 40, 70] {
            assert_eq!(d.look(t, &a), None);
            assert_eq!(d.look(t + 8, none), (t == 70).then_some(false), "{t}");
        }
        // One that stays a while in between starts the count again.
        let mut d = Desks::default();
        for (t, open) in [(0, &a[..]), (9, none), (10, &b[..]), (19, none), (20, &a[..]), (100, none), (110, &b[..]), (115, none), (120, &a[..]), (122, none)] {
            assert_eq!(d.look(t, open), None, "{t}");
        }
        assert_eq!(d.look(130, &b), None);
        assert_eq!(d.look(310, &b), Some(true));
        // Spread over an evening they mean nothing.
        let mut d = Desks::default();
        for t in [0, 400, 800, 1200] {
            d.look(t, &a);
            assert_eq!(d.look(t + 5, none), None);
        }
    }

    #[test]
    fn only_desktops_of_people_are_watched() {
        let dir = std::env::temp_dir().join(format!("desks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (n, class, place, state) in [("1", "greeter", "SEAT=seat0\nVTNR=1", "active"), ("2", "user", "SEAT=seat0\nVTNR=2", "active"), ("3", "user", "SEAT=seat0\nVTNR=1", "active"), ("4", "user", "SEAT=seat0\nVTNR=1", "closing"), ("5", "manager", "", "active"), ("6", "user", "REMOTE=1", "active")] {
            std::fs::write(dir.join(n), format!("UID=1000\nSTATE={state}\nCLASS={class}\n{place}\nSERVICE=login\nREALTIME=77\n")).unwrap();
        }
        assert_eq!(desktops_open(&dir), ["3 77"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_upgrade_runs_only_from_where_it_was_unpacked() {
        let t = std::env::temp_dir().join(format!("discovery-script-in-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (work, theirs) = (t.join("work"), t.join("theirs"));
        std::fs::create_dir_all(work.join("a/upgrade.sh")).unwrap();
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("upgrade.sh"), "").unwrap();
        std::os::unix::fs::symlink(&theirs, work.join("b")).unwrap();
        std::fs::create_dir_all(work.join("c")).unwrap();
        std::os::unix::fs::symlink(theirs.join("upgrade.sh"), work.join("c/upgrade.sh")).unwrap();
        assert_eq!(script_in(&work), None, "a link to someone else's folder or file");
        std::fs::create_dir_all(work.join("d")).unwrap();
        std::fs::write(work.join("d/upgrade.sh"), "").unwrap();
        assert_eq!(script_in(&work), Some(work.join("d/upgrade.sh")));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn the_recovery_menu_at_startup_stays_when_ctrl_d_is_pressed() {
        assert!(recovery_menu_ends(false, 1), "opened by hand: Ctrl-D leaves it");
        assert!(!recovery_menu_ends(true, 1), "in place of the sign-in screen there is nothing behind it");
        assert!(!recovery_menu_ends(true, 19));
        assert!(recovery_menu_ends(true, 20), "a keyboard that is gone: it must not ask for ever");
    }

    #[test]
    fn a_setup_list_carries_package_names_only() {
        for name in ["firefox", "gtk4", "libc++", "python-pip", "qt6-base", "r8168-dkms", "xorg-server", "lib32-mesa", "foo_bar", "a.b@c"] {
            assert!(package_name_ok(name), "{name}");
        }
        // Options for the package manager, a path, a shell word.
        for name in ["--noconfirm", "-dd", "--config", "-", "../x", "a/b", "a;b", "$(x)", "a b"] {
            assert!(!package_name_ok(name), "{name}");
        }
    }

    #[test]
    fn output_that_cannot_be_written_is_not_a_crash() {
        assert_eq!(output_failure("failed printing to stdout: Broken pipe (os error 32)"), Some((141, None)));
        assert_eq!(output_failure("failed printing to stderr: Broken pipe (os error 32)"), Some((141, None)));
        assert_eq!(output_failure("failed printing to stdout: No space left on device (os error 28)"), Some((1, Some("No space left on device (os error 28)"))));
        // A real mistake in the program is still reported as one.
        assert_eq!(output_failure("called `Option::unwrap()` on a `None` value"), None);
        assert_eq!(output_failure("index out of bounds: the len is 32 but the index is 32"), None);
    }

    #[test]
    fn a_stop_while_the_upgrade_script_runs_is_sat_out_and_remembered() {
        assert_eq!(sitting_out_a_stop(|| 7), (7, None), "nothing arrived");
        for sig in [libc::SIGINT, libc::SIGHUP] {
            // Whoever started the tests may have chosen to ignore it (nohup,
            // a background job): then it stays ignored and nothing is noted.
            let ignored = unsafe {
                let was = libc::signal(sig, libc::SIG_DFL);
                libc::signal(sig, was);
                was == libc::SIG_IGN
            };
            let (answer, stop) = sitting_out_a_stop(|| {
                unsafe { libc::raise(sig) };
                "still here"
            });
            assert_eq!(answer, "still here");
            assert_eq!(stop, (!ignored).then_some(sig));
            // And afterwards it is handled as it was before.
            let now = unsafe {
                let now = libc::signal(sig, libc::SIG_DFL);
                libc::signal(sig, now);
                now
            };
            assert_eq!(now == libc::SIG_IGN, ignored);
            assert_ne!(now, note_a_stop as extern "C" fn(libc::c_int) as libc::sighandler_t);
        }
    }

    #[test]
    fn end_of_input_is_not_a_bare_enter() {
        assert_eq!(answer_from(Ok(1), "\n"), Some(String::new()), "Enter");
        assert_eq!(answer_from(Ok(4), " 1 3\n"), Some("1 3".to_string()));
        assert_eq!(answer_from(Ok(0), ""), None, "Ctrl-D, or no keyboard");
        assert_eq!(answer_from(Err(std::io::Error::other("gone")), ""), None);
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn file_history_stays_in_the_home_folders() {
        assert_eq!(home_path("/home/guest/Documents/notes.md").unwrap(), PathBuf::from("/home/guest/Documents/notes.md"));
        assert_eq!(home_path("/home/guest/./Documents/../notes.md").unwrap(), PathBuf::from("/home/guest/notes.md"));
        assert!(home_path("/home/guest/../../etc/passwd").is_err());
        assert!(home_path("/homework/notes.md").is_err());
        assert!(home_path("/etc/passwd").is_err());
    }

    #[test]
    fn a_small_copy_does_not_look_empty() {
        assert_eq!(copy_size(false, 0), "empty");
        assert_eq!(copy_size(false, 12), "1 KB");
        assert_eq!(copy_size(false, 48_200), "49 KB");
        assert_eq!(copy_size(false, 3_400_000), "3 MB");
        assert_eq!(copy_size(true, 4096), "folder");
    }
}

#[cfg(test)]
mod power_saver_tests {
    use super::{power_saver_check, Level};

    #[test]
    fn off_is_a_note_only_where_on_is_usual() {
        assert_eq!(power_saver_check(true, false).level, Level::Good);
        let off = power_saver_check(false, false);
        assert_eq!(off.level, Level::Note);
        assert!(!off.detail.contains("Ground Control"), "Ground Control has no switch for it");
        // A game handheld comes with it off: nothing to look at.
        assert_eq!(power_saver_check(false, true).level, Level::Good);
    }
}

#[cfg(test)]
mod app_words_tests {
    use super::app_update_words;

    #[test]
    fn apps_by_their_names() {
        let l = "Zen\tapp/app.zen_browser.zen/x86_64/stable\nLocale\truntime/app.zen_browser.zen.Locale/x86_64/stable\n";
        assert_eq!(app_update_words(l), "Zen and app support files");
        let l = "Zen\tapp/app.zen_browser.zen/x86_64/stable\nFirefox\tapp/org.mozilla.firefox/x86_64/stable\n\tapp/com.example.Thing/x86_64/stable\n";
        assert_eq!(app_update_words(l), "Zen, Firefox and Thing");
        assert_eq!(app_update_words("Freedesktop Platform\truntime/org.freedesktop.Platform/x86_64/24.08\n"), "app support files");
        assert_eq!(app_update_words(""), "");
    }
}

#[cfg(test)]
mod sleep_tests {
    use super::sleep_words;

    #[test]
    fn sleep_line() {
        let l = sleep_words("ended=1\nseconds=28800\ndeep_us=27360000000\nused_uwh=2400000\n").unwrap();
        assert_eq!(l, "Last sleep: 8h 00m, 95% of it in the deepest power state, 2.4 Wh used (0.30 W)");
        assert!(sleep_words("seconds=7200\ndeep_us=0\n").unwrap().contains("(low:"));
        assert!(sleep_words("seconds=20\n").is_none());
        for (status, words) in [("changed", "batteries changed"), ("charging", "was charging"), ("unavailable", "readings unavailable")] {
            let l = sleep_words(&format!("seconds=3600\nbattery={status}\n")).unwrap();
            assert!(l.contains(words) && !l.contains("Wh used"));
        }
        assert!(sleep_words("seconds=3600\nused_uwh=0\n").unwrap().contains("0.0 Wh used"));
    }
}

#[cfg(test)]
mod finger_tests {
    use super::finger_words;

    #[test]
    fn the_reader_speaks_plainly() {
        let mut n = 0;
        let mut say = |l: &str| finger_words(l, &mut n);
        assert_eq!(say("Using device /net/reactivated/Fprint/Device/0"), None);
        assert!(say("Enrolling right-index-finger finger.").unwrap().contains("right index finger"));
        assert!(say("Enroll result: enroll-stage-passed").unwrap().contains("touch 1."));
        assert!(say("Enroll result: enroll-retry-scan").unwrap().contains("Try again"));
        assert!(say("Enroll result: enroll-stage-passed").unwrap().contains("touch 2."));
        assert_eq!(say("Enroll result: enroll-completed").unwrap(), "Your finger is recorded.");
    }
}
