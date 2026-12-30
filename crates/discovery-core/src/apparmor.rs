//! AppArmor (build 5.1).
//!
//! AppArmor gives a program a list of what it may touch. Discovery turns it on
//! the safe way:
//! - It is switched on in the kernel settings of the *next* system version
//!   (an update or an upgrade), never in the running one, so if it ever kept
//!   a computer from starting, the automatic fallback would undo it.
//! - Only a few network services that talk to other devices are held to
//!   their profile (`ENFORCED`). Every other profile only watches and writes
//!   down what it would have blocked (complain mode), so nothing breaks.
//! - Profiles marked "unconfined" (browsers, Steam, Flatpak and others in
//!   AppArmor 4) are left exactly as shipped: they only allow, never block.
//!
//! Off switch: the file /etc/discovery/apparmor-off (`discovery apparmor off`).

use crate::bail;
use crate::util::{self, Result};
use std::fs;
use std::path::{Path, PathBuf};

const OFF_SWITCH: &str = "etc/discovery/apparmor-off";
const ENFORCE_LIST: &str = "etc/discovery/apparmor-enforce";
const PROFILES_DIR: &str = "/etc/apparmor.d";
const KERNEL_ON: &str = "/sys/module/apparmor/parameters/enabled";
const LOADED: &str = "/sys/kernel/security/apparmor/profiles";
const REMOVE: &str = "/sys/kernel/security/apparmor/.remove";
const LSM_NOW: &str = "/sys/kernel/security/lsm";
/// Arch's own list, used when the running kernel's list cannot be read.
const FALLBACK_LSM: &str = "landlock,lockdown,yama,integrity,apparmor,bpf";
/// Only one of these can be active, and AppArmor is the one Discovery uses.
const EXCLUSIVE: &[&str] = &["selinux", "smack", "tomoyo"];

/// Held to their profile: services that answer other devices on the network
/// (printer and device discovery, and the hotspot's address service).
pub const ENFORCED: &[&str] = &["usr.sbin.avahi-daemon", "usr.sbin.dnsmasq"];

fn root() -> PathBuf {
    std::env::var_os("DISCOVERY_ROOT").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// Wanted in this system (or in the version at `root`), unless switched off.
pub fn wanted_in(root: &Path) -> bool {
    !root.join(OFF_SWITCH).exists()
}

pub fn wanted() -> bool {
    wanted_in(&root())
}

/// True when the running kernel has AppArmor switched on.
pub fn kernel_on() -> bool {
    fs::read_to_string(KERNEL_ON).map(|s| s.trim() == "Y").unwrap_or(false)
}

/// The `lsm=` list: the running kernel's own list with AppArmor added before
/// bpf (where Arch puts it), so nothing that is on today is turned off.
pub fn lsm_value(current: Option<&str>) -> String {
    let src = current.map(str::trim).filter(|c| !c.is_empty()).unwrap_or(FALLBACK_LSM);
    let mut out: Vec<String> = src
        .split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty() && *x != "capability" && *x != "apparmor" && !EXCLUSIVE.contains(x))
        .map(String::from)
        .collect();
    let at = out.iter().position(|x| x == "bpf").unwrap_or(out.len());
    out.insert(at, "apparmor".into());
    out.join(",")
}

/// A kernel command line with AppArmor on or off, leaving the rest alone.
pub fn set_cmdline(text: &str, on: bool, current_lsm: Option<&str>) -> String {
    let mut toks: Vec<String> = text.split_whitespace().filter(|t| !t.starts_with("lsm=")).map(String::from).collect();
    if on {
        toks.push(format!("lsm={}", lsm_value(current_lsm)));
    }
    toks.join(" ") + "\n"
}

/// The command line for the system version at `root`: AppArmor is on when
/// that version has AppArmor installed and it is not switched off.
pub fn cmdline_for(root: &Path, text: &str) -> String {
    let on = wanted_in(root) && root.join("usr/bin/apparmor_parser").exists();
    let now = fs::read_to_string(LSM_NOW).ok();
    set_cmdline(text, on, now.as_deref())
}

/// A profile that only allows (AppArmor 4 ships these for browsers, Steam,
/// Flatpak and others, so they may use user namespaces).
pub fn is_unconfined(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim_start();
        !l.starts_with('#') && l.contains("flags=(") && l.contains("unconfined")
    })
}

/// The profile files that should only watch.
pub fn watch_list(dir: &Path) -> Vec<PathBuf> {
    watch_list_keeping(dir, &[])
}

/// Profiles the owner wants held to their rules as well: one file name from
/// /etc/apparmor.d per line in /etc/discovery/apparmor-enforce. Discovery
/// then leaves those exactly as AppArmor loaded them.
pub fn local_enforced(root: &Path) -> Vec<String> {
    fs::read_to_string(root.join(ENFORCE_LIST))
        .map(|t| t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && !l.starts_with('#')).collect())
        .unwrap_or_default()
}

pub fn watch_list_keeping(dir: &Path, keep: &[String]) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            !name.is_empty()
                && !name.starts_with('.')
                && !name.ends_with('~')
                && !name.ends_with(".pacnew")
                && !name.ends_with(".pacsave")
                && !ENFORCED.contains(&name)
                && !keep.iter().any(|k| k == name)
                && !dir.join("disable").join(name).exists()
        })
        .filter(|p| fs::read_to_string(p).map(|t| !is_unconfined(&t)).unwrap_or(false))
        .collect();
    out.sort();
    out
}

/// Where the watch-only copies of the profiles are kept once compiled, so
/// that a start loads them as they are instead of compiling them again.
const CACHE_DIR: &str = "var/cache/discovery/apparmor-watch";
const PARSER: &str = "/usr/bin/apparmor_parser";

fn mark_of(p: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    match fs::metadata(p) {
        Ok(m) => format!("{} {}.{}", m.len(), m.mtime(), m.mtime_nsec()),
        Err(_) => "-".into(),
    }
}

fn marks_under(dir: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut names: Vec<(String, bool)> = rd.filter_map(|e| e.ok()).map(|e| (e.file_name().to_string_lossy().into_owned(), e.file_type().map(|t| t.is_dir()).unwrap_or(false))).collect();
    names.sort();
    for (name, is_dir) in names {
        let path = dir.join(&name);
        let rel = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        if is_dir {
            marks_under(&path, &rel, out);
        } else {
            out.push(format!("{rel} {}", mark_of(&path)));
        }
    }
}

/// Everything the compiled copies depend on, as text: the kernel, the
/// compiler and its settings, every file in the profiles folder (the profiles
/// and whatever they include) and which ones are held to their rules. The
/// copies are used only while this text is the same as when they were made.
pub fn cache_stamp(dir: &Path, kernel: &str, extra: &[&Path], files: &[PathBuf], keep: &[String]) -> String {
    let mut out = vec![format!("kernel {}", kernel.trim())];
    for p in extra {
        out.push(format!("{} {}", p.display(), mark_of(p)));
    }
    out.push(format!("watch {}", files.iter().filter_map(|p| p.file_name().and_then(|n| n.to_str())).collect::<Vec<_>>().join(" ")));
    out.push(format!("keep {}", keep.join(" ")));
    marks_under(dir, "", &mut out);
    out.join("\n") + "\n"
}

fn bin_name(profile: &Path) -> String {
    format!("{}.bin", profile.file_name().and_then(|n| n.to_str()).unwrap_or("profile"))
}

/// What separates the stamp from the list of copies in the `stamp` file.
const COPIES_MARK: &str = "--copies--\n";

/// The `stamp` file: what the copies were made from, then each copy's name
/// and size. The sizes catch a copy cut short by a power cut right after it
/// was made (a shortened copy could still load, with profiles missing).
fn stamp_file_text(stamp: &str, dir: &Path, files: &[PathBuf]) -> String {
    let mut out = format!("{stamp}{COPIES_MARK}");
    for f in files {
        let name = bin_name(f);
        if let Ok(m) = fs::metadata(dir.join(&name)) {
            if m.len() > 0 {
                out.push_str(&format!("{name} {}\n", m.len()));
            }
        }
    }
    out
}

/// The compiled copies in `cache` for these profiles, when they were made
/// from exactly what is there now and are whole. A profile that could not be
/// compiled has no copy (it is left as AppArmor itself loaded it, as before).
pub fn cached_copies(cache: &Path, stamp: &str, files: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let text = fs::read_to_string(cache.join("stamp")).ok()?;
    let (made_from, copies) = text.split_once(COPIES_MARK)?;
    if made_from != stamp {
        return None;
    }
    let mut bins = Vec::new();
    for line in copies.lines() {
        let (name, size) = line.rsplit_once(' ')?;
        let size = size.parse::<u64>().ok()?;
        // Only copies of the profiles asked for, and only whole ones: one
        // that is not as it was written means making them all afresh.
        if !files.iter().any(|f| bin_name(f) == name) {
            return None;
        }
        let bin = cache.join(name);
        if fs::metadata(&bin).map(|m| m.len()).ok()? != size {
            return None;
        }
        bins.push(bin);
    }
    (!bins.is_empty()).then_some(bins)
}

/// How the compiler is started (the tests put a stand-in here).
type Parser<'a> = &'a (dyn Fn() -> std::process::Command + Sync);

fn real_parser() -> std::process::Command {
    std::process::Command::new(PARSER)
}

/// Run the compiler with these arguments, quietly. True when it said all went well.
fn parser_ok(mut c: std::process::Command) -> bool {
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().map(|st| st.success()).unwrap_or(false)
}

/// Do `job` for each profile, a few at a time. How many it worked for.
fn for_each_profile(files: &[PathBuf], job: impl Fn(&Path) -> bool + Sync) -> usize {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 8).min(files.len().max(1));
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let Some(f) = files.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                if job(f) {
                    done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    done.load(Ordering::Relaxed)
}

/// Compile each profile to a watch-only copy in `to`, a few at a time.
/// Gives how many copies were made, and the profiles the compiler stopped
/// at: one it does not understand, or one whose copy could not be written.
/// (A file with nothing in it to load gets no copy and is not among them.)
fn compile_copies(parser: Parser, files: &[PathBuf], to: &Path) -> (usize, Vec<PathBuf>) {
    let refused = std::sync::Mutex::new(Vec::new());
    let made = for_each_profile(files, |f| {
        let bin = to.join(bin_name(f));
        let mut c = parser();
        c.args(["--Complain", "--skip-cache", "--quiet", "--ofile"]).arg(&bin).arg(f);
        let ok = parser_ok(c);
        if ok && fs::metadata(&bin).map(|m| m.len() > 0).unwrap_or(false) {
            return true;
        }
        let _ = fs::remove_file(&bin);
        if !ok {
            if let Ok(mut r) = refused.lock() {
                r.push(f.to_path_buf());
            }
        }
        false
    });
    let mut refused = refused.into_inner().unwrap_or_default();
    refused.sort();
    (made, refused)
}

/// Set these profiles to watch-only one by one, without keeping a copy (the
/// way of `apply_uncached`, but each on its own, so one the compiler does not
/// understand is told apart from one that is fine). How many took it.
fn load_singly(parser: Parser, files: &[PathBuf]) -> usize {
    for_each_profile(files, |f| {
        let mut c = parser();
        c.args(["--replace", "--Complain", "--skip-cache", "--quiet"]).arg(f);
        parser_ok(c)
    })
}

fn load_copies(bins: &[PathBuf]) -> bool {
    let mut argv: Vec<&str> = vec![PARSER, "--replace", "--binary", "--quiet"];
    argv.extend(bins.iter().map(|p| util::path_str(p)));
    util::run(&argv).map(|o| o.code == 0).unwrap_or(false)
}

/// The way every start did it before build 5.46: compile and load in one go.
fn apply_uncached(files: &[PathBuf]) -> Result<()> {
    let mut argv: Vec<&str> = vec!["apparmor_parser", "--replace", "--Complain", "--skip-cache", "--quiet"];
    argv.extend(files.iter().map(|p| util::path_str(p)));
    let o = util::run(&argv)?;
    if o.code != 0 {
        // Some profiles are for programs that are not installed; the rest still load.
        util::log(&format!("apparmor: {} of {} profiles could not be set to watch-only", o.err.lines().filter(|l| !l.trim().is_empty()).count(), files.len()));
    }
    Ok(())
}

/// After AppArmor has loaded its profiles at startup: everything except
/// `ENFORCED` (and the allow-only profiles) goes to watch-only mode.
///
/// Compiling the watch-only copies takes a few seconds of work, and the
/// sign-in screen waits for this. So the copies are kept (build 5.46): a
/// start whose kernel, compiler and profiles are the same as last time loads
/// them as they are. After an update that changed any of those they are made
/// afresh, once. If the kept copies ever cannot be loaded, this start and the
/// following ones go back to compiling at every start. If some copies could
/// not be written (a full drive), those profiles are set to watch-only
/// without one and the copies are made again at the next start.
pub fn apply() -> Result<()> {
    if !kernel_on() || !wanted() {
        return Ok(());
    }
    let keep = local_enforced(&root());
    let dir = Path::new(PROFILES_DIR);
    let files = watch_list_keeping(dir, &keep);
    if files.is_empty() {
        return Ok(());
    }
    let cache = root().join(CACHE_DIR);
    let kernel = fs::read_to_string("/proc/version").unwrap_or_default();
    let stamp = cache_stamp(dir, &kernel, &[Path::new(PARSER), Path::new("/etc/apparmor/parser.conf")], &files, &keep);
    // Kept copies that would not load are not tried again until something changes.
    if fs::read_to_string(cache.join("failed")).map(|t| t == stamp).unwrap_or(false) {
        return apply_uncached(&files);
    }
    if let Some(bins) = cached_copies(&cache, &stamp, &files) {
        if load_copies(&bins) {
            return Ok(());
        }
        util::log("apparmor: the kept watch-only copies could not be loaded; compiling them again");
    }
    // Make the copies afresh, beside the old ones, and swap them in whole.
    let fresh = cache.with_extension("new");
    let _ = fs::remove_dir_all(&fresh);
    let (made, refused) = match fs::create_dir_all(&fresh) {
        Ok(()) => {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&fresh, fs::Permissions::from_mode(0o700));
            compile_copies(&real_parser, &files, &fresh)
        }
        Err(_) => (0, Vec::new()),
    };
    let bins: Vec<PathBuf> = files.iter().map(|f| fresh.join(bin_name(f))).filter(|b| b.exists()).collect();
    if made == 0 || !load_copies(&bins) {
        let _ = fs::remove_dir_all(&fresh);
        let _ = fs::create_dir_all(&cache);
        let _ = util::write_atomic(&cache.join("failed"), stamp.as_bytes(), 0o600);
        let _ = fs::remove_file(cache.join("stamp"));
        util::log("apparmor: watch-only copies cannot be kept on this computer; compiling at every start, as before");
        return apply_uncached(&files);
    }
    if !refused.is_empty() {
        // The compiler stops at a profile it does not understand, and that one
        // cannot be loaded any other way either. But it also stops when only
        // the copy could not be written (the drive was full): a good profile
        // was then left held to its rules, on this start and, with the list
        // of copies written, on every later one. So each is tried the way it
        // was done before the copies were kept.
        let direct = load_singly(&real_parser, &refused);
        if refused.len() > direct {
            util::log(&format!("apparmor: {} of {} profiles could not be set to watch-only", refused.len() - direct, files.len()));
        }
        if direct > 0 {
            // These copies are not all of them, so they are not kept: the
            // next start makes them afresh.
            util::log(&format!("apparmor: {direct} watch-only copies could not be written (is the drive full?); not keeping the copies this time"));
            let _ = fs::remove_dir_all(&fresh);
            return Ok(());
        }
    }
    // On the drive before they count: each copy, then the list that names them.
    for b in &bins {
        if let Ok(f) = fs::File::open(b) {
            let _ = f.sync_all();
        }
    }
    if util::write_atomic(&fresh.join("stamp"), stamp_file_text(&stamp, &fresh, &files).as_bytes(), 0o600).is_err() {
        let _ = fs::remove_dir_all(&fresh);
        return Ok(());
    }
    let _ = fs::remove_dir_all(&cache);
    if fs::rename(&fresh, &cache).is_err() {
        let _ = fs::remove_dir_all(&fresh);
    }
    if let Some(parent) = cache.parent() {
        util::sync_dir(parent);
    }
    Ok(())
}

#[derive(Debug, Default, PartialEq)]
pub struct Status {
    pub enforce: usize,
    pub complain: usize,
}

/// Count loaded profiles by mode, from the kernel's list ("name (mode)").
pub fn count(list: &str) -> Status {
    let mut s = Status::default();
    for l in list.lines() {
        if l.ends_with("(enforce)") {
            s.enforce += 1;
        } else if l.ends_with("(complain)") {
            s.complain += 1;
        }
    }
    s
}

pub fn status() -> Option<Status> {
    kernel_on().then(|| count(&fs::read_to_string(LOADED).unwrap_or_default()))
}

const UNITS: [&str; 2] = ["apparmor.service", "discovery-apparmor.service"];

/// The switch and the two services, which must agree. With the switch off but
/// apparmor.service still on, the next start would hold every program to its
/// profile, with nothing to set them to watch-only. So when the services
/// cannot be changed, the switch goes back and the person is told.
fn switch_in(root: &Path, on: bool, systemctl: &dyn Fn(&str)) -> Result<()> {
    let switch = root.join(OFF_SWITCH);
    if on {
        match fs::remove_file(&switch) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => bail!("AppArmor could not be turned on: {e}"),
            _ => systemctl("enable"),
        }
    } else {
        util::write_atomic(&switch, b"# DiscoveryOS: AppArmor is off (discovery apparmor on undoes this).\n", 0o644)?;
        systemctl("disable");
        if UNITS.iter().any(|u| util::unit_enabled_in(root, u)) {
            let _ = fs::remove_file(&switch);
            systemctl("enable");
            bail!("AppArmor could not be turned off, so it was left on");
        }
    }
    Ok(())
}

/// Turn it on or off for good. Off takes effect now (every profile is
/// unloaded); the kernel setting follows with the next system version.
pub fn set(on: bool) -> Result<()> {
    switch_in(&root(), on, &|what| {
        let _ = util::run(&["systemctl", what, UNITS[0], UNITS[1]]);
    })?;
    // The services' links as well, not only the switch (apparmor.service also
    // looks at the switch itself: apparmor.service.d/50-discovery-switch.conf).
    util::settle_all();
    if !kernel_on() {
        return Ok(());
    }
    if on {
        let _ = util::run(&["systemctl", "restart", "apparmor.service"]);
        let _ = util::run(&["systemctl", "start", "discovery-apparmor.service"]);
    } else {
        for line in fs::read_to_string(LOADED).unwrap_or_default().lines() {
            if let Some((name, _)) = line.rsplit_once(" (") {
                let _ = fs::write(REMOVE, name);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsm_list_adds_apparmor_once_before_bpf() {
        assert_eq!(lsm_value(Some("capability,landlock,lockdown,yama,integrity,bpf\n")), "landlock,lockdown,yama,integrity,apparmor,bpf");
        assert_eq!(lsm_value(Some("capability,landlock,lockdown,yama,integrity,apparmor,bpf")), "landlock,lockdown,yama,integrity,apparmor,bpf");
        assert_eq!(lsm_value(Some("capability,yama,selinux")), "yama,apparmor");
        assert_eq!(lsm_value(None), FALLBACK_LSM);
    }

    #[test]
    fn command_line_on_and_off() {
        let base = "root=UUID=f rootflags=subvol=@sys/1 rw quiet\n";
        let on = set_cmdline(base, true, Some("capability,landlock,yama,bpf"));
        assert_eq!(on, "root=UUID=f rootflags=subvol=@sys/1 rw quiet lsm=landlock,yama,apparmor,bpf\n");
        assert_eq!(set_cmdline(&on, true, Some("capability,landlock,yama,apparmor,bpf")), on, "the same the second time");
        assert_eq!(set_cmdline(&on, false, None), base);
    }

    #[test]
    fn watch_list_skips_enforced_allow_only_and_disabled() {
        let d = std::env::temp_dir().join(format!("discovery-aa-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("disable")).unwrap();
        fs::create_dir_all(d.join("abstractions")).unwrap();
        fs::write(d.join("usr.sbin.avahi-daemon"), "profile avahi /usr/bin/avahi-daemon {}\n").unwrap();
        fs::write(d.join("steam"), "profile steam /usr/lib/steam/steam flags=(unconfined) {\n userns,\n}\n").unwrap();
        fs::write(d.join("bin.ping"), "profile ping /usr/bin/ping {}\n").unwrap();
        fs::write(d.join("usr.sbin.smbd"), "profile smbd /usr/bin/smbd {}\n").unwrap();
        fs::write(d.join("disable/usr.sbin.smbd"), "").unwrap();
        fs::write(d.join("bin.ping.pacnew"), "").unwrap();
        let names: Vec<String> = watch_list(&d).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["bin.ping"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn kept_copies_are_used_only_while_nothing_changed() {
        let d = std::env::temp_dir().join(format!("discovery-aa-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (profiles, cache) = (d.join("apparmor.d"), d.join("cache"));
        fs::create_dir_all(profiles.join("abstractions")).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::write(profiles.join("bin.ping"), "profile ping /usr/bin/ping {}\n").unwrap();
        fs::write(profiles.join("usr.sbin.smbd"), "profile smbd /usr/bin/smbd {}\n").unwrap();
        fs::write(profiles.join("abstractions/base"), "# base\n").unwrap();
        let files = watch_list(&profiles);
        let parser = d.join("parser");
        fs::write(&parser, "1").unwrap();
        let stamp = |kernel: &str, keep: &[String]| cache_stamp(&profiles, kernel, &[parser.as_path()], &files, keep);
        let first = stamp("Linux version 7.3.7", &[]);
        assert_eq!(first, stamp("Linux version 7.3.7", &[]), "the same while nothing changed");
        assert!(first.contains("abstractions/base "), "included files count too");

        // No copies yet, then copies made from exactly this.
        assert_eq!(cached_copies(&cache, &first, &files), None);
        fs::write(cache.join("stamp"), &first).unwrap();
        assert_eq!(cached_copies(&cache, &first, &files), None, "a stamp without its list of copies is not enough");
        fs::write(cache.join("bin.ping.bin"), "compiled").unwrap();
        fs::write(cache.join("usr.sbin.smbd.bin"), "").unwrap();
        fs::write(cache.join("stamp"), stamp_file_text(&first, &cache, &files)).unwrap();
        assert_eq!(cached_copies(&cache, &first, &files), Some(vec![cache.join("bin.ping.bin")]), "an empty copy is one that did not compile");
        // A copy cut short after it was listed (a power cut): none of them is used.
        fs::write(cache.join("bin.ping.bin"), "comp").unwrap();
        assert_eq!(cached_copies(&cache, &first, &files), None);
        fs::write(cache.join("bin.ping.bin"), "compiled").unwrap();
        assert!(cached_copies(&cache, &first, &files).is_some());

        // Another kernel, a changed include, a changed compiler or another keep list: made afresh.
        assert_ne!(stamp("Linux version 7.3.8", &[]), first);
        assert_ne!(stamp("Linux version 7.3.7", &["bin.ping".to_string()]), first);
        fs::write(profiles.join("abstractions/base"), "# base, changed\n").unwrap();
        let changed = stamp("Linux version 7.3.7", &[]);
        assert_ne!(changed, first);
        assert_eq!(cached_copies(&cache, &changed, &files), None);
        fs::write(&parser, "22").unwrap();
        assert_ne!(stamp("Linux version 7.3.7", &[]), changed);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_copy_that_could_not_be_written_is_told_apart_from_a_profile_that_is_wrong() {
        // A stand-in for the compiler, given the same arguments. "broken" is
        // a profile it does not understand; "big" is fine, but there is no
        // room for its copy; "empty" has nothing in it to load.
        const STAND_IN: &str = r#"for a; do profile=$a; done
case $profile in *broken*) exit 1 ;; esac
out=
while [ $# -gt 0 ]; do [ "$1" = --ofile ] && out=$2; shift; done
[ -n "$out" ] || exit 0
case $profile in *big*) exit 1 ;; *empty*) : > "$out"; exit 0 ;; esac
echo compiled > "$out""#;
        fn stand_in() -> std::process::Command {
            let mut c = std::process::Command::new("sh");
            c.args(["-c", STAND_IN, "apparmor_parser"]);
            c
        }
        let d = std::env::temp_dir().join(format!("discovery-aa-copies-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (profiles, to) = (d.join("apparmor.d"), d.join("new"));
        fs::create_dir_all(&profiles).unwrap();
        fs::create_dir_all(&to).unwrap();
        for name in ["bin.ping", "usr.bin.big", "usr.bin.broken", "usr.bin.empty"] {
            fs::write(profiles.join(name), "profile x /usr/bin/x {}\n").unwrap();
        }
        let files = watch_list(&profiles);
        assert_eq!(files.len(), 4);

        let (made, refused) = compile_copies(&stand_in, &files, &to);
        assert_eq!(made, 1);
        assert!(to.join("bin.ping.bin").exists() && !to.join("usr.bin.empty.bin").exists());
        assert_eq!(refused, vec![profiles.join("usr.bin.big"), profiles.join("usr.bin.broken")], "nothing to load is not a refusal");
        // Tried without a copy: the good one goes to watch-only after all,
        // which also says that these copies are not all of them.
        assert_eq!(load_singly(&stand_in, &refused), 1);
        assert_eq!(load_singly(&stand_in, &[profiles.join("usr.bin.broken")]), 0);
        assert_eq!(load_singly(&stand_in, &[]), 0);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn turning_it_off_keeps_the_switch_and_the_services_together() {
        let d = std::env::temp_dir().join(format!("discovery-aa-switch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let wants = d.join("etc/systemd/system/sysinit.target.wants");
        fs::create_dir_all(&wants).unwrap();
        // A stand-in for systemctl: it links and unlinks the service.
        let link = wants.join("apparmor.service");
        let works = |what: &str| {
            let _ = fs::remove_file(&link);
            if what == "enable" {
                std::os::unix::fs::symlink("/usr/lib/systemd/system/apparmor.service", &link).unwrap();
            }
        };
        works("enable");
        // The services stay on (a full drive, say): the switch does not say off.
        assert!(switch_in(&d, false, &|_| {}).is_err());
        assert!(wanted_in(&d) && link.is_symlink());
        assert!(switch_in(&d, false, &works).is_ok());
        assert!(!wanted_in(&d) && !link.is_symlink());
        assert!(switch_in(&d, true, &works).is_ok());
        assert!(wanted_in(&d) && link.is_symlink());
        // On when it already was: nothing to remove is not an error.
        assert!(switch_in(&d, true, &works).is_ok());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn counts_profiles_by_mode() {
        let list = "avahi-daemon (enforce)\nping (complain)\nsteam (unconfined)\ndnsmasq (enforce)\n";
        assert_eq!(count(list), Status { enforce: 2, complain: 1 });
    }
}
