//! Subtitles that come too early or too late: every time in the file moved by
//! the app. A small model got two of five wrong, and a film has a thousand.

use crate::localai_make as make;
use crate::localai_tools::{Ctx, Outcome};
use serde_json::{json, Value};

pub const TOOL: &str = "move_subtitles";

fn is(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".srt") || n.ends_with(".vtt")
}

pub fn offered(ctx: &Ctx) -> bool {
    ctx.chat.msgs.iter().any(|m| m.attachments.iter().any(|a| is(&a.name)) || m.files.iter().any(|f| is(f)))
}

/// "00:01:03,900" or "01:03.900" in thousandths, and the sign before them.
fn at(t: &str) -> Option<(i64, char)> {
    let t = t.trim();
    let point = t.rfind([',', '.'])?;
    let (clock, ms) = (&t[..point], &t[point + 1..]);
    let parts: Vec<i64> = clock.split(':').map(|p| p.parse().ok().filter(|n| *n >= 0)).collect::<Option<_>>()?;
    if !(2..=3).contains(&parts.len()) || ms.len() != 3 {
        return None;
    }
    Some((parts.iter().fold(0, |a, p| a * 60 + p) * 1000 + ms.parse::<i64>().ok()?, t[point..].chars().next()?))
}

fn clock(ms: i64, point: char, hours: bool) -> String {
    let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
    if hours || h > 0 { format!("{h:02}:{m:02}:{s:02}{point}{:03}", ms % 1000) } else { format!("{m:02}:{s:02}{point}{:03}", ms % 1000) }
}

/// The text with every time moved; how many, and how many fell before 0.
fn moved(text: &str, by: i64, from: i64) -> (String, usize, usize) {
    let (mut n, mut early) = (0, 0);
    let out = text.split_inclusive('\n').map(|l| {
        let Some((a, b)) = l.split_once("-->") else { return l.to_string() };
        let b = b.trim_start();
        // WebVTT may have where it stands behind the times.
        let end = b.find(char::is_whitespace).unwrap_or(b.len());
        let (Some((x, p)), Some((y, q))) = (at(a), at(&b[..end])) else { return l.to_string() };
        if x < from {
            return l.to_string();
        }
        n += 1;
        early += usize::from(x + by < 0);
        let hours = |t: &str| t.matches(':').count() == 2;
        format!("{} --> {}{}", clock((x + by).max(0), p, hours(a)), clock((y + by).max(0), q, hours(&b[..end])), &b[end..])
    }).collect();
    (out, n, early)
}

pub fn tool(ctx: &Ctx, v: &Value) -> Outcome {
    let err = |e: String| Outcome { result: json!({ "error": e }), words: "Couldn't move the subtitles".into(), file: None };
    let Some(s) = v["later_by_seconds"].as_f64().or_else(|| v["later_by_seconds"].as_str()?.trim().trim_start_matches('+').parse().ok()).filter(|s| s.is_finite() && *s != 0.0 && s.abs() < 36_000.0) else {
        return err("Say by how many seconds in later_by_seconds: 2.5 for later, -2.5 for earlier.".into());
    };
    let from = v["only_from"].as_str().filter(|t| !t.trim().is_empty()).map(|t| at(t).or_else(|| at(&format!("{},000", t.trim()))).map(|x| x.0));
    if from == Some(None) {
        return err("only_from is a time like 00:45:10.".into());
    }
    let (path, bytes) = match make::file_bytes(ctx, v["file"].as_str().unwrap_or(""), &is) {
        Ok(x) => x,
        Err(e) => return err(e),
    };
    // Old subtitles aren't always in UTF-8: each byte is kept as it is.
    let text: String = bytes.iter().map(|b| char::from(*b)).collect();
    let (out, n, early) = moved(&text, (s * 1000.0).round() as i64, from.flatten().unwrap_or(0));
    if n == 0 {
        return err("No subtitle times were found there to move.".into());
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match make::save_bytes(ctx, &name, &out.chars().map(|c| c as u8).collect::<Vec<_>>()) {
        Ok(p) => {
            let times: Vec<String> = out.lines().filter(|l| l.contains("-->")).map(|l| l.trim().to_string()).collect();
            let mut r = json!({ "saved": true, "file": p.file_name().map(|n| n.to_string_lossy().into_owned()), "moved": n, "first_now": times.first(), "last_now": times.last(), "note": "All of them were moved exactly. The person sees the file under your answer; say in a sentence what was done." });
            if early > 0 {
                r["careful"] = json!(format!("{early} would begin before the film does, so they begin at 0."));
            }
            Outcome { result: r, words: format!("Moved {n} subtitles"), file: Some(p.display().to_string()) }
        }
        Err(e) => err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_time_is_moved() {
        let t = "\u{ef}\u{bb}\u{bf}1\r\n00:00:58,200 --> 00:01:00,100\r\nI heard a door.\r\n\r\n2\r\n00:59:58,000 --> 00:59:59,500\r\nCaf\u{e9} --> home\r\n";
        let (s, n, early) = moved(t, 2_500, 0);
        assert_eq!((s.as_str(), n, early), ("\u{ef}\u{bb}\u{bf}1\r\n00:01:00,700 --> 00:01:02,600\r\nI heard a door.\r\n\r\n2\r\n01:00:00,500 --> 01:00:02,000\r\nCaf\u{e9} --> home\r\n", 2, 0));
        assert_eq!(moved(&s, -2_500, 0).0, t);
        let (s, n, early) = moved("WEBVTT\n\n00:01.000 --> 00:03.000 align:start\nHi\n\n59:59.000 --> 01:00:02.500\nBye\n", -2_000, 0);
        assert_eq!((s.as_str(), n, early), ("WEBVTT\n\n00:00.000 --> 00:01.000 align:start\nHi\n\n59:57.000 --> 01:00:00.500\nBye\n", 2, 1));
        assert_eq!(moved(t, 1_000, 60_000).1, 1);
    }
}
