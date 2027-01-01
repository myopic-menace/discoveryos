//! Make pictures (build 5.86): the chat model asks for a picture in words,
//! and the picture model picked in Settings › Pictures (FLUX.2 klein 4B
//! unless another is picked) draws it on this computer with
//! stable-diffusion.cpp (the Make pictures add-on). The same model changes a picture it is
//! given: "make the sky darker" sends the chat's last picture back in with
//! the change asked for. "In the wallpaper style" adds DiscoveryOS's own
//! wallpaper look (a quiet night sky in the Noctilucent colours) and makes
//! it desktop-shaped.
//!
//! The chat model and the drawing model can't both fit on most graphics
//! cards, so the chat model is asked to step aside first; it comes back by
//! itself for the rest of the answer.

use crate::localai;
use crate::localai_addons as addons;
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// DiscoveryOS's wallpaper look, from the wallpaper brief.
pub const WALLPAPER_STYLE: &str = "Desktop wallpaper, a calm night sky seen from a quiet ground station. Deep navy grounds (#0B1220, #172136), never pure black; soft pastel light only: teal #86DCCB, aqua #A8E4F2, periwinkle #BFD2FF, lavender #B3A4E8, a touch of rose. Small soft stars denser near the top, at most two four-point glint stars. Lots of empty night air, smooth gradients, fine grain, low overall brightness, the bottom tenth dark and calm. No text, no letters, no logos, no people, no neon, no lens flares.";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Square,
    Wide,
    Tall,
    Desktop,
}

impl Shape {
    pub fn from_words(w: &str) -> Shape {
        match w.to_lowercase().as_str() {
            "wide" | "landscape" => Shape::Wide,
            "tall" | "portrait" => Shape::Tall,
            "desktop" | "wallpaper" => Shape::Desktop,
            _ => Shape::Square,
        }
    }
    /// Width and height; multiples of 64, about a megapixel or a bit more.
    pub fn size(self) -> (u32, u32) {
        match self {
            Shape::Square => (1024, 1024),
            Shape::Wide => (1216, 832),
            Shape::Tall => (832, 1216),
            Shape::Desktop => (1536, 960),
        }
    }
    /// Full size (5.105), about 4 megapixels, for models made for it
    /// (Qwen-Image 2.1's own sizes; multiples of 32).
    pub fn size_full(self) -> (u32, u32) {
        match self {
            Shape::Square => (2048, 2048),
            Shape::Wide => (2528, 1696),
            Shape::Tall => (1696, 2528),
            Shape::Desktop => (2560, 1600),
        }
    }
}

pub fn ready(home: &Path) -> bool {
    addons::ready(home, "pictures")
}

/// The chat's last picture: one it made, or one dropped in.
pub fn last_picture(chat: &localai::Chat) -> Option<PathBuf> {
    for m in chat.msgs.iter().rev() {
        let made = m.files.iter().rev().find(|f| localai::is_image(Path::new(f)));
        if let Some(f) = made {
            return Some(PathBuf::from(f));
        }
        if let Some(a) = m.attachments.iter().rev().find(|a| a.image) {
            return Some(PathBuf::from(&a.path));
        }
    }
    None
}

/// The command that draws (or changes) a picture.
pub fn command(home: &Path, prompt: &str, change: Option<&Path>, shape: Shape, out: &Path) -> Command {
    let f = addons::picture_files(home);
    let (w, h) = if f.full_size { shape.size_full() } else { shape.size() };
    let mut c = Command::new(&f.cli);
    for (flag, file) in &f.args {
        c.arg(flag).arg(file);
    }
    c.args(["-p", prompt, "--cfg-scale", &format!("{:.1}", f.cfg), "--steps", &f.steps.to_string(), "--seed", "-1", "--offload-to-cpu"]);
    if !f.sampler.is_empty() {
        c.args(["--sampling-method", f.sampler]);
    }
    if !f.scheduler.is_empty() {
        c.args(["--scheduler", f.scheduler]);
    }
    // A 4-megapixel picture is decoded in pieces, so it fits on the card.
    if f.full_size {
        c.arg("--vae-tiling");
    }
    if let Some(r) = change {
        c.arg("-r").arg(r);
        // A phone's photo has 12 megapixels or more, far past what the
        // models draw: the changed picture keeps its shape at their size.
        let room = if f.full_size { 4_100_000.0 } else { 1_500_000.0 };
        if let Some((pw, ph)) = picture_size(r).filter(|(pw, ph)| *pw as f64 * *ph as f64 > room) {
            let by = (room / (pw as f64 * ph as f64)).sqrt();
            let to = |x: u32| (((x as f64 * by) as u32) / 32 * 32).max(64).to_string();
            c.args(["-W", &to(pw), "-H", &to(ph)]);
        }
    } else {
        c.args(["-W", &w.to_string(), "-H", &h.to_string()]);
    }
    c.arg("-o").arg(out);
    c
}

fn picture_size(p: &Path) -> Option<(u32, u32)> {
    let mut head = Vec::new();
    std::fs::File::open(p).ok()?.take(2 << 20).read_to_end(&mut head).ok()?;
    crate::localai_doc::picture_size(&head)
}

/// Most pixels a model is given to look at. A phone's photo has 12 million
/// or more: that takes a model many times longer to take in, can fill its
/// memory by itself, and is more than Claude accepts, for nothing it could
/// tell apart.
const LOOK_PIXELS: f64 = 1_600_000.0;

/// A picture as a model gets it: no bigger than it can use, and the right
/// way up (phones save a photo as the sensor saw it, with a note on how it
/// was held that models don't read). One that is fine stays as it is, and so
/// does one that can't be read here.
pub(crate) fn to_look_at(b: Vec<u8>) -> Vec<u8> {
    let kind = if b.starts_with(b"\x89PNG") { image::ImageFormat::Png } else if b.starts_with(&[0xff, 0xd8]) { image::ImageFormat::Jpeg } else { return b };
    let Some((w, h)) = crate::localai_doc::picture_size(&b) else { return b };
    let turn = if kind == image::ImageFormat::Jpeg { held(&b) } else { 1 };
    let pixels = w as f64 * h as f64;
    // Past this it would take more memory to open than it is worth.
    if turn == 1 && pixels <= LOOK_PIXELS && b.len() < 3 << 20 || pixels > 120_000_000.0 {
        return b;
    }
    let Ok(mut img) = image::load_from_memory_with_format(&b, kind) else { return b };
    if pixels > LOOK_PIXELS {
        let by = (LOOK_PIXELS / pixels).sqrt();
        img = img.resize((w as f64 * by).ceil() as u32, (h as f64 * by).ceil() as u32, image::imageops::FilterType::Triangle);
    }
    let img = match turn {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    };
    // See-through parts are white, as on a page.
    let mut rgba = img.to_rgba8();
    for p in rgba.pixels_mut().filter(|p| p.0[3] < 255) {
        let a = p.0[3] as u32;
        for c in &mut p.0[..3] {
            *c = ((*c as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
        p.0[3] = 255;
    }
    let mut out = std::io::Cursor::new(Vec::new());
    match image::DynamicImage::ImageRgba8(rgba).to_rgb8().write_to(&mut out, image::ImageOutputFormat::Jpeg(90)) {
        Ok(()) => out.into_inner(),
        Err(_) => b,
    }
}

/// How a photo was held, 1 (upright) to 8, from its Exif note.
fn held(b: &[u8]) -> u16 {
    fn find(b: &[u8]) -> Option<u16> {
        let mut i = 2;
        while b.get(i) == Some(&0xff) {
            let (kind, len) = (*b.get(i + 1)?, u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]) as usize);
            if kind == 0xda {
                return None;
            }
            if kind == 0xe1 && b.get(i + 4..i + 10) == Some(b"Exif\0\0".as_slice()) {
                let t = b.get(i + 10..i + 2 + len)?;
                let little = t.starts_with(b"II");
                let two = |at: usize| Some(if little { u16::from_le_bytes([*t.get(at)?, *t.get(at + 1)?]) } else { u16::from_be_bytes([*t.get(at)?, *t.get(at + 1)?]) });
                let four = |at: usize| Some(if little { two(at)? as usize | (two(at + 2)? as usize) << 16 } else { (two(at)? as usize) << 16 | two(at + 2)? as usize });
                let list = four(4)?;
                return (0..two(list)? as usize).map(|n| list + 2 + n * 12).find(|e| two(*e) == Some(0x0112)).and_then(|e| two(e + 8));
            }
            i += 2 + len;
        }
        None
    }
    find(b).filter(|t| (1..=8).contains(t)).unwrap_or(1)
}

/// How far along, from stable-diffusion.cpp's progress bar ("| 2/4 - 1.2s/it").
/// Its bars for loading weights count bytes (MB/s), not steps, and are left out.
pub fn step_of(line: &str) -> Option<(u32, u32)> {
    if !line.contains("s/it") && !line.contains("it/s") {
        return None;
    }
    let i = line.rfind('|')?;
    let rest = line[i + 1..].trim();
    let frac = rest.split_whitespace().next()?;
    let (a, b) = frac.split_once('/')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// Ask Ollama to set its models aside, so the graphics card is free.
fn free_the_card() {
    let Some(ps) = crate::localai::ollama_curl().args(["-s", "--max-time", "5", &format!("{}/api/ps", localai::OLLAMA)]).output().ok().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()) else { return };
    for m in ps["models"].as_array().cloned().unwrap_or_default() {
        if let Some(name) = m["name"].as_str() {
            let body = json!({ "model": name, "keep_alive": 0 }).to_string();
            let _ = crate::localai::ollama_curl().args(["-s", "--max-time", "20", "-o", "/dev/null", "-d", &body, &format!("{}/api/generate", localai::OLLAMA)]).status();
        }
    }
}

/// Draw it. `status` gets a few words now and then ("Drawing\u{2026} 2 of 4").
pub fn make(home: &Path, chat: &localai::Chat, prompt: &str, change_last: bool, shape: Shape, wallpaper: bool, stop: &AtomicBool, status: &mut dyn FnMut(String)) -> std::result::Result<PathBuf, String> {
    if addons::picture_engine_outdated(home) {
        return Err("The picture maker has an update this build needs (46 MB): Settings \u{203a} Pictures, then Get on the model in use. Local AI fetches it by itself when it opens.".into());
    }
    if !ready(home) {
        return Err("Making pictures needs the Make pictures add-on: Settings \u{203a} Pictures \u{203a} Get.".into());
    }
    if change_last && !addons::picture_files(home).edits {
        return Err("The picture model picked in Settings can't change a picture. Draw it again as a new picture (change_last_picture false), describing the whole picture with the change made.".into());
    }
    let change = if change_last { last_picture(chat) } else { None };
    if change_last && change.is_none() {
        return Err("There's no picture in this chat to change yet.".into());
    }
    let shape = if wallpaper && change.is_none() { Shape::Desktop } else { shape };
    let full = if wallpaper { format!("{prompt}. {WALLPAPER_STYLE}") } else { prompt.to_string() };
    let dir = localai::outputs_dir(home, &chat.id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("{}-{}.png", if wallpaper { "wallpaper" } else { "picture" }, crate::util::now_unix_ms()));
    status("Getting ready to draw\u{2026}".into());
    free_the_card();
    let mut child = command(home, &full, change.as_deref(), shape, &out).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("The picture maker couldn't start ({e}). Remove the add-on in Settings \u{203a} Pictures and get it again."))?;
    // Progress comes on either stream, with carriage returns between updates.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    for s in [child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>), child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>)].into_iter().flatten() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut s = s;
            let mut buf = [0u8; 4096];
            let mut line = String::new();
            while let Ok(n) = s.read(&mut buf) {
                if n == 0 {
                    break;
                }
                for ch in String::from_utf8_lossy(&buf[..n]).chars() {
                    if ch == '\r' || ch == '\n' {
                        let _ = tx.send(std::mem::take(&mut line));
                    } else {
                        line.push(ch);
                    }
                }
            }
        });
    }
    drop(tx);
    let mut last = (0, 0);
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&out);
            return Err("Stopped.".into());
        }
        while let Ok(l) = rx.try_recv() {
            if let Some(s) = step_of(&l) {
                if s != last && s.1 > 0 {
                    last = s;
                    status(format!("{}\u{2026} step {} of {}", if change.is_some() { "Changing the picture" } else { "Drawing" }, s.0, s.1));
                }
            } else if l.contains("decod") && last.0 > 0 {
                status("Finishing the picture\u{2026}".into());
            }
        }
        match child.try_wait() {
            Ok(Some(s)) => {
                if s.success() && out.exists() {
                    return Ok(out);
                }
                return Err("The picture couldn't be made. If this keeps happening, the graphics card may be too small for it.".into());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(150)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_are_made_smaller_and_turned_upright_for_a_model() {
        let jpeg = |w: u32, h: u32| {
            // Red at the top left, blue elsewhere.
            let img = image::RgbImage::from_fn(w, h, |x, y| if x < w / 4 && y < h / 4 { image::Rgb([230, 20, 20]) } else { image::Rgb([20, 20, 230]) });
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageOutputFormat::Jpeg(90)).unwrap();
            out.into_inner()
        };
        // Fine as it is, or not a picture at all: untouched.
        let small = jpeg(800, 600);
        assert!(to_look_at(small.clone()) == small && to_look_at(b"foo".to_vec()) == b"foo" && to_look_at(vec![0xff, 0xd8, 0xff]) == [0xff, 0xd8, 0xff]);
        let back = image::load_from_memory(&to_look_at(jpeg(4000, 3000))).unwrap();
        assert!(back.width() as f64 * back.height() as f64 <= LOOK_PIXELS * 1.01 && back.width() > 1400, "{} x {}", back.width(), back.height());
        // Held on its side (6: turn it a quarter to the right), both byte orders.
        for little in [true, false] {
            let n = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
            let n4 = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
            let mut note = b"Exif\0\0".to_vec();
            note.extend(if little { b"II" } else { b"MM" });
            note.extend(n(42));
            note.extend(n4(8));
            note.extend(n(1));
            note.extend(n(0x0112));
            note.extend(n(3));
            note.extend(n4(1));
            note.extend(n(6));
            note.extend([0; 6]);
            let mut b = vec![0xff, 0xd8, 0xff, 0xe1];
            b.extend((note.len() as u16 + 2).to_be_bytes());
            b.extend(note);
            b.extend(&small[2..]);
            assert_eq!(held(&b), 6);
            let up = image::load_from_memory(&to_look_at(b)).unwrap().to_rgb8();
            assert_eq!((up.width(), up.height()), (600, 800));
            assert!(up.get_pixel(590, 10).0[0] > 150 && up.get_pixel(10, 10).0[0] < 90, "the red corner is now at the top right");
        }
    }

    #[test]
    fn progress_is_read_from_the_bar() {
        assert_eq!(step_of("  |=========================>                        | 2/4 - 3.51s/it"), Some((2, 4)));
        assert_eq!(step_of("[INFO ] loading model"), None);
        assert_eq!(step_of("\r  |==========>          |  3/16 -   2.10s/it - ETA 00:27\x1b[K"), Some((3, 16)));
        assert_eq!(step_of("\r  |##########           | 120/800 - 950.00MB/s\x1b[K"), None);
    }

    #[test]
    fn the_last_picture_is_found() {
        let mut c = localai::Chat::new("", "m", 1);
        assert_eq!(last_picture(&c), None);
        c.msgs.push(localai::Msg { user: true, attachments: vec![localai::Attachment { name: "a.png".into(), path: "/x/a.png".into(), image: true }], ..Default::default() });
        c.msgs.push(localai::Msg { user: false, files: vec!["/x/notes.md".into(), "/x/picture-1.png".into()], ..Default::default() });
        assert_eq!(last_picture(&c), Some(PathBuf::from("/x/picture-1.png")));
        c.msgs.pop();
        assert_eq!(last_picture(&c), Some(PathBuf::from("/x/a.png")));
    }

    #[test]
    fn the_command_draws_or_changes() {
        let home = Path::new("/home/u");
        let a: Vec<String> = command(home, "a fox", None, Shape::Wide, Path::new("/o.png")).get_args().map(|s| s.to_string_lossy().into_owned()).collect();
        assert!(a.windows(2).any(|w| w == ["-W", "1216"]) && a.windows(2).any(|w| w == ["-p", "a fox"]) && !a.contains(&"-r".to_string()));
        let a: Vec<String> = command(home, "darker sky", Some(Path::new("/p.png")), Shape::Square, Path::new("/o.png")).get_args().map(|s| s.to_string_lossy().into_owned()).collect();
        assert!(a.windows(2).any(|w| w == ["-r", "/p.png"]) && !a.contains(&"-W".to_string()));
        assert!(!a.contains(&"--vae-tiling".to_string()));
        // A big photo comes back in its own shape, at the model's size.
        let photo = std::env::temp_dir().join(format!("discovery-photo-{}.png", std::process::id()));
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([4000u32.to_be_bytes(), 3000u32.to_be_bytes()].concat());
        png.extend([8, 2, 0, 0, 0, 0, 0, 0, 0]);
        std::fs::write(&photo, &png).unwrap();
        let a: Vec<String> = command(home, "darker sky", Some(&photo), Shape::Square, Path::new("/o.png")).get_args().map(|s| s.to_string_lossy().into_owned()).collect();
        assert!(a.windows(2).any(|w| w == ["-W", "1408"]) && a.windows(2).any(|w| w == ["-H", "1056"]), "{a:?}");
        let _ = std::fs::remove_file(photo);
        assert_eq!(Shape::Square.size_full(), (2048, 2048));
        for s in [Shape::Square, Shape::Wide, Shape::Tall, Shape::Desktop] {
            let (w, h) = s.size_full();
            assert!(w % 32 == 0 && h % 32 == 0 && w * h > 3_900_000 && w * h < 4_400_000);
        }
    }

    #[test]
    fn without_the_addon_it_says_how_to_get_it() {
        let c = localai::Chat::new("", "m", 1);
        let e = make(Path::new("/nonexistent-home"), &c, "x", false, Shape::Square, false, &AtomicBool::new(false), &mut |_| {}).unwrap_err();
        assert!(e.contains("Settings"));
    }
}
