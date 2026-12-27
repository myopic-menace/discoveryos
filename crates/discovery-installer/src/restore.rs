//! Looking for a backup to bring a computer back from (5.151).
//!
//! Runs as root (`--restore <what>`), started by the window, and prints one
//! JSON document. Drives are opened for reading only.
//!
//!   find         backups on plugged-in drives, and locked drives
//!   open UUID    unlock one (password on standard input) and look inside
//!   size         how much a pick (JSON on standard input) comes to
//!   later        the installation leaves the rest of the files for later
//!   close        lock the drive again

use crate::backend::{BACKUP_KEY, BACK_LATER, LOOKING};
use crate::repair::reply;
use discovery_core::bringback::{self, Pick, Source};
use discovery_core::careful::{self, Drives};
use discovery_core::layout::Layout;
use discovery_core::util::{self, Result};
use discovery_core::{backup, bail};
use std::fs;
use std::io::Read as _;
use std::path::Path;

fn system() -> Drives {
    careful::system_drives(&Layout::from_env().esp)
}

fn input() -> Result<String> {
    let mut t = String::new();
    std::io::stdin().take(1 << 20).read_to_string(&mut t)?;
    Ok(t)
}

/// Not while an installation is running: no drive may be opened then.
fn look<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    fs::create_dir_all("/run/discovery")?;
    let _lock = util::Lock::take_wait(Path::new(LOOKING), 10).map_err(|_| util::Error("The drives are being looked at already. Try again.".into()))?;
    f()
}

pub fn main(args: &[String]) -> u8 {
    if !util::is_root() {
        println!("{}", serde_json::json!({ "error": "This needs administrator rights." }));
        return 1;
    }
    match (args.first().map(|s| s.as_str()), args.get(1)) {
        (Some("find"), _) => reply(look(|| Ok(bringback::find(&system())))),
        (Some("open"), Some(id)) => reply(look(|| -> Result<Source> {
            let pw = input()?;
            bringback::unlock(id, pw.trim_end_matches('\n'), Path::new(BACKUP_KEY), &system())
        })),
        (Some("size"), _) => reply(look(|| -> Result<u64> {
            let p: Pick = serde_json::from_str(&input()?)?;
            if !p.valid() {
                bail!("That backup can't be read.");
            }
            bringback::size(&p, &system())
        })),
        (Some("later"), _) => reply(fs::write(BACK_LATER, b"").map(|_| true).map_err(util::Error::from)),
        (Some("close"), _) => reply(look(|| {
            backup::relock();
            let _ = fs::remove_file(BACKUP_KEY);
            Ok(true)
        })),
        _ => 2,
    }
}
