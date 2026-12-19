//! The login keyring: where apps such as Brave keep the key to their saved
//! passwords (build 5.111).
//!
//! Signing in with a password opens it through the sign-in rules
//! (`pam_gnome_keyring`, put in by apply-defaults). Signing in once, straight
//! after the drive is unlocked, types no password, so the sign-in rules run
//! `discovery keyring sign-in-once`: it hands the keyring the password that
//! unlocked the drive moments before. systemd keeps that password in the
//! kernel's keyring for root, under "cryptsetup", for two and a half minutes
//! (the same thing GNOME's automatic sign-in uses, pam_systemd_loadkey).

use crate::util::{self, Result};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The sign-in rules that open the keyring (see apply-defaults).
pub const PAM_FILES: [&str; 3] = ["cosmic-greeter", "greetd", "login"];

/// gnome-keyring's control socket protocol (daemon/control/gkd-control-codes.h).
const OP_UNLOCK: u32 = 1;
pub const RESULT_OK: u32 = 0;
pub const RESULT_DENIED: u32 = 1;

/// Where a person's keyrings are kept.
pub fn folder(home: &Path) -> PathBuf {
    home.join(".local/share/keyrings")
}

/// Does a sign-in rule file open the keyring?
pub fn pam_opens_keyring(text: &str) -> bool {
    text.lines().any(|l| !l.trim_start().starts_with('#') && l.contains("pam_gnome_keyring.so"))
}

/// The last of the NUL-separated passwords systemd keeps (the one that
/// worked is added last).
pub fn last_password(raw: &[u8]) -> Option<&[u8]> {
    raw.split(|b| *b == 0).filter(|p| !p.is_empty()).last()
}

/// The password that unlocked the drive at startup, while systemd still keeps
/// it (root only). None when the drive opened without one (no encryption,
/// TPM, a PIN) or it has expired. Only for a short-lived helper: see
/// `cached_user_key`.
pub fn drive_password() -> Option<Vec<u8>> {
    let mut raw = cached_user_key(c"cryptsetup")?;
    let out = last_password(&raw).map(<[u8]>::to_vec);
    wipe(&mut raw);
    out
}

const KEYCTL_JOIN_SESSION_KEYRING: libc::c_long = 1;
const KEYCTL_LINK: libc::c_long = 8;
const KEYCTL_UNLINK: libc::c_long = 9;
const KEYCTL_READ: libc::c_long = 11;
const KEY_SPEC_SESSION_KEYRING: libc::c_long = -3;
const KEY_SPEC_USER_KEYRING: libc::c_long = -4;

fn request_user_key(name: &std::ffi::CStr) -> Option<libc::c_long> {
    let serial = unsafe { libc::syscall(libc::SYS_request_key, c"user".as_ptr(), name.as_ptr(), std::ptr::null::<libc::c_char>(), 0) };
    (serial >= 0).then_some(serial)
}

fn read_key(serial: libc::c_long) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 4096];
    let n = unsafe { libc::syscall(libc::SYS_keyctl, KEYCTL_READ, serial, buf.as_mut_ptr(), buf.len()) };
    if n <= 0 || n as usize > buf.len() {
        wipe(&mut buf);
        return None;
    }
    let out = buf[..n as usize].to_vec();
    wipe(&mut buf);
    Some(out)
}

/// What a key kept in this account's own kernel keyring holds (systemd keeps
/// the drive password in root's, as "cryptsetup").
///
/// The sign-in rules give each sign-in a session keyring of its own
/// (pam_keyinit) that is joined to the keyring of the person signing in, not
/// to root's, so from there the key is not found, and a key found any other
/// way may not be read (the reason signing in once never opened the
/// login keyring before). When the plain search finds nothing, this gives the
/// calling thread a private session keyring, joins this account's keyring to
/// it just long enough to read the key, and takes it out again. The private
/// session keyring stays with the caller, so this is for a short-lived helper.
pub fn cached_user_key(name: &std::ffi::CStr) -> Option<Vec<u8>> {
    if let Some(found) = request_user_key(name).and_then(read_key) {
        return Some(found);
    }
    unsafe {
        if libc::syscall(libc::SYS_keyctl, KEYCTL_JOIN_SESSION_KEYRING, std::ptr::null::<libc::c_char>()) < 0 {
            return None;
        }
        if libc::syscall(libc::SYS_keyctl, KEYCTL_LINK, KEY_SPEC_USER_KEYRING, KEY_SPEC_SESSION_KEYRING) < 0 {
            return None;
        }
    }
    let out = request_user_key(name).and_then(read_key);
    unsafe { libc::syscall(libc::SYS_keyctl, KEYCTL_UNLINK, KEY_SPEC_USER_KEYRING, KEY_SPEC_SESSION_KEYRING) };
    out
}

pub fn wipe(b: &mut [u8]) {
    for x in b.iter_mut() {
        unsafe { std::ptr::write_volatile(x, 0) };
    }
}

/// The bytes of one "unlock the login keyring with this password" request.
pub fn unlock_request(password: &[u8]) -> Vec<u8> {
    let len = 8 + 4 + password.len() as u32;
    let mut m = Vec::with_capacity(len as usize);
    m.extend_from_slice(&len.to_be_bytes());
    m.extend_from_slice(&OP_UNLOCK.to_be_bytes());
    m.extend_from_slice(&(password.len() as u32).to_be_bytes());
    m.extend_from_slice(password);
    m
}

/// Ask the running keyring (as its own user) to open the login keyring with
/// this password, or to make it with this password when there is none yet.
/// Waits up to `wait` for the keyring to start. Returns its answer.
pub fn unlock(control: &Path, password: &[u8], wait: Duration) -> Result<u32> {
    let start = Instant::now();
    let mut s = loop {
        match UnixStream::connect(control) {
            Ok(s) => break s,
            Err(e) if start.elapsed() >= wait => return Err(util::Error(format!("the keyring is not running ({}): {e}", control.display()))),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    let mut req = unlock_request(password);
    // The first byte only carries who is asking (the keyring checks it).
    let sent = s.write_all(&[0]).and_then(|_| s.write_all(&req));
    wipe(&mut req);
    sent.map_err(|e| util::Error(format!("could not reach the keyring: {e}")))?;
    let mut answer = [0u8; 8];
    s.read_exact(&mut answer).map_err(|e| util::Error(format!("the keyring did not answer: {e}")))?;
    if u32::from_be_bytes(answer[..4].try_into().unwrap()) != 8 {
        crate::bail!("the keyring gave an answer this build does not understand");
    }
    Ok(u32::from_be_bytes(answer[4..].try_into().unwrap()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_that_worked_is_the_last_one() {
        assert_eq!(last_password(b"first\0second"), Some(&b"second"[..]));
        assert_eq!(last_password(b"only"), Some(&b"only"[..]));
        assert_eq!(last_password(b"only\0"), Some(&b"only"[..]));
        assert_eq!(last_password(b""), None);
    }

    /// A sign-in's own session keyring does not reach this account's keys;
    /// the key is still read, and the session keyring is left without them.
    #[test]
    fn reads_a_key_from_inside_a_sign_in_session() {
        let name = std::ffi::CString::new(format!("discovery-keyring-test-{}", std::process::id())).unwrap();
        let payload = b"first\0second";
        let serial = unsafe { libc::syscall(libc::SYS_add_key, c"user".as_ptr(), name.as_ptr(), payload.as_ptr(), payload.len(), KEY_SPEC_USER_KEYRING) };
        if serial < 0 {
            eprintln!("skipped: this system does not let the test keep a key in the kernel keyring");
            return;
        }
        // Keyrings are per thread, so the other tests keep theirs.
        let n = name.clone();
        let (hidden, got, after) = std::thread::spawn(move || {
            // What pam_keyinit leaves: a new session keyring without this account's keys.
            unsafe { libc::syscall(libc::SYS_keyctl, KEYCTL_JOIN_SESSION_KEYRING, std::ptr::null::<libc::c_char>()) };
            let hidden = request_user_key(&n).is_none();
            let got = cached_user_key(&n);
            (hidden, got, request_user_key(&n).is_none())
        })
        .join()
        .unwrap();
        unsafe { libc::syscall(libc::SYS_keyctl, KEYCTL_UNLINK, serial, KEY_SPEC_USER_KEYRING) };
        assert!(hidden, "the plain search should not find the key from a new session keyring");
        assert_eq!(got.as_deref(), Some(&payload[..]));
        assert_eq!(last_password(&got.unwrap()), Some(&b"second"[..]));
        assert!(after, "the account's keys must not stay joined to the session keyring");
    }

    #[test]
    fn request_is_what_gnome_keyring_expects() {
        // length, op (unlock = 1), then the password as length + bytes, big-endian.
        assert_eq!(unlock_request(b"pw"), vec![0, 0, 0, 14, 0, 0, 0, 1, 0, 0, 0, 2, b'p', b'w']);
    }

    #[test]
    fn rules_that_open_the_keyring() {
        assert!(pam_opens_keyring("auth include system-local-login\nauth optional pam_gnome_keyring.so  # discovery-keyring\n"));
        assert!(!pam_opens_keyring("auth include system-local-login\n#session optional pam_gnome_keyring.so auto_start\n"));
    }

    #[test]
    fn talks_to_a_keyring() {
        use std::os::unix::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("discovery-keyring-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let sock = dir.join("control");
        let _ = std::fs::remove_file(&sock);
        let l = UnixListener::bind(&sock).unwrap();
        let t = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut got = [0u8; 1 + 14];
            c.read_exact(&mut got).unwrap();
            assert_eq!(&got[..], &[0, 0, 0, 0, 14, 0, 0, 0, 1, 0, 0, 0, 2, b'p', b'w']);
            c.write_all(&[0, 0, 0, 8, 0, 0, 0, RESULT_DENIED as u8]).unwrap();
        });
        assert_eq!(unlock(&sock, b"pw", Duration::from_secs(2)).unwrap(), RESULT_DENIED);
        t.join().unwrap();
        assert!(unlock(&dir.join("none"), b"pw", Duration::from_millis(300)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
