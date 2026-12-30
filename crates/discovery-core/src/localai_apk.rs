//! Android apps out of pages Local AI made (build 5.138), with no Android
//! tools and no internet: a small ready-made app (tools/android-shell, 40 KB)
//! gets the page, a name and an icon put into it, and is signed here with a
//! key made on this computer the first time. The same key signs every app
//! made here, so a newer version installs over the older one and keeps what
//! was entered. The app works offline, asks for no permissions until it needs
//! one, and can ring reminders, share, and save files on the phone.

use crate::localai;
use crate::localai_doc::{esc, zip};
use crate::localai_page as page;
use crate::util;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SHELL: &[u8] = include_bytes!("../assets/android-shell.apk");

/// How to write a page that becomes an app, for the model.
pub const HOW: &str = "Save it with save_file as name.apk, the content being one self-contained HTML page made for a phone held upright (it becomes a real Android app that works offline; nothing from the internet). Finish every feature: no placeholders. Buttons at least 48px tall, the main action within thumb's reach, a tab bar at the bottom if there's more than one screen, everything the person enters kept in localStorage at once. `<title>` is the app's name (short), `<meta name=\"theme-color\" content=\"#...\">` its icon's color, and `<link rel=\"icon\" href=\"data:image/svg+xml,...\">` a simple white icon. The app can use the phone, always behind `if (window.Phone)`: Phone.remind(id, title, text, timeInMs, daily) rings a notification even when closed, Phone.cancelReminder(id), Phone.vibrate(ms), Phone.share(text), Phone.saveFile(name, text), Phone.keepScreenOn(true). Browser notifications don't exist there. Anything counted per day starts again when the date changes. Camera, location, widgets and working in the background aren't possible: say so if asked. Pick a look that suits the subject: two or three colors, one clear focus, no emoji as icons.";

/// What the page says about itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct About {
    pub name: String,
    pub color: String,
    pub icon: String,
    /// `<meta name="internet">`: it needs the internet and says so.
    pub internet: bool,
}

/// The value of an attribute of the first tag that has all of `with` in it.
fn attr(html: &str, tag: &str, with: &str, name: &str) -> Option<String> {
    let low = html.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = low[at..].find(&format!("<{tag}")).map(|i| i + at) {
        at = i + 1;
        // An icon written into the page has > in it: the tag ends at the first
        // one outside quotes.
        let mut quote = None;
        let end = html[i..].char_indices().find(|(_, c)| {
            match (quote, c) {
                (None, '"' | '\'') => quote = Some(*c),
                (Some(q), c) if q == *c => quote = None,
                (None, '>') => return true,
                _ => {}
            }
            false
        });
        let Some((e, _)) = end else { continue };
        let (t, tl) = (&html[i..i + e], &low[i..i + e]);
        if !tl.contains(with) {
            continue;
        }
        let k = format!(" {name}=");
        if let Some(v) = tl.find(&k).map(|p| &t[p + k.len()..]) {
            let q = v.chars().next()?;
            return Some(if q == '"' || q == '\'' { v[1..].split(q).next()?.to_string() } else { v.split_whitespace().next()?.to_string() });
        }
    }
    None
}

pub fn about(html: &str, file: &Path) -> About {
    let low = html.to_ascii_lowercase();
    let title = low.find("<title").and_then(|i| low[i..].find('>').map(|e| i + e + 1)).and_then(|i| low[i..].find("</title").map(|e| html[i..i + e].trim().to_string())).unwrap_or_default();
    let title = title.replace("&amp;", "&").replace("&#39;", "'");
    let of_file = crate::localai_extras::app_name(file);
    let hex = |c: &str| c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit());
    let color = attr(html, "meta", "theme-color", "content").map(|c| c.trim().to_string()).filter(|c| hex(c)).unwrap_or_else(|| {
        // The same app always gets the same color.
        let n = of_file.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
        ["#1F6FB2", "#2F7D4F", "#B4532A", "#7A4B9A", "#A83E5B", "#2D7C95"][n as usize % 6].into()
    });
    About {
        // Longer names are cut off under an icon anyway.
        name: if title.is_empty() || title.chars().count() > 30 { of_file } else { title },
        color,
        icon: attr(html, "link", "icon", "href").filter(|h| h.starts_with("data:image/")).unwrap_or_default(),
        internet: !crate::localai_make::is_sealed(html) && attr(html, "meta", "\"internet\"", "content").or_else(|| attr(html, "meta", "'internet'", "content")).is_some(),
    }
}

/// The app's id on the phone: the same for every version of the same file.
fn app_id(file: &Path) -> String {
    let s: String = crate::localai_extras::app_name(file).to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).take(40).collect();
    format!("local.discovery.app{s}")
}

/// Stand-ins for the phone's own abilities, while the page is looked over.
pub const PRETEND: &str = "<script>window.Phone={remind(){},cancelReminder(){},vibrate(){},share(){},saveFile(){},keepScreenOn(){}}</script>";

/// Make the app: the file's bytes, ready to install.
pub fn make(home: &Path, file: &Path, html: &str) -> Result<Vec<u8>, String> {
    let a = about(html, file);
    let code = (util::now_unix() / 60).clamp(1, i32::MAX as i64) as u32;
    let mut files = unzip(SHELL).ok_or("the app shell is damaged")?;
    let mut html = html.to_string();
    if attr(&html, "meta", "viewport", "content").is_none() {
        let low = html.to_ascii_lowercase();
        let at = low.find("<head>").map(|i| i + 6).unwrap_or(0);
        html.insert_str(at, "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">");
    }
    for (n, b) in &mut files {
        if n == "AndroidManifest.xml" {
            *b = manifest(b, &app_id(file), &a.name, code, a.internet).ok_or("the app shell's manifest is damaged")?;
        } else if n.ends_with("/back.png") {
            *b = icon(&a);
        }
    }
    files.push(("assets/index.html".into(), html.into_bytes()));
    sign(&zip(&files, true), &key(home)?)
}

/// The icon: the page's own drawing, else the name's first letter, on its color.
fn icon(a: &About) -> Vec<u8> {
    let inside = if a.icon.is_empty() {
        let l: String = a.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "A".into());
        format!("<b>{}</b>", esc(&l))
    } else {
        format!("<img src=\"{}\">", a.icon.replace('"', "%22"))
    };
    let html = format!("<!DOCTYPE html><meta charset=utf-8><style>html,body{{margin:0;height:100%;overflow:hidden}}body{{background:{};display:flex;align-items:center;justify-content:center;color:#fff;font:700 104px/1 'Noto Sans','Liberation Sans',sans-serif}}img{{width:104px;height:104px;object-fit:contain}}</style>{inside}", a.color);
    if page::available() {
        if let Ok(p) = page::icon(&html, 216) {
            return p;
        }
    }
    flat(&a.color)
}

/// A square of one color as a PNG, for a computer with no browser to draw with.
fn flat(color: &str) -> Vec<u8> {
    let c = |i: usize| u8::from_str_radix(color.get(i..i + 2).unwrap_or("55"), 16).unwrap_or(0x55);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], data: &[u8]| {
        let body = [kind, data].concat();
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(&body);
        out.extend(crate::localai_doc::crc32(&body).to_be_bytes());
    };
    // One dot, which Android stretches over the icon.
    chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
    let row = [0, c(1), c(3), c(5)];
    let (mut a, mut b) = (1u32, 0u32);
    for x in row {
        a = (a + x as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    let mut z = vec![0x78, 0x01, 0x01, 4, 0, 0xfb, 0xff];
    z.extend(row);
    z.extend((b << 16 | a).to_be_bytes());
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

// ---------------------------------------------------------------- the shell's pieces

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

/// The files of a zip that keeps them as they are.
fn unzip(b: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let end = b.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (n, mut at) = (u16_at(b, end + 10)?, u32_at(b, end + 16)?);
    let mut out = Vec::new();
    for _ in 0..n {
        if b.get(at..at + 4)? != b"PK\x01\x02" || u16_at(b, at + 10)? != 0 {
            return None;
        }
        let (size, name, extra, note, head) = (u32_at(b, at + 24)?, u16_at(b, at + 28)?, u16_at(b, at + 30)?, u16_at(b, at + 32)?, u32_at(b, at + 42)?);
        let name_s = String::from_utf8(b.get(at + 46..at + 46 + name)?.to_vec()).ok()?;
        let from = head + 30 + u16_at(b, head + 26)? + u16_at(b, head + 28)?;
        if !name_s.ends_with('/') {
            out.push((name_s, b.get(from..from + size)?.to_vec()));
        }
        at += 46 + name + extra + note;
    }
    Some(out)
}

/// Android's packed manifest, with this app's id, name and version put in.
/// Its words all sit in one list at the start; the rest points into it.
fn manifest(b: &[u8], id: &str, name: &str, code: u32, internet: bool) -> Option<Vec<u8>> {
    let pool = 8;
    if u16_at(b, 0)? != 3 || u16_at(b, pool)? != 1 {
        return None;
    }
    let (pool_len, n, flags, start) = (u32_at(b, pool + 4)?, u32_at(b, pool + 8)?, u32_at(b, pool + 16)?, pool + u32_at(b, pool + 20)?);
    let utf8 = flags & 0x100 != 0;
    let mut words = Vec::new();
    for i in 0..n {
        let mut at = start + u32_at(b, pool + 28 + 4 * i)?;
        words.push(if utf8 {
            // Its length in letters, then in bytes; each one or two bytes long.
            at += if *b.get(at)? & 0x80 != 0 { 2 } else { 1 };
            let l = *b.get(at)? as usize;
            let (l, skip) = if l & 0x80 != 0 { ((l & 0x7f) << 8 | *b.get(at + 1)? as usize, 2) } else { (l, 1) };
            String::from_utf8_lossy(b.get(at + skip..at + skip + l)?).into_owned()
        } else {
            let l = u16_at(b, at)?;
            let (l, skip) = if l & 0x8000 != 0 { ((l & 0x7fff) << 16 | u16_at(b, at + 2)?, 4) } else { (l, 2) };
            let u: Vec<u16> = (0..l).map(|k| u16_at(b, at + skip + 2 * k).map(|v| v as u16)).collect::<Option<_>>()?;
            String::from_utf16_lossy(&u)
        });
    }
    let mut hits = 0;
    for w in &mut words {
        let new = match w.as_str() {
            "app.discovery.placeholder" => id.to_string(),
            "ShellAppName" => name.to_string(),
            "9.9.9" => format!("1.{code}"),
            // A permission by a name nobody has: the app can't go online.
            "android.permission.INTERNET" if !internet => "local.discovery.OFFLINE".to_string(),
            _ => continue,
        };
        *w = new;
        hits += 1;
    }
    if hits < 3 {
        return None;
    }
    let mut list = Vec::new();
    let mut offs = Vec::new();
    for w in &words {
        offs.extend((list.len() as u32).to_le_bytes());
        let u: Vec<u16> = w.encode_utf16().collect();
        list.extend((u.len().min(0x7fff) as u16).to_le_bytes());
        u.iter().take(0x7fff).for_each(|c| list.extend(c.to_le_bytes()));
        list.extend([0, 0]);
    }
    while list.len() % 4 != 0 {
        list.push(0);
    }
    let mut rest = b.get(pool + pool_len..)?.to_vec();
    // The version is a number in a tag: which attribute it is, the second list tells.
    let ids: Vec<usize> = if u16_at(&rest, 0)? == 0x180 { (2..u32_at(&rest, 4)? / 4).filter_map(|k| u32_at(&rest, 4 * k)).collect() } else { Vec::new() };
    let mut at = 0;
    while at + 8 <= rest.len() {
        let len = u32_at(&rest, at + 4)?;
        if u16_at(&rest, at)? == 0x102 {
            let ext = at + 16;
            let (first, size, count) = (ext + u16_at(&rest, ext + 8)?, u16_at(&rest, ext + 10)?, u16_at(&rest, ext + 12)?);
            for k in 0..count {
                let a = first + k * size;
                if ids.get(u32_at(&rest, a + 4)?) == Some(&0x0101_021b) {
                    rest.get_mut(a + 16..a + 20)?.copy_from_slice(&code.to_le_bytes());
                }
            }
        }
        if len < 8 {
            return None;
        }
        at += len;
    }
    let head = 28 + offs.len();
    let mut out = Vec::new();
    out.extend(3u16.to_le_bytes());
    out.extend(8u16.to_le_bytes());
    out.extend(((8 + head + list.len() + rest.len()) as u32).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(28u16.to_le_bytes());
    for v in [head + list.len(), words.len(), 0, 0, head, 0] {
        out.extend((v as u32).to_le_bytes());
    }
    out.extend(offs);
    out.extend(list);
    out.extend(rest);
    Some(out)
}

// ---------------------------------------------------------------- signing

/// This computer's own key for apps, made the first time: (key, certificate).
fn key(home: &Path) -> Result<(PathBuf, PathBuf), String> {
    let d = localai::data_dir(home).join("android-key");
    let (k, c) = (d.join("key.pem"), d.join("cert.der"));
    if !util::have("openssl") {
        return Err("Signing the app needs openssl, which isn't on this computer.".into());
    }
    let reads = |args: &[&str], f: &Path| Command::new("openssl").args(args).arg(f).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if k.is_file() && c.is_file() {
        if reads(&["pkey", "-noout", "-in"], &k) && reads(&["x509", "-inform", "DER", "-noout", "-in"], &c) {
            return Ok((k, c));
        }
        // Damaged: nothing could be signed with it ever again.
        for f in [&k, &c] {
            fs::rename(f, f.with_file_name(format!("{}.damaged", f.file_name().unwrap_or_default().to_string_lossy()))).map_err(|e| e.to_string())?;
        }
    }
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(&d).and_then(|_| fs::set_permissions(&d, fs::Permissions::from_mode(0o700))).map_err(|e| e.to_string())?;
    // Under other names first: a half-made key must never be taken for a whole one.
    let (kn, cn) = (d.join("key.new"), d.join("cert.new"));
    let ok = Command::new("openssl").args(["req", "-x509", "-newkey", "rsa:2048", "-sha256", "-nodes", "-days", "10950", "-subj", "/CN=Local AI apps", "-outform", "DER", "-keyout"]).arg(&kn).arg("-out").arg(&cn).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if !ok {
        return Err("The key that signs apps couldn't be made.".into());
    }
    let _ = fs::set_permissions(&kn, fs::Permissions::from_mode(0o600));
    // On the drive before they get their names, for a power cut right after.
    let safe = |f: &Path| fs::File::open(f).and_then(|f| f.sync_all());
    safe(&kn).and_then(|_| safe(&cn)).map_err(|e| e.to_string())?;
    fs::rename(&cn, &c).and_then(|_| fs::rename(&kn, &k)).map_err(|e| e.to_string())?;
    Ok((k, c))
}

fn openssl(args: &[&str], file: &Path, input: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let mut c = Command::new("openssl").args(args).arg(file).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    if let Some(mut i) = c.stdin.take() {
        let _ = i.write_all(input);
    }
    let o = c.wait_with_output().map_err(|e| e.to_string())?;
    if o.status.success() && !o.stdout.is_empty() { Ok(o.stdout) } else { Err("The app couldn't be signed.".into()) }
}

/// A piece with its length in front, as the signature block is built of.
fn sized(b: &[u8]) -> Vec<u8> {
    [&(b.len() as u32).to_le_bytes()[..], b].concat()
}

/// Sign the way Android 7 and later check (APK Signature Scheme v2).
fn sign(apk: &[u8], key: &(PathBuf, PathBuf)) -> Result<Vec<u8>, String> {
    const RSA_SHA256: u32 = 0x0103;
    let end = apk.len() - 22;
    let list = u32_at(apk, end + 16).ok_or("no list in the app")?;
    // Everything in pieces of 1 MB, each with its own sum, then a sum of those.
    // The end record is summed as it was: pointing at where the list started.
    let mut sums = Vec::new();
    let mut n = 0u32;
    for part in [&apk[..list], &apk[list..end], &apk[end..]] {
        for c in part.chunks(1 << 20) {
            sums.extend(sha256(&[&[0xa5], &(c.len() as u32).to_le_bytes(), c]));
            n += 1;
        }
    }
    let digest = sha256(&[&[0x5a], &n.to_le_bytes(), &sums]);
    let cert = fs::read(&key.1).map_err(|e| e.to_string())?;
    let algo = RSA_SHA256.to_le_bytes();
    let signed = [sized(&sized(&[&algo[..], &sized(&digest)].concat())), sized(&sized(&cert)), sized(&[])].concat();
    let sig = openssl(&["dgst", "-sha256", "-sign"], &key.0, &signed)?;
    let public = openssl(&["pkey", "-pubout", "-outform", "DER", "-in"], &key.0, &[])?;
    let signer = [sized(&signed), sized(&sized(&[&algo[..], &sized(&sig)].concat())), sized(&public)].concat();
    let value = sized(&sized(&signer));
    let pair = [&(value.len() as u64 + 4).to_le_bytes()[..], &0x7109_871au32.to_le_bytes(), &value].concat();
    let size = (pair.len() + 24) as u64;
    let block = [&size.to_le_bytes()[..], &pair, &size.to_le_bytes(), b"APK Sig Block 42"].concat();
    let mut out = [&apk[..list], &block, &apk[list..]].concat();
    let at = out.len() - 6;
    out[at..at + 4].copy_from_slice(&((list + block.len()) as u32).to_le_bytes());
    Ok(out)
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa,
        0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
        0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut m = parts.concat();
    let bits = (m.len() as u64) * 8;
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend(bits.to_be_bytes());
    for b in m.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, c) in b.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes(c.try_into().expect("four bytes"));
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let t2 = s0.wrapping_add((v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]));
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        h.iter_mut().zip(v).for_each(|(a, b)| *a = a.wrapping_add(b));
    }
    let mut out = [0; 32];
    h.iter().enumerate().for_each(|(i, x)| out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<!doctype html><html><head><title>Plant Care &amp; Co</title><meta name=\"theme-color\" content=\"#2F7D4F\"><link rel=\"icon\" href=\"data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><circle cx='12' cy='12' r='9' fill='white'/></svg>\"></head><body><h1>Plants</h1></body></html>";

    #[test]
    fn sums_match() {
        let hex = |b: [u8; 32]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(hex(sha256(&[b"abc"])), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(sha256(&[&[b'a'; 1000]])), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    }

    #[test]
    fn the_page_says_what_the_app_is() {
        let a = about(PAGE, Path::new("/x/plants-v3.apk"));
        assert_eq!((a.name.as_str(), a.color.as_str(), a.internet), ("Plant Care & Co", "#2F7D4F", false));
        assert!(a.icon.ends_with("</svg>"), "{}", a.icon);
        assert_eq!(app_id(Path::new("/x/plant-care-v3.apk")), app_id(Path::new("plant-care.html")));
        assert_eq!(about("<p>hi", Path::new("tip-calculator.apk")).name, "Tip Calculator");
    }

    /// A key a power cut left empty would stop every app from then on.
    #[test]
    fn a_damaged_key_is_put_aside_for_a_new_one() {
        if !util::have("openssl") {
            eprintln!("skipped: no openssl here");
            return;
        }
        let d = std::env::temp_dir().join(format!("discovery-apk-key-{}", std::process::id()));
        let f = d.join("a.apk");
        make(&d, &f, PAGE).unwrap();
        let keys = localai::data_dir(&d).join("android-key");
        let first = fs::read(keys.join("cert.der")).unwrap();
        make(&d, &f, PAGE).unwrap();
        assert_eq!(fs::read(keys.join("cert.der")).unwrap(), first, "a good key stays");
        for n in ["key.pem", "cert.der"] {
            fs::write(keys.join(n), "").unwrap();
            make(&d, &f, PAGE).unwrap_or_else(|e| panic!("{n}: {e}"));
            assert!(keys.join(format!("{n}.damaged")).exists());
            assert!(fs::metadata(keys.join(n)).unwrap().len() > 0, "{n}");
        }
        let _ = fs::remove_dir_all(&d);
    }

    /// Whole when it's made: the sums, the signature and the manifest are
    /// checked by Android's own tools where they are (the Android shell
    /// workflow, which also installs it in an emulator).
    #[test]
    fn an_app_is_made_and_signed() {
        if !util::have("openssl") {
            eprintln!("skipped: no openssl here");
            return;
        }
        let d = std::env::var_os("DISCOVERY_KEEP_APK").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join(format!("discovery-apk-{}", std::process::id())));
        fs::create_dir_all(&d).unwrap();
        let f = d.join("plant-care.apk");
        let apk = make(&d, &f, PAGE).unwrap();
        fs::write(&f, &apk).unwrap();
        let files = unzip(&apk).unwrap();
        let get = |n: &str| files.iter().find(|x| x.0 == n).map(|x| x.1.clone()).unwrap();
        assert!(String::from_utf8(get("assets/index.html")).unwrap().contains("viewport"));
        let m = get("AndroidManifest.xml");
        let has = |s: &str| m.windows(s.len() * 2).any(|w| w == s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
        assert!(has("local.discovery.appplantcare") && has("Plant Care & Co") && !has("android.permission.INTERNET"));
        // Another version is signed with the same key.
        let before = fs::read(d.join(".local/share/discovery/local-ai/android-key/cert.der")).ok();
        make(&d, &f, PAGE).unwrap();
        assert_eq!(before, fs::read(d.join(".local/share/discovery/local-ai/android-key/cert.der")).ok());
        if std::env::var_os("DISCOVERY_KEEP_APK").is_none() {
            let _ = fs::remove_dir_all(&d);
        }
    }

    /// Any page as an app, beside it: DISCOVERY_APK_PAGE=page.html
    #[test]
    #[ignore = "makes an app out of a page you name"]
    fn one_from_a_page() {
        let from = PathBuf::from(std::env::var_os("DISCOVERY_APK_PAGE").expect("DISCOVERY_APK_PAGE"));
        let to = from.with_extension("apk");
        fs::write(&to, make(from.parent().unwrap(), &to, &fs::read_to_string(&from).unwrap()).unwrap()).unwrap();
    }

    #[test]
    fn a_flat_icon_is_a_whole_png() {
        let p = flat("#2F7D4F");
        assert_eq!(crate::localai_doc::picture_size(&p), Some((1, 1)));
    }
}
