//! Long documents by meaning: "What does a new key cost?" belongs to the
//! passage on lost keys being replaced, though hardly a word is the same.
//! The small search model (the one that finds the person's files) turns each
//! passage into numbers, on the processor and only while a question waits or
//! is being typed. What was read is kept for the next question. Without that
//! model, or without the time, the words alone decide, as before.

use crate::localai_index::{embed, query_numbers, MODEL};
use crate::util::held;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a question waits for a document to be read this way.
const WAIT: Duration = Duration::from_secs(8);
/// Passages at a time: so few that the time is kept to.
const AT_ONCE: usize = 8;
/// About a megabyte of text. Longer ones go by their words.
const MOST: usize = 1_200;
/// Documents and questions kept in mind.
const KEPT: usize = 8;
/// As close as a passage must be to have anything to do with the question.
pub const NEAR: f32 = 0.38;

type Numbers = Vec<f32>;

struct Doc {
    key: u64,
    numbers: Arc<Mutex<Vec<Numbers>>>,
}

static DOCS: Mutex<Vec<Doc>> = Mutex::new(Vec::new());
static ASKS: Mutex<Vec<(u64, Numbers)>> = Mutex::new(Vec::new());
/// Not asked again for a while when the model isn't there.
static MISSING: Mutex<Option<Instant>> = Mutex::new(None);

pub fn key_of(x: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

fn here() -> bool {
    // Ordinary tests never reach for a model that may be on this computer.
    if cfg!(test) && std::env::var_os("DISCOVERY_TEST_MEANING").is_none() {
        return false;
    }
    held(&MISSING).is_none_or(|t| t.elapsed() > Duration::from_secs(600))
}

fn failed(why: &str) {
    if why.contains(MODEL) || why.contains("couldn't be reached") || why.contains("didn't answer") {
        *held(&MISSING) = Some(Instant::now());
    }
}

fn kept(t: &str) -> Arc<Mutex<Vec<Numbers>>> {
    let key = key_of(t);
    let mut all = held(&DOCS);
    if let Some(i) = all.iter().position(|d| d.key == key) {
        let d = all.remove(i);
        let n = d.numbers.clone();
        all.push(d);
        return n;
    }
    let numbers = Arc::new(Mutex::new(Vec::new()));
    if all.len() >= KEPT {
        all.remove(0);
    }
    all.push(Doc { key, numbers: numbers.clone() });
    numbers
}

/// Read on in a document for at most `time`. What is done is kept, so a
/// stopped one goes on from there.
fn read_on(t: &str, passages: &[(usize, usize)], time: Duration, stop: &AtomicBool) -> Arc<Mutex<Vec<Numbers>>> {
    let numbers = kept(t);
    let began = Instant::now();
    // One at a time: a second question waits for the same passages.
    let mut have = held(&numbers);
    while have.len() < passages.len() && began.elapsed() < time && !stop.load(Ordering::Relaxed) {
        let next: Vec<String> = passages[have.len()..].iter().take(AT_ONCE).map(|p| crate::localai_index::doc_words(&t[p.0..p.1])).collect();
        match embed(&next, stop) {
            Ok(n) => have.extend(n),
            Err(why) => {
                failed(&why);
                break;
            }
        }
    }
    drop(have);
    numbers
}

/// Begin on a document that was dropped in, while its question is typed.
pub fn ahead(t: &str, passages: &[(usize, usize)], stop: &AtomicBool) {
    if passages.len() <= MOST && here() {
        read_on(t, passages, Duration::from_secs(120), stop);
    }
}

/// Is there nothing (more) to read in this one?
pub fn has_read(t: &str, passages: usize) -> bool {
    if passages > MOST || !here() {
        return true;
    }
    let numbers = kept(t);
    // Being read right now: not finished then.
    let done = numbers.try_lock().is_ok_and(|n| n.len() >= passages);
    done
}

/// How close each passage is to the question, by where the passage begins.
/// Empty when that can't be told.
pub fn near(t: &str, passages: &[(usize, usize)], ask: &str) -> HashMap<usize, f32> {
    let none = HashMap::new();
    if passages.len() > MOST || ask.trim().is_empty() || !here() {
        return none;
    }
    let stop = AtomicBool::new(false);
    let key = key_of(ask);
    let known = held(&ASKS).iter().find(|a| a.0 == key).map(|a| a.1.clone());
    let q = match known {
        Some(q) => q,
        None => match query_numbers(ask, &stop) {
            Ok(q) => {
                let mut all = held(&ASKS);
                if all.len() >= 4 * KEPT {
                    all.remove(0);
                }
                all.push((key, q.clone()));
                q
            }
            Err(why) => {
                failed(&why);
                return none;
            }
        },
    };
    let numbers = read_on(t, passages, WAIT, &stop);
    let have = held(&numbers);
    passages.iter().zip(have.iter()).map(|(p, n)| (p.0, n.iter().zip(&q).map(|(a, b)| a * b).sum())).collect()
}
