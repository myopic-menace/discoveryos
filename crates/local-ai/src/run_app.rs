//! `local-ai --run-app ID`: opens a COSMIC app that Forge made.
//!
//! The app was written by a model, so it runs in a sealed box: it sees the
//! system's own programs, fonts and icons, the desktop's colors and one
//! folder of its own to keep things in. No other files, no internet, no
//! sound, no other apps. Its window comes through a socket of its own that
//! the desktop was told belongs to a boxed app (Wayland's security context),
//! so it can't read the clipboard behind the person's back, look at the
//! screen or steer other windows.

use cosmic::cctk::wayland_client::globals::{registry_queue_init, GlobalListContents};
use cosmic::cctk::wayland_client::protocol::wl_registry::WlRegistry;
use cosmic::cctk::wayland_client::{Connection, Dispatch, QueueHandle};
use cosmic::cctk::wayland_protocols::wp::security_context::v1::client::wp_security_context_manager_v1::WpSecurityContextManagerV1;
use cosmic::cctk::wayland_protocols::wp::security_context::v1::client::wp_security_context_v1::WpSecurityContextV1;
use discovery_core::localai_build as build;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Nothing;

impl Dispatch<WlRegistry, GlobalListContents> for Nothing {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as cosmic::cctk::wayland_client::Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WpSecurityContextManagerV1, ()> for Nothing {
    fn event(_: &mut Self, _: &WpSecurityContextManagerV1, _: <WpSecurityContextManagerV1 as cosmic::cctk::wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WpSecurityContextV1, ()> for Nothing {
    fn event(_: &mut Self, _: &WpSecurityContextV1, _: <WpSecurityContextV1 as cosmic::cctk::wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

/// A socket for one boxed app. It takes new windows until what is returned
/// is dropped.
fn door(at: &Path, app_id: &str, instance: &str) -> Result<OwnedFd, String> {
    let off = |e: &dyn std::fmt::Display| format!("the desktop can't open a window for a boxed app ({e})");
    let conn = Connection::connect_to_env().map_err(|e| off(&e))?;
    let (globals, mut queue) = registry_queue_init::<Nothing>(&conn).map_err(|e| off(&e))?;
    let manager: WpSecurityContextManagerV1 = globals.bind(&queue.handle(), 1..=1, ()).map_err(|e| off(&e))?;
    let _ = std::fs::remove_file(at);
    let listener = UnixListener::bind(at).map_err(|e| off(&e))?;
    let (theirs, ours) = std::io::pipe().map_err(|e| off(&e))?;
    let ctx = manager.create_listener(listener.as_fd(), theirs.as_fd(), &queue.handle(), ());
    ctx.set_sandbox_engine("org.discoveryos.forge".into());
    ctx.set_app_id(app_id.into());
    ctx.set_instance_id(instance.into());
    ctx.commit();
    ctx.destroy();
    queue.roundtrip(&mut Nothing).map_err(|e| off(&e))?;
    Ok(ours.into())
}

/// The box around it: what it can see, and nothing else.
fn sealed(program: &Path, kept: &Path, socket: &Path, config: &Path) -> Command {
    let mut c = Command::new("bwrap");
    c.args(["--unshare-all", "--unshare-user", "--disable-userns", "--die-with-parent", "--new-session", "--clearenv"]);
    for d in ["/usr", "/etc/fonts", "/etc/localtime"] {
        c.args(["--ro-bind-try", d, d]);
    }
    let lib64 = if Path::new("/usr/lib64/ld-linux-x86-64.so.2").exists() { "usr/lib64" } else { "usr/lib" };
    for (to, at) in [("usr/bin", "/bin"), ("usr/lib", "/lib"), (lib64, "/lib64")] {
        c.args(["--symlink", to, at]);
    }
    c.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--dir", "/tmp/run", "--chmod", "0700", "/tmp/run"]);
    // The desktop's colors, fonts and corners: only these folders of settings.
    for e in std::fs::read_dir(config.join("cosmic")).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if e.file_type().is_ok_and(|t| t.is_dir()) && (n.starts_with("com.system76.CosmicTheme.") || n == "com.system76.CosmicTk") {
            c.arg("--ro-bind").arg(e.path()).arg(format!("/tmp/.config/cosmic/{n}"));
        }
    }
    c.arg("--ro-bind").arg(program).arg("/tmp/app").arg("--bind").arg(kept).arg("/kept").arg("--bind").arg(socket).arg("/tmp/run/wayland-0");
    let lang = std::env::var("LANG").unwrap_or_else(|_| "C.UTF-8".into());
    // Drawn by the processor: the graphics card would be one more way out.
    for (k, v) in [("HOME", "/tmp"), ("XDG_CONFIG_HOME", "/tmp/.config"), ("XDG_RUNTIME_DIR", "/tmp/run"), ("WAYLAND_DISPLAY", "wayland-0"), ("PATH", "/usr/bin"), ("LANG", &lang), ("APP_DATA", "/kept"), ("ICED_BACKEND", "tiny-skia"), ("XDG_CURRENT_DESKTOP", "COSMIC")] {
        c.args(["--setenv", k, v]);
    }
    c.args(["--chdir", "/kept", "--", "/tmp/app"]);
    c.stdin(Stdio::null());
    c
}

pub fn run(id: &str) -> cosmic::iced::Result {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    if let Err(e) = open(&home, id) {
        eprintln!("local-ai: {e}");
        let _ = Command::new("notify-send").args(["-a", "Local AI", "The app couldn't be opened", &e]).status();
        std::process::exit(1);
    }
    Ok(())
}

fn open(home: &Path, id: &str) -> Result<(), String> {
    let p = build::load(home, id).ok_or("it isn't on this computer any more")?;
    let (program, kept) = build::cosmic_app(home, &p).ok_or("it hasn't been finished yet")?;
    let run = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or("there is no desktop here")?);
    let Some(_only) = only_one(&run, &p.id) else {
        let _ = Command::new("notify-send").args(["-a", "Local AI", &format!("{} is already open", p.name)]).status();
        return Ok(());
    };
    let socket = run.join(format!("forge-{}-{}", p.id, std::process::id()));
    let door = door(&socket, &build::cosmic_id(&p), &std::process::id().to_string())?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    let r = sealed(&program, &kept, &socket, &config).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().and_then(|mut c| {
        let end = c.stderr.take().map(last_words).unwrap_or_default();
        Ok((c.wait()?, end))
    });
    drop(door);
    let _ = std::fs::remove_file(&socket);
    let (status, end) = r.map_err(|e| format!("the sealed box couldn't start: {e}"))?;
    if status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&end);
    let l = said.lines().rev().find(|l| l.contains("panicked") || l.starts_with("bwrap:")).or(said.lines().rev().find(|l| !l.trim().is_empty())).unwrap_or("").chars().take(200).collect::<String>();
    Err(format!("{} stopped by itself. Ask Local AI to fix it: {l}", p.name))
}

/// Each window of an app keeps all it knows, over what the other kept: two of
/// them lose what was entered in one. Held for as long as the app is open.
fn only_one(run: &Path, id: &str) -> Option<std::fs::File> {
    let f = std::fs::File::create(run.join(format!("forge-{id}.lock"))).ok()?;
    let held = matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock));
    (!held).then_some(f)
}

/// The end of what it says until it closes. An app that's open for days and
/// says something with every picture would fill the memory otherwise.
fn last_words(mut from: impl std::io::Read) -> Vec<u8> {
    let (mut end, mut b) = (Vec::new(), [0u8; 4096]);
    loop {
        match from.read(&mut b) {
            Ok(n) if n > 0 => {
                end.extend_from_slice(&b[..n]);
                let over = end.len().saturating_sub(16_384);
                end.drain(..over);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            _ => return end,
        }
    }
}

/// Open one from Local AI's own window.
pub fn start(id: &str) {
    if let Ok(me) = std::env::current_exe() {
        if let Ok(mut c) = Command::new(me).args(["--run-app", id]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            std::thread::spawn(move || c.wait());
        }
    }
}

const ABLE: [&str; 5] = ["brave", "chromium", "chrome", "vivaldi", "microsoft-edge"];

#[derive(Debug, PartialEq)]
enum Browser {
    Program(String),
    Flatpak(String),
}

/// The browser the person uses, when it can show a page in a window of its
/// own: Brave, Chromium and their kin.
fn own_window(entry: &str) -> Option<Browser> {
    let l = entry.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('[')).find_map(|l| l.strip_prefix("Exec="))?;
    let program = if let Some(q) = l.strip_prefix('"') { q.split('"').next()? } else { l.split_whitespace().next()? };
    let able = |n: &str| ABLE.iter().any(|b| n.to_lowercase().contains(b));
    let name = program.rsplit('/').next()?;
    if name == "flatpak" {
        let id = l.split_whitespace().skip_while(|w| *w != "run").skip(1).find(|w| !w.starts_with('-'))?;
        return able(id).then(|| Browser::Flatpak(id.to_string()));
    }
    able(name).then(|| Browser::Program(program.to_string()))
}

fn address(file: &str) -> String {
    file.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Open a made page like an app: in a window of its own where the browser
/// can, else as a page. What it keeps is the same either way.
pub fn page(file: &str) {
    let quiet = |c: &mut Command| discovery_core::util::let_go(c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())).is_some();
    let said = |c: &mut Command| c.stderr(Stdio::null()).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let browser = said(Command::new("xdg-settings").args(["get", "default-web-browser"])).filter(|b| b.ends_with(".desktop") && !b.contains('/'));
    let home = std::env::var("HOME").unwrap_or_default();
    let entry = browser.and_then(|b| {
        [format!("{home}/.local/share"), format!("{home}/.local/share/flatpak/exports/share"), "/var/lib/flatpak/exports/share".into(), "/usr/local/share".into(), "/usr/share".into()].iter().find_map(|d| std::fs::read_to_string(Path::new(d).join("applications").join(&b)).ok())
    });
    let done = match entry.as_deref().and_then(own_window) {
        Some(Browser::Program(p)) => quiet(Command::new(p).arg(format!("--app=file://{}", address(file)))),
        // It sees only what it is handed: this one page, to read.
        Some(Browser::Flatpak(id)) => said(Command::new("flatpak").args(["document-export", "--allow-read", &format!("--app={id}"), file]))
            .filter(|at| at.starts_with("/run/"))
            .is_some_and(|at| quiet(Command::new("flatpak").args(["run", &id, &format!("--app=file://{}", address(&at))]))),
        None => false,
    };
    if !done {
        quiet(Command::new("xdg-open").arg(file));
    }
}

#[cfg(test)]
mod tests {
    use super::{own_window, Browser};

    #[test]
    fn an_app_that_keeps_things_is_open_once() {
        let d = std::env::temp_dir().join(format!("local-ai-once-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let first = super::only_one(&d, "a");
        assert!(first.is_some() && super::only_one(&d, "a").is_none() && super::only_one(&d, "b").is_some());
        drop(first);
        // A program another test is just starting holds a copy of the lock for a moment.
        assert!((0..100).any(|_| super::only_one(&d, "a").is_some() || { std::thread::sleep(std::time::Duration::from_millis(50)); false }));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_a_browser_that_can_opens_a_window_of_its_own() {
        let e = |x: &str| format!("[Desktop Entry]\nName=B\nExec={x}\n[Desktop Action new]\nExec=/x/chrome\n");
        assert_eq!(own_window(&e("brave %U")), Some(Browser::Program("brave".into())));
        assert_eq!(own_window(&e("/usr/bin/google-chrome-stable %U")), Some(Browser::Program("/usr/bin/google-chrome-stable".into())));
        assert_eq!(own_window(&e("/usr/lib/firefox/firefox %u")), None);
        assert_eq!(own_window(&e("/usr/bin/flatpak run --command=zen app.zen_browser.zen @@u %U @@")), None);
        assert_eq!(own_window(&e("/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=brave --file-forwarding com.brave.Browser @@u %U @@")), Some(Browser::Flatpak("com.brave.Browser".into())));
    }
}
