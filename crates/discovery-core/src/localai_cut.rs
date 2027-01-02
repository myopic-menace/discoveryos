//! A plan that is being carried out, and the computer goes off in the middle.
//!
//! How far it is stands on the drive before each step. At the next start the
//! chat says what was done and what wasn't, what can be told of the step in
//! the middle is looked at, what was done can be undone as usual, and the
//! rest waits for one more OK. An email or a command that was on its way is
//! never sent or run a second time by itself: nobody can know.

use crate::localai_actions::{self as act, Plan, Step};
use crate::localai_undo::{self as undo, Change};
use crate::{localai, localai_mend as mend, util};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// One step as the report shows it: its words, whether it was done, why not.
type Line = (String, bool, String);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Under {
    chat: String,
    plan: Plan,
    /// The steps that are over; the one after them had begun.
    over: Vec<Line>,
    did: Vec<String>,
    changes: Vec<Change>,
}

fn folder(home: &Path) -> PathBuf {
    localai::data_dir(home).join("plans")
}

const ENDING: &str = ".doing";

/// A plan at work. Dropped, its note stays: only `over` takes it away.
pub struct AtWork {
    file: PathBuf,
    now: Under,
    /// Whoever looks for plans that were cut off leaves those at work alone.
    _held: Option<fs::File>,
}

fn hold(home: &Path, how: i32) -> Option<fs::File> {
    use std::os::unix::{fs::OpenOptionsExt, io::AsRawFd};
    fs::create_dir_all(folder(home)).ok()?;
    let f = fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(folder(home).join("at-work.lock")).ok()?;
    // SAFETY: flock on a descriptor this function owns; closing it lets go.
    (unsafe { libc::flock(f.as_raw_fd(), how | libc::LOCK_NB) } == 0).then_some(f)
}

impl AtWork {
    /// Before the plan's own file goes, so one of the two is always there.
    pub fn begin(home: &Path, chat: &str, plan: &Plan) -> AtWork {
        let name: String = chat.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        let w = AtWork { file: folder(home).join(format!("{name}{ENDING}")), now: Under { chat: chat.into(), plan: plan.clone(), ..Default::default() }, _held: hold(home, libc::LOCK_SH) };
        w.write();
        w
    }

    /// The next step begins; all before it is over. On a full drive the plan
    /// goes on without a note.
    pub fn next(&mut self, over: &[Line], did: &[String], changes: &[Change]) {
        if over.is_empty() {
            return;
        }
        (self.now.over, self.now.did, self.now.changes) = (over.to_vec(), did.to_vec(), changes.to_vec());
        self.write();
    }

    fn write(&self) {
        let _ = util::write_atomic(&self.file, &serde_json::to_vec(&self.now).unwrap_or_default(), 0o600);
    }

    pub fn over(self) {
        let _ = fs::remove_file(&self.file);
    }
}

/// Was this step done after all? None: nobody can tell.
fn happened(home: &Path, s: &Step) -> Option<bool> {
    let at = |t: &str| crate::ai::meant(home, t);
    let there = |p: &Path| fs::symlink_metadata(p).is_ok();
    match s.action.as_str() {
        "write_file" => Some(fs::read(at(&s.path)).is_ok_and(|b| b == s.text.as_bytes())),
        "make_folder" => Some(at(&s.path).is_dir()),
        "move" | act::NAME_MOVIE => {
            let (from, to) = (at(&s.path), at(&s.to));
            if there(&from) {
                return Some(false);
            }
            (from.file_name().is_some_and(|n| there(&to.join(n))) || there(&to) && !to.is_dir()).then_some(true)
        }
        _ => None,
    }
}

/// A plan that was cut off, and what its chat says about it now.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub chat: String,
    pub words: String,
    /// The plan with the rest, waiting for an OK.
    pub rest: Option<Plan>,
}

const SIGN: &str = "Done after your OK";

/// Plans the computer went off under, of the chats `mine` says yes to: each
/// is told of in its chat (signed with `sign` added), once.
pub fn cut_off(home: &Path, mine: &dyn Fn(&str) -> bool, sign: &str) -> Vec<Cut> {
    let files: Vec<PathBuf> = fs::read_dir(folder(home)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(ENDING)).collect();
    if files.is_empty() {
        return Vec::new();
    }
    let Some(_alone) = hold(home, libc::LOCK_EX) else { return Vec::new() };
    let mut out = Vec::new();
    for f in files {
        let Some(u) = fs::read(&f).ok().and_then(|b| serde_json::from_slice::<Under>(&b).ok()) else {
            let _ = fs::remove_file(&f);
            continue;
        };
        if !mine(&u.chat) {
            continue;
        }
        // Cut before the first step: the card is still there as it was. Or
        // the chat is gone, and a private one never was kept.
        let begun = act::pending(home, &u.chat).is_none_or(|p| p != u.plan);
        if begun && localai::load_chat(home, &u.chat).is_some() {
            match tell(home, &u, sign) {
                Some(c) => out.push(c),
                // It couldn't be written down (a full drive): next time.
                None => continue,
            }
        }
        let _ = fs::remove_file(&f);
    }
    out
}

fn tell(home: &Path, u: &Under, sign: &str) -> Option<Cut> {
    let mut lines = u.over.clone();
    let mut did = u.did.clone();
    let mut changes = u.changes.clone();
    let mut rest: Vec<Step> = Vec::new();
    if let Some(s) = u.plan.steps.get(u.over.len()) {
        let w = act::words(s);
        match happened(home, s) {
            Some(true) => {
                // Its earlier copy isn't known here, so Undo leaves it alone.
                changes.push(Change::Stays { why: w.clone() });
                did.push(w.clone());
                lines.push((w, true, String::new()));
            }
            Some(false) => rest.push(s.clone()),
            None => lines.push((w, false, "cut off in the middle, so please look whether it was done".into())),
        }
        rest.extend(u.plan.steps.iter().skip(u.over.len() + 1).cloned());
    }
    // "Copy it, then delete the first one": not the second by itself when
    // the first went wrong, or nobody knows.
    let apart = rest.iter().any(|s| s.action == "run_command") && lines.iter().any(|l| !l.1);
    let offer = !rest.is_empty() && !apart;
    let done = lines.iter().filter(|l| l.1).count();
    let mut words = format!("The computer or Local AI went off in the middle of this. Done {done} of {} steps.\n", u.plan.steps.len());
    for (w, ok, why) in &lines {
        words.push_str(&if *ok { format!("\n- \u{2713} {w}") } else { format!("\n- \u{2717} {w}: {why}") });
    }
    if !offer {
        rest.iter().for_each(|s| words.push_str(&format!("\n- \u{2717} {}: not done", act::words(s))));
    }

    let _turn = localai::chat_turn(home);
    let mut chat = localai::load_chat(home, &u.chat)?;
    let by = format!("{SIGN}{sign}");
    let at = util::now_unix();
    // Told already, and only the note of it stayed.
    if !chat.msgs.last().is_some_and(|m| m.by == by && m.text.starts_with("The computer or Local AI went off")) {
        // The card first: words that promise it must never stand alone.
        if offer && act::pending(home, &u.chat).is_none() {
            act::propose(home, &u.chat, &Plan { summary: "The rest of the plan".into(), steps: rest, made: at }).ok()?;
        }
        chat.msgs.push(localai::Msg { user: false, text: words.clone(), by, at, ..Default::default() });
        chat.updated = at;
        localai::save_chat(home, &chat).ok()?;
        undo::note(home, &u.chat, did, changes);
    }
    Some(Cut { chat: u.chat.clone(), words, rest: act::pending(home, &u.chat).filter(|_| offer) })
}

// ------------------------------------------------------ the answer being written

fn answering_file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("answering.json")
}

/// Which chat the window is writing an answer in (None: it is done), so the
/// next start knows where it was cut off.
pub fn answering(home: &Path, chat: Option<&str>) {
    let f = answering_file(home);
    let _ = match chat {
        Some(id) => util::write_atomic(&f, &serde_json::to_vec(&[id]).unwrap_or_default(), 0o600),
        None => fs::remove_file(&f).map_err(Into::into),
    };
}

/// The chat whose answer was cut off when Local AI last ended, asked once.
pub fn left_open(home: &Path) -> Option<localai::Chat> {
    let id = mend::list::<String>(&answering_file(home)).into_iter().next()?;
    answering(home, None);
    localai::load_chat(home, &id).filter(|c| c.msgs.last().is_some_and(|m| m.cut_off))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localai::{Chat, Msg};

    fn home(n: &str) -> PathBuf {
        let h = std::env::temp_dir().join(format!("discovery-cut-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        fs::create_dir_all(h.join("Documents")).unwrap();
        fs::create_dir_all(h.join(".config/discovery")).unwrap();
        crate::ai::Settings { files: true, folders: vec!["Documents".into()], editable: Some(vec!["Documents".into()]), ..Default::default() }.save(&h.join(".config/discovery/ai.json")).unwrap();
        let mut c = Chat::new("", "m", 1);
        c.id = "c1".into();
        c.msgs = vec![Msg::ask("Tidy up"), Msg { text: "Here is the plan.".into(), ..Default::default() }];
        localai::save_chat(&h, &c).unwrap();
        h
    }

    fn step(action: &str, path: &str, to: &str, text: &str) -> Step {
        Step { action: action.into(), path: path.into(), to: to.into(), text: text.into(), ..Default::default() }
    }

    fn plan(h: &Path, steps: Vec<Step>) -> Plan {
        act::propose(h, "c1", &Plan { summary: "Tidy".into(), steps, made: 5 }).unwrap();
        act::pending(h, "c1").unwrap()
    }

    /// Ended for real as the third step begins (the program this test starts
    /// ends itself there): told in the chat, and the rest is offered.
    #[test]
    fn a_plan_cut_off_in_the_middle_is_told_and_the_rest_offered() {
        if let Some(h) = std::env::var_os("DISCOVERY_TEST_CUT_PLAN").map(PathBuf::from) {
            let p = act::pending(&h, "c1").unwrap();
            act::carry_out(&h, "c1", &p);
            return;
        }
        let h = home("plan");
        plan(&h, vec![step("write_file", "Documents/a.txt", "", "one"), step("make_folder", "Documents/new", "", ""), step("write_file", "Documents/CUT", "", "two"), step("write_file", "Documents/b.txt", "", "three")]);
        let s = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "localai_cut::tests::a_plan_cut_off_in_the_middle_is_told_and_the_rest_offered"]).env("DISCOVERY_TEST_CUT_PLAN", &h).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().unwrap();
        assert!(!s.success() && h.join("Documents/a.txt").exists() && !h.join("Documents/b.txt").exists() && act::pending(&h, "c1").is_none());
        // Another chat's isn't ours to tell.
        assert!(cut_off(&h, &|_| false, "").is_empty());
        let got = cut_off(&h, &|_| true, "");
        assert!(got.len() == 1 && got[0].words.contains("Done 2 of 4 steps") && got[0].words.matches('\u{2713}').count() == 2, "{got:?}");
        assert_eq!(act::pending(&h, "c1").unwrap().steps.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["two", "three"]);
        let c = localai::load_chat(&h, "c1").unwrap();
        assert!(c.msgs.len() == 3 && c.msgs[2].text == got[0].words);
        // Once, and what was done can be undone.
        assert!(cut_off(&h, &|_| true, "").is_empty());
        let b = undo::fresh(&h, &c).expect("an undo");
        assert!(undo::undo(&h, &b.id).iter().all(|r| r.1) && !h.join("Documents/a.txt").exists());
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn what_was_on_its_way_isnt_done_twice() {
        let h = home("email");
        let p = plan(&h, vec![step("make_folder", "Documents/x", "", ""), step("send_email", "", "a@b.c", "hi"), step("run_command", "", "", "rm old")]);
        let mut w = AtWork::begin(&h, "c1", &p);
        w.next(&[("Make x".into(), true, String::new())], &[], &[]);
        // Still at work: left alone.
        assert!(cut_off(&h, &|_| true, "").is_empty());
        act::drop_plan(&h, "c1");
        drop(w);
        let got = cut_off(&h, &|_| true, "");
        assert!(got[0].rest.is_none() && act::pending(&h, "c1").is_none() && got[0].words.contains("please look whether") && got[0].words.contains("not done"), "{got:?}");

        // Cut before the first step: the card stands as it was.
        let p = plan(&h, vec![step("make_folder", "Documents/y", "", "")]);
        drop(AtWork::begin(&h, "c1", &p));
        assert!(cut_off(&h, &|_| true, "").is_empty() && act::pending(&h, "c1") == Some(p));
        // A move that went through counts as done.
        fs::write(h.join("Documents/f.txt"), "f").unwrap();
        fs::create_dir(h.join("Documents/to")).unwrap();
        let m = step("move", &h.join("Documents/f.txt").display().to_string(), &h.join("Documents/to").display().to_string(), "");
        assert_eq!(happened(&h, &m), Some(false));
        fs::rename(h.join("Documents/f.txt"), h.join("Documents/to/f.txt")).unwrap();
        assert_eq!(happened(&h, &m), Some(true));
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn the_chat_that_was_being_answered_is_known_once() {
        let h = home("answering");
        let mut c = localai::load_chat(&h, "c1").unwrap();
        answering(&h, Some("c1"));
        assert!(left_open(&h).is_none(), "it was whole");
        c.msgs[1].cut_off = true;
        localai::save_chat(&h, &c).unwrap();
        answering(&h, Some("c1"));
        assert!(left_open(&h).is_some_and(|c| c.id == "c1") && left_open(&h).is_none());
        let _ = fs::remove_dir_all(h);
    }
}
