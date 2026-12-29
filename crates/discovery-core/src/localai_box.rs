//! The sealed box code runs in that a model wrote.
//!
//! Everything is shut unless a call opens it: no internet, no home folder, no
//! screen, no sound, no desktop services, no other programs to be seen. The
//! system's own programs can be read. A build gets the kit and the app's
//! files to read and one folder to write in, and nothing written there leads
//! out again: what is taken from it is taken by `take`, which follows no link.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How a program in the box ended.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ran {
    pub printed: String,
    pub errors: String,
    pub ok: bool,
    pub timed_out: bool,
}

impl Ran {
    /// Both, as a compiler's or a test's words, without color codes.
    pub fn words(&self) -> String {
        let mut out = String::new();
        let both = format!("{}\n{}", self.printed.trim_end(), self.errors.trim_end());
        let mut c = both.chars().peekable();
        while let Some(x) = c.next() {
            if x == '\u{1b}' {
                // ESC [ ... letter
                if c.peek() == Some(&'[') {
                    c.next();
                    for y in c.by_ref() {
                        if y.is_ascii_alphabetic() {
                            break;
                        }
                    }
                }
            } else if x == '\n' || x == '\t' || !x.is_control() {
                out.push(x);
            }
        }
        out.trim().to_string()
    }
}

/// A box, shut until something is opened.
#[derive(Debug, Clone)]
pub struct Sealed {
    read: Vec<(PathBuf, PathBuf)>,
    write: Vec<(PathBuf, PathBuf)>,
    env: Vec<(String, String)>,
    at: PathBuf,
    seconds: u64,
    /// Megabytes of memory for everything in it together.
    memory: u64,
    /// Megabytes one file may grow to.
    file: u64,
}

impl Default for Sealed {
    fn default() -> Self {
        Sealed { read: Vec::new(), write: Vec::new(), env: Vec::new(), at: "/tmp".into(), seconds: 60, memory: 4096, file: 1024 }
    }
}

/// Is there what it takes to seal anything off?
pub fn there() -> bool {
    crate::util::have("bwrap")
}

impl Sealed {
    /// A folder or file to be read, at the same place in the box.
    pub fn read(self, p: &Path) -> Self {
        self.read_as(p, p)
    }
    pub fn read_as(mut self, p: &Path, inside: &Path) -> Self {
        self.read.push((p.into(), inside.into()));
        self
    }
    /// A folder that can be written to.
    pub fn write_as(mut self, p: &Path, inside: &Path) -> Self {
        self.write.push((p.into(), inside.into()));
        self
    }
    pub fn env(mut self, k: &str, v: &str) -> Self {
        self.env.push((k.into(), v.into()));
        self
    }
    /// Where it starts.
    pub fn at(mut self, p: &Path) -> Self {
        self.at = p.into();
        self
    }
    pub fn seconds(mut self, s: u64) -> Self {
        self.seconds = s;
        self
    }
    pub fn memory(mut self, mb: u64) -> Self {
        self.memory = mb;
        self
    }

    fn args(&self) -> Vec<std::ffi::OsString> {
        let mut a: Vec<std::ffi::OsString> = Vec::new();
        let mut add = |l: &[&std::ffi::OsStr]| a.extend(l.iter().map(|x| x.to_os_string()));
        let o = std::ffi::OsStr::new::<str>;
        let lib64 = if Path::new("/usr/lib64/ld-linux-x86-64.so.2").exists() { "usr/lib64" } else { "usr/lib" };
        for w in ["--unshare-all", "--unshare-user", "--disable-userns", "--die-with-parent", "--new-session", "--clearenv"] {
            add(&[o(w)]);
        }
        for (x, y) in [("/usr", "/usr"), ("/etc/fonts", "/etc/fonts")] {
            add(&[o("--ro-bind-try"), o(x), o(y)]);
        }
        for (x, y) in [("usr/bin", "/bin"), ("usr/lib", "/lib"), (lib64, "/lib64")] {
            add(&[o("--symlink"), o(x), o(y)]);
        }
        for (x, y) in [("--proc", "/proc"), ("--dev", "/dev"), ("--tmpfs", "/tmp")] {
            add(&[o(x), o(y)]);
        }
        for (x, y) in &self.read {
            add(&[o("--ro-bind"), x.as_os_str(), y.as_os_str()]);
        }
        for (x, y) in &self.write {
            add(&[o("--bind"), x.as_os_str(), y.as_os_str()]);
        }
        for (k, v) in [("HOME", "/tmp"), ("PATH", "/usr/bin"), ("LANG", "C.UTF-8")] {
            if !self.env.iter().any(|e| e.0 == k) {
                add(&[o("--setenv"), o(k), o(v)]);
            }
        }
        for (k, v) in &self.env {
            add(&[o("--setenv"), o(k), o(v)]);
        }
        add(&[o("--chdir"), self.at.as_os_str()]);
        a
    }

    /// Run a program in it and wait. An error is only when it couldn't be
    /// started at all; `stop` ends it like the time limit does.
    pub fn run(&self, program: &[&str], input: &str, stop: &AtomicBool) -> Result<Ran, String> {
        if !there() {
            return Err("The sealed box (bubblewrap) isn't on this computer, and nothing is run outside it.".into());
        }
        // Memory for all of it together: Java and compilers reserve far more
        // address space than they use, so a limit on that would stop them.
        let mut c = if held() {
            let mut c = Command::new("systemd-run");
            c.args(["--user", "--scope", "--quiet", "--collect", "-p", &format!("MemoryMax={}M", self.memory), "-p", "MemorySwapMax=0", "-p", "TasksMax=600", "--", "nice", "bwrap"]);
            c
        } else {
            let mut c = Command::new("nice");
            c.arg("bwrap");
            c
        };
        c.args(self.args()).args(["prlimit", &format!("--fsize={}", self.file * 1_048_576), "--core=0", "--"]).args(program);
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("The sealed box couldn't start: {e}"))?;
        let (input, mut to) = (input.to_string(), child.stdin.take());
        std::thread::spawn(move || {
            if let Some(i) = to.as_mut() {
                let _ = i.write_all(input.as_bytes());
            }
        });
        fn all(r: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
            std::thread::spawn(move || {
                let mut b = Vec::new();
                if let Some(mut r) = r {
                    let _ = r.by_ref().take(400_000).read_to_end(&mut b);
                    // Read on and dropped, or a program that says a lot waits forever.
                    let _ = std::io::copy(&mut r, &mut std::io::sink());
                }
                b
            })
        }
        let (out, err) = (all(child.stdout.take()), all(child.stderr.take()));
        let (start, mut timed_out) = (Instant::now(), false);
        let status = loop {
            if let Ok(Some(s)) = child.try_wait() {
                break Some(s);
            }
            let stopped = stop.load(Ordering::Relaxed);
            if stopped || start.elapsed() > Duration::from_secs(self.seconds) {
                let _ = child.kill();
                timed_out = !stopped;
                break child.wait().ok();
            }
            std::thread::sleep(Duration::from_millis(40));
        };
        let t = |h: std::thread::JoinHandle<Vec<u8>>| String::from_utf8_lossy(&h.join().unwrap_or_default()).into_owned();
        Ok(Ran { printed: t(out), errors: t(err), ok: status.is_some_and(|s| s.success()), timed_out })
    }
}

/// Can memory be held to a limit here? Asked once.
fn held() -> bool {
    static YES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *YES.get_or_init(|| {
        crate::util::have("systemd-run") && Command::new("systemd-run").args(["--user", "--scope", "--quiet", "--collect", "-p", "MemoryMax=64M", "--", "true"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    })
}

/// A file a program in the box made, read without following a link anywhere
/// on the way: none of the folders between `root` and it may be one either.
pub fn take(root: &Path, name: &str, most: u64) -> Option<Vec<u8>> {
    let rel = Path::new(name);
    if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    let mut at = root.to_path_buf();
    let n = rel.components().count();
    for (i, c) in rel.components().enumerate() {
        at.push(c);
        let m = std::fs::symlink_metadata(&at).ok()?;
        if !(if i + 1 == n { m.is_file() && m.len() <= most } else { m.is_dir() }) {
            return None;
        }
    }
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(&at).ok()?;
    let mut b = Vec::new();
    f.take(most).read_to_end(&mut b).ok()?;
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_is_shut_but_for_what_was_opened() {
        if !there() {
            eprintln!("skipped: no bwrap");
            return;
        }
        let d = std::env::temp_dir().join(format!("discovery-box-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for x in ["src", "out"] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        std::fs::write(d.join("src/a.txt"), "hello").unwrap();
        std::fs::write(d.join("secret"), "mine").unwrap();
        let stop = AtomicBool::new(false);
        let b = Sealed::default().read_as(&d.join("src"), Path::new("/src")).write_as(&d.join("out"), Path::new("/out")).at(Path::new("/out"));
        let run = |s: &str| b.run(&["bash", "-c", s], "", &stop).unwrap();
        let r = run("cat /src/a.txt; echo made > /out/b; ln -s /etc/passwd /out/link; mkdir /out/d; ln -s / /out/d/up");
        assert!(r.ok && r.printed == "hello", "{r:?}");
        assert!(!run("echo x > /src/a.txt").ok && !run("echo x > /usr/x").ok);
        assert_eq!(run(&format!("cat {} /root/.bashrc /home/*/* 2>/dev/null; ls /home /root /run /var 2>/dev/null; echo end", d.join("secret").display())).printed, "end\n");
        assert_eq!(run("env | cut -d= -f1 | grep -vE '^(HOME|PATH|LANG|PWD|SHLVL|_)$'; echo end").printed, "end\n");
        // Only itself: no network but the inner one, no programs of the person's.
        assert_eq!(run("tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' '; [ $(ls /proc | grep -cE '^[0-9]+$') -lt 9 ] && echo 1").printed, "lo\n1\n");
        assert!(!run("unshare -U true").ok);
        assert_eq!(take(&d.join("out"), "b", 100).unwrap(), b"made\n");
        for bad in ["link", "d/up/etc/passwd", "../secret", "/etc/passwd", "none"] {
            assert!(take(&d.join("out"), bad, 1 << 20).is_none(), "{bad}");
        }
        assert!(b.clone().seconds(1).run(&["sleep", "20"], "", &stop).unwrap().timed_out);
        assert_eq!(Ran { printed: "\u{1b}[31mred\u{1b}[0m\u{7}".into(), ..Default::default() }.words(), "red");
        let _ = std::fs::remove_dir_all(&d);
    }
}
