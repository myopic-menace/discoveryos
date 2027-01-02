//! Local AI's small saved lists, read with care (5.161).
//!
//! A list with one broken entry (a drive going bad, a file edited by hand, a
//! program from another version) used to be read as an empty one, and the
//! next change wrote that empty list over everything that was still good.
//! Here every entry that can be read is kept, and the damaged file stays
//! beside the list as NAME.damaged, so nothing is thrown away for good.

use crate::util;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn damaged_name(path: &Path) -> PathBuf {
    let mut n = path.file_name().unwrap_or_default().to_os_string();
    n.push(".damaged");
    path.with_file_name(n)
}

/// Keep a copy of a damaged file. Reading it again later doesn't write it again.
fn set_aside(path: &Path, bytes: &[u8]) {
    let to = damaged_name(path);
    if fs::read(&to).ok().as_deref() != Some(bytes) {
        let _ = util::write_atomic(&to, bytes, 0o600);
    }
}

/// The person removed something from this list: it isn't kept in the copy either.
pub fn drop_copy(path: &Path) {
    let _ = fs::remove_file(damaged_name(path));
}

/// None when there is no such file.
fn bytes_of(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The value `text` begins with, and what comes after it.
fn value_at(text: &str) -> Option<(Value, &str)> {
    let mut s = serde_json::Deserializer::from_str(text).into_iter::<Value>();
    let v = s.next()?.ok()?;
    Some((v, text.get(s.byte_offset()..)?))
}

/// What can still be read of a list. `next` is how the lines of its entries
/// begin, to find the one after a broken one.
fn entries(text: &str, next: Option<&str>) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(mut rest) = text.find('[').map(|i| &text[i + 1..]) else { return out };
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        if rest.is_empty() || rest.starts_with(']') {
            return out;
        }
        match value_at(rest) {
            Some((v, after)) => {
                out.push(v);
                rest = after;
            }
            None => match next.and_then(|n| rest.find(n)) {
                Some(i) => rest = &rest[i..],
                None => return out,
            },
        }
    }
}

/// What can still be read of an object whose text is broken somewhere.
fn fields(text: &str) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(mut rest) = text.find('{').map(|i| &text[i + 1..]) else { return out };
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        if rest.is_empty() || rest.starts_with('}') {
            return out;
        }
        let one = (|| {
            let (Value::String(k), after) = value_at(rest)? else { return None };
            let after = after.trim_start().strip_prefix(':')?.trim_start();
            Some(match value_at(after) {
                Some((v, after)) => (k, v, after),
                // Cut off inside a list: what came before the cut is still good.
                None if after.starts_with('[') => {
                    // As far as the next field of the object, whose lines are set in less.
                    let end = ["\n  ]", "\n  \""].iter().filter_map(|e| after.find(e)).min().unwrap_or(after.len());
                    (k, Value::Array(entries(&after[..end], Some("\n    {"))), after)
                }
                None => return None,
            })
        })();
        let from = match one {
            Some((k, v, after)) => {
                let whole = after.trim_start().starts_with([',', '}']);
                out.insert(k, v);
                if whole {
                    rest = after;
                    continue;
                }
                after
            }
            None => rest,
        };
        // The next line that begins a field of the object itself.
        match from.find("\n  \"") {
            Some(i) => rest = &from[i..],
            None => return out,
        }
    }
}

/// A saved list: empty when there is none yet, every entry that can be read
/// when it is damaged, an error only when the file can't be read at all.
pub fn read_list<T: DeserializeOwned>(path: &Path) -> io::Result<Vec<T>> {
    let Some(b) = bytes_of(path)? else { return Ok(Vec::new()) };
    if let Ok(v) = serde_json::from_slice(&b) {
        return Ok(v);
    }
    set_aside(path, &b);
    let text = String::from_utf8_lossy(&b);
    Ok(entries(&text, Some("\n  {")).into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

/// The same for looking only, where a file that can't be read shows nothing.
pub fn list<T: DeserializeOwned>(path: &Path) -> Vec<T> {
    read_list(path).unwrap_or_default()
}

/// Something saved as an object whose fields may all be left out. With it, the
/// fields that were read: None when nothing was wrong with the file.
pub fn read_object<T: DeserializeOwned + Default>(path: &Path) -> io::Result<(T, Option<Vec<String>>)> {
    let Some(b) = bytes_of(path)? else { return Ok((T::default(), None)) };
    let r = object_in(&b);
    if r.1.is_some() {
        set_aside(path, &b);
    }
    Ok(r)
}

/// The same from what was read already, writing nothing.
pub fn object_in<T: DeserializeOwned + Default>(b: &[u8]) -> (T, Option<Vec<String>>) {
    if let Ok(v) = serde_json::from_slice(b) {
        return (v, None);
    }
    let fits = |m: &Map<String, Value>| T::deserialize(Value::Object(m.clone())).is_ok();
    let mut good = Map::new();
    for (k, v) in fields(&String::from_utf8_lossy(b)) {
        good.insert(k.clone(), v.clone());
        if fits(&good) {
            continue;
        }
        good.remove(&k);
        // One bad entry doesn't take the rest of its list with it.
        if let Value::Array(all) = v {
            let kept: Vec<Value> = all.into_iter().filter(|x| fits(&Map::from_iter([(k.clone(), Value::Array(vec![x.clone()]))]))).collect();
            good.insert(k.clone(), Value::Array(kept));
            if !fits(&good) {
                good.remove(&k);
            }
        }
    }
    let names = good.keys().cloned().collect();
    (T::deserialize(Value::Object(good)).unwrap_or_default(), Some(names))
}

pub fn object<T: DeserializeOwned + Default>(path: &Path) -> T {
    read_object(path).map(|x| x.0).unwrap_or_default()
}

/// Changing a list is reading it, then writing it whole: the window, the
/// phone's service and the jobs' runner are programs of their own, so each
/// waits here for its turn. Letting go of the file ends it.
pub fn turn(lock: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    if let Some(d) = lock.parent() {
        fs::create_dir_all(d)?;
    }
    let f = fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(lock)?;
    // SAFETY: flock on a descriptor this function owns; closing it lets go.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{localai, localai_extras as extras, localai_schedule as schedule, localai_today as today};

    fn home(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-mend-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(localai::data_dir(&d)).unwrap();
        d
    }
    fn put(h: &Path, name: &str, b: impl AsRef<[u8]>) {
        fs::write(localai::data_dir(h).join(name), b).unwrap();
    }
    fn aside(h: &Path, name: &str) -> bool {
        localai::data_dir(h).join(format!("{name}.damaged")).exists()
    }

    #[test]
    fn a_damaged_list_keeps_every_entry_that_can_be_read() {
        // A bad byte, a broken entry in the middle, a file cut off, rubbish.
        let h = home("list");
        for (text, left) in [
            (&b"[\n  {\n    \"text\": \"one \xff\"\n  },\n  {\n    \"text\": \"two\"\n  }\n]"[..], 2),
            (b"[\n  {\n    \"text\": \"one\"\n  },\n  {\n    \"te\0\0\"\n  },\n  {\n    \"text\": \"three\"\n  }\n]", 2),
            (b"[\n  {\n    \"text\": \"one\"\n  },\n  {\n    \"text\": \"tw", 1),
            (b"[{\"text\":\"one\"},{\"text\":7},{\"text\":\"three\"}]", 2),
            (b"\0\0\0\0", 0),
        ] {
            put(&h, "memory.json", text);
            assert_eq!(localai::memory(&h).len(), left, "{}", String::from_utf8_lossy(text));
            // The next change adds to them, and the damaged file stays.
            localai::remember(&h, "a new note").unwrap();
            let now = localai::memory(&h);
            assert_eq!(now.len(), left + 1);
            assert!(left == 0 || now[0].text.starts_with("one"));
            assert_eq!(fs::read(localai::data_dir(&h).join("memory.json.damaged")).unwrap(), text);
        }
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn damaged_settings_keep_what_can_be_read_and_never_shorten_how_long_chats_stay() {
        let h = home("prefs");
        let mine = localai::Prefs { about: "Likes tea".into(), keep_days: 0, offline: true, brief_day: "2026-12-30".into(), ..Default::default() };
        localai::save_prefs(&h, &mine).unwrap();
        let f = localai::data_dir(&h).join("prefs.json");
        let good = fs::read_to_string(&f).unwrap();
        // One bad byte in a text.
        let mut b = good.clone().into_bytes();
        let at = good.find("Likes tea").unwrap();
        b[at] = 0xff;
        fs::write(&f, &b).unwrap();
        let p = localai::load_prefs(&h);
        assert!(p.keep_days == 0 && p.offline && p.about.ends_with("ikes tea"));
        assert!(aside(&h, "prefs.json"));
        // One field of a kind this version doesn't know.
        fs::write(&f, good.replace("\"keep_days\": 0", "\"keep_days\": \"x\"")).unwrap();
        let p = localai::load_prefs(&h);
        assert!(p.keep_days == 0 && p.offline && p.about == "Likes tea", "{p:?}");
        // Cut off after the first lines: what isn't known is the careful choice,
        // and saving it again doesn't turn it into the ordinary one.
        fs::write(&f, &good[..good.find("\"keep_days\"").unwrap()]).unwrap();
        assert!(localai::prefs_damaged(&h));
        let p = localai::load_prefs(&h);
        assert!(p.keep_days == 0 && p.offline && p.about == "Likes tea");
        localai::save_prefs(&h, &p).unwrap();
        assert!(!localai::prefs_damaged(&h));
        assert_eq!(localai::load_prefs(&h), p);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn jobs_schedules_timers_and_today_go_on_after_damage() {
        let h = home("rest");
        extras::change_jobs(&h, |js| {
            for t in ["first", "second"] {
                js.push(extras::Job { id: t.into(), task: t.into(), made: util::now_unix(), ..Default::default() });
            }
        })
        .unwrap();
        let f = localai::data_dir(&h).join("jobs.json");
        let t = fs::read_to_string(&f).unwrap().replacen("\"first\"", "3", 1);
        fs::write(&f, t).unwrap();
        extras::change_jobs(&h, |js| js.push(extras::Job { id: "third".into(), made: util::now_unix(), ..Default::default() })).unwrap();
        assert_eq!(extras::jobs(&h).iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), ["second", "third"]);

        // A list that couldn't be read refused every new job for ever.
        let when = || schedule::When { days: vec![0, 1, 2, 3, 4, 5, 6], time: 600, ..Default::default() };
        schedule::save(&h, "", "News", "news", when(), "").unwrap();
        let f = localai::data_dir(&h).join("schedules.json");
        let mut b = fs::read(&f).unwrap();
        b.truncate(b.len() - 3);
        fs::write(&f, &b).unwrap();
        schedule::save(&h, "", "Weather", "weather", when(), "").unwrap();
        assert!(schedule::all(&h).iter().any(|s| s.title == "Weather"));
        assert!(aside(&h, "schedules.json"));

        extras::set_timer(&h, 600, "eggs", false).unwrap();
        let f = localai::data_dir(&h).join("timers.json");
        let mut b = fs::read(&f).unwrap();
        b.pop();
        fs::write(&f, &b).unwrap();
        extras::set_timer(&h, 600, "tea", false).unwrap();
        assert_eq!(extras::timers(&h).len(), 2);

        today::add_todo(&h, "call the bank").unwrap();
        today::add_todo(&h, "buy milk").unwrap();
        let f = localai::data_dir(&h).join("today.json");
        let t = fs::read_to_string(&f).unwrap().replacen("\"call the bank\"", "null", 1);
        fs::write(&f, t).unwrap();
        today::add_todo(&h, "water the plants").unwrap();
        assert_eq!(today::load(&h).items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["buy milk", "water the plants"]);

        let mut all = localai::AllUnsent::new();
        all.insert("a".into(), localai::Unsent { chat: "a".into(), text: "half a letter".into(), files: Vec::new() });
        localai::save_unsent(&h, &all).unwrap();
        let f = localai::data_dir(&h).join("unsent.json");
        let mut b = fs::read(&f).unwrap();
        b.pop();
        fs::write(&f, &b).unwrap();
        assert_eq!(localai::load_unsent(&h), all);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn notes_and_timers_from_several_programs_at_once_all_stay() {
        let h = home("together");
        let all: Vec<_> = (0..8)
            .map(|n| {
                let h = h.clone();
                std::thread::spawn(move || {
                    for i in 0..5 {
                        localai::remember(&h, &format!("note {n} {i}")).unwrap();
                        extras::set_timer(&h, 600, &format!("timer {n} {i}"), false).unwrap();
                    }
                })
            })
            .collect();
        all.into_iter().for_each(|t| t.join().unwrap());
        assert_eq!(localai::memory(&h).len(), 40);
        assert_eq!(extras::timers(&h).len(), 40);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn a_timer_that_ran_out_unseen_is_still_told_after_another_is_set() {
        let h = home("untold");
        let t = extras::Timer { id: "t1".into(), label: "bread".into(), ends: util::now_unix() - 3600, rang: Some(false), ..Default::default() };
        put(&h, "timers.json", serde_json::to_vec(&[t]).unwrap());
        extras::set_timer(&h, 600, "tea", false).unwrap();
        assert!(fs::read_to_string(localai::data_dir(&h).join("timers.json")).unwrap().contains("bread"));
        assert_eq!(extras::timers(&h).len(), 1);
        let _ = fs::remove_dir_all(&h);
    }
}
