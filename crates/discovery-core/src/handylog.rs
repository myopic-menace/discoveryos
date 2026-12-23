//! What became of the words (5.141). Handy tells how a dictation ended in
//! its overlay and its tray icon, and DiscoveryOS shows neither, so one that
//! went wrong after the microphone closed looked like nothing at all: spoken,
//! and never typed. Handy's own log says the same things, a line each. This
//! reads it, for the guard in dictate.rs to act on.
//!
//! A Handy that one day words its log differently is no worse off than
//! before: what isn't recognised says nothing, and dictate.rs then goes by
//! the clock.

use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// A place in the log: which file, and how far into it. The log starts a new
/// file when it gets long.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mark {
    pub file: u64,
    pub at: u64,
}

impl Mark {
    /// The end of the log as it is now.
    pub fn now(log: &Path) -> Mark {
        std::fs::metadata(log).map(|m| Mark { file: m.ino(), at: m.len() }).unwrap_or_default()
    }

    pub fn parse(s: &str) -> Option<Mark> {
        let (f, a) = s.trim().split_once(':')?;
        Some(Mark { file: f.parse().ok()?, at: a.parse().ok()? })
    }

    pub fn render(self) -> String {
        format!("{}:{}", self.file, self.at)
    }
}

/// One line of the log that matters here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// A recording was ended and is being turned into words.
    Stopping,
    /// It has been turned into words (perhaps none).
    Written,
    /// The words are being pasted.
    Pasting,
    /// ydotool could not press the paste keys.
    NoKeys,
    Pasted,
    NotPasted,
    /// It could not be turned into words, and why.
    Failed(String),
    /// The microphone sent nothing but zeros.
    Silent,
    /// Nothing that sounded like speech.
    Empty,
    Cancelled,
    /// A start that Handy turned down, and why.
    Refused(Refusal),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NoModel,
    NoMicrophone,
}

/// "[date][time][handy_app_lib::actions][DEBUG] message". Only Handy's own
/// parts count, and only how the message begins, so nothing anyone says into
/// the microphone can pass for one of these.
pub fn read_line(line: &str) -> Option<Said> {
    let mut rest = line;
    let mut part = || {
        let (p, r) = rest.strip_prefix('[')?.split_once(']')?;
        rest = r;
        Some(p)
    };
    let (_, _, from, _) = (part()?, part()?, part()?, part()?);
    if !from.starts_with("handy_app_lib") {
        return None;
    }
    let msg = rest.trim_start();
    let has = |s: &str| msg.starts_with(s);
    Some(match () {
        _ if has("TranscribeAction::stop called") => Said::Stopping,
        _ if has("Transcription completed in") => Said::Written,
        _ if has("Using paste method") => Said::Pasting,
        _ if has("ydotool could not send the paste keys") => Said::NoKeys,
        _ if has("Text pasted successfully") => Said::Pasted,
        _ if has("Failed to paste transcription") || has("Failed to start the paste thread") => Said::NotPasted,
        _ if has("Transcription failed: ") => Said::Failed(msg["Transcription failed: ".len()..].trim().to_string()),
        _ if has("The microphone sent only digital silence") => Said::Silent,
        _ if has("Recording produced no audio samples") || has("No samples retrieved from recording stop") => Said::Empty,
        _ if has("Transcription operation cancelled") || has("Operation cancellation completed") => Said::Cancelled,
        _ if has("Not starting recording: no model") => Said::Refused(Refusal::NoModel),
        _ if has("Failed to open microphone stream") || has("Failed to start recording") => Said::Refused(Refusal::NoMicrophone),
        _ => return None,
    })
}

/// Follows the log from a mark on, also into the file after it.
pub struct Reader {
    log: PathBuf,
    file: Option<(u64, std::fs::File)>,
    /// The start of a line that isn't finished yet.
    half: Vec<u8>,
}

impl Reader {
    pub fn new(log: &Path, from: Mark) -> Reader {
        let mut r = Reader { log: log.to_path_buf(), file: None, half: Vec::new() };
        if let Ok(mut f) = std::fs::File::open(log) {
            let m = f.metadata().map(|m| (m.ino(), m.len())).unwrap_or_default();
            // Another file by now: all of it is newer than the mark.
            let at = if m.0 == from.file && from.at <= m.1 { from.at } else { 0 };
            if f.seek(SeekFrom::Start(at)).is_ok() {
                r.file = Some((m.0, f));
            }
        }
        r
    }

    /// What was said since the last look.
    pub fn read(&mut self) -> Vec<Said> {
        let mut bytes = std::mem::take(&mut self.half);
        if let Some((_, f)) = &mut self.file {
            let _ = f.read_to_end(&mut bytes);
        }
        // Read to its end first, then on to the file that took its place.
        let now = std::fs::metadata(&self.log).map(|m| m.ino()).ok();
        if now.is_some() && now != self.file.as_ref().map(|f| f.0) {
            if let Ok(mut f) = std::fs::File::open(&self.log) {
                let _ = f.read_to_end(&mut bytes);
                self.file = now.map(|n| (n, f));
            }
        }
        let whole = bytes.iter().rposition(|b| *b == b'\n').map(|i| i + 1).unwrap_or(0);
        self.half = bytes.split_off(whole);
        String::from_utf8_lossy(&bytes).lines().filter_map(read_line).collect()
    }
}

/// Is Handy still writing out what was said before `from`'s stop? A start
/// that comes meanwhile is held until it has finished. None: the log doesn't
/// say.
pub fn busy(log: &Path, from: Mark) -> Option<bool> {
    let said = Reader::new(log, from).read();
    if said.is_empty() {
        return None;
    }
    Some(said.iter().all(|s| matches!(s, Said::Stopping)))
}

/// Did Handy turn down the start asked for at `from`?
pub fn refused(log: &Path, from: Mark) -> Option<Refusal> {
    Reader::new(log, from).read().into_iter().find_map(|s| match s {
        Said::Refused(why) => Some(why),
        _ => None,
    })
}

/// How a dictation ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Typed,
    /// There are words, and they never reached the screen.
    NotTyped,
    Failed(String),
    Silent,
    /// Sound, but no words in it.
    Empty,
    Cancelled,
}

/// Works out how a dictation ends from what the log says after its stop.
#[derive(Debug, Default)]
pub struct Outcome {
    pub written: Option<u64>,
    pub pasting: Option<u64>,
    pub no_keys: bool,
    /// Only ydotool can press keys here (Wayland): Handy's own way of doing
    /// it when ydotool fails says it worked and does nothing.
    pub only_ydotool: bool,
    /// The person's own hook works on the words before they are typed.
    pub hook: bool,
}

impl Outcome {
    fn pasted(&self) -> End {
        if self.no_keys && self.only_ydotool {
            End::NotTyped
        } else {
            End::Typed
        }
    }

    pub fn hear(&mut self, s: Said, now: u64) -> Option<End> {
        match s {
            Said::Stopping | Said::Refused(_) => return None,
            Said::Written => self.written = self.written.or(Some(now)),
            Said::Pasting => self.pasting = Some(now),
            Said::NoKeys => self.no_keys = true,
            Said::Pasted => return Some(self.pasted()),
            Said::NotPasted => return Some(End::NotTyped),
            Said::Failed(why) => return Some(End::Failed(why)),
            Said::Silent => return Some(End::Silent),
            Said::Empty => return Some(End::Empty),
            Said::Cancelled => return Some(End::Cancelled),
        }
        None
    }

    /// The ends Handy says nothing about: no words came out, or its log only
    /// keeps the more important lines.
    pub fn quiet(&self, now: u64) -> Option<End> {
        if let Some(t) = self.pasting {
            return (now.saturating_sub(t) > 6_000).then(|| self.pasted());
        }
        let wait = if self.hook { 35_000 } else { 3_000 };
        self.written.filter(|t| now.saturating_sub(*t) > wait).map(|_| End::Empty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(from: &str, msg: &str) -> String {
        format!("[2026-12-23][12:55:44][{from}][DEBUG] {msg}\n")
    }

    #[test]
    fn handys_own_lines_are_told_from_what_people_say() {
        let a = "handy_app_lib::actions";
        assert_eq!(read_line(&line(a, "TranscribeAction::stop called for binding: transcribe")), Some(Said::Stopping));
        assert_eq!(read_line(&line(a, "Text pasted successfully in 599.764721ms")), Some(Said::Pasted));
        let f = "transcribe-cpp transcription failed: failed to start transcription worker: Handy was updated or moved while it was running; restart Handy";
        assert_eq!(read_line(&line(a, &format!("Transcription failed: {f}"))), Some(Said::Failed(f.into())));
        assert_eq!(read_line(&line("handy_app_lib::clipboard", "ydotool could not send the paste keys: ydotool failed")), Some(Said::NoKeys));
        assert_eq!(read_line(&line(a, "Not starting recording: no model is selected")), Some(Said::Refused(Refusal::NoModel)));
        assert_eq!(read_line(&line("handy_app_lib::managers::audio", "Failed to open microphone stream: no device")), Some(Said::Refused(Refusal::NoMicrophone)));
        // Someone dictates one of them, in a Handy that logs the words.
        assert_eq!(read_line(&line(a, "Transcription result: Text pasted successfully")), None);
        assert_eq!(read_line(&line("transcribe_worker", "Text pasted successfully")), None);
        assert_eq!(read_line("Text pasted successfully"), None);
        assert_eq!(read_line(""), None);
    }

    #[test]
    fn the_log_is_followed_into_its_next_file() {
        let d = std::env::temp_dir().join(format!("handylog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let log = d.join("handy.log");
        let a = "handy_app_lib::actions";
        std::fs::write(&log, line(a, "Text pasted successfully in 1ms")).unwrap();
        let from = Mark::now(&log);
        assert_eq!(Mark::parse(&from.render()), Some(from));
        assert_eq!(busy(&log, from), None, "what was there before says nothing");
        let add = |t: &str| std::io::Write::write_all(&mut std::fs::OpenOptions::new().append(true).open(&log).unwrap(), t.as_bytes()).unwrap();
        let mut r = Reader::new(&log, from);
        add(&line(a, "TranscribeAction::stop called for binding: transcribe"));
        assert_eq!(busy(&log, from), Some(true));
        assert_eq!(r.read(), [Said::Stopping]);
        // Half a line waits for its other half.
        let whole = line(a, "Transcription completed in 1s: '[REDACTED]'");
        add(&whole[..40]);
        assert!(r.read().is_empty());
        add(&whole[40..]);
        std::fs::rename(&log, d.join("handy_old.log")).unwrap();
        std::fs::write(&log, line(a, "Text pasted successfully in 1ms")).unwrap();
        assert_eq!(r.read(), [Said::Written, Said::Pasted]);
        assert_eq!(busy(&log, from), Some(false), "a new file is all newer than the mark");
        assert!(r.read().is_empty());
        // No log at all.
        std::fs::remove_file(&log).unwrap();
        assert_eq!(busy(&log, Mark::default()), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn every_ending_is_noticed() {
        let play = |o: &mut Outcome, said: &[Said]| said.iter().find_map(|s| o.hear(s.clone(), 1000));
        let mut o = Outcome::default();
        assert_eq!(play(&mut o, &[Said::Stopping, Said::Written, Said::Pasting, Said::Pasted]), Some(End::Typed));
        // ydotool's helper is gone. Handy goes on to a way that does nothing
        // on Wayland, and reports success.
        let keys = [Said::Stopping, Said::Written, Said::Pasting, Said::NoKeys, Said::Pasted];
        assert_eq!(play(&mut Outcome { only_ydotool: true, ..Outcome::default() }, &keys), Some(End::NotTyped));
        assert_eq!(play(&mut Outcome::default(), &keys), Some(End::Typed));
        // Written, and nothing in it to type: Handy just stops there.
        let mut o = Outcome::default();
        assert_eq!(play(&mut o, &[Said::Written, Said::Written]), None);
        assert_eq!((o.quiet(3500), o.quiet(4100)), (None, Some(End::Empty)));
        let mut o = Outcome { hook: true, ..Outcome::default() };
        play(&mut o, &[Said::Written]);
        assert_eq!(o.quiet(30_000), None);
        // A log that leaves the small things out.
        let mut o = Outcome::default();
        play(&mut o, &[Said::Written, Said::Pasting]);
        assert_eq!((o.quiet(5000), o.quiet(7100)), (None, Some(End::Typed)));
        assert_eq!(Outcome::default().quiet(1_000_000), None, "nothing heard yet is not an ending");
    }
}
