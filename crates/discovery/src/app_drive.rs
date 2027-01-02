//! `discovery app-drive`: apps on a USB drive, to install without the
//! internet (5.149). The work is in discovery_core::appdrive; this asks,
//! says how it goes and says how it ended.

use super::*;
use discovery_core::appdrive::{self, Local, Mounted, OnDrive, Outcome, Source};
use discovery_core::catalog::Catalog;

const NONE: &str = "No USB drive that can hold apps was found. Plug one in and try again. (It needs a format computers can read, such as exFAT or ext4.)";

/// Which drive: a folder, a named one, or whichever is plugged in.
struct On {
    at: Option<PathBuf>,
    drive: Option<String>,
}

pub fn command(l: &Layout, args: &[String], rest: &[String]) -> Result<u8> {
    let mut rest: Vec<String> = rest.to_vec();
    let mut option = |name: &str| -> Result<Option<String>> {
        let Some(i) = rest.iter().position(|a| a == name) else { return Ok(None) };
        if i + 1 >= rest.len() {
            bail!("say which after {name}");
        }
        let v = rest.remove(i + 1);
        rest.remove(i);
        Ok(Some(v))
    };
    let on = On {
        // A folder in place of a plugged-in drive: a network share, or a test.
        at: option("--at")?.map(PathBuf::from),
        // One of several drives, by name or ID.
        drive: option("--drive")?,
    };
    let names: Vec<String> = rest.iter().skip(1).filter(|a| !a.starts_with("--")).cloned().collect();
    let what = rest.first().map(|s| s.as_str());
    if !matches!(what, None | Some("list" | "--plugged")) && !appdrive::have_tools() {
        bail!("Flatpak is missing on this system, so there are no store apps to copy");
    }
    match what {
        None | Some("list") => {
            show(l, &on);
            Ok(0)
        }
        // A drive was plugged in (94-discovery-app-drive.rules).
        Some("--plugged") => {
            if !util::is_root() {
                bail!("this is run by the system and needs administrator rights");
            }
            let _ = util::log_to(&l.logdir.join("discovery.log"));
            plugged_in(l);
            Ok(0)
        }
        // The installer asks, in the live session.
        Some("--look") => {
            if !util::is_root() {
                bail!("this is run by the installer and needs administrator rights");
            }
            println!("{}", serde_json::to_string(&appdrive::find(l, &system(l)))?);
            Ok(0)
        }
        // The work goes on until the drive is closed again, whatever stops it.
        Some("choose" | "make") => held(args, || choose(l, &on)),
        Some("add") => held(args, || add(l, &on, &names)),
        Some("remove") => held(args, || remove(l, &on, &names)),
        Some("refresh") => held(args, || refresh(l, &on)),
        Some("size") => held(args, || size(l, &on, &names)),
        Some("install") => held(args, || install(l, &on, &names)),
        Some(other) => bail!("'{other}' is not an app drive option. Try: discovery app-drive"),
    }
}

fn held(args: &[String], f: impl FnOnce() -> Result<u8>) -> Result<u8> {
    let _stay = util::Unstopped::hold();
    as_root(args, f)
}

fn system(l: &Layout) -> discovery_core::careful::Drives {
    discovery_core::careful::system_drives(&l.esp)
}

fn show(l: &Layout, on: &On) {
    let seen = match &on.at {
        Some(d) => Mounted::folder(d).map(|m| m.look(l)).into_iter().filter(|s| !s.apps.is_empty()).collect(),
        None => appdrive::plugged(l),
    };
    if seen.is_empty() {
        println!("No drive with apps is plugged in.");
        println!("\nAn offline app drive is a USB drive with apps on it. Any DiscoveryOS computer installs them from it");
        println!("without the internet. Plug in a drive and type: discovery app-drive make");
        println!("Everything else on the drive stays as it is.");
        return;
    }
    for d in &seen {
        println!("{}: {}, {} free", d.name, count(d.apps.len()), util::human_size(d.free));
        for a in &d.apps {
            println!("  {:<32} {}", a.name, appdrive::age(a.when));
        }
        println!();
    }
    println!("  discovery app-drive install   Install apps from it on this computer");
    println!("  discovery app-drive choose    Choose which apps are on it");
    println!("  discovery app-drive refresh   Bring the apps on it up to date");
}

fn count(n: usize) -> String {
    match n {
        0 => "no apps".into(),
        1 => "1 app".into(),
        _ => format!("{n} apps"),
    }
}

/// The drive to work on: the only one, the one named, or the one picked.
fn pick(l: &Layout, on: &On, with_apps: bool) -> Result<Option<Mounted>> {
    if let Some(d) = &on.at {
        return Mounted::folder(d).map(Some);
    }
    let system = system(l);
    let mut found = appdrive::drives(&system);
    if with_apps {
        let seen = appdrive::find(l, &system);
        found.retain(|d| seen.iter().any(|s| s.uuid == d.uuid));
        if found.is_empty() {
            bail!("no drive with apps on it is plugged in");
        }
    }
    if found.is_empty() {
        bail!("{}", NONE.trim_end_matches('.'));
    }
    let n = match &on.drive {
        Some(w) => found.iter().position(|d| d.uuid == *w || d.label == *w || d.path == *w).ok_or_else(|| format!("no drive called '{w}' was found"))?,
        None if found.len() == 1 => 0,
        None => {
            let names: Vec<String> = found.iter().map(|d| d.title()).collect();
            let picked = if window::on() {
                window::pick("Which drive?", &names)
            } else {
                for (n, name) in names.iter().enumerate() {
                    println!("  {}. {name}", n + 1);
                }
                read_line("\nType a number and press Enter (q to leave): ").parse::<usize>().ok().filter(|n| *n >= 1 && *n <= found.len()).map(|n| n - 1)
            };
            match picked {
                Some(n) => n,
                None => return Ok(None),
            }
        }
    };
    Mounted::open(&found[n], appdrive::For::Work).map(Some)
}

/// Apps by name, ID or DiscoveryOS's own name for them.
fn wanted(names: &[String]) -> Result<Vec<Local>> {
    let c = Catalog::load();
    let (here, cannot) = appdrive::installed();
    names
        .iter()
        .map(|n| {
            if cannot.iter().any(|x| x.eq_ignore_ascii_case(n)) {
                bail!("{n} always fetches its program from its maker's site, so it can't be installed without the internet");
            }
            let same = |a: &Local| a.id == *n || a.name.eq_ignore_ascii_case(n);
            if let Some(a) = here.iter().find(|a| same(a)) {
                return Ok(a.clone());
            }
            let known = c.apps().filter(|a| a.pacman.is_empty() && a.aur.is_empty()).find(|a| a.flatpak == *n || a.id == *n || a.name.eq_ignore_ascii_case(n));
            match known {
                Some(a) => Ok(Local { id: a.flatpak.clone(), name: a.name.clone() }),
                None if discovery_core::perms::valid_id(n) => Ok(Local { id: n.clone(), name: n.rsplit('.').next().unwrap_or(n).to_string() }),
                None => bail!("no app called '{n}' was found. Give its name as on this computer, or its ID (org.gimp.GIMP)"),
            }
        })
        .collect()
}

fn screen(title: &str) {
    if window::on() {
        progress::start_lines();
    } else {
        progress::start(title);
    }
    progress::step(title);
}

/// Which apps are on the drive: tick to add, untick to take off.
fn choose(l: &Layout, to: &On) -> Result<u8> {
    let Some(m) = pick(l, to, false)? else {
        println!("Nothing changed.");
        return Ok(0);
    };
    println!("Looking at your apps\u{2026}");
    let on: Vec<OnDrive> = appdrive::list(&m.dir);
    let (here, cannot) = appdrive::installed();
    let has = |id: &str| on.iter().any(|a| a.id == id);
    // On the drive first, then what is on this computer, then what
    // DiscoveryOS offers and could be fetched for it.
    let mut all: Vec<(Local, &str)> = on.iter().map(|a| (Local { id: a.id.clone(), name: a.name.clone() }, "on the drive")).collect();
    let mut more = |a: Local, why: &'static str| {
        if !all.iter().any(|(x, _)| x.id == a.id) {
            all.push((a, why));
        }
    };
    here.iter().for_each(|a| more(a.clone(), ""));
    let c = Catalog::load();
    let mut offered: Vec<Local> = c.apps().filter(|a| a.pacman.is_empty() && a.aur.is_empty() && !a.flatpak.is_empty() && !cannot.contains(&a.name)).map(|a| Local { id: a.flatpak.clone(), name: a.name.clone() }).collect();
    // Offline there is nothing to download them with.
    if !setup::online() && !layout::scratch_mode() {
        offered.clear();
    }
    offered.sort_by_key(|a| a.name.to_lowercase());
    offered.into_iter().for_each(|a| more(a, "downloads first"));
    if all.is_empty() {
        bail!("there are no store apps on this computer to copy");
    }
    let ids: Vec<String> = all.iter().map(|(a, _)| a.id.clone()).collect();
    let mut s = appdrive::sizes(&ids, &m);
    // What is on the drive already takes nothing more.
    for i in (0..ids.len()).filter(|i| has(&ids[*i])) {
        s.own[i] = 0;
        s.shared.iter_mut().for_each(|x| x.1.retain(|n| *n != i));
    }
    // A drive that is new gets this computer's apps; later, what it has.
    let ticks: Vec<bool> = ids.iter().map(|id| if on.is_empty() { here.iter().any(|a| a.id == *id) } else { has(id) }).collect();
    let labels: Vec<String> = all.iter().enumerate().map(|(i, (a, why))| {
        let size = if s.own[i] > 0 { util::human_size(s.own[i]) } else { String::new() };
        let about: Vec<&str> = [why, size.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
        if about.is_empty() { a.name.clone() } else { format!("{} ({})", a.name, about.join(", ")) }
    }).collect();
    let mut text = format!("Which apps should be on {}? Everything else on it stays as it is.", m.name);
    if !cannot.is_empty() {
        text.push_str(&format!("\nThese always need the internet, so they can't go on a drive: {}.", cannot.join(", ")));
    }
    let picked = if window::on() {
        window::pick_some(&text, &labels, if on.is_empty() { "Put them on the drive" } else { "Save" }, &ticks, Some(s))
    } else {
        by_number(&text, &labels, &ticks, &s)
    };
    let Some(picked) = picked else {
        println!("Nothing changed.");
        return Ok(0);
    };
    let off: Vec<String> = on.iter().filter(|a| !picked.iter().any(|i| ids[*i] == a.id)).map(|a| a.id.clone()).collect();
    let new: Vec<Local> = picked.iter().filter(|i| !has(&ids[**i])).map(|i| all[*i].0.clone()).collect();
    if off.is_empty() && new.is_empty() {
        println!("Nothing changed.");
        return Ok(0);
    }
    screen("Copying the apps");
    let r = (|| {
        if !off.is_empty() {
            progress::within(0.0, "Making room");
            appdrive::remove(l, &m, &off)?;
        }
        if new.is_empty() { Ok(Outcome::default()) } else { appdrive::put(l, &m, &new, &mut |f, w| progress::within(f, w)) }
    })();
    ended(l, m, r, off.len())
}

/// In a terminal: the list with numbers.
fn by_number(text: &str, labels: &[String], ticks: &[bool], s: &window::Room) -> Option<Vec<usize>> {
    println!("\n{text}\n");
    for (i, n) in labels.iter().enumerate() {
        println!("  {:>3}. [{}] {n}", i + 1, if ticks[i] { "x" } else { " " });
    }
    let as_is: Vec<usize> = (0..labels.len()).filter(|i| ticks[*i]).collect();
    let a = read_answer("\nPress Enter for the ones marked x, type the numbers of all that should be on it (for example: 1 3 5), or q to leave: ")?;
    let picked = if a.is_empty() {
        as_is
    } else {
        let mut v = Vec::new();
        for w in a.split([' ', ',']).filter(|w| !w.is_empty()) {
            match w.parse::<usize>() {
                Ok(n) if n >= 1 && n <= labels.len() => v.push(n - 1),
                _ => return None,
            }
        }
        v
    };
    let takes = s.takes(&(0..labels.len()).map(|i| picked.contains(&i)).collect::<Vec<_>>());
    println!("\nThat takes about {} of the {} free.", util::human_size(takes), util::human_size(s.free));
    if takes > s.free {
        println!("It does not fit. Choose fewer apps.");
        return None;
    }
    yes_no("Go on?", "", "").ok()?.then_some(picked)
}

/// Say how a change to a drive ended, and close it.
fn ended(l: &Layout, m: Mounted, r: Result<Outcome>, off: usize) -> Result<u8> {
    progress::finish(r.is_ok());
    // Nothing to look at, even while the system still thinks it is there.
    if let Err(e) = &r {
        if e.0.starts_with(appdrive::UNPLUGGED) {
            return Err(util::Error(e.0.clone()));
        }
    }
    let seen = m.look(l);
    let name = m.name.clone();
    let o = match r {
        Ok(o) => o,
        Err(e) if e.0 == appdrive::STOPPED => {
            drop(m);
            println!("Stopped. What was copied before works: {name} has {} on it.", count(seen.apps.len()));
            return Ok(1);
        }
        Err(e) => return Err(e),
    };
    let unplug = m.finish()?;
    if !o.done.is_empty() {
        flair::shine(&format!("\n{name} has {} on it now.", count(seen.apps.len())));
    } else if off > 0 {
        println!("\n{} taken off. {name} has {} on it now.", count(off), count(seen.apps.len()));
    }
    for (n, why) in &o.left {
        println!("{n} is not on it: {why}.");
    }
    if !o.done.is_empty() {
        println!("Plug it into any DiscoveryOS computer and open Ground Control \u{203a} Your apps there: no internet needed.");
    }
    println!("{}", if unplug { "It can be unplugged." } else { "Eject it in Files before you unplug it." });
    Ok(if o.done.is_empty() && !o.left.is_empty() { 1 } else { 0 })
}

fn add(l: &Layout, on: &On, names: &[String]) -> Result<u8> {
    if names.is_empty() {
        bail!("name the apps, for example: discovery app-drive add GIMP");
    }
    let apps = wanted(names)?;
    let Some(m) = pick(l, on, false)? else { return Ok(0) };
    screen("Copying the apps");
    let r = appdrive::put(l, &m, &apps, &mut |f, w| progress::within(f, w));
    ended(l, m, r, 0)
}

fn remove(l: &Layout, on: &On, names: &[String]) -> Result<u8> {
    let Some(m) = pick(l, on, true)? else { return Ok(0) };
    let there = appdrive::list(&m.dir);
    let mut ids = Vec::new();
    for n in names {
        match there.iter().find(|a| a.id == *n || a.name.eq_ignore_ascii_case(n)) {
            Some(a) => ids.push(a.id.clone()),
            None => bail!("'{n}' is not on {}. Nothing was changed", m.name),
        }
    }
    if ids.is_empty() {
        bail!("name the apps to take off, for example: discovery app-drive remove GIMP");
    }
    let n = appdrive::remove(l, &m, &ids)?.len();
    ended(l, m, Ok(Outcome::default()), n)
}

fn refresh(l: &Layout, on: &On) -> Result<u8> {
    let Some(m) = pick(l, on, true)? else { return Ok(0) };
    if !setup::online() && !layout::scratch_mode() {
        bail!("the computer is offline, so there is nothing newer to fetch. Try again when it is online");
    }
    screen("Updating the apps");
    let r = appdrive::refresh(l, &m, &mut |f, w| progress::within(f, w));
    ended(l, m, r, 0)
}

fn size(l: &Layout, on: &On, names: &[String]) -> Result<u8> {
    let apps = if names.is_empty() { appdrive::installed().0 } else { wanted(names)? };
    let Some(m) = pick(l, on, false)? else { return Ok(0) };
    let ids: Vec<String> = apps.iter().map(|a| a.id.clone()).collect();
    let s = appdrive::sizes(&ids, &m);
    for (a, b) in apps.iter().zip(&s.own) {
        println!("  {:<32} {}", a.name, util::human_size(*b));
    }
    let shared: u64 = s.shared.iter().map(|x| x.0).sum();
    if shared > 0 {
        println!("  {:<32} {}", "Shared by several of them", util::human_size(shared));
    }
    println!("About {} to copy; {} has {} free.", util::human_size(s.takes(&vec![true; ids.len()])), m.name, util::human_size(s.free));
    Ok(0)
}

/// Install apps from the drive on this computer.
fn install(l: &Layout, on: &On, names: &[String]) -> Result<u8> {
    let src = match (&on.at, &on.drive) {
        (Some(d), _) => Source::of(l, Mounted::folder(d)?)?,
        (_, Some(_)) => match pick(l, on, true)? {
            Some(m) => Source::of(l, m)?,
            None => return Ok(0),
        },
        _ => Source::open(l, &system(l)).ok_or("no drive with apps on it is plugged in")?,
    };
    let (new, newer) = src.offers();
    let all: Vec<&OnDrive> = newer.iter().chain(&new).collect();
    let picked: Vec<OnDrive> = if names.is_empty() {
        if all.is_empty() {
            println!("Everything on the drive is on this computer already.");
            return Ok(0);
        }
        let labels: Vec<String> = newer.iter().map(|a| format!("{} (newer version)", a.name)).chain(new.iter().map(|a| a.name.clone())).collect();
        let v = if window::on() {
            window::pick_many("Which apps should be installed from the drive?", &labels, "Install")
        } else {
            println!("On the drive and not on this computer:\n");
            for (i, n) in labels.iter().enumerate() {
                println!("  {:>3}. {n}", i + 1);
            }
            read_answer("\nPress Enter for all of them, type numbers for only some, or q to leave: ").and_then(|a| {
                if a.is_empty() {
                    return Some((0..labels.len()).collect());
                }
                a.split([' ', ',']).filter(|w| !w.is_empty()).map(|w| w.parse::<usize>().ok().filter(|n| *n >= 1 && *n <= labels.len()).map(|n| n - 1)).collect()
            })
        };
        match v.filter(|v: &Vec<usize>| !v.is_empty()) {
            Some(v) => v.into_iter().map(|i| all[i].clone()).collect(),
            None => {
                println!("Nothing changed.");
                return Ok(0);
            }
        }
    } else {
        let there: Vec<OnDrive> = src.from.iter().flat_map(|m| appdrive::list(&m.dir)).collect();
        names.iter().map(|n| there.iter().find(|a| a.id == *n || a.name.eq_ignore_ascii_case(n)).cloned().ok_or_else(|| util::Error(format!("'{n}' is not on the drive. Nothing was installed")))).collect::<Result<_>>()?
    };
    // Picked by hand: their first opening asks nothing about permissions.
    if !layout::scratch_mode() {
        let _ = discovery_core::perms::mark_picked(Path::new("/"), &picked.iter().map(|a| a.id.clone()).collect::<Vec<_>>());
    }
    let _awake = util::KeepAwake::new("DiscoveryOS", "Installing apps from a USB drive");
    screen("Installing the apps");
    let (mut done, mut failed) = (0, Vec::new());
    for (i, a) in picked.iter().enumerate() {
        let (at, of) = (i as f64, picked.len() as f64);
        match src.install(&a.id, &mut |f, _| progress::within((at + f) / of, &a.name)) {
            Ok(()) => done += 1,
            Err(e) if e.0 == appdrive::STOPPED || e.0 == appdrive::UNPLUGGED => {
                progress::finish(false);
                if e.0 == appdrive::STOPPED {
                    println!("Stopped. {} installed.", count(done));
                    return Ok(1);
                }
                return Err(e);
            }
            Err(e) => failed.push((a.name.clone(), if e.0 == appdrive::CHANGED { e.0 } else { setup::plain_error(&e.0) })),
        }
    }
    progress::finish(failed.is_empty());
    if done > 0 {
        flair::shine(&format!("\n{} installed from the drive.", count(done)));
    }
    if let [(_, why), more @ ..] = &failed[..] {
        let names: Vec<&str> = failed.iter().map(|f| f.0.as_str()).collect();
        if more.iter().all(|m| m.1 == *why) {
            bail!("not installed: {} ({why})", names.join(", "));
        }
        for (n, why) in &failed {
            println!("{n} was not installed: {why}.");
        }
        return Ok(1);
    }
    Ok(0)
}

/// Look at what was plugged in: note it for Ground Control, go on with apps
/// that were waiting for the internet, and say it once if there is something
/// on it that this computer does not have.
fn plugged_in(l: &Layout) {
    if !appdrive::have_tools() {
        return;
    }
    let system = system(l);
    // At a start this also runs for a drive that stays plugged in; without
    // any it is over here.
    if appdrive::drives(&system).is_empty() || deploy::booted_id().is_err() {
        return;
    }
    // The desktop may want to open the drive itself: it goes first.
    std::thread::sleep(Duration::from_secs(4));
    let mut seen = appdrive::find(l, &system);
    loop {
        tell(l, &seen);
        // One plugged in meanwhile did not start this again.
        let now = appdrive::find(l, &system);
        if now == seen {
            return;
        }
        seen = now;
    }
}

fn tell(l: &Layout, seen: &[appdrive::Seen]) {
    if seen.is_empty() {
        return;
    }
    let on = appdrive::ids_on(seen);
    let waiting = |j: &discovery_core::catalog::Job| !j.done && j.actions.flatpak.iter().any(|f| on.contains(f));
    if discovery_core::catalog::Queue::load(&setup::queue_file(l)).is_some_and(|q| q.jobs.iter().any(waiting)) {
        start_setup();
    }
    let here: Vec<String> = appdrive::installed().0.into_iter().map(|a| a.id).collect();
    let marker = l.run.join("app-drive-noted");
    let marks: Vec<String> = util::read_opt(&marker).map(|t| t.lines().map(str::to_string).collect()).unwrap_or_default();
    let mut said = marks.clone();
    // One that was in at the start was not just plugged in: no notice every day.
    let up = util::read_opt(Path::new("/proc/uptime")).and_then(|u| u.split('.').next()?.trim().parse::<u64>().ok()).unwrap_or(u64::MAX);
    for (n, d) in seen.iter().enumerate().filter(|(_, d)| !d.mark.is_empty() && !marks.contains(&d.mark)) {
        said.push(d.mark.clone());
        if up < 180 {
            continue;
        }
        let new = d.apps.iter().filter(|a| !here.contains(&a.id)).count();
        if new > 0 {
            let title = format!("Offline app drive: {} ready", count(new));
            // A button that opens the page; the notice goes away by itself.
            let show = "[ \"$(timeout 10m notify-send -a DiscoveryOS -i drive-removable-media -A open=Show \"$1\" \"$2\")\" = open ] && exec ground-control --page apps";
            setup::in_each_session(&format!("discovery-app-drive-note-{}-{n}", util::now_unix()), &["sh", "-c", show, "sh", &title, "They can be installed from the drive, without the internet."]);
        }
    }
    said.retain(|m| seen.iter().any(|d| d.mark == *m));
    let _ = std::fs::create_dir_all(&l.run);
    let _ = std::fs::write(&marker, said.join("\n"));
}
