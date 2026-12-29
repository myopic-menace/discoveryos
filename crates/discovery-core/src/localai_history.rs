//! Rebuildable history cache. Never save a query or pass it on the command line.
//! As in library.rs use the system Python SQLite module, with a JSON fallback.
use super::*;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

const MIN_CHATS: usize = 128;

fn path(home: &Path) -> PathBuf {
    home.join(".cache/discovery/local-ai-history-v1/chats.sqlite3")
}

pub(super) fn invalidate(home: &Path) {
    let _ = fs::remove_file(path(home));
}

pub(super) fn sidebar(home: &Path) -> Option<Vec<ChatInfo>> {
    if !path(home).exists() {
        if fs::read_dir(chats_dir(home)).ok()?.take(MIN_CHATS).count() >= MIN_CHATS {
            // Never hold the first window open for a full index build.
            let home = home.to_owned();
            std::thread::spawn(move || { let _ = lookup(&home, "", &AtomicBool::new(false)); });
        }
        return None;
    }
    lookup(home, "", &AtomicBool::new(false))
}

pub(super) fn candidates(home: &Path, words: &[String], count: usize, cancel: &AtomicBool)
    -> Option<std::collections::HashSet<String>>
{
    if count < MIN_CHATS || !path(home).exists() { return None; }
    // A single required substring narrows the search. Rust still checks every
    // word, the original order, and the limit against the authoritative JSON.
    let term = words.iter().filter(|s| s.is_ascii() && (3..=128).contains(&s.len()) && !s.contains('\0')).max_by_key(|s| s.len())?;
    Some(lookup(home, term, cancel)?.into_iter().map(|c| c.id).collect())
}

fn lookup(home: &Path, term: &str, cancel: &AtomicBool) -> Option<Vec<ChatInfo>> {
    if cancel.load(Ordering::Relaxed) { return None; }
    let db = path(home);
    let dir = db.parent()?;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).ok()?;
    let meta = dir.symlink_metadata().ok()?;
    if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 { return None; }
    if let Ok(meta) = db.symlink_metadata() {
        if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 { return None; }
    }
    let mut child = Command::new("/usr/bin/python3")
        .args(["-I", "-c", include_str!("localai_history.py")])
        .arg(chats_dir(home)).arg(db)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let input = child.stdin.take()?;
    if serde_json::to_writer(input, term).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let mut output = child.stdout.take()?;
    std::thread::scope(|scope| {
        let reader = scope.spawn(move || {
            let mut bytes = Vec::new();
            output.read_to_end(&mut bytes).ok()?;
            serde_json::from_slice::<Vec<ChatInfo>>(&bytes).ok()
        });
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            match child.try_wait().ok()? {
                Some(status) if status.success() => return reader.join().ok()?,
                Some(_) => return None,
                None => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        }
    })
}

#[test]
fn history_cache_tracks_edits_and_deletes() {
    let home = std::env::temp_dir().join(new_id("history-cache-"));
    let stop = AtomicBool::new(false);
    let mut c = Chat::new("", "test", 1);
    c.title = "Example".into();
    c.msgs.push(Msg::ask("a Lighthouse Café"));
    c.msgs[0].files.push("reports/forecast.pdf".into());
    save_chat(&home, &c).unwrap();
    let Some(found) = lookup(&home, "house", &stop) else {
        // Hosts without FTS5 must retain ordinary JSON search.
        assert_eq!(search(&home, "house").len(), 1);
        let _ = fs::remove_dir_all(home);
        return;
    };
    assert_eq!(found.len(), 1);
    assert_eq!(lookup(&home, "cafe", &stop).unwrap().len(), 1);
    assert_eq!(lookup(&home, "forecast", &stop).unwrap().len(), 1);
    assert_eq!(fs::metadata(path(&home)).unwrap().permissions().mode() & 0o777, 0o600);
    c.msgs[0].text = "a new phrase".into();
    save_chat(&home, &c).unwrap();
    assert!(lookup(&home, "house", &stop).unwrap().is_empty());
    assert_eq!(lookup(&home, "phra", &stop).unwrap().len(), 1);
    assert!(lookup(&home, "", &AtomicBool::new(true)).is_none());
    delete_chat(&home, &c.id);
    assert!(!path(&home).exists());
    assert!(list_chats(&home).is_empty());
    let _ = fs::remove_dir_all(home);
}
