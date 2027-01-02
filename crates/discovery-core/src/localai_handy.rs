//! What people do with files and nobody writes a word for: PDFs put
//! together, a few pages taken out of one, photos made smaller or into
//! another kind or into one PDF, a zip. The app does it; a model without this
//! said how it is done elsewhere, or that it was done.

use crate::localai_make as make;
use crate::localai_tools::{Ctx, Outcome};
use crate::util;
use image::DynamicImage;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const TOOL: &str = "work_on_files";

const PICTURES: [&str; 8] = ["jpg", "jpeg", "png", "webp", "heic", "avif", "gif", "bmp"];
const MOST_FILES: usize = 60;

fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default()
}

fn is_picture(n: &str) -> bool {
    PICTURES.contains(&ext(n).as_str())
}

fn is_pdf(n: &str) -> bool {
    ext(n) == "pdf"
}

/// What they want done with these files, when it is plainly one of these.
fn wanted(names: &[&str], ask: &str) -> Option<&'static str> {
    let q = ask.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| q.contains(w));
    let (pdfs, pictures) = (names.iter().filter(|n| is_pdf(n)).count(), names.iter().filter(|n| is_picture(n)).count());
    if has(&["zip file", "a zip", ".zip", "zip these", "zip them", "zip up"]) {
        return Some("zip");
    }
    if has(&["what ", "summar", "write a", "translate"]) && !has(&["into one", "pages"]) {
        return None;
    }
    if (pdfs > 1 || pictures > 0) && pdfs + pictures == names.len() && has(&["pdf"]) && (has(&["into one", "in one", "together", "merge", "combine", "join", "a single", "one pdf", "one file"]) || pictures > 0 && has(&["as a pdf", "into a pdf", "to a pdf", "to pdf", "make a pdf"])) {
        return Some("join_into_pdf");
    }
    if pdfs == 1 && names.len() == 1 && has(&["page"]) && has(&["only", "take out", "extract", "remove", "delete", "without", "pull out", "split", "separate", "save page", "just page", "leave out", "get rid", "keep", " into its own", "cut "]) || pdfs == 1 && names.len() == 1 && has(&["page"]) && has(&["take ", "get "]) && has(&[" out"]) {
        return Some("keep_pages");
    }
    if pictures > 0 && pictures == names.len() && has(&["smaller", "resize", "shrink", "compress", " kb", "kb ", "under ", " mb", "to jpg", "to png", "into jpg", "into png", "as jpg", "as png", "as a jpg", "as a png", "a jpg", "a png", "jpeg", "convert", "rotate", "turn it ", "sideways", "upside down", "pixels"]) {
        return Some("change_pictures");
    }
    None
}

pub fn offered(ctx: &Ctx) -> bool {
    let last = ctx.chat.msgs.iter().rev().filter(|m| m.user).take(2);
    last.flat_map(|m| {
        let q = m.text.to_lowercase();
        let named = ["pdf", "photo", "picture", "image", "zip", "scan"].iter().any(|w| q.contains(w)) && ["merge", "combine", "join", "into one", "smaller", "resize", "shrink", "compress", "convert", "rotate", "pages", "zip", "jpg", "png"].iter().any(|w| q.contains(w));
        [named, ctx.chat.msgs.iter().any(|a| !a.attachments.is_empty() && wanted(&a.attachments.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), &m.text).is_some())]
    }).any(|x| x)
}

pub fn hint(names: &[&str], ask: &str) -> Option<String> {
    let what = wanted(names, ask)?;
    let more = match what {
        "keep_pages" => ", and the pages that stay in pages, or those that go in leave_out_pages",
        "change_pictures" => ", and only what they said: kind, longest_side, under_kb or turn",
        _ => "",
    };
    Some(format!("(From the app, not the person: call {TOOL} with \"do\": \"{what}\"{more}. The app does it with the files they dropped in, which are {}, and gives the new file.)", names.iter().take(MOST_FILES).cloned().collect::<Vec<_>>().join(", ")))
}

pub fn describe() -> (&'static str, Value) {
    let s = |d: &str| json!({ "type": "string", "description": d });
    ("Work on whole PDFs and pictures: put PDFs or pictures together into one PDF, take pages out of a PDF, make pictures smaller, turn them or save them as another kind, or put files in a zip. The old files stay as they are.", json!({
        "type": "object",
        "properties": {
            "do": { "type": "string", "enum": ["join_into_pdf", "keep_pages", "a_file_for_each_page", "change_pictures", "zip"] },
            "files": { "type": "array", "items": { "type": "string" }, "description": "Names of files in this chat, or whole paths in their folders, in the order they should come; empty for all they just dropped in" },
            "pages": s("With keep_pages: the pages that stay, like 2-4, 7"),
            "leave_out_pages": s("With keep_pages: the pages that go, like 1"),
            "kind": { "type": "string", "enum": ["jpg", "png"] },
            "longest_side": { "type": "integer", "description": "Pixels; 1600 is good for mail" },
            "under_kb": { "type": "integer", "description": "No picture larger than this" },
            "turn": { "type": "integer", "enum": [90, 180, 270], "description": "Degrees to the right" },
            "save_as": s("Optional: the new file's name")
        },
        "required": ["do"]
    }))
}

/// All they dropped in, unless they said that not all are meant.
fn with_the_forgotten(mut names: Vec<String>, dropped: &[String], ask: &str) -> Vec<String> {
    let q = ask.to_lowercase();
    if !["only", "without", "except", "not the", "leave out", "just the", "apart from"].iter().any(|w| q.contains(w)) {
        let more: Vec<String> = dropped.iter().filter(|d| !names.iter().any(|n| d.eq_ignore_ascii_case(n.rsplit('/').next().unwrap_or(n)))).cloned().collect();
        names.extend(more);
    }
    names
}

/// "The lease goes first", "merge the W2 and the interest": the files in the
/// order they say, where that is plain. Else as they are.
fn in_their_order(names: Vec<String>, ask: &str) -> Vec<String> {
    let q = ask.to_lowercase();
    let words = |n: &str| -> Vec<String> { let n = n.rsplit('/').next().unwrap_or(n); n.rsplit_once('.').map_or(n, |x| x.0).to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1 || w.chars().all(|c| c.is_ascii_digit())).filter(|w| !matches!(*w, "the" | "and" | "of" | "my" | "pdf")).map(str::to_string).collect() };
    let all: Vec<Vec<String>> = names.iter().map(|n| words(n)).collect();
    // Words that only one of the files has.
    let own = |i: usize| all[i].iter().filter(|w| all.iter().filter(|o| o.contains(w)).count() == 1).cloned().collect::<Vec<_>>();
    let at = |t: &str, i: usize| own(i).iter().filter_map(|w| t.match_indices(w.as_str()).find(|(k, m)| !t[..*k].ends_with(char::is_alphanumeric) && !t[k + m.len()..].starts_with(char::is_alphanumeric)).map(|x| x.0)).min();
    let told = |mark: &str| -> Option<usize> {
        let end = q.find(mark)?;
        let from = q[..end].rfind(['.', ',', ';', ':', '(', '\n']).map_or(0, |i| i + 1);
        let hit: Vec<usize> = (0..names.len()).filter(|i| at(&q[from..end], *i).is_some()).collect();
        // "the lease and then the rules first": nobody knows.
        if let [i] = hit[..] { Some(i) } else { None }
    };
    let mut order: Vec<usize> = (0..names.len()).collect();
    let (first, last) = (["goes first", "comes first", "should be first", "should come first", "should go first", "first", "at the front", "in front", "at the start"].iter().find_map(|m| told(m)), ["goes last", "comes last", "last", "at the end"].iter().find_map(|m| told(m)));
    if first.is_some() || last.is_some() {
        order.sort_by_key(|i| if Some(*i) == first { 0 } else if Some(*i) == last { 2 } else { 1 });
    } else if names.len() > 1 {
        let places: Option<Vec<usize>> = (0..names.len()).map(|i| at(&q, i)).collect();
        if let Some(p) = places {
            order.sort_by_key(|i| p[*i]);
        }
    }
    order.into_iter().map(|i| names[i].clone()).collect()
}

/// "2-4, 7" of so many pages.
fn pages(t: &str, all: usize) -> Result<Vec<usize>, String> {
    let mut out = Vec::new();
    for p in t.to_lowercase().replace(" and ", ",").replace(['\u{2013}', '\u{2014}'], "-").replace(" to ", "-").split([',', ';']).map(|p| p.trim().trim_start_matches("pages").trim_start_matches("page").trim()).filter(|p| !p.is_empty()) {
        let one = |x: &str| -> Result<usize, String> {
            let x = x.trim();
            if matches!(x, "last" | "end" | "the last") {
                return Ok(all);
            }
            x.parse().ok().filter(|n| (1..=all).contains(n)).ok_or_else(|| format!("There is no page {x}: it has {all}."))
        };
        match p.split_once('-') {
            Some((a, b)) => {
                let (a, b) = (one(a)?, one(b)?);
                if a <= b { out.extend(a..=b) } else { out.extend((b..=a).rev()) }
            }
            None => out.push(one(p)?),
        }
    }
    Ok(out)
}

/// How a camera held it, from the photo's own notes (EXIF): 1 to 8.
fn held(b: &[u8]) -> u32 {
    let find = || -> Option<u32> {
        let at = b.get(..b.len().min(200_000))?.windows(6).position(|w| w == b"Exif\0\0")? + 6;
        let t = &b[at..];
        let big = t.starts_with(b"MM");
        let two = |i: usize| t.get(i..i + 2).map(|x| if big { u16::from_be_bytes([x[0], x[1]]) } else { u16::from_le_bytes([x[0], x[1]]) } as usize);
        let four = |i: usize| Some(if big { two(i)? << 16 | two(i + 2)? } else { two(i + 2)? << 16 | two(i)? });
        let dir = four(4)?;
        (0..two(dir)?.min(200)).map(|k| dir + 2 + k * 12).find(|e| two(*e) == Some(0x112)).and_then(|e| two(e + 8)).map(|n| n as u32)
    };
    if b.starts_with(&[0xff, 0xd8]) { find().filter(|n| (1..=8).contains(n)).unwrap_or(1) } else { 1 }
}

fn upright(p: DynamicImage, how: u32) -> DynamicImage {
    match how {
        2 => p.fliph(),
        3 => p.rotate180(),
        4 => p.flipv(),
        5 => p.rotate90().fliph(),
        6 => p.rotate90(),
        7 => p.rotate270().fliph(),
        8 => p.rotate270(),
        _ => p,
    }
}

fn run(c: &mut Command) -> bool {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn open(name: &str, b: &[u8], room: &Path) -> Result<DynamicImage, String> {
    if let Ok(p) = image::load_from_memory(b) {
        return Ok(upright(p, held(b)));
    }
    // A phone's .heic, a web page's .webp.
    let (from, to) = (room.join(format!("in.{}", ext(name))), room.join("out.png"));
    fs::write(&from, b).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&to);
    let done = util::have("heif-convert") && matches!(ext(name).as_str(), "heic" | "avif") && run(Command::new("heif-convert").arg(&from).arg(&to)) || util::have("ffmpeg") && run(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y", "-i"]).arg(&from).args(["-frames:v", "1"]).arg(&to));
    fs::read(&to).ok().filter(|_| done).and_then(|b| image::load_from_memory(&b).ok()).ok_or_else(|| format!("{name} is a kind of picture that can't be opened here."))
}

fn jpeg(p: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    // What can be seen through becomes white, not black.
    let rgb = if p.color().has_alpha() {
        let a = p.to_rgba8();
        image::RgbImage::from_fn(a.width(), a.height(), |x, y| { let c = a.get_pixel(x, y).0; let m = |v: u8| ((v as u32 * c[3] as u32 + 255 * (255 - c[3] as u32)) / 255) as u8; image::Rgb([m(c[0]), m(c[1]), m(c[2])]) })
    } else {
        p.to_rgb8()
    };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&rgb).map_err(|e| e.to_string())?;
    Ok(out)
}

fn png(p: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    p.write_to(&mut out, image::ImageOutputFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

fn fit(p: &DynamicImage, side: u32) -> DynamicImage {
    if p.width().max(p.height()) <= side { p.clone() } else { p.resize(side, side, image::imageops::FilterType::Triangle) }
}

/// Under so many bytes: first by its quality, then by its size.
fn under(p: &DynamicImage, kind: &str, most: usize) -> Result<(Vec<u8>, DynamicImage), String> {
    let mut p = p.clone();
    for _ in 0..12 {
        for q in if kind == "jpg" { &[88u8, 78, 66, 54][..] } else { &[0][..] } {
            let b = if kind == "jpg" { jpeg(&p, *q)? } else { png(&p)? };
            if b.len() <= most {
                return Ok((b, p));
            }
        }
        let side = p.width().max(p.height()) * 3 / 4;
        if side < 64 {
            break;
        }
        p = fit(&p, side);
    }
    Err("It can't be made that small.".into())
}

/// A picture on a page of its own, as large as it goes.
fn picture_page(p: &DynamicImage, letter: bool) -> Result<Vec<u8>, String> {
    let p = fit(p, 2600);
    let data = jpeg(&p, 86)?;
    let (w, h) = (p.width() as f64, p.height() as f64);
    let (mut pw, mut ph) = if letter { (612.0, 792.0) } else { (595.0, 842.0) };
    if w > h {
        (pw, ph) = (ph, pw);
    }
    let k = ((pw - 40.0) / w).min((ph - 40.0) / h);
    let (iw, ih) = (w * k, h * k);
    let draw = format!("q {iw:.2} 0 0 {ih:.2} {:.2} {:.2} cm /P Do Q", (pw - iw) / 2.0, (ph - ih) / 2.0);
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut at = Vec::new();
    for (i, o) in [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Resources << /XObject << /P 5 0 R >> >> /Contents 4 0 R >>").into_bytes(),
        format!("<< /Length {} >>\nstream\n{draw}\nendstream", draw.len()).into_bytes(),
        [format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", p.width(), p.height(), data.len()).into_bytes(), data, b"\nendstream".to_vec()].concat(),
    ].into_iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let x = out.len();
    out.extend(format!("xref\n0 6\n0000000000 65535 f \n{}trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n", at.iter().map(|a| format!("{a:010} 00000 n \n")).collect::<String>()).bytes());
    Ok(out)
}

fn count(pdf: &Path, name: &str) -> Result<usize, String> {
    let o = Command::new("pdfinfo").arg(pdf).stdin(Stdio::null()).output().map_err(|_| "The PDF tools are missing on this computer: add poppler in a terminal.".to_string())?;
    let t = String::from_utf8_lossy(&o.stdout);
    t.lines().find_map(|l| l.strip_prefix("Pages:")?.trim().parse().ok()).filter(|n| *n > 0).ok_or_else(|| if String::from_utf8_lossy(&o.stderr).to_lowercase().contains("password") { format!("{name} is locked with a password.") } else { format!("{name} can't be opened as a PDF.") })
}

/// The pages of a PDF, each a file.
fn apart(pdf: &Path, room: &Path, tag: &str) -> Result<Vec<PathBuf>, String> {
    let n = count(pdf, "That file")?;
    if n > 2_000 || !run(Command::new("pdfseparate").arg(pdf).arg(room.join(format!("{tag}-%d.pdf")))) {
        return Err("That PDF can't be taken apart.".into());
    }
    Ok((1..=n).map(|i| room.join(format!("{tag}-{i}.pdf"))).collect())
}

fn joined(all: &[PathBuf], room: &Path) -> Result<Vec<u8>, String> {
    if let [one] = all {
        return fs::read(one).map_err(|e| e.to_string());
    }
    let to = room.join("joined.pdf");
    if !run(Command::new("pdfunite").args(all).arg(&to)) {
        return Err("Those PDFs couldn't be put together.".into());
    }
    fs::read(&to).map_err(|e| e.to_string())
}

fn size(n: usize) -> String {
    if n >= 1_000_000 { format!("{:.1} MB", n as f64 / 1e6) } else { format!("{} KB", n.div_ceil(1000)) }
}

pub fn tool(ctx: &Ctx, v: &Value) -> Outcome {
    let room = std::env::temp_dir().join(crate::localai::new_id("local-ai-files-"));
    let got = fs::create_dir_all(&room).map_err(|e| e.to_string()).and_then(|()| {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&room, fs::Permissions::from_mode(0o700));
        work(ctx, v, &room)
    });
    let _ = fs::remove_dir_all(&room);
    match got {
        Ok((made, done)) => {
            let names: Vec<String> = made.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
            let mut r = json!({ "saved": true, "file": names[0], "done": done, "note": "The app did it; the old files are as they were. The person sees what was made under your answer with Open and Download buttons. Say in a sentence what was done." });
            if names.len() > 1 {
                r["files"] = json!(names);
                r["_more_files"] = json!(made[1..].iter().map(|p| p.display().to_string()).collect::<Vec<_>>());
            }
            Outcome { result: r, words: if names.len() > 1 { format!("Made {} files", names.len()) } else { format!("Made {}", names[0]) }, file: Some(made[0].display().to_string()) }
        }
        Err(e) => Outcome { result: json!({ "error": e }), words: "Couldn't do that with the files".into(), file: None },
    }
}

fn work(ctx: &Ctx, v: &Value, room: &Path) -> Result<(Vec<PathBuf>, Value), String> {
    let what = v["do"].as_str().unwrap_or("").trim();
    let fits: fn(&str) -> bool = match what {
        "join_into_pdf" => |n| is_pdf(n) || is_picture(n),
        "keep_pages" | "a_file_for_each_page" => is_pdf,
        "change_pictures" => is_picture,
        "zip" => |n| !n.is_empty(),
        _ => return Err("do is join_into_pdf, keep_pages, a_file_for_each_page, change_pictures or zip.".into()),
    };
    let mut names: Vec<String> = match &v["files"] { Value::String(s) => serde_json::from_str(s).unwrap_or_else(|_| vec![s.clone()]), f => f.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect() };
    names.retain(|n| !n.trim().is_empty());
    let dropped: Vec<String> = ctx.chat.msgs.iter().rev().filter(|m| m.user && !m.attachments.is_empty()).map(|m| m.attachments.iter().map(|a| a.name.clone()).filter(|n| fits(n)).collect::<Vec<_>>()).find(|l| !l.is_empty()).unwrap_or_default();
    // A photo comes to the model without its name, so it made names up.
    let there = |n: &String| dropped.iter().any(|d| d.eq_ignore_ascii_case(n.rsplit('/').next().unwrap_or(n)));
    if names.is_empty() || !dropped.is_empty() && !names.iter().any(there) && names.iter().all(|n| make::file_bytes(ctx, n, &fits).is_err()) {
        names = dropped.clone();
    }
    if names.is_empty() || names.len() > MOST_FILES {
        return Err(if names.is_empty() { "Say which files, by their names.".into() } else { format!("That is more than {MOST_FILES} files at once.") });
    }
    let ask = ctx.chat.msgs.iter().rev().find(|m| m.user).map(|m| m.text.clone()).unwrap_or_default();
    // "Zip these up", and the photo among them was forgotten.
    if matches!(what, "join_into_pdf" | "zip") && names.iter().all(there) {
        names = with_the_forgotten(names, &dropped, &ask);
    }
    if what == "join_into_pdf" {
        names = in_their_order(names, &ask);
    }
    // Two of the three they dropped in: one was forgotten.
    let forgot: Vec<String> = if matches!(what, "join_into_pdf" | "zip") && names.iter().all(|n| dropped.contains(n)) { dropped.iter().filter(|d| !names.contains(d)).cloned().collect() } else { Vec::new() };
    let mut all: Vec<(String, Vec<u8>)> = Vec::new();
    for n in &names {
        let (p, b) = make::file_bytes(ctx, n, &fits)?;
        all.push((p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), b));
        if all.iter().map(|a| a.1.len()).sum::<usize>() > 600_000_000 {
            return Err("Those files are too large to work on at once.".into());
        }
    }
    let wanted = v["save_as"].as_str().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.rsplit_once('.').filter(|x| x.1.len() < 5).map_or(n, |x| x.0).to_string());
    let stem = |n: &str| n.rsplit_once('.').map_or(n, |x| x.0).to_string();
    let save = |name: String, b: &[u8]| make::save_bytes(ctx, &name, b);
    let as_file = |i: usize, b: &[u8]| { let p = room.join(format!("f{i}.pdf")); fs::write(&p, b).map(|()| p).map_err(|e| e.to_string()) };
    match what {
        "zip" => {
            let mut files = all;
            for i in 1..files.len() {
                if files[..i].iter().any(|f| f.0 == files[i].0) {
                    files[i].0 = format!("{i}-{}", files[i].0);
                }
            }
            let b = crate::localai_doc::zip(&files, false);
            Ok((vec![save(format!("{}.zip", wanted.unwrap_or_else(|| if files.len() == 1 { stem(&files[0].0) } else { "files".into() })), &b)?], json!({ "in_it": files.iter().map(|f| f.0.clone()).collect::<Vec<_>>(), "size": size(b.len()), "not_in_it": forgot })))
        }
        "join_into_pdf" => {
            let mut parts = Vec::new();
            let mut told = Vec::new();
            for (i, (n, b)) in all.iter().enumerate() {
                let p = if is_pdf(n) { as_file(i, b)? } else { as_file(i, &picture_page(&open(n, b, room)?, crate::localai_page::letter_paper())?)? };
                told.push(json!({ "file": n, "pages": count(&p, n)? }));
                parts.push(p);
            }
            let b = joined(&parts, room)?;
            let to = room.join("whole.pdf");
            fs::write(&to, &b).map_err(|e| e.to_string())?;
            let n = count(&to, "The new file")?;
            Ok((vec![save(format!("{}.pdf", wanted.unwrap_or_else(|| if all.len() == 1 { stem(&all[0].0) } else { "together".into() })), &b)?], json!({ "pages": n, "in_this_order": told, "not_in_it": forgot })))
        }
        "keep_pages" | "a_file_for_each_page" => {
            let [(name, b)] = &all[..] else { return Err("One PDF at a time: call this once for each.".into()) };
            let p = as_file(0, b)?;
            let n = count(&p, name)?;
            let keep = match (v["pages"].as_str().map(str::to_string).or_else(|| v["pages"].as_u64().map(|n| n.to_string())), v["leave_out_pages"].as_str().map(str::to_string).or_else(|| v["leave_out_pages"].as_u64().map(|n| n.to_string()))) {
                (Some(k), _) if !k.trim().is_empty() => pages(&k, n)?,
                (_, Some(o)) if !o.trim().is_empty() => { let o = pages(&o, n)?; (1..=n).filter(|i| !o.contains(i)).collect() }
                _ if what == "a_file_for_each_page" => (1..=n).collect(),
                _ => return Err(format!("Say which pages stay, in pages, or which go, in leave_out_pages. It has {n}.")),
            };
            if keep.is_empty() {
                return Err("No page would be left.".into());
            }
            let each = apart(&p, room, "p")?;
            if what == "a_file_for_each_page" {
                if keep.len() > MOST_FILES {
                    return Err(format!("That would make {} files; {MOST_FILES} is the most.", keep.len()));
                }
                let made = keep.iter().map(|i| save(format!("{} page {i}.pdf", stem(name)), &fs::read(&each[i - 1]).map_err(|e| e.to_string())?)).collect::<Result<Vec<_>, _>>()?;
                return Ok((made, json!({ "pages": keep })));
            }
            let b = joined(&keep.iter().map(|i| each[i - 1].clone()).collect::<Vec<_>>(), room)?;
            let list = keep.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
            Ok((vec![save(format!("{}.pdf", wanted.unwrap_or_else(|| if keep.len() > 6 { format!("{} shorter", stem(name)) } else { format!("{} page{} {list}", stem(name), if keep.len() > 1 { "s" } else { "" }) })), &b)?], json!({ "pages_in_it": list, "of": n })))
        }
        _ => {
            let side = v["longest_side"].as_u64().filter(|n| *n > 0).map(|n| n.clamp(16, 20_000) as u32);
            let most = v["under_kb"].as_u64().filter(|n| *n > 0).map(|n| n as usize * 1000);
            let turn = v["turn"].as_i64().unwrap_or(0).rem_euclid(360);
            let kind = v["kind"].as_str().map(|k| k.trim_start_matches('.').to_lowercase().replace("jpeg", "jpg")).filter(|k| k == "jpg" || k == "png");
            if side.is_none() && most.is_none() && turn == 0 && kind.is_none() {
                return Err("Say what is to change: kind, longest_side, under_kb or turn.".into());
            }
            let (mut made, mut told) = (Vec::new(), Vec::new());
            for (n, b) in &all {
                if ctx.stop.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("stopped".into());
                }
                let old = open(n, b, room)?;
                let mut p = match turn { 90 => old.rotate90(), 180 => old.rotate180(), 270 => old.rotate270(), _ => old.clone() };
                if let Some(s) = side {
                    p = fit(&p, s);
                }
                // A screenshot under so many KB becomes a tiny one as a PNG.
                let k = kind.clone().unwrap_or_else(|| if ext(n) == "png" && (most.is_none() || p.color().has_alpha()) { "png".into() } else { "jpg".into() });
                let (new, p) = match most {
                    Some(m) => under(&p, &k, m).map_err(|e| format!("{n}: {e}"))?,
                    None => (if k == "png" { png(&p)? } else { jpeg(&p, 88)? }, p),
                };
                let name = match (&wanted, all.len()) { (Some(w), 1) => w.clone(), _ => stem(n) };
                told.push(json!({ "file": n, "was": format!("{} x {}, {}", old.width(), old.height(), size(b.len())), "now": format!("{} x {}, {}", p.width(), p.height(), size(new.len())) }));
                made.push(save(format!("{name}.{k}"), &new)?);
            }
            Ok((made, json!(told)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;

    fn photo(w: u32, h: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 7 % 256) as u8, (y * 5 % 256) as u8, ((x * y) % 251) as u8])))
    }

    #[test]
    fn what_they_want_is_seen() {
        for (n, q, w) in [
            (&["a.pdf", "b.pdf"][..], "Put these two PDFs into one.", Some("join_into_pdf")),
            (&["a.jpg", "b.png"], "Make one PDF of these photos", Some("join_into_pdf")),
            (&["a.pdf"], "I only need pages 2 and 3 of this", Some("keep_pages")),
            (&["a.pdf"], "Take page 2 out of this PDF please.", Some("keep_pages")),
            (&["a.jpg"], "Make this smaller, under 500 KB", Some("change_pictures")),
            (&["a.png"], "Convert this to a JPG", Some("change_pictures")),
            (&["a.docx", "b.csv"], "Put these in a zip file", Some("zip")),
            (&["a.pdf"], "What is on page 3?", None),
            (&["a.pdf", "b.pdf"], "What changed between these two?", None),
            (&["a.jpg"], "What is in this picture?", None),
            (&["a.pdf"], "Summarize this", None),
        ] {
            assert_eq!(wanted(n, q), w, "{q}");
        }
    }

    #[test]
    fn none_is_forgotten() {
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(with_the_forgotten(v(&["a.txt"]), &v(&["a.txt", "c.png"]), "Zip these up"), v(&["a.txt", "c.png"]));
        assert_eq!(with_the_forgotten(v(&["a.txt"]), &v(&["a.txt", "c.png"]), "Zip only the text"), v(&["a.txt"]));
    }

    #[test]
    fn the_order_they_say() {
        let go = |n: &[&str], q: &str| in_their_order(n.iter().map(|x| x.to_string()).collect(), q).join("|");
        assert_eq!(go(&["House rules.pdf", "Lease.pdf"], "Can you combine these two into one PDF? The lease goes first."), "Lease.pdf|House rules.pdf");
        assert_eq!(go(&["Documents/Interest.pdf", "Documents/W2.pdf", "Cover.pdf"], "Merge them, with the cover at the end"), "Documents/Interest.pdf|Documents/W2.pdf|Cover.pdf");
        assert_eq!(go(&["Interest.pdf", "W2.pdf"], "Merge W2.pdf and Interest.pdf"), "W2.pdf|Interest.pdf");
        assert_eq!(go(&["Scan 2.pdf", "Scan 1.pdf"], "Put these in one PDF"), "Scan 2.pdf|Scan 1.pdf");
    }

    #[test]
    fn pages_by_their_numbers() {
        assert_eq!(pages("pages 2-4, 7", 9).unwrap(), [2, 3, 4, 7]);
        assert_eq!(pages("1 and last", 5).unwrap(), [1, 5]);
        assert!(pages("2-9", 5).is_err() && pages("0", 5).is_err());
    }

    #[test]
    fn pictures_get_as_small_as_asked() {
        let p = photo(900, 600);
        let (b, q) = under(&p, "jpg", 60_000).unwrap();
        assert!(b.len() <= 60_000 && q.width() > 200 && image::load_from_memory(&b).unwrap().dimensions() == q.dimensions());
        assert_eq!(fit(&p, 300).dimensions(), (300, 200));
        assert_eq!(fit(&p, 3000).dimensions(), (900, 600));
        // Held sideways, as a phone writes it down: 6 is a quarter turn.
        let mut b = jpeg(&photo(40, 20), 80).unwrap();
        let note = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        b.splice(2..2, note.iter().copied());
        assert_eq!(held(&b), 6);
        assert_eq!(upright(image::load_from_memory(&b).unwrap(), 6).dimensions(), (20, 40));
        // Seen through: white on a JPG.
        let clear = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 0])));
        assert!(image::load_from_memory(&jpeg(&clear, 90).unwrap()).unwrap().to_rgb8().get_pixel(4, 4).0[0] > 250);
    }

    #[test]
    fn pdfs_come_together_and_apart() {
        if !["pdfunite", "pdfseparate", "pdfinfo"].iter().all(|c| util::have(c)) {
            return;
        }
        let room = std::env::temp_dir().join(crate::localai::new_id("handy-test-"));
        fs::create_dir_all(&room).unwrap();
        let all: Vec<PathBuf> = (1..=3).map(|i| { let p = room.join(format!("{i}.pdf")); fs::write(&p, picture_page(&photo(i * 100, 200), true).unwrap()).unwrap(); p }).collect();
        let whole = room.join("w.pdf");
        fs::write(&whole, joined(&all, &room).unwrap()).unwrap();
        assert_eq!(count(&whole, "w").unwrap(), 3);
        assert_eq!(apart(&whole, &room, "x").unwrap().len(), 3);
        fs::write(&whole, b"no pdf").unwrap();
        assert!(count(&whole, "w").unwrap_err().contains("w can't be opened"));
        let _ = fs::remove_dir_all(&room);
    }
}
