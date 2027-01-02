//! Waiting for files to change without looking again and again (5.180).
//!
//! Local AI's window and its icon in the panel looked at a few small files
//! several times a second, all day. Here the kernel tells (inotify), so
//! nothing runs until one of them changes, and then it is noticed at once.

use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often the files are looked at where the kernel can't tell.
const LOOK: Duration = Duration::from_millis(600);
/// How often a folder that isn't there yet is tried again.
const MISSING: Duration = Duration::from_secs(5);

/// Files to wait for. They need not be there, and their folders may come later.
pub struct Files {
    fd: Option<OwnedFd>,
    /// Each folder, the kernel's number for it, and the names that matter in it.
    folders: Vec<(PathBuf, Option<i32>, Vec<Vec<u8>>)>,
}

impl Files {
    pub fn new(files: &[PathBuf]) -> Files {
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        let mut w = Files { fd: (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) }), folders: Vec::new() };
        for f in files {
            let (Some(dir), Some(name)) = (f.parent(), f.file_name()) else { continue };
            let name = name.as_bytes().to_vec();
            match w.folders.iter_mut().find(|(d, ..)| d == dir) {
                Some((_, _, names)) => names.push(name),
                None => w.folders.push((dir.to_path_buf(), None, vec![name])),
            }
        }
        w.follow();
        w
    }

    /// Ask the kernel about the folders it doesn't watch yet. True when one
    /// was added: its files may have changed before.
    fn follow(&mut self) -> bool {
        let Some(fd) = &self.fd else { return false };
        let mut new = false;
        for (dir, number, _) in self.folders.iter_mut().filter(|f| f.1.is_none()) {
            let Ok(path) = CString::new(dir.as_os_str().as_bytes()) else { continue };
            let mask = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_MOVED_FROM | libc::IN_DELETE | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_ONLYDIR;
            let n = unsafe { libc::inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), mask) };
            if n >= 0 {
                *number = Some(n);
                new = true;
            }
        }
        new
    }

    /// Wait until one of the files was written, came or went, but at most
    /// this long. True when something happened (or may have).
    pub fn wait(&mut self, at_most: Duration) -> bool {
        let until = Instant::now() + at_most;
        loop {
            if self.follow() {
                return true;
            }
            let Some(fd) = self.fd.as_ref().map(|f| f.as_raw_fd()) else {
                std::thread::sleep(at_most.min(LOOK));
                return true;
            };
            let mut left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            if self.folders.iter().any(|f| f.1.is_none()) {
                left = left.min(MISSING);
            }
            let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // Rounded up: a part of a millisecond left would go round and round.
            let ms = left.as_millis().saturating_add(1).min(i32::MAX as u128) as i32;
            if unsafe { libc::poll(&mut p, 1, ms) } > 0 && self.happened(fd) {
                return true;
            }
        }
    }

    /// Read what the kernel told, all of it. Was one of the files meant?
    fn happened(&mut self, fd: i32) -> bool {
        const HEAD: usize = std::mem::size_of::<libc::inotify_event>();
        let mut meant = false;
        let mut buf = [0u8; 8192];
        loop {
            let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                if n < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::WouldBlock {
                    // Broken off, or it no longer answers: looked at by the clock from here on.
                    if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    self.fd = None;
                    return true;
                }
                return meant;
            }
            let told = &buf[..n as usize];
            let mut at = 0;
            while at + HEAD <= told.len() {
                let e: libc::inotify_event = unsafe { std::ptr::read_unaligned(told[at..].as_ptr().cast()) };
                let name = &told[at + HEAD..(at + HEAD + e.len as usize).min(told.len())];
                let name = name.split(|b| *b == 0).next().unwrap_or_default();
                at += HEAD + e.len as usize;
                if e.mask & libc::IN_Q_OVERFLOW != 0 {
                    meant = true;
                    continue;
                }
                let Some(folder) = self.folders.iter_mut().find(|f| f.1 == Some(e.wd)) else { continue };
                if e.mask & (libc::IN_IGNORED | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_UNMOUNT) != 0 {
                    // The folder itself is gone: another may come in its place.
                    if e.mask & libc::IN_IGNORED == 0 {
                        unsafe { libc::inotify_rm_watch(fd, e.wd) };
                    }
                    folder.1 = None;
                    meant = true;
                } else if folder.2.iter().any(|n| n == name) {
                    meant = true;
                }
            }
        }
    }
}

/// The same for one file.
pub fn file(path: &Path) -> Files {
    Files::new(&[path.to_path_buf()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const LONG: Duration = Duration::from_secs(20);
    const SHORT: Duration = Duration::from_millis(60);

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-watch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn tells_at_once_and_only_about_its_files() {
        let d = dir("once");
        let (a, b) = (d.join("a"), d.join("b"));
        let mut w = Files::new(&[a.clone(), b.clone()]);
        assert!(!w.wait(SHORT), "nothing happened");
        fs::write(d.join("other"), "x").unwrap();
        assert!(!w.wait(SHORT), "another file");
        // Changed before the wait began: not missed.
        fs::write(&a, "x").unwrap();
        assert!(w.wait(LONG));
        assert!(!w.wait(SHORT), "told once");
        // Written aside and moved into place, as most of ours are.
        fs::write(d.join("aside"), "x").unwrap();
        let (from, to) = (d.join("aside"), b.clone());
        let t = Instant::now();
        let s = std::thread::spawn(move || {
            std::thread::sleep(SHORT);
            fs::rename(from, to).unwrap();
        });
        assert!(w.wait(LONG) && t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
        s.join().unwrap();
        fs::remove_file(&b).unwrap();
        assert!(w.wait(LONG), "gone");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_folder_may_come_later_and_go() {
        let d = dir("later");
        let f = d.join("sub/file");
        let mut w = file(&f);
        assert!(!w.wait(SHORT));
        fs::create_dir(d.join("sub")).unwrap();
        fs::write(&f, "x").unwrap();
        assert!(w.wait(LONG), "the folder came, with the file in it");
        fs::remove_dir_all(d.join("sub")).unwrap();
        assert!(w.wait(LONG));
        while w.wait(SHORT) {}
        fs::create_dir(d.join("sub")).unwrap();
        fs::write(&f, "y").unwrap();
        assert!(w.wait(LONG), "and once more");
        fs::remove_dir_all(d).unwrap();
    }
}
