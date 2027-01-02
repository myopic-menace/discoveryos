//! Android apps (Waydroid) on DiscoveryOS: folders shared into Android, and
//! which microG bundle Android has (build 5.26).
//!
//! A shared folder shows inside Android as Computer/<name> in its own
//! storage, so Android's Files app and every app with a file picker can open
//! it. It is a bindfs mount of the real folder: Android sees the files as its
//! own (owner media_rw, 1023), and files Android makes belong to the person on
//! this computer. Nothing is shared until the person adds a folder.

use crate::util::{self, Result};
use std::path::{Path, PathBuf};

/// The folders shared into Android: one "user<TAB>folder" a line.
pub const SHARES: &str = "etc/discovery/android-shares";
/// The folder inside Android's storage that holds the shared folders.
pub const SHARE_DIR: &str = "Computer";
/// Android's owner of shared storage (media_rw); Waydroid uses the same number.
pub const MEDIA_RW: u32 = 1023;
/// Mounts every shared folder at start-up (enabled when one is first shared).
pub const SERVICE: &str = "discovery-android-shares.service";
/// What setup leaves when microG went into Android.
pub const MICROG_DONE: &str = "var/lib/discovery/microg-added";
/// Android's added system files (waydroid_script's overlay).
pub const OVERLAY: &str = "var/lib/waydroid/overlay/system";

#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    pub user: String,
    pub path: PathBuf,
}

pub fn parse(text: &str) -> Vec<Share> {
    // Lines are taken as they are: a folder's name may end in a space.
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .filter(|(u, p)| !u.is_empty() && p.starts_with('/'))
        .map(|(u, p)| Share { user: u.to_string(), path: PathBuf::from(p) })
        .collect()
}

pub fn format(list: &[Share]) -> String {
    let mut s = String::from("# Folders shared into Android (discovery android share). One \"user<TAB>folder\" a line.\n");
    for sh in list {
        s.push_str(&format!("{}\t{}\n", sh.user, sh.path.display()));
    }
    s
}

pub fn load(root: &Path) -> Vec<Share> {
    util::read_opt(&root.join(SHARES)).map(|t| parse(&t)).unwrap_or_default()
}

pub fn save(root: &Path, list: &[Share]) -> Result<()> {
    let f = root.join(SHARES);
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d)?;
    }
    util::write_atomic(&f, format(list).as_bytes(), 0o644)
}

/// Android's own storage for one account (Waydroid keeps it in the home folder).
pub fn storage(home: &Path) -> PathBuf {
    home.join(".local/share/waydroid/data/media/0")
}

/// The name a folder has inside Android.
pub fn name_in_android(path: &Path) -> String {
    let n = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let n: String = n.chars().filter(|c| !c.is_control() && *c != '/').collect();
    if n.is_empty() || n == "." || n == ".." {
        "Shared".into()
    } else {
        n
    }
}

pub fn target(home: &Path, path: &Path) -> PathBuf {
    storage(home).join(SHARE_DIR).join(name_in_android(path))
}

/// Whether `path` (already made absolute and real) may be shared by the
/// person whose home is `home`: a folder inside the home, not the home
/// itself, not hidden settings, and never Android's own storage.
pub fn check_folder(home: &Path, path: &Path) -> std::result::Result<(), String> {
    let s = path.to_string_lossy();
    if s.contains('\t') || s.contains('\n') {
        return Err("That folder's name can't be used. Rename it and try again.".into());
    }
    if path == home {
        return Err("The whole home folder can't be shared. Pick a folder inside it, such as Documents.".into());
    }
    let Ok(rel) = path.strip_prefix(home) else {
        return Err(format!("Only folders inside your home folder ({}) can be shared.", home.display()));
    };
    if rel.components().next().is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
        return Err("Hidden settings folders can't be shared into Android.".into());
    }
    Ok(())
}

/// microG went in as the old "Standard" bundle, which brings a Google Play
/// Store, Aurora Droid and Aurora Services into the app list (before 5.26).
pub fn microg_bundle_old(root: &Path) -> bool {
    let done = util::read_opt(&root.join(MICROG_DONE));
    let o = root.join(OVERLAY);
    done.is_some_and(|d| !d.contains("Minimal")) && (o.join("priv-app/PatchPhonesky").exists() || o.join("app/AuroraDroid").exists() || o.join("priv-app/AuroraServices").exists())
}

/// (uid, gid, home) of an account, from /etc/passwd.
pub fn account(root: &Path, user: &str) -> Option<(u32, u32, PathBuf)> {
    let passwd = util::read_opt(&root.join("etc/passwd"))?;
    passwd.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() > 5 && f[0] == user).then(|| Some((f[2].parse().ok()?, f[3].parse().ok()?, PathBuf::from(f[5]))))?
    })
}

/// Where each shared folder is held while it is shared: root's own place,
/// out of everyone else's reach.
pub const STAGE: &str = "/run/discovery/android-shares";

/// A folder opened by walking `rel` down from `base` one name at a time,
/// never through a link (5.84). The person can rename and relink folders in
/// their home at any moment, so a path checked a moment ago can lead
/// somewhere else now; the opened folder cannot. `make`: create missing
/// folders on the way (owned by `owner`).
fn open_no_links(base: &Path, rel: &Path, make: Option<(u32, u32)>) -> Result<std::fs::File> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::{AsRawFd, FromRawFd};
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let c = std::ffi::CString::new(base.as_os_str().as_bytes()).map_err(|_| "bad path")?;
    // SAFETY: c is a valid C string; the fd is owned by the File made from it.
    let fd = unsafe { libc::open(c.as_ptr(), flags) };
    if fd < 0 {
        return Err(format!("{} could not be opened: {}", base.display(), std::io::Error::last_os_error()).into());
    }
    let mut dir = unsafe { std::fs::File::from_raw_fd(fd) };
    for comp in rel.components() {
        let std::path::Component::Normal(name) = comp else {
            return Err(format!("{} is not a plain path", rel.display()).into());
        };
        let n = std::ffi::CString::new(name.as_bytes()).map_err(|_| "bad path")?;
        // SAFETY: dir is an open folder and n a valid C string.
        let mut fd = unsafe { libc::openat(dir.as_raw_fd(), n.as_ptr(), flags) };
        if fd < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT) {
            if let Some((u, g)) = make {
                // SAFETY: as above; mkdirat never follows a link in the last name.
                unsafe {
                    libc::mkdirat(dir.as_raw_fd(), n.as_ptr(), 0o755);
                    fd = libc::openat(dir.as_raw_fd(), n.as_ptr(), flags);
                    if fd >= 0 {
                        libc::fchown(fd, u, g);
                    }
                }
            }
        }
        if fd < 0 {
            let e = std::io::Error::last_os_error();
            let why = if matches!(e.raw_os_error(), Some(libc::ELOOP) | Some(libc::ENOTDIR)) { "is a link or not a folder".to_string() } else { e.to_string() };
            return Err(format!("{} {why}, so it is not shared", base.join(rel).display()).into());
        }
        dir = unsafe { std::fs::File::from_raw_fd(fd) };
    }
    Ok(dir)
}

/// mount(2) by open folders: the kernel takes "/proc/self/fd/N" to the very
/// folder that was opened, not to whatever its path names now.
fn mount_fd(source: &str, target: &std::fs::File, flags: libc::c_ulong) -> Result<()> {
    use std::os::unix::io::AsRawFd;
    let s = std::ffi::CString::new(source).map_err(|_| "bad path")?;
    let t = std::ffi::CString::new(format!("/proc/self/fd/{}", target.as_raw_fd())).map_err(|_| "bad path")?;
    // SAFETY: valid C strings; no file system type or data for a bind.
    let r = unsafe { libc::mount(s.as_ptr(), t.as_ptr(), std::ptr::null(), flags, std::ptr::null()) };
    if r != 0 {
        return Err(format!("could not be mounted: {}", std::io::Error::last_os_error()).into());
    }
    Ok(())
}

fn fd_path(f: &std::fs::File) -> String {
    use std::os::unix::io::AsRawFd;
    format!("/proc/self/fd/{}", f.as_raw_fd())
}

fn umount_path(p: &str) -> bool {
    let Ok(c) = std::ffi::CString::new(p) else { return false };
    // SAFETY: valid C string.
    unsafe { libc::umount2(c.as_ptr(), 0) == 0 || libc::umount2(c.as_ptr(), libc::MNT_DETACH) == 0 }
}

/// Takes away what is mounted at `t` (inside `home`), by its parent folder,
/// opened without following links. That works too when bindfs has died and
/// left a mount that can't be opened any more. False when it is still there.
fn umount_target(home: &Path, t: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    // A link the person put there is not a mount of ours.
    if std::fs::symlink_metadata(t).is_ok_and(|m| m.file_type().is_symlink()) || !util::is_mountpoint(t) {
        return true;
    }
    let (Some(rel), Some(name)) = (t.parent().and_then(|p| p.strip_prefix(home).ok()), t.file_name()) else { return false };
    let Ok(parent) = open_no_links(home, rel, None) else { return false };
    let mut at = fd_path(&parent).into_bytes();
    at.push(b'/');
    at.extend_from_slice(name.as_bytes());
    let Ok(c) = std::ffi::CString::new(at) else { return false };
    // SAFETY: valid C string; a link in the last name is never followed.
    unsafe { libc::umount2(c.as_ptr(), libc::UMOUNT_NOFOLLOW) == 0 || libc::umount2(c.as_ptr(), libc::MNT_DETACH | libc::UMOUNT_NOFOLLOW) == 0 }
}

/// Root's holding place for one share: STAGE/<uid>-<name>.
fn stage_for(uid: u32, path: &Path) -> PathBuf {
    Path::new(STAGE).join(format!("{uid}-{}", name_in_android(path)))
}

/// Mount one shared folder into Android (needs root and bindfs).
///
/// Every folder on the way, in the shared folder's path and in Android's
/// storage, is opened one name at a time and never through a link, and the
/// mounts are made by those open folders (5.84): a folder swapped for a link
/// between the check and the mount can't bring another place into Android,
/// nor put the folder over a system folder. bindfs itself only ever sees
/// root's own holding place.
pub fn mount(sh: &Share) -> Result<()> {
    let Some((uid, gid, home)) = account(Path::new("/"), &sh.user) else {
        return Err(format!("there is no account called {}", sh.user).into());
    };
    // The home's own place is the system's (only its owner's folders are not).
    let home = std::fs::canonicalize(&home).unwrap_or(home);
    check_folder(&home, &sh.path).map_err(util::Error)?;
    let rel = sh.path.strip_prefix(&home).map_err(|_| "not in the home folder")?.to_path_buf();
    let src = open_no_links(&home, &rel, None).map_err(|e| util::Error(format!("{}: {e}", sh.path.display())))?;
    let store_rel = storage(&home).strip_prefix(&home).map(Path::to_path_buf).unwrap_or_default();
    let store = match open_no_links(&home, &store_rel, None) {
        Ok(f) => f,
        Err(_) if !storage(&home).is_dir() => return Err("Android hasn't been opened yet. Open it once, close it, then share the folder again.".into()),
        Err(e) => return Err(e),
    };
    let t = target(&home, &sh.path);
    if util::is_mountpoint(&t) {
        // Still working: nothing to do. If bindfs died, the folder is there
        // but can't be opened, and is mounted afresh below.
        if std::fs::metadata(&t).is_ok() {
            return Ok(());
        }
        if !umount_target(&home, &t) {
            return Err(format!("{} is in use and could not be shared again. Close Android, then try again", sh.path.display()).into());
        }
    }
    let tgt = open_no_links(&home, &store_rel.join(SHARE_DIR).join(name_in_android(&sh.path)), Some((MEDIA_RW, MEDIA_RW)))?;
    drop(store);
    // Root's holding place: the folder itself, then bindfs's view of it.
    let stage = stage_for(uid, &sh.path);
    let (held, view) = (stage.join("folder"), stage.join("view"));
    // Leftovers of an earlier share go first: a dead one can't be opened, and
    // the permissions below must never land on the person's own folder.
    for d in [&view, &held] {
        if util::is_mountpoint(d) && !umount_path(util::path_str(d)) {
            return Err(format!("{} could not be shared: an earlier share of it is still in use. Close Android, then try again", sh.path.display()).into());
        }
    }
    for d in [Path::new(STAGE), &stage, &held, &view] {
        std::fs::create_dir_all(d)?;
        let _ = std::fs::set_permissions(d, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    }
    let held_f = std::fs::File::open(&held)?;
    mount_fd(&fd_path(&src), &held_f, libc::MS_BIND)?;
    let force = format!("--force-user={MEDIA_RW}");
    let forceg = format!("--force-group={MEDIA_RW}");
    let cu = format!("--create-for-user={uid}");
    let cg = format!("--create-for-group={gid}");
    let fail = |e: String| {
        umount_path(util::path_str(&view));
        umount_path(util::path_str(&held));
        util::Error(format!("{} could not be shared: {e}", sh.path.display()))
    };
    let bindfs = ["bindfs", &force, &forceg, &cu, &cg, "--chown-ignore", "--chgrp-ignore", "--chmod-ignore", "--perms=ug+rwX", util::path_str(&held), util::path_str(&view)];
    // In a scope of its own: started from Ground Control it would belong to
    // the person's session and be stopped when they sign out, leaving a
    // folder in Android that can't be opened.
    let mut own = vec!["systemd-run", "--scope", "--quiet", "--collect"];
    own.extend_from_slice(&bindfs);
    if util::run_ok(&own).is_err() {
        util::run_ok(&bindfs).map_err(|e| fail(e.0))?;
    }
    mount_fd(util::path_str(&view), &tgt, libc::MS_BIND).map_err(|e| fail(e.0))?;
    Ok(())
}

/// Take one shared folder out of Android again. The real folder is untouched.
pub fn unmount(sh: &Share) -> Result<()> {
    let Some((uid, _, home)) = account(Path::new("/"), &sh.user) else { return Ok(()) };
    let home = std::fs::canonicalize(&home).unwrap_or(home);
    let t = target(&home, &sh.path);
    let rel = t.strip_prefix(&home).map(Path::to_path_buf).unwrap_or_default();
    // By the open folder, never through a link the person may have put on the way.
    if !umount_target(&home, &t) {
        return Err(format!("{} is in use and could not be taken out of Android. Close Android, then try again", sh.path.display()).into());
    }
    // Only the empty mount point goes; anything Android left in it stays.
    if let (Some(parent), Some(name)) = (rel.parent(), rel.file_name()) {
        if let Ok(p) = open_no_links(&home, parent, None) {
            use std::os::unix::ffi::OsStrExt;
            use std::os::unix::io::AsRawFd;
            if let Ok(n) = std::ffi::CString::new(name.as_bytes()) {
                // SAFETY: an open folder and a valid C string; removes only an empty folder.
                unsafe { libc::unlinkat(p.as_raw_fd(), n.as_ptr(), libc::AT_REMOVEDIR) };
            }
        }
    }
    let stage = stage_for(uid, &sh.path);
    for d in [stage.join("view"), stage.join("folder")] {
        if util::is_mountpoint(&d) {
            umount_path(util::path_str(&d));
        }
    }
    let _ = std::fs::remove_dir(stage.join("view"));
    let _ = std::fs::remove_dir(stage.join("folder"));
    let _ = std::fs::remove_dir(&stage);
    Ok(())
}

// ------------------------------------------------------------ round 2 (5.28)

/// Which ARM translation layer is in Android ("libhoudini" or "libndk").
pub const ARM_DONE: &str = "var/lib/discovery/android-arm";
/// Present when Android should not stop by itself.
pub const AUTOSTOP_OFF: &str = "etc/discovery/android-autostop-off";
/// Minutes with no Android app open before Android stops by itself.
pub const AUTOSTOP_MINUTES: i64 = 10;
/// When Android was first seen with no app open (cleared when one opens).
pub const IDLE_SINCE: &str = "run/discovery/android-idle-since";
/// Packages for copy and paste between Android and the desktop.
pub const CLIPBOARD_PACKAGES: [&str; 2] = ["python-pyclip", "wl-clipboard"];
/// The Android apps a person chose to see in the app list (desktop file names).
pub const SHOWN: &str = ".config/discovery/android-shown";
/// Waydroid's own launcher, the full Android screen.
pub const FULL_UI: &str = "Waydroid.desktop";
/// Marks a desktop file Discovery hid.
const HIDDEN_MARK: &str = "X-Discovery-Hidden=true";

/// The translation layer that suits the processor: Intel's own for Intel,
/// Google's for everything else (AMD).
pub fn arm_layer_for(cpuinfo: &str) -> &'static str {
    if cpuinfo.contains("GenuineIntel") {
        "libhoudini"
    } else {
        "libndk"
    }
}

pub fn arm_layer(root: &Path) -> Option<String> {
    if let Some(s) = util::read_opt(&root.join(ARM_DONE)).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        return Some(s);
    }
    // Added by hand with waydroid_script (the paste-able fix of 5.27).
    let lib = root.join(OVERLAY).join("lib64");
    if lib.join("libhoudini.so").exists() {
        Some("libhoudini".into())
    } else if lib.join("libndk_translation.so").exists() {
        Some("libndk".into())
    } else {
        None
    }
}

/// Copy and paste between Android and the desktop: Waydroid does it by
/// itself when pyclip (and wl-clipboard) are installed.
pub fn clipboard_on() -> bool {
    Path::new("/usr/bin/wl-copy").exists() && crate::pkg::installed("python-pyclip")
}

/// Whether Android is running right now. Waydroid is only asked (which
/// starts Python, half a second) when one of its programs is there at all.
pub fn running() -> bool {
    may_be_running(Path::new("/proc")) && util::run(&["waydroid", "status"]).map(|o| session_running(&o.out)).unwrap_or(false)
}

/// `waydroid status` says "Session: RUNNING". The container's own line can
/// say RUNNING while the session is stopped, which is not Android running.
pub fn session_running(status: &str) -> bool {
    status.lines().any(|l| l.trim_start().starts_with("Session:") && l.contains("RUNNING"))
}

pub fn autostop(root: &Path) -> bool {
    !root.join(AUTOSTOP_OFF).exists()
}

/// Whether Android shows each app in its own window (Waydroid's multi_windows).
pub fn own_windows(cfg: &str) -> bool {
    cfg.lines().any(|l| {
        let l = l.replace(' ', "");
        l.eq_ignore_ascii_case("persist.waydroid.multi_windows=true")
    })
}

/// waydroid.cfg with multi_windows set, in its [properties] section.
pub fn with_own_windows(cfg: &str, on: bool) -> String {
    let line = format!("persist.waydroid.multi_windows = {}", if on { "true" } else { "false" });
    let mut out: Vec<String> = Vec::new();
    let mut in_props = false;
    let mut done = false;
    for l in cfg.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            if in_props && !done {
                out.push(line.clone());
                done = true;
            }
            in_props = t == "[properties]";
        }
        if in_props && t.replace(' ', "").starts_with("persist.waydroid.multi_windows=") {
            if !done {
                out.push(line.clone());
                done = true;
            }
            continue;
        }
        out.push(l.to_string());
    }
    if !done {
        if !in_props {
            out.push("[properties]".into());
        }
        out.push(line);
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// The apps on show in Android, from `dumpsys activity activities`. With each
/// app in its own window there can be several at once.
pub fn resumed_packages(dumpsys: &str) -> Vec<String> {
    dumpsys
        .lines()
        .filter(|l| l.contains("ResumedActivity"))
        .filter_map(|l| l.split_whitespace().find(|w| w.contains('/') && !w.starts_with('{')))
        .map(|w| w.split('/').next().unwrap_or("").trim_matches(|c: char| c == '{' || c == '}').to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// No Android app is open: only Android's home screen, or nothing.
pub fn is_idle(dumpsys: &str) -> bool {
    resumed_packages(dumpsys).iter().all(|p| p == "com.android.launcher3" || p == "com.android.systemui" || p.starts_with("id.waydro") || p.contains("launcher"))
}

/// Whether these program arguments belong to Android in use: Waydroid's own
/// program doing anything but its always-on container service, or the
/// container itself (`lxc-start … -n waydroid`).
pub fn is_android_process(argv: &[&str]) -> bool {
    let base = |s: &str| s.rsplit('/').next().unwrap_or("").to_string();
    let Some(first) = argv.first() else { return false };
    if base(first) == "lxc-start" {
        return argv.iter().any(|a| *a == "waydroid");
    }
    // The program is Python running /usr/bin/waydroid: look at the first few words.
    match argv.iter().take(3).position(|a| base(a) == "waydroid") {
        // Its first word after any options says what it is doing.
        Some(at) => argv[at + 1..].iter().find(|a| !a.starts_with('-')).is_some_and(|what| *what != "container"),
        None => false,
    }
}

/// A quick look, without starting anything, whether Android may be in use
/// (5.46). The idle check runs every two minutes on every computer that has
/// Android set up; asking Waydroid itself starts Python each time, which is
/// only worth it while one of its programs is actually running.
pub fn may_be_running(proc: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(proc) else { return true };
    for e in rd.flatten() {
        if !e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(raw) = std::fs::read(e.path().join("cmdline")) else { continue };
        if raw.is_empty() || !raw.windows(8).any(|w| w == b"waydroid") {
            continue;
        }
        let text = String::from_utf8_lossy(&raw);
        let argv: Vec<&str> = text.split('\0').filter(|a| !a.is_empty()).collect();
        if is_android_process(&argv) {
            return true;
        }
    }
    false
}

/// A desktop file's text with Discovery's hiding added, or None when it is
/// already hidden.
pub fn hide_text(text: &str) -> Option<String> {
    if text.contains(HIDDEN_MARK) {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    let mut in_entry = false;
    let mut added = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            if in_entry && !added {
                out.push("NoDisplay=true".into());
                out.push(HIDDEN_MARK.into());
                added = true;
            }
            in_entry = t == "[Desktop Entry]";
        }
        if in_entry && t.starts_with("NoDisplay=") {
            if t == "NoDisplay=true" {
                return None; // hidden by its maker
            }
            continue;
        }
        out.push(l.to_string());
    }
    if !added {
        out.push("NoDisplay=true".into());
        out.push(HIDDEN_MARK.into());
    }
    Some(out.join("\n") + "\n")
}

/// The text without Discovery's hiding, or None when Discovery didn't hide it.
pub fn unhide_text(text: &str) -> Option<String> {
    if !text.contains(HIDDEN_MARK) {
        return None;
    }
    let mut in_entry = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_entry = t == "[Desktop Entry]";
        }
        if in_entry && (t == HIDDEN_MARK || t == "NoDisplay=true") {
            continue;
        }
        out.push(line);
    }
    Some(out.join("\n") + "\n")
}

pub fn shown_list(home: &Path) -> Vec<String> {
    util::read_opt(&home.join(SHOWN)).map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default()
}

pub fn set_shown(home: &Path, file: &str, on: bool) -> Result<()> {
    let mut l = shown_list(home);
    l.retain(|f| f != file);
    if on {
        l.push(file.to_string());
    }
    let p = home.join(SHOWN);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    util::write_atomic(&p, (l.join("\n") + "\n").as_bytes(), 0o644)?;
    tidy_launchers(home, Path::new("/usr/share/applications"));
    Ok(())
}

/// One Android app with a launcher: (desktop file name, name, shown).
pub fn launchers(home: &Path, system_apps: &Path) -> Vec<(String, String, bool)> {
    let shown = shown_list(home);
    let mut out = Vec::new();
    let dir = home.join(".local/share/applications");
    if system_apps.join(FULL_UI).exists() {
        out.push((FULL_UI.to_string(), "Android (the full Android screen)".to_string(), shown.iter().any(|f| f == FULL_UI)));
    }
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut apps: Vec<(String, String, bool)> = rd
            .flatten()
            .filter_map(|e| {
                let f = e.file_name().to_string_lossy().to_string();
                if !(f.starts_with("waydroid.") && f.ends_with(".desktop")) {
                    return None;
                }
                let text = util::read_opt(&e.path())?;
                let name = text.lines().find_map(|l| l.strip_prefix("Name=")).unwrap_or(&f).to_string();
                Some((f.clone(), name, shown.contains(&f)))
            })
            .collect();
        apps.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        out.extend(apps);
    }
    out
}

/// The Android app stores the installer offers, and the icon name Discovery
/// gives their launchers (5.59). Waydroid points Icon= at a picture file in
/// its own folder, which no icon set can change; these names are in the
/// Starlight and Nebula sets (and hicolor, for the plain COSMIC icons).
pub const STORE_ICONS: [(&str, &str); 5] = [
    ("waydroid.org.fdroid.fdroid.desktop", "waydroid.org.fdroid.fdroid"),
    ("waydroid.com.aurora.store.desktop", "waydroid.com.aurora.store"),
    ("waydroid.dev.imranr.obtainium.desktop", "waydroid.dev.imranr.obtainium"),
    ("waydroid.dev.imranr.obtainium.fdroid.desktop", "waydroid.dev.imranr.obtainium"),
    ("waydroid.com.android.vending.desktop", "waydroid.com.android.vending"),
];

/// The text with its [Desktop Entry] Icon= set to `icon`, or None when it already is.
pub fn with_icon(text: &str, icon: &str) -> Option<String> {
    let mut out: Vec<String> = Vec::new();
    let mut in_entry = false;
    let mut done = false;
    let mut changed = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            if in_entry && !done {
                out.push(format!("Icon={icon}"));
                done = true;
                changed = true;
            }
            in_entry = t == "[Desktop Entry]";
        }
        if in_entry && !done && t.starts_with("Icon=") {
            done = true;
            if t != format!("Icon={icon}") {
                changed = true;
                out.push(format!("Icon={icon}"));
                continue;
            }
        }
        out.push(l.to_string());
    }
    if in_entry && !done {
        out.push(format!("Icon={icon}"));
        changed = true;
    }
    changed.then(|| out.join("\n") + "\n")
}

/// Hide every Android launcher the person hasn't chosen, and show the ones
/// they have (5.28: nothing from Android is in the app list unless picked in
/// Ground Control › Your apps › Android). Run when the applications folder changes.
pub fn tidy_launchers(home: &Path, system_apps: &Path) {
    let shown = shown_list(home);
    let dir = home.join(".local/share/applications");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().to_string();
            if !(f.starts_with("waydroid.") && f.ends_with(".desktop")) {
                continue;
            }
            let Some(text) = util::read_opt(&e.path()) else { continue };
            let new = if shown.contains(&f) { unhide_text(&text) } else { hide_text(&text) };
            // The app stores get Discovery's own icons (5.59).
            let icon = STORE_ICONS.iter().find(|(file, _)| *file == f).and_then(|(_, icon)| with_icon(new.as_deref().unwrap_or(&text), icon));
            if let Some(n) = icon.or(new) {
                let _ = util::write_atomic(&e.path(), n.as_bytes(), 0o644);
            }
        }
    }
    // Waydroid's own launcher lives in /usr: a hidden copy in the home folder covers it.
    let sys = system_apps.join(FULL_UI);
    let mine = dir.join(FULL_UI);
    if shown.iter().any(|f| f == FULL_UI) {
        if util::read_opt(&mine).is_some_and(|t| t.contains(HIDDEN_MARK)) {
            let _ = std::fs::remove_file(&mine);
        }
    } else if let Some(text) = util::read_opt(&sys) {
        if !mine.exists() {
            if let Some(h) = hide_text(&text) {
                let _ = std::fs::create_dir_all(&dir);
                let _ = util::write_atomic(&mine, h.as_bytes(), 0o644);
            }
        }
    }
}

#[cfg(test)]
mod round2_tests {
    use super::*;

    #[test]
    fn app_stores_get_discovery_icons() {
        let w = "[Desktop Entry]\nType=Application\nName=F-Droid\nExec=waydroid app launch org.fdroid.fdroid\nIcon=/home/a/.local/share/waydroid/data/icons/org.fdroid.fdroid.png\n\n[Desktop Action app_settings]\nName=App Settings\nIcon=x\n";
        let n = with_icon(w, "waydroid.org.fdroid.fdroid").unwrap();
        assert!(n.contains("\nIcon=waydroid.org.fdroid.fdroid\n\n[Desktop Action app_settings]\nName=App Settings\nIcon=x\n"));
        assert!(!n.contains("data/icons"));
        // Already set: nothing to write, so the folder watch doesn't run again.
        assert_eq!(with_icon(&n, "waydroid.org.fdroid.fdroid"), None);
        // No Icon= line at all: one is added to the entry, not to the action.
        let a = with_icon("[Desktop Entry]\nName=x\n[Desktop Action a]\nName=y\n", "i").unwrap();
        assert_eq!(a, "[Desktop Entry]\nName=x\nIcon=i\n[Desktop Action a]\nName=y\n");
        assert_eq!(with_icon("[Desktop Entry]\nName=x\n", "i").unwrap(), "[Desktop Entry]\nName=x\nIcon=i\n");
        // Hiding and the icon go together.
        let dir = std::env::temp_dir().join(format!("discovery-store-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let apps = dir.join(".local/share/applications");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join("waydroid.org.fdroid.fdroid.desktop"), w).unwrap();
        std::fs::write(apps.join("waydroid.com.example.desktop"), "[Desktop Entry]\nName=E\nIcon=/p.png\n").unwrap();
        tidy_launchers(&dir, &dir.join("none"));
        let f = std::fs::read_to_string(apps.join("waydroid.org.fdroid.fdroid.desktop")).unwrap();
        assert!(f.contains("Icon=waydroid.org.fdroid.fdroid\n") && f.contains(HIDDEN_MARK));
        let e = std::fs::read_to_string(apps.join("waydroid.com.example.desktop")).unwrap();
        assert!(e.contains("Icon=/p.png") && e.contains(HIDDEN_MARK));
        set_shown(&dir, "waydroid.org.fdroid.fdroid.desktop", true).unwrap();
        let f = std::fs::read_to_string(apps.join("waydroid.org.fdroid.fdroid.desktop")).unwrap();
        assert!(f.contains("Icon=waydroid.org.fdroid.fdroid\n") && !f.contains(HIDDEN_MARK));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn android_in_use_is_seen_without_asking_waydroid() {
        // The always-on container service alone is not Android in use.
        assert!(!is_android_process(&["/usr/bin/python3", "/usr/bin/waydroid", "-w", "container", "start"]));
        assert!(!is_android_process(&["/usr/bin/python3", "/usr/bin/waydroid", "container", "start"]));
        // A session, however it was started, and the container itself are.
        assert!(is_android_process(&["python3", "/usr/bin/waydroid", "session", "start"]));
        assert!(is_android_process(&["/usr/bin/python3", "/usr/bin/waydroid", "app", "launch", "org.fdroid.fdroid"]));
        assert!(is_android_process(&["waydroid", "show-full-ui"]));
        assert!(is_android_process(&["lxc-start", "-P", "/var/lib/waydroid/lxc", "-F", "-n", "waydroid", "--", "/init"]));
        // Other programs that only mention it are not.
        assert!(!is_android_process(&["lxc-start", "-n", "ubuntu"]));
        assert!(!is_android_process(&["/usr/bin/discovery", "android", "idle-check"]));
        assert!(!is_android_process(&["nano", "/var/lib/waydroid/waydroid.cfg"]));
        assert!(!is_android_process(&["journalctl", "-u", "waydroid-container", "-f", "waydroid"]));
        assert!(!is_android_process(&[]));

        let p = std::env::temp_dir().join(format!("discovery-proc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        for (pid, cmd) in [("1", "/sbin/init\0"), ("411", "/usr/bin/python3\0/usr/bin/waydroid\0-w\0container\0start\0"), ("977", "cosmic-comp\0")] {
            std::fs::create_dir_all(p.join(pid)).unwrap();
            std::fs::write(p.join(pid).join("cmdline"), cmd).unwrap();
        }
        std::fs::create_dir_all(p.join("self")).unwrap();
        std::fs::write(p.join("self/cmdline"), "waydroid\0session\0start\0").unwrap();
        assert!(!may_be_running(&p), "only the container service: nothing to ask");
        std::fs::create_dir_all(p.join("1502")).unwrap();
        std::fs::write(p.join("1502/cmdline"), "/usr/bin/python3\0/usr/bin/waydroid\0session\0start\0").unwrap();
        assert!(may_be_running(&p));
        // When the list of programs cannot be read at all, ask as before.
        assert!(may_be_running(&p.join("missing")));
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn showing_an_app_preserves_desktop_action_properties() {
        let original = "[Desktop Entry]\nName=Example\n[Desktop Action extra]\nName=Extra\nNoDisplay=true\n";
        let hidden = hide_text(original).unwrap();
        assert_eq!(unhide_text(&hidden).as_deref(), Some(original));
    }

    #[test]
    fn hiding_launchers() {
        let t = "[Desktop Entry]\nType=Application\nName=F-Droid\nExec=waydroid app launch org.fdroid.fdroid\n\n[Desktop Action app_settings]\nName=App Settings\n";
        let h = hide_text(t).unwrap();
        assert!(h.contains("NoDisplay=true\nX-Discovery-Hidden=true\n[Desktop Action"));
        assert!(hide_text(&h).is_none());
        let back = unhide_text(&h).unwrap();
        assert!(!back.contains("NoDisplay") && back.contains("Name=F-Droid"));
        assert!(unhide_text(t).is_none());
        assert!(hide_text("[Desktop Entry]\nName=x\nNoDisplay=true\n").is_none());
        assert_eq!(hide_text("[Desktop Entry]\nName=x\nNoDisplay=false\n").unwrap(), "[Desktop Entry]\nName=x\nNoDisplay=true\nX-Discovery-Hidden=true\n");
    }

    #[test]
    fn idle_and_windows() {
        let busy = "  topResumedActivity=ActivityRecord{1b2 u0 com.kilonotes/.MainActivity t12}\n    ResumedActivity: ActivityRecord{1b2 u0 com.kilonotes/.MainActivity t12}\n";
        assert_eq!(resumed_packages(busy), ["com.kilonotes", "com.kilonotes"]);
        assert!(!is_idle(busy));
        assert!(is_idle("    ResumedActivity: ActivityRecord{9 u0 com.android.launcher3/.uioverrides.QuickstepLauncher t1}\n"));
        assert!(is_idle("nothing here\n"));
        // The home screen is listed first, but an app's window is open too.
        let both = "    topResumedActivity=ActivityRecord{9 u0 com.android.launcher3/.Launcher t1}\n    ResumedActivity: ActivityRecord{1b2 u0 com.kilonotes/.MainActivity t12}\n";
        assert!(!is_idle(both));
        let cfg = "[waydroid]\nimages_path = /x\n\n[properties]\nro.foo = 1\n";
        let on = with_own_windows(cfg, true);
        assert!(own_windows(&on) && on.contains("[waydroid]\nimages_path = /x"));
        assert!(!own_windows(&with_own_windows(&on, false)));
        assert!(own_windows(&with_own_windows("[waydroid]\nx = 1\n", true)));
        assert_eq!(arm_layer_for("vendor_id\t: GenuineIntel"), "libhoudini");
        assert_eq!(arm_layer_for("vendor_id\t: AuthenticAMD"), "libndk");
    }
}

#[cfg(test)]
mod tests {
    /// Sharing never follows a link the person swapped in (5.84). Needs root,
    /// bindfs, /dev/fuse and a spare account whose home may be filled:
    /// sudo DISCOVERY_TEST_USER=tester cargo test -- --ignored shares_never_follow_links
    #[test]
    #[ignore]
    fn shares_never_follow_links() {
        use std::fs;
        use std::os::unix::fs::{symlink, MetadataExt};
        let user = std::env::var("DISCOVERY_TEST_USER").unwrap();
        let (uid, gid, home) = account(Path::new("/"), &user).unwrap();
        let docs = home.join("ShareTest");
        let st = storage(&home);
        fs::create_dir_all(&docs).unwrap();
        fs::create_dir_all(&st).unwrap();
        fs::write(docs.join("note.txt"), "hello").unwrap();
        crate::util::run_ok(&["chown", "-hR", &format!("{uid}:{gid}"), crate::util::path_str(&docs), crate::util::path_str(&home.join(".local"))]).unwrap();
        let sh = Share { user: user.clone(), path: docs.clone() };
        mount(&sh).unwrap();
        let t = target(&home, &docs);
        assert_eq!(fs::read_to_string(t.join("note.txt")).unwrap(), "hello");
        assert_eq!(fs::metadata(t.join("note.txt")).unwrap().uid(), MEDIA_RW);
        unmount(&sh).unwrap();
        assert!(!crate::util::is_mountpoint(&t) && !t.exists());
        // The shared folder swapped for a link to root's folder.
        fs::rename(&docs, home.join("ShareTest.real")).unwrap();
        symlink("/root", &docs).unwrap();
        assert!(mount(&sh).is_err());
        assert!(!crate::util::is_mountpoint(&t));
        fs::remove_file(&docs).unwrap();
        fs::rename(home.join("ShareTest.real"), &docs).unwrap();
        // Android's Computer folder swapped for a link to a system folder.
        let sysdir = std::env::temp_dir().join(format!("discovery-sys-{}", std::process::id()));
        fs::create_dir_all(&sysdir).unwrap();
        let _ = fs::remove_dir_all(st.join(SHARE_DIR));
        symlink(&sysdir, st.join(SHARE_DIR)).unwrap();
        assert!(mount(&sh).is_err());
        assert!(fs::read_dir(&sysdir).unwrap().next().is_none(), "nothing was made or mounted in the system folder");
        fs::remove_file(st.join(SHARE_DIR)).unwrap();
        let _ = fs::remove_dir_all(&sysdir);
        let _ = fs::remove_dir_all(&docs);
        let _ = fs::remove_dir_all(home.join(".local/share/waydroid"));
    }

    use super::*;

    #[test]
    fn shares_round_trip() {
        let l = vec![Share { user: "al".into(), path: "/home/al/Documents".into() }, Share { user: "al".into(), path: "/home/al/Books shelf".into() }];
        assert_eq!(parse(&format(&l)), l);
        // A name that ends in a space comes back as it was, so the folder
        // is still found at the next start and can be taken out again.
        let odd = vec![Share { user: "guest".into(), path: "/home/guest/Scans ".into() }];
        assert_eq!(parse(&format(&odd)), odd);
        assert_eq!(parse("guest\t/home/guest/Music\r\n").len(), 1);
        assert!(parse("# x\nbad line\nguest\trelative\n").is_empty());
    }

    #[test]
    fn folder_rules() {
        let h = Path::new("/home/al");
        assert!(check_folder(h, Path::new("/home/al/Documents")).is_ok());
        assert!(check_folder(h, Path::new("/home/al/Books/Epub")).is_ok());
        assert!(check_folder(h, h).is_err());
        assert!(check_folder(h, Path::new("/etc")).is_err());
        assert!(check_folder(h, Path::new("/home/al/.local/share/waydroid")).is_err());
        assert!(check_folder(h, Path::new("/home/evan/Documents")).is_err());
        assert_eq!(target(h, Path::new("/home/al/Books")), PathBuf::from("/home/al/.local/share/waydroid/data/media/0/Computer/Books"));
    }

    #[test]
    fn old_microg_bundle() {
        let d = std::env::temp_dir().join(format!("disc-android-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(OVERLAY).join("priv-app/PatchPhonesky")).unwrap();
        assert!(!microg_bundle_old(&d)); // no microG marker: not ours
        std::fs::create_dir_all(d.join("var/lib/discovery")).unwrap();
        std::fs::write(d.join(MICROG_DONE), "microG added for Android 13\n").unwrap();
        assert!(microg_bundle_old(&d));
        std::fs::write(d.join(MICROG_DONE), "microG (Minimal) added for Android 13\n").unwrap();
        assert!(!microg_bundle_old(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn accounts_are_read_or_not_at_all() {
        let d = std::env::temp_dir().join(format!("disc-android-passwd-{}", std::process::id()));
        std::fs::create_dir_all(d.join("etc")).unwrap();
        std::fs::write(d.join("etc/passwd"), "root:x:0:0::/root:/bin/sh\nbad:x:12a:1000::/home/bad:/bin/sh\nshort:x:1001\nguest:x:1002:1003::/home/guest:/bin/sh\n").unwrap();
        assert_eq!(account(&d, "guest"), Some((1002, 1003, PathBuf::from("/home/guest"))));
        for none in ["bad", "short", "nobody", ""] {
            assert_eq!(account(&d, none), None, "{none}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_a_mount_of_ours_is_taken_out() {
        let home = std::env::temp_dir().join(format!("disc-android-umount-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let t = target(&home, &home.join("Books"));
        // Not there at all, an ordinary folder, and a link to a real mount.
        assert!(umount_target(&home, &t));
        std::fs::create_dir_all(&t).unwrap();
        assert!(umount_target(&home, &t) && t.is_dir());
        std::fs::remove_dir(&t).unwrap();
        std::os::unix::fs::symlink("/proc", &t).unwrap();
        assert!(umount_target(&home, &t) && Path::new("/proc/self").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_running_container_is_not_a_running_session() {
        assert!(session_running("Session:\tRUNNING\nContainer:\tRUNNING\n"));
        assert!(!session_running("Session:\tSTOPPED\nContainer:\tRUNNING\n"));
        assert!(!session_running("Session:\tSTOPPED\n"));
    }
}
