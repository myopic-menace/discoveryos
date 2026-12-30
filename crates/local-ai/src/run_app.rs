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
    let socket = run.join(format!("forge-{}-{}", p.id, std::process::id()));
    let door = door(&socket, &build::cosmic_id(&p), &std::process::id().to_string())?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    let r = sealed(&program, &kept, &socket, &config).stderr(Stdio::piped()).output().map_err(|e| format!("the sealed box couldn't start: {e}"));
    drop(door);
    let _ = std::fs::remove_file(&socket);
    let r = r?;
    if r.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&r.stderr);
    let l = said.lines().rev().find(|l| l.contains("panicked") || l.starts_with("bwrap:")).or(said.lines().rev().find(|l| !l.trim().is_empty())).unwrap_or("").chars().take(200).collect::<String>();
    Err(format!("{} stopped by itself. Ask Local AI to fix it: {l}", p.name))
}

/// Open one from Local AI's own window.
pub fn start(id: &str) {
    if let Ok(me) = std::env::current_exe() {
        if let Ok(mut c) = Command::new(me).args(["--run-app", id]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            std::thread::spawn(move || c.wait());
        }
    }
}
