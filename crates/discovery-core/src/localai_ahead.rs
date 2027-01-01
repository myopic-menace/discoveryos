//! A long chat is summed up while its last answer is being read, not when
//! the next question waits for it. On this computer's own models only.
//! What came out is kept here until the next question takes it.

use crate::localai::{Chat, Msg};
use crate::util::held;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

struct Working {
    nr: u64,
    chat: String,
    model: String,
    stop: Arc<AtomicBool>,
}

struct Ready {
    chat: String,
    /// The messages it stands for, exactly as they were.
    upto: usize,
    was: u64,
    notes: String,
}

static WORKING: Mutex<Option<Working>> = Mutex::new(None);
static READY: Mutex<Option<Ready>> = Mutex::new(None);
static NR: AtomicU64 = AtomicU64::new(1);

fn print_of(msgs: &[Msg]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for m in msgs {
        (m.user, &m.text, m.attachments.len()).hash(&mut h);
        // The summary prompt names attached and generated files, so counting
        // attachments alone cannot identify the conversation being summarized.
        for a in &m.attachments {
            (&a.name, &a.path, a.image).hash(&mut h);
        }
        m.files.hash(&mut h);
    }
    h.finish()
}

/// Held while a chat is being summed up; `stop` ends it.
pub(crate) struct Turn {
    nr: u64,
    pub stop: Arc<AtomicBool>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut w = held(&WORKING);
        if w.as_ref().is_some_and(|w| w.nr == self.nr) {
            *w = None;
        }
    }
}

/// Begin on this chat, unless that is already being done. Another chat's is ended.
pub(crate) fn begin(chat: &Chat, model: &str) -> Option<Turn> {
    let mut w = held(&WORKING);
    if let Some(old) = w.as_ref() {
        if old.chat == chat.id && old.model == model {
            return None;
        }
        old.stop.store(true, Ordering::Relaxed);
    }
    let (nr, stop) = (NR.fetch_add(1, Ordering::Relaxed), Arc::new(AtomicBool::new(false)));
    *w = Some(Working { nr, chat: chat.id.clone(), model: model.into(), stop: stop.clone() });
    Some(Turn { nr, stop })
}

pub(crate) fn keep(chat: &Chat, upto: usize, notes: &str) {
    *held(&READY) = Some(Ready { chat: chat.id.clone(), upto, was: print_of(&chat.msgs[..upto]), notes: notes.into() });
}

/// The notes made ahead for this chat and how many messages they stand for.
/// Waits for the ones being made right now: starting over would take longer.
/// Work for another chat or model is ended, this question goes first.
pub(crate) fn ready(chat: &Chat, model: &str, stop: &AtomicBool) -> Option<(String, usize)> {
    if cfg!(test) && !chat.id.starts_with("ahead") {
        return None; // the many other tests running beside these
    }
    loop {
        {
            let w = held(&WORKING);
            let Some(w) = w.as_ref() else { break };
            if w.chat != chat.id || w.model != model {
                w.stop.store(true, Ordering::Relaxed);
                break;
            }
        }
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let r = held(&READY);
    let r = r.as_ref().filter(|r| r.chat == chat.id && r.upto > chat.summary_upto && r.upto < chat.msgs.len())?;
    (print_of(&chat.msgs[..r.upto]) == r.was).then(|| (r.notes.clone(), r.upto))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(id: &str, n: usize) -> Chat {
        Chat { id: id.into(), msgs: (0..n).map(|i| Msg { user: i % 2 == 0, text: format!("line {i}"), ..Default::default() }).collect(), ..Default::default() }
    }

    #[test]
    fn notes_made_ahead_are_only_used_for_the_very_same_words() {
        let _one = held(&ONE_AT_A_TIME);
        let no = AtomicBool::new(false);
        let mut c = chat("ahead-a", 7);
        keep(&c, 4, "notes");
        assert_eq!(ready(&c, "m", &no), Some(("notes".into(), 4)));
        assert_eq!(ready(&chat("ahead-b", 7), "m", &no), None);
        c.summary_upto = 4;
        assert_eq!(ready(&c, "m", &no), None); // it has them already
        c.summary_upto = 0;
        c.msgs[1].text = "changed".into();
        assert_eq!(ready(&c, "m", &no), None);
    }

    #[test]
    fn ahead_notes_are_invalid_when_document_names_or_identity_change() {
        let _one = held(&ONE_AT_A_TIME);
        let no = AtomicBool::new(false);
        let mut c = chat("ahead-files", 7);
        c.msgs[0].attachments.push(crate::localai::Attachment {
            name: "draft.txt".into(), path: "first/draft.txt".into(), image: false,
        });
        c.msgs[1].files.push("out/draft-report.txt".into());
        keep(&c, 4, "old notes");
        assert_eq!(ready(&c, "m", &no), Some(("old notes".into(), 4)));
        let mut changed = c.clone();
        changed.msgs[0].attachments[0].name = "final.txt".into();
        assert_eq!(ready(&changed, "m", &no), None);
        changed = c.clone();
        changed.msgs[0].attachments[0].path = "second/draft.txt".into();
        assert_eq!(ready(&changed, "m", &no), None);
        changed = c.clone();
        changed.msgs[0].attachments[0].image = true;
        assert_eq!(ready(&changed, "m", &no), None);
        changed = c.clone();
        changed.msgs[1].files[0] = "out/final-report.txt".into();
        assert_eq!(ready(&changed, "m", &no), None);
        changed.msgs[1].files.clear();
        assert_eq!(ready(&changed, "m", &no), None);
        // A new file after the summarized prefix does not invalidate it.
        c.msgs[5].files.push("later.txt".into());
        assert_eq!(ready(&c, "m", &no), Some(("old notes".into(), 4)));
    }

    #[test]
    fn a_question_waits_for_its_own_notes_and_ends_others() {
        let _one = held(&ONE_AT_A_TIME);
        let no = AtomicBool::new(false);
        let c = chat("ahead-c", 7);
        let t = begin(&c, "m").unwrap();
        assert!(begin(&c, "m").is_none());
        let (c2, began) = (c.clone(), std::time::Instant::now());
        let w = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            keep(&c2, 4, "notes");
            drop(t);
        });
        assert_eq!(ready(&c, "m", &no), Some(("notes".into(), 4)));
        assert!(began.elapsed().as_millis() >= 200);
        w.join().unwrap();
        // Stop is heard while waiting.
        let t = begin(&c, "m").unwrap();
        assert_eq!(ready(&c, "m", &AtomicBool::new(true)), None);
        // Another chat's question goes first.
        assert_eq!(ready(&chat("ahead-d", 7), "m", &no), None);
        assert!(t.stop.load(Ordering::Relaxed));
    }
}

/// Tests that use the one place this is kept take turns.
#[cfg(test)]
pub(crate) static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
