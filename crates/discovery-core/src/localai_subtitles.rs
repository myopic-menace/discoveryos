//! Subtitles for a movie that has none (localai_movies.rs): found on
//! OpenSubtitles with the person's own free key, or written on this
//! computer from what is said, with the voice add-on.
//!
//! OpenSubtitles hears a fingerprint of the movie file, its title and its
//! year, and only when the person switched it on. What comes back is only
//! ever kept as a subtitle file: it is checked to be one, and no model
//! reads it.

use crate::localai_movies::{self as movies, Movie};
use crate::localai_sound as sound;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;

/// What the key is kept under, with the other keys.
pub const SERVICE: &str = "opensubtitles";
pub const KEY_PAGE: &str = "https://www.opensubtitles.com/consumers";
const API: &str = "https://api.opensubtitles.com/api/v1";

#[derive(Debug, Clone, PartialEq)]
pub struct Trouble {
    pub words: String,
    /// The next movie would get the same answer.
    pub for_all: bool,
}

type Answer<T> = std::result::Result<T, Trouble>;

fn all(words: &str) -> Trouble {
    Trouble { words: words.into(), for_all: true }
}
fn this(words: &str) -> Trouble {
    Trouble { words: words.into(), for_all: false }
}

pub fn has_key(home: &Path) -> bool {
    crate::localai_online::key(home, SERVICE).is_some()
}

/// Keep the key, once the service has taken it.
pub fn connect(home: &Path, key: &str) -> std::result::Result<(), String> {
    let key = key.trim();
    if !crate::localai_online::key_looks_right(key) {
        return Err("That doesn't look like a key. Copy the whole key, with nothing else.".into());
    }
    // A search that costs nothing.
    let v = ask(API, key, "/subtitles?languages=en&query=metropolis&year=1927", None).map_err(|e| e.words)?;
    if !v["data"].is_array() {
        return Err("OpenSubtitles answered in a way that can't be read. Try again later.".into());
    }
    crate::localai_online::save_key(home, SERVICE, key).map_err(|e| format!("The key couldn't be saved: {e}"))
}
pub fn forget(home: &Path) {
    crate::localai_online::forget_key(home, SERVICE);
}

/// Ask the service. The key goes in through curl's input, never on its
/// command line, and never along to another address.
fn ask(api: &str, key: &str, path: &str, body: Option<&Value>) -> Answer<Value> {
    let mut c = Command::new("curl");
    c.args(["-sS", "--compressed", "--max-time", "30", "--max-filesize", "8000000", "--proto", if api == API { "=https" } else { "=http" }, "-A", &format!("DiscoveryOS-LocalAI v{}", env!("CARGO_PKG_VERSION")), "-H", "@-", "-w", "\n%{http_code}"]);
    if let Some(b) = body {
        c.args(["--data-raw", &b.to_string()]);
    }
    let gone = || all("OpenSubtitles couldn't be reached. Is the computer online?");
    let mut child = c.arg(format!("{api}{path}")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| gone())?;
    if let Some(mut i) = child.stdin.take() {
        let _ = i.write_all(format!("Api-Key: {key}\nContent-Type: application/json\nAccept: application/json").as_bytes());
    }
    let o = child.wait_with_output().map_err(|_| gone())?;
    if !o.status.success() {
        return Err(gone());
    }
    let out = String::from_utf8_lossy(&o.stdout);
    let (text, code) = out.rsplit_once('\n').unwrap_or((&out, "0"));
    match code.trim().parse().unwrap_or(0) {
        200..=299 => serde_json::from_str(text).map_err(|_| this("OpenSubtitles answered in a way that can't be read.")),
        401 if path == "/download" => Err(all("The key doesn't allow downloads without signing in. On opensubtitles.com, under API consumers, switch on \u{201c}Allow anonymous downloads\u{201d} for it.")),
        401 | 403 => Err(all("OpenSubtitles didn't accept the key. Check that it was copied whole, or make a new one.")),
        406 => Err(all("Today's free downloads are used up. The rest can be done tomorrow.")),
        429 => Err(all("OpenSubtitles is asking for a pause. Try again in a few minutes.")),
        500.. => Err(all("OpenSubtitles isn't working right now. Try again later.")),
        n => Err(this(&format!("OpenSubtitles answered with an error ({n})."))),
    }
}

/// The fingerprint OpenSubtitles knows a movie file by: its size, with the
/// first and the last 64 KB added up.
pub fn fingerprint(p: &Path) -> std::io::Result<String> {
    const PIECE: u64 = 65536;
    let mut f = File::open(p)?;
    let len = f.metadata()?.len();
    if len < PIECE * 2 {
        return Err(std::io::Error::other("too short"));
    }
    let mut sum = len;
    let mut b = vec![0u8; PIECE as usize];
    for at in [0, len - PIECE] {
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut b)?;
        for c in b.chunks_exact(8) {
            sum = sum.wrapping_add(u64::from_le_bytes(c.try_into().unwrap_or_default()));
        }
    }
    Ok(format!("{sum:016x}"))
}

/// Subtitles that surely belong to this movie, or None.
pub fn find(home: &Path, m: &Movie, lang: &str, stop: &AtomicBool) -> Answer<Option<String>> {
    // Looked at each time: it may be switched on halfway.
    if crate::localai::load_prefs(home).offline {
        return Err(all("Local AI is set to stay offline."));
    }
    let key = crate::localai_online::key(home, SERVICE).ok_or_else(|| all("There is no key for OpenSubtitles yet."))?;
    find_at(API, &key, m, lang, stop)
}

fn find_at(api: &str, key: &str, m: &Movie, lang: &str, stop: &AtomicBool) -> Answer<Option<String>> {
    let sent = if lang == "pt" { "pt-br,pt-pt" } else if lang == "zh" { "zh-cn,zh-tw" } else { lang };
    let mut picks: Vec<(u64, bool)> = Vec::new();
    // In the order of the letters and in small ones, as it wants them: else
    // it sends on to another address, which isn't followed.
    if let Ok(h) = fingerprint(&m.path) {
        picks = fitting(&ask(api, key, &format!("/subtitles?languages={sent}&moviehash={h}"), None)?, m, true);
    }
    // By name it could be made for another cut of the movie: the times are
    // checked against how long the movie is, so that has to be known.
    if let (true, Some(y), true) = (picks.is_empty(), m.name.year, m.sound.seconds > 60.0) {
        let q = crate::localai_tools::pct(&m.name.title.to_lowercase());
        picks = fitting(&ask(api, key, &format!("/subtitles?languages={sent}&query={q}&type=movie&year={y}"), None)?, m, false);
    }
    // Each download counts towards the day's few, so not many tries.
    for (id, exact) in picks.into_iter().take(2) {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(None);
        }
        let v = ask(api, key, "/download", Some(&json!({ "file_id": id, "sub_format": "srt" })))?;
        let link = v["link"].as_str().unwrap_or("");
        let b = if api == API {
            if !link.starts_with("https://") {
                return Err(this("OpenSubtitles gave no download."));
            }
            crate::localai_tools::fetch_public(link, 30, stop).map_err(|e| this(&e))?
        } else {
            Command::new("curl").args(["-sS", link]).output().map(|o| o.stdout).unwrap_or_default()
        };
        let t = as_text(&b, lang);
        if checked(&t, m.sound.seconds, exact) {
            return Ok(Some(t));
        }
    }
    Ok(None)
}

/// The ones that belong to the movie, the best first: (file, made for this very file).
fn fitting(v: &Value, m: &Movie, by_hash: bool) -> Vec<(u64, bool)> {
    let mut out: Vec<(i64, u64)> = Vec::new();
    for s in v["data"].as_array().into_iter().flatten() {
        let a = &s["attributes"];
        let yes = |k: &str| a[k].as_bool().unwrap_or(false);
        let files = a["files"].as_array().map(Vec::as_slice).unwrap_or_default();
        // Two discs' worth doesn't fit one file. Parts in another language only aren't what is missing.
        let (1, Some(id)) = (files.len(), files.first().and_then(|f| f["file_id"].as_u64())) else { continue };
        if yes("foreign_parts_only") || yes("ai_translated") || yes("machine_translated") {
            continue;
        }
        let of = &a["feature_details"];
        let title = ["title", "original_title"].iter().any(|k| of[k].as_str().is_some_and(|t| movies::same_title(t, &m.name.title)));
        let year = of["year"].as_u64().is_some_and(|y| Some(y as u32) == m.name.year);
        if by_hash {
            // Fingerprints are given by people, and some are wrong: where the
            // file's own name is known, it must agree.
            if !yes("moviehash_match") || (m.sure && !title && !year) {
                continue;
            }
        } else if !title || !year {
            continue;
        }
        let score = a["download_count"].as_i64().unwrap_or(0).min(1_000_000) + if yes("from_trusted") { 1_000_000 } else { 0 } - if yes("hearing_impaired") { 500_000 } else { 0 };
        out.push((score, id));
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.0));
    out.into_iter().map(|x| (x.1, by_hash)).collect()
}

/// The text of a subtitle file. Older ones are written in the letters
/// Windows used for that language, and don't say so.
fn as_text(b: &[u8], lang: &str) -> String {
    use crate::localai_letters as letters;
    let mut t = letters::text(b);
    if !letters::wide(b) && std::str::from_utf8(b).is_err() {
        // A few bad spots in a file that is UTF-8 leave far more good letters than bad ones.
        let as_utf8 = String::from_utf8_lossy(b);
        let bad = as_utf8.chars().filter(|c| *c == '\u{fffd}').count();
        let good = as_utf8.chars().filter(|c| !c.is_ascii()).count() - bad;
        if bad >= good {
            let kind = match lang {
                "pl" | "cs" | "hu" | "ro" => "CP1250",
                "ru" | "uk" => "CP1251",
                "el" => "CP1253",
                "tr" => "CP1254",
                "he" => "CP1255",
                "ar" => "CP1256",
                "ja" => "CP932",
                "ko" => "CP949",
                "zh" => "GB18030",
                _ => "CP1252",
            };
            t = letters::decode(b, kind).unwrap_or(t);
        }
    }
    t.replace("\r\n", "\n").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// "01:02:03,450" in seconds.
fn seconds(t: &str) -> Option<f32> {
    let t = t.trim().split(' ').next()?.replace(',', ".");
    let mut p = t.splitn(3, ':');
    Some(p.next()?.parse::<f32>().ok()? * 3600.0 + p.next()?.parse::<f32>().ok()? * 60.0 + p.next()?.parse::<f32>().ok()?)
}

/// Is it a subtitle file, and do its times fit the movie?
fn checked(t: &str, movie: f32, exact: bool) -> bool {
    let ends: Vec<f32> = t.lines().filter_map(|l| l.split_once("-->")).filter_map(|(_, e)| seconds(e)).collect();
    let Some(end) = ends.iter().copied().max_by(f32::total_cmp) else { return false };
    let least = if movie > 1800.0 { 100 } else { 5 };
    ends.len() >= least && (exact || movie > 0.0 && end < movie + 5.0 && end > movie * 0.75)
}

// ---------------------------------------------------------------- by ear

/// Can it write subtitles itself? It needs the voice add-on.
pub fn can_hear(home: &Path) -> bool {
    crate::localai_addons::ready(home, "voice")
}

/// Subtitles written from what is said, as the text of an .srt file.
/// "" when it was stopped. The voice add-on only knows English.
pub fn by_ear(home: &Path, m: &Movie, stop: &AtomicBool, each: &mut dyn FnMut(f32)) -> std::result::Result<String, String> {
    if !can_hear(home) {
        return Err("Writing subtitles needs the voice add-on, in Settings \u{203a} Voice.".into());
    }
    let s = &m.sound.spoken;
    let track = s.iter().position(|l| movies::lang_code(l) == Some("en")).or_else(|| s.iter().position(|l| l.is_empty() || l == "und"));
    let track = match track {
        Some(t) => t,
        None if s.is_empty() => 0,
        None => return Err("The talking in it isn't in English, and Local AI can only write down English.".into()),
    };
    let words = sound::words_in(home, &m.path, track, stop, &mut |p| each(p as f32 / 100.0))?;
    if stop.load(std::sync::atomic::Ordering::Relaxed) {
        return Ok(String::new());
    }
    if words.is_empty() {
        return Err("No talking could be made out in it.".into());
    }
    if !english(&words) {
        return Err("The talking in it doesn't seem to be in English, and Local AI can only write down English.".into());
    }
    Ok(srt(&words))
}

/// A word and when it is said, in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub at: f32,
    pub end: f32,
    pub text: String,
}

/// Another language heard as English comes out without its little words.
fn english(w: &[Said]) -> bool {
    const LITTLE: [&str; 30] = ["the", "a", "to", "you", "i", "and", "it", "of", "is", "that", "in", "what", "we", "me", "this", "my", "for", "your", "have", "do", "not", "no", "on", "was", "be", "with", "are", "he", "she", "don't"];
    let n = w.iter().filter(|x| LITTLE.contains(&x.text.to_lowercase().trim_matches(|c: char| !c.is_alphanumeric()))).count();
    w.len() < 60 || n * 100 / w.len() >= 15
}

/// The most letters on the screen at once (two lines of 42), and the longest time.
const LETTERS: usize = 84;
const LONGEST: f32 = 6.0;

fn srt(words: &[Said]) -> String {
    let mut cues: Vec<Said> = Vec::new();
    let mut open = false;
    for w in words {
        if let Some(c) = cues.last_mut().filter(|_| open) {
            let n = c.text.chars().count();
            let sentence = c.text.ends_with(['.', '?', '!', '\u{2026}']) && n > 12;
            let comma = c.text.ends_with([',', ';', ':']) && n > 45;
            if !sentence && !comma && n + 1 + w.text.chars().count() <= LETTERS && w.end - c.at <= LONGEST && w.at - c.end < 1.2 {
                c.text.push(' ');
                c.text.push_str(&w.text);
                c.end = w.end;
                continue;
            }
        }
        cues.push(w.clone());
        open = true;
    }
    let mut out = String::new();
    for (i, c) in cues.iter().enumerate() {
        // Long enough to read, and gone before the next one comes.
        let mut end = (c.end + 0.5).max(c.at + 1.0 + c.text.chars().count() as f32 / 30.0);
        if let Some(n) = cues.get(i + 1) {
            end = end.min(n.at - 0.05);
        }
        out.push_str(&format!("{}\n{} --> {}\n{}\n\n", i + 1, stamp(c.at), stamp(end.max(c.at + 0.1)), two_lines(&c.text)));
    }
    out
}

fn stamp(s: f32) -> String {
    let ms = (s.max(0.0) as f64 * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// A long line is broken near its middle.
fn two_lines(t: &str) -> String {
    let n = t.chars().count();
    if n <= 42 {
        return t.into();
    }
    let mid = t.char_indices().filter(|(_, c)| *c == ' ').min_by_key(|(i, _)| (t[..*i].chars().count() as i64 - n as i64 / 2).abs());
    match mid {
        Some((i, _)) => format!("{}\n{}", &t[..i], &t[i + 1..]),
        None => t.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    fn said(t: &str, at: f32) -> Vec<Said> {
        t.split(' ').enumerate().map(|(i, w)| Said { at: at + i as f32 * 0.3, end: at + i as f32 * 0.3 + 0.2, text: w.into() }).collect()
    }

    #[test]
    fn words_become_subtitles() {
        let mut w = said("Hello there, my friend. How are you doing on this very long and rather tiring day at the office with all of these people around us?", 1.0);
        w.extend(said("Fine.", 3700.5));
        let t = srt(&w);
        assert!(t.starts_with("1\n00:00:01,000 --> 00:00:02,150\nHello there, my friend.\n\n2\n"), "{t}");
        assert!(t.contains("01:01:40,500 --> "), "{t}");
        let mut last = 0.0;
        for b in t.trim().split("\n\n") {
            let l: Vec<&str> = b.lines().collect();
            assert!(l.len() <= 4 && l[2..].iter().all(|x| x.chars().count() <= 50), "{b}");
            let (a, z) = l[1].split_once(" --> ").unwrap();
            assert!(seconds(a).unwrap() >= last && seconds(z).unwrap() > seconds(a).unwrap(), "{b}");
            last = seconds(z).unwrap();
        }
        assert_eq!(t.split_whitespace().filter(|x| x.chars().any(char::is_alphabetic)).count(), 27);
        assert!(english(&said(&"what do you want of me and the dog ".repeat(10), 0.0)) && !english(&said(&"bonjour monsieur comment allez vous aujourd hui ".repeat(12), 0.0)));
    }

    #[test]
    fn only_what_fits_is_kept() {
        let long = |to: u32| (0..150).map(|i| format!("{}\n{} --> {}\nHi\n\n", i + 1, stamp((i * to / 150) as f32), stamp(((i + 1) * to / 150) as f32))).collect::<String>();
        assert!(checked(&long(6000), 6300.0, false) && checked(&long(6000), 0.0, true));
        assert!(!checked(&long(6000), 5000.0, false) && !checked(&long(3000), 6300.0, false) && !checked("<html>no</html>", 6300.0, true));
        assert_eq!(as_text(b"\xef\xbb\xbfcaf\xc3\xa9\r\n\x1b[0m", "en"), "caf\u{e9}\n[0m");
        // Older files: curly quotes stay, and each language has its own letters.
        assert_eq!(as_text(b"caf\xe9, I don\x92t", "en"), "caf\u{e9}, I don\u{2019}t");
        assert_eq!(as_text(b"\xcf\xf0\xe8\xe2\xe5\xf2", "ru"), "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}");
        assert_eq!(as_text(b"Za\xbf\xf3\xb3\xe6", "pl"), "Za\u{17c}\u{f3}\u{142}\u{107}");
        // Written as "Unicode" by Windows, and UTF-8 with one bad spot.
        assert_eq!(as_text(b"\xff\xfeH\0i\0", "ru"), "Hi");
        assert_eq!(as_text("\u{41f}\u{440}\u{438}".bytes().chain([0xff]).collect::<Vec<_>>().as_slice(), "ru"), "\u{41f}\u{440}\u{438}\u{fffd}");
    }

    #[test]
    fn the_right_one_is_picked() {
        let m = Movie { name: movies::Name { title: "Heat".into(), year: Some(1995), ..Default::default() }, sure: true, ..Default::default() };
        let one = |id: u64, title: &str, year: u32, more: Value| {
            let mut a = json!({ "language": "en", "download_count": 10, "moviehash_match": true, "files": [{ "file_id": id }], "feature_details": { "title": title, "year": year } });
            a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            json!({ "attributes": a })
        };
        let v = json!({ "data": [
            one(1, "Heat", 1995, json!({})), one(2, "Heat", 1995, json!({ "download_count": 900 })), one(3, "Another", 2001, json!({ "download_count": 9999 })),
            one(4, "Heat", 1995, json!({ "machine_translated": true })), one(5, "Heat", 1995, json!({ "foreign_parts_only": true })), one(6, "Heat", 1995, json!({ "moviehash_match": false, "download_count": 5000 })),
            one(7, "Heat", 1986, json!({ "moviehash_match": false })), json!({}), json!({ "attributes": { "files": "?" } })
        ] });
        assert_eq!(fitting(&v, &m, true), [(2, true), (1, true)]);
        assert_eq!(fitting(&v, &m, false).iter().map(|x| x.0).collect::<Vec<_>>(), [6, 2, 1]);
        assert!(fitting(&json!("no"), &m, true).is_empty());
    }

    /// The whole job on a real movie file, with the real voice add-on (0.8 GB
    /// the first time). DISCOVERY_TEST_HOME=folder that is kept,
    /// DISCOVERY_TEST_MOVIE=movie with English talking in it.
    #[test]
    #[ignore]
    fn a_real_movie_gets_subtitles() {
        let h = std::path::PathBuf::from(std::env::var("DISCOVERY_TEST_HOME").unwrap());
        let p = std::path::PathBuf::from(std::env::var("DISCOVERY_TEST_MOVIE").unwrap());
        let no = AtomicBool::new(false);
        if !can_hear(&h) {
            crate::localai_addons::install(&h, &crate::localai_addons::voice(), &no, &mut |_, _| {}).unwrap();
        }
        let mut m = movies::look_at(&p).unwrap();
        m.sound = movies::listen_in(&p);
        println!("{m:#?}");
        let t = std::time::Instant::now();
        let r = movies::tidy_all(&h, &[movies::Todo { to: Some(m.name.stem()), subtitles: true, movie: m }], movies::How { online: false, by_ear: true }, &no, &mut |w, p| println!("{w} {p:.2}"));
        println!("{r:?} in {:?}", t.elapsed());
        assert_eq!((r.renamed, r.subtitles), (1, 1));
        for c in movies::last(&h).unwrap().changes.iter().filter(|c| c.kind == "added") {
            println!("{}", std::fs::read_to_string(&c.to).unwrap());
        }
        assert_eq!(movies::undo(&h, &r.id).unwrap().0, 2);
        assert!(p.exists());
    }

    /// Stands in for the service: answers each request with the next of `say`.
    fn service(say: Vec<(u32, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let me = at.clone();
        let t = std::thread::spawn(move || {
            say.into_iter()
                .map(|(code, body)| {
                    let (mut s, _) = l.accept().unwrap();
                    let mut r = BufReader::new(s.try_clone().unwrap());
                    let (mut head, mut n) = (String::new(), 0);
                    loop {
                        let mut line = String::new();
                        r.read_line(&mut line).unwrap();
                        if let Some(x) = line.to_lowercase().strip_prefix("content-length:") {
                            n = x.trim().parse().unwrap();
                        }
                        if line.trim().is_empty() {
                            break;
                        }
                        head.push_str(&line);
                    }
                    let mut b = vec![0; n];
                    r.read_exact(&mut b).unwrap();
                    let body = body.replace("HERE", &me);
                    write!(s, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                    head + &String::from_utf8_lossy(&b)
                })
                .collect()
        });
        (at, t)
    }

    #[test]
    fn asking_the_service() {
        let d = std::env::temp_dir().join(format!("discovery-subs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("Heat (1995).mkv");
        std::fs::write(&p, vec![1u8; 200_000]).unwrap();
        // 200000 and 16384 times 0x0101010101010101, going round.
        assert_eq!(fingerprint(&p).unwrap(), format!("{:016x}", 200_000u64.wrapping_add(0x0101_0101_0101_0101u64.wrapping_mul(16384))));
        let m = Movie { path: p, name: movies::Name { title: "Heat".into(), year: Some(1995), ..Default::default() }, sure: true, sound: movies::Sound { seconds: 100.0, ..Default::default() }, ..Default::default() };
        let srt_text: String = (0..9).map(|i| format!("{}\n{} --> {}\nHi\n\n", i + 1, stamp(i as f32 * 10.0), stamp(i as f32 * 10.0 + 5.0))).collect();
        let hit = json!({ "data": [{ "attributes": { "files": [{ "file_id": 7 }], "feature_details": { "title": "Heat", "year": 1995 } } }] }).to_string();
        let no = AtomicBool::new(false);
        let (at, t) = service(vec![(200, r#"{"data":[]}"#.into()), (200, hit), (200, r#"{"link":"HERE/file.srt"}"#.into()), (200, srt_text.clone())]);
        assert_eq!(find_at(&at, "secret-key", &m, "en", &no).unwrap(), Some(srt_text));
        let asked = t.join().unwrap();
        assert!(asked[0].starts_with("GET /subtitles?languages=en&moviehash=") && asked[0].contains("Api-Key: secret-key"), "{asked:?}");
        assert!(asked[1].starts_with("GET /subtitles?languages=en&query=heat&type=movie&year=1995 "), "{asked:?}");
        assert!(asked[2].starts_with("POST /download") && asked[2].contains(r#""file_id":7"#), "{asked:?}");
        // The key never goes along to where the file is.
        assert!(!asked[3].contains("secret-key"));
        for (code, words) in [(406, "used up"), (401, "didn't accept"), (429, "pause"), (503, "isn't working")] {
            let (at, t) = service(vec![(code, "{}".into())]);
            let e = find_at(&at, "k", &m, "en", &no).unwrap_err();
            assert!(e.for_all && e.words.contains(words), "{e:?}");
            t.join().unwrap();
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
