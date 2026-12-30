//! Forge's offline Rust kit: everything it takes to make a COSMIC app in Rust
//! without internet. Fetched only when the person asks for it, as one of
//! Local AI's add-ons (localai_addons), and described in docs/RUST-KIT.md.
//!
//!   rust/      Rust's compiler, cargo, standard library and documentation
//!   cc/        a C compiler and linker, which Rust needs to put a program together
//!   app/       our own part:
//!     bin/       `cc` and `pkg-config`, which start the ones in cc/
//!     cargo/     cargo's settings: crates come from vendor/, never the internet
//!     vendor/    the source of every crate, with its licence
//!     starter/   the app a new one begins as
//!     HOWTO.md   how to write one, for the model
//!   warm/      the starter's crates compiled, made here as the last step
//!
//! Nothing in it is written to once it is ready, so a build in a sealed box
//! can have it read-only.

use crate::localai_addons::{self as addons, Addon, Part, Unpack};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const KEY: &str = "rust";
/// The version of our part, in data/rust-kit/VERSION.
const KIT: &str = "1";
const OURS_SHA256: &str = "d6fe0d5c75fb10dad678624d61d609acdef240df3f01fe484ecdfdcb1d0f5075";
const OURS_BYTES: u64 = 51_655_957;
/// What all of it takes on the drive once it is ready.
const TAKES: u64 = 3_700_000_000;

/// Rust 1.101.0, from its own servers (addresses that never change).
const RUST_DAY: &str = "https://static.rust-lang.org/dist/2026-12-24";
const RUST: [(&str, &str, u64); 7] = [
    ("rustc-1.101.0-x86_64-unknown-linux-gnu.tar.xz", "e4b015cbd2cc8abd44ab79e97f813e9f6053069ef1cb3093829d2f25e1a6baed", 84_501_412),
    ("cargo-1.101.0-x86_64-unknown-linux-gnu.tar.xz", "3e345d27736d3fd84da125f6d9023c493bceaa3a8a6d5007cb3988a28fbca20e", 10_823_024),
    ("rust-std-1.101.0-x86_64-unknown-linux-gnu.tar.xz", "6114df92459b012144a6cdefd7779549344a115cb145d55541a51cba7719b3b4", 31_844_388),
    ("rust-docs-1.101.0-x86_64-unknown-linux-gnu.tar.xz", "55e7ec0ccd9b87d898077717ed8486b3641bdc87249170727905b13d29a4f10c", 25_171_884),
    ("rust-src-1.101.0.tar.xz", "3b07a7dead424a5f21ed8a09e5b6547180db934f1236b89ad3cd72a2df677256", 6_031_636),
    ("clippy-1.101.0-x86_64-unknown-linux-gnu.tar.xz", "f5c4516c2e69d95a10ee2103d723470654b9b8ab17c499827736df52299ea40f", 5_292_428),
    ("rustfmt-1.101.0-x86_64-unknown-linux-gnu.tar.xz", "e7e9e6336f64abfb6931ebf86fe53f0f5a335d9f839b7e0f8e0a50ad2ea98e05", 2_522_384),
];
/// Pages nobody building an app needs: chip instructions one by one (a
/// quarter of a gigabyte), the source as pages, embedded and unstable Rust.
const RUST_SKIP: &[&str] = &["*/html/core/arch", "*/html/core/arch/*", "*/html/src", "*/html/src/*", "*/html/embedded-book", "*/html/embedded-book/*", "*/html/unstable-book", "*/html/unstable-book/*", "*/manifest.in"];

/// The C compiler, from the Arch Linux Archive, which keeps every version.
const ARCH: &str = "https://archive.archlinux.org/packages";
const ARCH_PARTS: [(&str, &str, u64); 9] = [
    ("g/gcc/gcc-16.2.1+r23+gd564253eb6c8-1-x86_64.pkg.tar.zst", "1d79371ccf3138e3c172dd83b51560687b65ab824c1ad7e9cb41b7857ed9c55f", 60_743_018),
    ("b/binutils/binutils-2.47-4-x86_64.pkg.tar.zst", "d9508ad848fd6c31473ac0925cf8c3ec0d2a71bbbb5c7e39274186338a285660", 8_594_742),
    ("l/libmpc/libmpc-1.4.1-1-x86_64.pkg.tar.zst", "880bdba957ebe5136449c7b61821e92628d7bdd43f370e5a0818d229372d3851", 94_077),
    ("m/mpfr/mpfr-4.2.2-1-x86_64.pkg.tar.zst", "e765082b2c3260550887ccf34f6f0d24289fc5ca8c0949eb5c2e9937272ea80f", 447_319),
    ("g/gmp/gmp-6.3.0-3-x86_64.pkg.tar.zst", "2969061e117d2a8c19d89427b0b88e1c956a6269bc0602087d41aecd15097064", 453_294),
    ("l/libisl/libisl-0.28-1-x86_64.pkg.tar.zst", "e72fd1165d674f440ff9882b514c999423098a5852ea41fa692db65f391c98c1", 980_886),
    ("j/jansson/jansson-2.15.1-1-x86_64.pkg.tar.zst", "ff1ff9da9ec0520b30cc4add6160ba5a171d9a478408863a2d99b61f5bb9866b", 94_532),
    ("l/libelf/libelf-0.197-1-x86_64.pkg.tar.zst", "f8341a1e281ffd294d81891c95dfcd7cbcf9b5527b160d4b54848ec79a19abc1", 734_261),
    ("p/pkgconf/pkgconf-3.0.11-1-x86_64.pkg.tar.zst", "da534ddab613748216815fbe9b2dfe7cebe8fec913cbc2da90033e84cf7d7d54", 125_199),
];
/// 32-bit programs, plugins and link-time optimizing for C: not needed here.
const ARCH_SKIP: &[&str] = &[".*", "*/x86_64-pc-linux-gnu/*/32", "*/x86_64-pc-linux-gnu/*/32/*", "*/x86_64-pc-linux-gnu/*/plugin", "*/x86_64-pc-linux-gnu/*/plugin/*", "*/lto1", "usr/lib32", "usr/lib32/*", "usr/share/info*", "usr/share/man*", "usr/share/locale*"];

/// All of it, for Get in Forge's settings.
pub fn addon() -> Addon {
    let mut parts: Vec<Part> = RUST.iter().map(|(f, sha256, bytes)| Part { url: format!("{RUST_DAY}/{f}"), sha256, bytes: *bytes, unpack: Unpack::Merge { into: "rust", strip: 2, keep: &[], skip: RUST_SKIP } }).collect();
    parts.extend(ARCH_PARTS.iter().map(|(f, sha256, bytes)| Part { url: format!("{ARCH}/{f}"), sha256, bytes: *bytes, unpack: Unpack::Merge { into: "cc", strip: 0, keep: &[], skip: ARCH_SKIP } }));
    parts.push(Part { url: format!("https://github.com/myopic-menace/discoveryos/releases/download/rust-kit-{KIT}/discovery-rust-kit-{KIT}.tar.zst"), sha256: OURS_SHA256, bytes: OURS_BYTES, unpack: Unpack::Merge { into: "app", strip: 0, keep: &[], skip: &[] } });
    Addon { key: KEY, name: "Rust kit", parts, takes: TAKES, finish: Some(make_ready), terms: None }
}

// ---------------------------------------------------------------- the kit in use

/// The kit, once it is whole.
#[derive(Debug, Clone, PartialEq)]
pub struct Kit {
    /// Its real folder, with links followed: a sealed box needs only this one, read-only.
    pub root: PathBuf,
}

/// The kit on this computer, or None unless it is whole and was made ready.
pub fn ready(home: &Path) -> Option<Kit> {
    let root = addons::dir(home, KEY).canonicalize().ok()?;
    addons::ready(home, KEY).then_some(Kit { root })
}

/// Is every part this version needs there? The compiled crates count only in
/// the place they were made: cargo makes them anew once the kit has moved.
pub fn whole(d: &Path) -> bool {
    let here = d.canonicalize().map(|p| p.display().to_string()).unwrap_or_default();
    addons::left_in(d, &addon()) == 0 && ["rust/bin/cargo", "cc/usr/bin/gcc", "app/vendor", "app/starter/Cargo.toml"].iter().all(|p| d.join(p).exists()) && fs::read_to_string(d.join(WARM).join(MADE_AT)).is_ok_and(|p| p == here)
}

const WARM: &str = "warm";
const MADE_AT: &str = ".made-at";

#[derive(Deserialize)]
struct Offered {
    crates: Vec<OfferedCrate>,
}

#[derive(Deserialize)]
struct OfferedCrate {
    name: String,
    version: String,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default = "yes")]
    default_features: bool,
}

fn yes() -> bool {
    true
}

impl Kit {
    /// What cargo needs in its surroundings to work without internet. HOME
    /// must be a folder that can be written to; nothing in the kit is.
    pub fn env(&self) -> Vec<(String, String)> {
        let at = |p: &str| self.root.join(p).display().to_string();
        vec![
            ("PATH".into(), format!("{}:{}:/usr/bin", at("app/bin"), at("rust/bin"))),
            ("CARGO_HOME".into(), at("app/cargo")),
            ("CARGO_NET_OFFLINE".into(), "true".into()),
            ("LANG".into(), "C.UTF-8".into()),
        ]
    }

    /// The app a new one begins as: copy the folder.
    pub fn starter(&self) -> PathBuf {
        self.root.join("app/starter")
    }

    /// A target folder with the starter's crates compiled: copy it into a new
    /// app, and only the app itself is left to build.
    pub fn warm(&self) -> Option<PathBuf> {
        Some(self.root.join(WARM)).filter(|p| p.join("debug").is_dir())
    }

    /// How to write an app with it, short enough for every question.
    pub fn howto(&self) -> String {
        fs::read_to_string(self.root.join("app/HOWTO.md")).unwrap_or_default()
    }

    /// The crates an app may add to its Cargo.toml: (name, version).
    pub fn crates(&self) -> Vec<(String, String)> {
        let l: Option<Offered> = fs::read(self.root.join("app/kit.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        l.map(|l| l.crates.into_iter().map(|c| (c.name, c.version.split('+').next().unwrap_or("").to_string())).collect()).unwrap_or_default()
    }

    /// The line of Cargo.toml for a crate the kit has, by its name in code.
    pub fn crate_line(&self, name: &str) -> Option<String> {
        let l: Offered = serde_json::from_slice(&fs::read(self.root.join("app/kit.json")).ok()?).ok()?;
        let c = l.crates.into_iter().find(|c| c.name.replace('-', "_") == name)?;
        let plain = if c.default_features { "" } else { ", default-features = false" };
        let with = if c.features.is_empty() { String::new() } else { format!(", features = {}", serde_json::to_string(&c.features).ok()?) };
        Some(format!("{} = {{ version = \"{}\"{plain}{with} }}", c.name, c.version.split('+').next().unwrap_or("")))
    }

    /// Rust's own book and reference, to read in a browser.
    pub fn book(&self) -> PathBuf {
        self.root.join("rust/share/doc/rust/html/index.html")
    }

    pub fn limits(&self) -> &'static str {
        LIMITS
    }

    /// A few short passages about the names in `words` (a question, or what
    /// the compiler said): (title, text), the most useful first.
    pub fn find_docs(&self, words: &str) -> Vec<(String, String)> {
        docs::find(self, words)
    }
}

/// What can't be made with the kit alone, in words for the model and the person.
pub const LIMITS: &str = "The kit makes desktop apps for this computer (64-bit Linux, COSMIC). Without internet it can't: \
use a crate that isn't in its list (an app that truly needs one waits until there is internet), use a newer version of a crate or of Rust, \
make apps for Windows, macOS or Android, or use a system library this computer doesn't have. \
An app that shows things from the web builds, but has nothing to show without internet. \
Run in its sealed box, an app makes no sound and can't reach the web.";

// ---------------------------------------------------------------- the last step

/// Build the starter once, sealed off and without internet, and let it draw
/// its window. That compiles its crates for every app after it, and shows
/// that the kit works on this computer. Stopped halfway it carries on.
fn make_ready(d: &Path, stop: &AtomicBool) -> std::result::Result<(), String> {
    let kit = Kit { root: d.to_path_buf() };
    let here = d.display().to_string();
    if fs::read_to_string(d.join(WARM).join(MADE_AT)).is_ok_and(|p| p == here) {
        return Ok(());
    }
    let (work, warm) = (d.join(".making"), d.join(WARM));
    let bad = |e: std::io::Error| format!("The kit is here but couldn't be made ready: {e}");
    let _ = fs::remove_dir_all(work.join("app"));
    fs::create_dir_all(work.join("target")).map_err(bad)?;
    let _ = fs::remove_dir_all(&warm);
    if !Command::new("cp").arg("-r").arg(kit.starter()).arg(work.join("app")).status().is_ok_and(|s| s.success()) {
        return Err("The kit is here but its starter app couldn't be copied. Is the drive full?".into());
    }
    let log = work.join("said.txt");
    for what in [vec!["cargo", "build", "--offline"], vec!["../target/debug/starter", "--look", "../look.png"]] {
        let said = fs::File::create(&log).map_err(bad)?;
        let mut c = sealed(&kit, &work);
        c.args(what).stdin(Stdio::null()).stdout(Stdio::null()).stderr(said);
        let mut child = c.spawn().map_err(|e| format!("The kit is here but its sealed box couldn't start: {e}"))?;
        let ok = loop {
            if stop.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Stopped.".into());
            }
            match child.try_wait() {
                Ok(Some(s)) => break s.success(),
                Ok(None) => std::thread::sleep(Duration::from_millis(200)),
                Err(e) => return Err(bad(e)),
            }
        };
        if !ok {
            let all = fs::read_to_string(&log).unwrap_or_default();
            let last = all.lines().rev().find(|l| l.trim_start().starts_with("error")).or(all.lines().rev().find(|l| !l.trim().is_empty())).unwrap_or("").trim().to_string();
            return Err(format!("The kit is here, but its starter app didn't build on this computer: {last}"));
        }
    }
    // Only the crates are kept, not the starter's own pieces.
    let _ = fs::remove_dir_all(work.join("target/debug/incremental"));
    fs::rename(work.join("target"), &warm).map_err(bad)?;
    crate::util::settle_all(); // a power cut can't leave it said to be made and empty
    fs::write(warm.join(MADE_AT), here).map_err(bad)?;
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

/// A box with the system and the kit to read, one folder to write in, and no internet.
fn sealed(kit: &Kit, work: &Path) -> Command {
    let mut c = Command::new("nice");
    c.args(["bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib", "/lib64", "--ro-bind-try", "/etc/fonts", "/etc/fonts", "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]);
    c.arg("--ro-bind").arg(&kit.root).arg(&kit.root).arg("--bind").arg(work).arg(work).arg("--chdir").arg(work.join("app"));
    c.args(["--clearenv", "--setenv", "HOME", "/tmp", "--setenv", "CARGO_TARGET_DIR"]).arg(work.join("target"));
    for (k, v) in kit.env() {
        c.args(["--setenv", &k, &v]);
    }
    c
}

mod docs {
    //! Looking things up in the kit: what a type or function is, from the
    //! crates' own sources and Rust's, where the words about it are.
    use super::*;

    /// Longest passage handed to a model, in characters.
    const LONG: usize = 1_400;

    pub fn find(kit: &Kit, words: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for code in error_codes(words).into_iter().take(2) {
            if let Some(t) = explained(kit, &code) {
                out.push((format!("Rust's explanation of {code}"), t));
            }
        }
        let names = names_in(words);
        if names.is_empty() {
            return out;
        }
        // Where the answer most likely is comes first.
        let vendor = kit.root.join("app/vendor");
        let have: Vec<String> = fs::read_dir(&vendor).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        let offered: Vec<String> = kit.crates().into_iter().map(|c| c.0).collect();
        let mut places: Vec<(String, PathBuf)> = Vec::new();
        for want in ["libcosmic", "iced_widget", "iced_core", "iced_runtime", "iced_futures", "iced_graphics", "cosmic-theme"].iter().map(|s| s.to_string()).chain(offered) {
            for h in have.iter().filter(|h| h.strip_prefix(&want).and_then(|r| r.strip_prefix('-')).is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))) {
                places.push((want.clone(), vendor.join(h).join("src")));
            }
        }
        for s in ["std", "alloc", "core"] {
            places.push((s.into(), kit.root.join(format!("rust/lib/rustlib/src/rust/library/{s}/src"))));
        }
        // A crate named in the words goes to the front.
        places.sort_by_key(|(c, _)| !words.contains(&format!("{}::", c.replace('-', "_"))));
        for (krate, dir) in places {
            if out.len() >= 5 {
                break;
            }
            let mut files = Vec::new();
            rust_files(&dir, &mut files, 8);
            let mut best: Vec<(String, String)> = Vec::new();
            for f in files {
                let Ok(text) = fs::read_to_string(&f) else { continue };
                for name in &names {
                    if !text.contains(name.as_str()) || out.iter().any(|(t, _)| t.starts_with(&format!("{name} in "))) {
                        continue;
                    }
                    // Of several with one name, the one that says the most: a
                    // text field rather than the list of its looks.
                    if let Some(p) = passage(&text, name) {
                        match best.iter_mut().find(|(n, _)| n == name) {
                            Some(b) if b.1.len() < p.len() => b.1 = p,
                            Some(_) => {}
                            None => best.push((name.clone(), p)),
                        }
                    }
                }
            }
            out.extend(best.into_iter().map(|(n, p)| (format!("{n} in {krate}"), p)));
        }
        out.truncate(5);
        out
    }

    fn error_codes(words: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for w in words.split(|c: char| !c.is_ascii_alphanumeric()) {
            if w.len() == 5 && w.starts_with('E') && w[1..].bytes().all(|b| b.is_ascii_digit()) && !out.iter().any(|x| x == w) {
                out.push(w.to_string());
            }
        }
        out
    }

    /// Names worth looking up: what stands in `backticks` when anything does,
    /// else words written like code. At most six.
    pub(super) fn names_in(words: &str) -> Vec<String> {
        let ticked: Vec<&str> = words.split('`').skip(1).step_by(2).collect();
        let from: Vec<&str> = if ticked.is_empty() { vec![words] } else { ticked };
        let common = ["self", "Self", "str", "String", "Option", "Some", "None", "Result", "Vec", "Box", "Element", "Msg", "App", "the", "crate", "std", "impl", "dyn", "mut", "let", "fn", "pub", "use"];
        let mut out: Vec<String> = Vec::new();
        for part in from.iter().flat_map(|w| w.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')) {
            let like_code = !words.contains('`') && (part.contains('_') || part.chars().skip(1).any(|c| c.is_ascii_uppercase()) || words.contains(&format!("{part}(")) || words.contains(&format!("::{part}")));
            if part.len() > 2 && !part.starts_with(|c: char| c.is_ascii_digit()) && !common.contains(&part) && (words.contains('`') || like_code) && !out.iter().any(|x| x == part) {
                out.push(part.to_string());
            }
        }
        out.truncate(6);
        out
    }

    fn rust_files(d: &Path, out: &mut Vec<PathBuf>, deep: u8) {
        let mut here: Vec<_> = fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
        here.sort();
        for p in here {
            if p.is_dir() {
                if deep > 0 && !p.ends_with("tests") && !p.ends_with("benches") {
                    rust_files(&p, out, deep - 1);
                }
            } else if p.extension().is_some_and(|e| e == "rs") {
                out.push(p);
            }
        }
    }

    /// Does this line make something public called `name`? What it is.
    fn makes(line: &str, name: &str) -> Option<&'static str> {
        let l = line.trim_start();
        let l = l.strip_prefix("pub ").or_else(|| l.strip_prefix("macro_rules! ").map(|_| l))?;
        let mut w = l.split(|c: char| c.is_whitespace() || "(<{;:=".contains(c)).filter(|w| !w.is_empty());
        let mut kind = w.next()?;
        while matches!(kind, "const" | "async" | "unsafe" | "extern") {
            let n = w.next()?;
            if kind == "const" && n == name {
                return Some("const");
            }
            kind = n;
        }
        let kind = ["fn", "struct", "enum", "trait", "type", "mod", "macro_rules!", "static"].into_iter().find(|k| *k == kind)?;
        (w.next()? == name && kind != "mod").then_some(kind)
    }

    /// The words above it, how it is written, and for a type what can be done with it.
    pub(super) fn passage(text: &str, name: &str) -> Option<String> {
        let lines: Vec<&str> = text.lines().collect();
        let (at, kind) = lines.iter().enumerate().find_map(|(i, l)| Some((i, makes(l, name)?)))?;
        let above: Vec<&str> = lines[..at].iter().rev().take_while(|l| matches!(l.trim_start().get(..2), Some("//" | "#[")) || l.trim() == ")]").copied().collect();
        let mut said: Vec<&str> = above.iter().rev().filter_map(|l| l.trim_start().strip_prefix("///")).map(|l| l.strip_prefix(' ').unwrap_or(l)).collect();
        said.truncate(14);
        let mut out = said.join("\n");
        out.push_str("\n\n");
        out.push_str(&signature(&lines[at..], matches!(kind, "struct" | "enum")));
        if matches!(kind, "struct" | "enum" | "trait") {
            let own = methods(&lines, name);
            if !own.is_empty() {
                out.push_str("\n\n");
                out.push_str(&own.join("\n"));
            }
        }
        let out = out.trim();
        Some(out.char_indices().nth(LONG).map(|(i, _)| format!("{}\u{2026}", &out[..i])).unwrap_or_else(|| out.to_string()))
    }

    /// From its first line up to its body; a type with what it holds.
    fn signature(lines: &[&str], body: bool) -> String {
        let mut out = Vec::new();
        for l in lines.iter().take(24) {
            let end = l.trim_end();
            if !body && end.ends_with('{') {
                out.push(end.trim_end_matches('{').trim_end());
                break;
            }
            out.push(end);
            if end.ends_with(';') || body && (end == "}" || end.ends_with('}') && out.len() == 1) {
                break;
            }
        }
        out.join("\n")
    }

    /// `pub fn` lines in the `impl` blocks of `name`, on one line each.
    fn methods(lines: &[&str], name: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut inside = false;
        for (i, l) in lines.iter().enumerate() {
            if l.starts_with("impl") {
                let head = l.split(" for ").last().unwrap_or(l);
                inside = !l.contains(" for ") && head.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|w| w == name);
            } else if *l == "}" {
                inside = false;
            } else if inside && l.trim_start().starts_with("pub ") && l.contains("fn ") && out.len() < 30 {
                out.push(signature(&lines[i..], false).split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }
        out
    }

    /// Rust's own page on an error, as plain words.
    fn explained(kit: &Kit, code: &str) -> Option<String> {
        let page = fs::read_to_string(kit.root.join(format!("rust/share/doc/rust/html/error_codes/{code}.html"))).ok()?;
        let main = page.split("<main>").nth(1)?.split("</main>").next()?;
        let mut out = String::new();
        let mut tag = false;
        for c in main.chars() {
            match c {
                '<' => tag = true,
                '>' if tag => tag = false,
                c if !tag => out.push(c),
                _ => {}
            }
        }
        for (a, b) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&#x27;", "'"), ("&amp;", "&")] {
            out = out.replace(a, b);
        }
        // Lines that only make an example compile.
        let out: Vec<&str> = out.lines().filter(|l| !l.starts_with("#![allow")).collect();
        let out = out.join("\n");
        let out = out.trim();
        Some(out.chars().take(LONG).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_in_it_is_pinned_and_sized() {
        let a = addon();
        assert!(a.parts.iter().all(|p| p.sha256.len() == 64 && p.url.starts_with("https://") && matches!(p.unpack, Unpack::Merge { .. })));
        assert!(a.bytes() > 200_000_000 && a.bytes() < 400_000_000, "{}", a.bytes());
        // Every file has a name of its own: a stamp is named after it.
        let mut names: Vec<&str> = a.parts.iter().filter_map(|p| p.url.rsplit('/').next()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), a.parts.len());
        assert!(ready(Path::new("/nowhere")).is_none());
    }

    #[test]
    fn the_names_worth_looking_up_are_found() {
        assert_eq!(docs::names_in("no method named `on_presed` found for struct `Button<'a, _>` in the current scope"), ["on_presed", "Button"]);
        assert_eq!(docs::names_in("how does text_input work with TextInput"), ["text_input", "TextInput"]);
        assert!(docs::names_in("make the list longer please").is_empty());
    }

    #[test]
    fn a_passage_says_what_it_is_and_how_it_is_written() {
        let t = "/// Not this one.\npub fn dropdown_old() {}\n\n/// Pick one of a few.\n///\n/// Closes by itself.\n#[must_use]\npub fn dropdown<'a>(\n    all: &'a [&'a str],\n) -> Dropdown<'a> {\n    body()\n}\n\npub struct Dropdown<'a> {\n    all: &'a [&'a str],\n}\n\nimpl<'a> Dropdown<'a> {\n    /// Its width.\n    pub fn width(mut self, w: f32) -> Self {\n        self\n    }\n    fn hidden(&self) {}\n}\n\nimpl Drop for Dropdown<'_> {\n    fn drop(&mut self) {}\n}\n";
        let f = docs::passage(t, "dropdown").unwrap();
        assert!(f.starts_with("Pick one of a few.") && f.contains(") -> Dropdown<'a>") && !f.contains("body()") && !f.contains("Not this one"), "{f}");
        let s = docs::passage(t, "Dropdown").unwrap();
        assert!(s.contains("pub fn width(mut self, w: f32) -> Self") && !s.contains("hidden"), "{s}");
        assert_eq!(docs::passage(t, "width_of"), None);
    }

    /// With a real kit: DISCOVERY_TRY_KIT=its folder (a copy of the kit that
    /// is made ready there), as tests/vm does in a computer without internet.
    #[test]
    #[ignore]
    fn a_real_kit_is_made_ready_and_answers() {
        let Some(d) = std::env::var_os("DISCOVERY_TRY_KIT").map(PathBuf::from) else { return };
        make_ready(&d, &AtomicBool::new(false)).unwrap();
        let kit = Kit { root: d };
        assert!(kit.warm().is_some());
        for w in ["`on_press_maybe`", "error[E0382]: borrow of moved value", "`TextInput`", "`dropdown`", "chrono::Local::now", "`Subscription`", "`Connection`"] {
            let at = std::time::Instant::now();
            let r = kit.find_docs(w);
            println!("== {w} ({:?})", at.elapsed());
            for (t, x) in &r {
                println!("-- {t}\n{x}");
            }
            assert!(!r.is_empty(), "{w}");
        }
    }
}
