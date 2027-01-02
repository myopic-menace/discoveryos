//! Forge's compiled apps: a COSMIC app in Rust, an Android app in Java.
//!
//! Both are built with a kit that was fetched on purpose and holds all it
//! takes, so there's no internet in it anywhere. The app's files are copied
//! into a scratch folder; only that folder is seen by the sealed box the
//! compiler and the app run in (localai_box). A test is a list of steps a
//! person would do, which the kit's own `look` does without a screen.

use crate::localai_box::{take, Ran, Sealed};
use crate::localai_build::{self as build, Files, Kind, Project, Tried};
use crate::{localai_kit, localai_kit_android as droid};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

/// The scratch folder as the box knows it: always the same, so what was
/// compiled in it stays good.
const WORK: &str = "/work";
const LONGEST_BUILD: u64 = 1200;
/// Most runs of the app for one try.
const RUNS: usize = 40;

/// Is what this kind of app is built with on this computer?
pub fn ready(home: &Path, kind: Kind) -> bool {
    match kind {
        Kind::Cosmic => localai_kit::ready(home).is_some() && crate::localai_box::there(),
        Kind::Native | Kind::Own => crate::localai_addons::ready(home, droid::KEY) && crate::localai_box::there(),
        _ => true,
    }
}

/// How to write one: goes with every piece.
pub fn how(home: &Path, kind: Kind) -> String {
    match kind {
        Kind::Cosmic => localai_kit::ready(home).map(|k| format!("{}\n\nThe crates there are (name version), for [dependencies] in Cargo.toml; no others can be had:\n{}\nDates, months and days between are chrono's work (add `chrono` to Cargo.toml), never worked out by hand.\n", // The first kit says to change main.rs, which is laid down here.
            k.howto().replace("`src/rules.rs`, and `mod rules;` in `main.rs` under `mod app;`", "`src/app/rules.rs`, with `mod rules;` at the top of `app.rs`"), k.crates().iter().map(|(n, v)| format!("{n} {v}")).collect::<Vec<_>>().join(", "))).unwrap_or_default() + &STEPS.replace(IN_IT, BESIDE_IT) + "\n" + NO_LISTS,
        _ => droid::ready(home).map(|k| format!("{}\n\n{}\n", k.howto().split("\n## The commands").next().unwrap_or("").trim(), k.limits())).unwrap_or_default() + &steps(),
    }
}

/// How a test finds a field: Android's kit knows it by its hint as well.
const IN_IT: &str = "the words beside or in the field";
const BESIDE_IT: &str = "the words beside or over the field, so give each field such words and not only a placeholder (`settings::item(\"Title\", text_input(\u{2026}))`, or a caption over it); only a search field goes by the words in it";

/// The kit's `look` neither sees nor opens a dropdown.
const NO_LISTS: &str = "A test can't see or open a `dropdown`. For up to five choices use buttons in a row, quicker for the person, and a test can press them: `let b = if self.order == i { button::suggested(words) } else { button::standard(words) }; r = r.push(b.on_press(Msg::Order(i)));` for each choice. Leave a dropdown's choice out of the tests.";

/// A step that fills in the search field by the words in it, which is all
/// that such a field has. When it's the only field in the window, that's it.
fn by_search(steps: &[String], e: &str, f: &Files) -> Option<Vec<String>> {
    let which = e.split_once("no field \"")?.1;
    let (which, rest) = which.split_once("\". The window has ")?;
    let there = f.iter().filter(|(n, _)| n.ends_with(".rs")).flat_map(|(_, t)| t.split("search_input(\"").skip(1)).filter_map(|t| t.split('"').next()).any(|w| w.to_lowercase().contains(&which.to_lowercase()));
    if which.is_empty() || !there || !rest.starts_with("1 ") {
        return None;
    }
    let mut out = steps.to_vec();
    let at = out.iter().rposition(|s| s.strip_prefix("fill ").and_then(|s| s.split_once('=')).is_some_and(|(w, _)| w.trim() == which))?;
    out[at] = format!("fill 1 ={}", out[at].split_once('=')?.1);
    Some(out)
}

/// The tests both kinds have.
const STEPS: &str = r#"
TESTS
2 to 4 short tests for each piece, as steps a person does. Each starts on the app as it opens with nothing kept, so a test makes what it needs itself. One step on a line, nothing else:

### TESTS
```
test: a thing can be added and is still there later
press Add
fill Name = Milk
press Save
see Milk
gone Nothing here yet
open again
see Milk
```

press: the words on the button ("press Edit #2" is the second one; a button without words is "press (icon 1)", counted from the top). fill: the words beside or in the field, = what is typed. key: Enter, Escape, Space, Tab, ArrowLeft or a letter. see and gone: words that must be, or must not be, in the window then. open again: the app is closed and opened, with what it kept."#;

/// The files a new app begins with: the kit's starter under its own name.
pub fn begin(home: &Path, p: &Project) -> Result<Files, String> {
    if p.kind == Kind::Own {
        return Ok(Files::new());
    }
    if p.kind == Kind::Native {
        let kit = droid::ready(home).ok_or(GONE)?;
        let mut f = build::read_folder(&kit.starter());
        // Its own tests are about the starter's notes.
        f.retain(|n, _| !n.starts_with("test/") && !p.ready.contains(n));
        f.insert("app.properties".into(), about_it(p));
        return Ok(f);
    }
    let kit = localai_kit::ready(home).ok_or("The Rust kit isn't on this computer. Get it in Settings \u{203a} Forge.")?;
    let mut f = Files::new();
    let read = |n: &str| fs::read_to_string(kit.starter().join(n)).map_err(|e| format!("The kit's starter app couldn't be read: {e}"));
    f.insert("Cargo.toml".into(), read("Cargo.toml")?.replacen("name = \"starter\"", &format!("name = \"{}\"", package(p)), 1));
    f.insert("src/main.rs".into(), read("src/main.rs")?);
    let name: String = p.name.chars().filter(|c| !matches!(c, '"' | '\\')).collect();
    f.insert("src/app.rs".into(), read("src/app.rs")?.replacen("org.example.Starter", &app_id(p), 1).replacen("TITLE: &str = \"Starter\"", &format!("TITLE: &str = \"{name}\""), 1));
    Ok(f)
}

const GONE: &str = "The Android kit isn't on this computer any more. Get it again in Settings \u{203a} Forge.";

/// What the phone knows it by. The number goes up with every version made.
fn about_it(p: &Project) -> String {
    let name: String = p.name.chars().filter(|c| !matches!(c, '\\' | '\n')).collect();
    format!("id={}\nname={name}\nversion=1.{}\ncode={}\n", app_id(p), p.version, p.version + 1)
}

/// One of the Android kit's commands on a folder, which it can only read:
/// what it said, and whether it went well. OUT is seen as /out.
pub(crate) fn android(home: &Path, app: &Path, out: &Path, words: &[&str], seconds: u64, stop: &AtomicBool) -> Result<Ran, String> {
    in_kit(home, app, out, &[&["android"], words].concat(), seconds, stop)
}

/// The same for any program the kit has.
pub(crate) fn in_kit(home: &Path, app: &Path, out: &Path, words: &[&str], seconds: u64, stop: &AtomicBool) -> Result<Ran, String> {
    #[cfg(test)]
    if let Ok(a) = fs::read(home.join("fake.apk")) {
        fs::write(out.join("app.apk"), a).unwrap();
        return Ok(Ran { ok: true, printed: "0 of 0 tests passed".into(), ..Default::default() });
    }
    let kit = droid::ready(home).ok_or(GONE)?;
    let mut b = Sealed::default().read(&kit.root).read_as(app, Path::new("/app")).write_as(out, Path::new("/out")).at(Path::new("/app")).seconds(seconds).memory(6144);
    for (k, v) in kit.env() {
        b = b.env(&k, &if k == "PATH" { format!("{v}:{}", kit.root.join("node/bin").display()) } else { v });
    }
    let r = b.run(words, "", stop)?;
    if stop.load(std::sync::atomic::Ordering::Relaxed) { Err("stopped".into()) } else { Ok(r) }
}

/// What the kit says about names in an error, for the next try.
pub(crate) fn android_docs(home: &Path, said: &str) -> Option<String> {
    let docs = droid::ready(home)?.find_docs(said);
    let d: String = docs.iter().take(4).map(|(a, b)| format!("{a}\n{b}")).collect::<Vec<_>>().join("\n").chars().take(2200).collect();
    (!d.trim().is_empty()).then(|| format!("How Android's classes in there are really written:\n{d}"))
}

/// The starter's `Ui.color` takes a color of the theme. Given one of the app's
/// own (`R.color.mark`), as models do, it said "see-through", and words were
/// there for every test and for nobody's eyes. It takes both.
fn any_color(ui: &str) -> String {
    ui.replace("        c.getTheme().resolveAttribute(attr, v, true);\n", "        if (!c.getTheme().resolveAttribute(attr, v, true)) return c.getColor(attr);\n")
}

/// The scratch folders of an Android app: the code, and what is made of it.
fn lay_out_native(home: &Path, p: &Project, f: &Files) -> Result<(PathBuf, PathBuf), String> {
    let w = work(home, p);
    let (app, out) = (w.join("app"), w.join("out"));
    let bad = |e: std::io::Error| format!("The app's scratch folder couldn't be made: {e}");
    if fs::symlink_metadata(&out).is_ok() {
        fs::remove_dir_all(&out).or_else(|_| fs::remove_file(&out)).map_err(bad)?;
    }
    fs::create_dir_all(&out).map_err(bad)?;
    let mut f: Files = f.iter().filter(|(n, _)| !n.starts_with("tests-")).map(|(n, t)| (n.clone(), t.clone())).collect();
    f.insert("app.properties".into(), about_it(p));
    if let Some(ui) = f.get_mut("src/forge/app/Ui.java") {
        *ui = any_color(ui);
    }
    build::write_folder(&app, &f)?;
    crate::localai_build::guide::lay(home, p, &f, &app)?;
    Ok((app, out))
}

/// Compile it, open it, do every test in one go, and take its pictures.
fn try_native(home: &Path, p: &Project, f: &Files, stop: &AtomicBool) -> Result<Tried, String> {
    let mut t = Tried::default();
    let (app, out) = lay_out_native(home, p, f)?;
    run_steps(home, &app, &out, f, stop, &mut t)?;
    Ok(t)
}

/// Only the Android kit can turn the clock on. A timer that forgot the day's
/// time at the second start passed every test there was without it.
const WAIT: &str = "wait: time passes at once, like \"wait 5 minutes\" or \"wait 1 day\". Whatever counts time or belongs to a day (a timer, today's total, a streak) gets a test with it that does it twice and sees the sum: start, wait 5 minutes, stop, start, wait 2 minutes, stop, see 7; and one for the next day.\nhome screen: leaves the app, and from then on it's the app's widget that is seen and pressed: \"home screen\", \"see Row 1 of 3\", \"press Count a row\" (a picture goes by its contentDescription). \"key Back\" is the app again. Test a widget that way, never in the app.";

pub(crate) fn steps() -> String {
    format!("{} {WAIT}", STEPS.replace("Escape, Space, Tab, ArrowLeft or a letter", "or Back"))
}

/// Open the app without a phone and do the tests in its `tests-` files.
pub(crate) fn run_steps(home: &Path, app: &Path, out: &Path, f: &Files, stop: &AtomicBool, t: &mut Tried) -> Result<(), String> {
    // Each test under a name that says which file it is from.
    let (mut steps, mut whose) = (String::new(), Vec::new());
    for (file, text) in f.iter().filter(|(n, _)| n.starts_with("tests-")) {
        let (tests, odd) = read_steps(text);
        if !odd.is_empty() {
            t.failed.push((file.clone(), format!("These lines aren't steps a test can do: {}", odd.iter().take(4).map(|l| format!("\u{201c}{l}\u{201d}")).collect::<Vec<_>>().join(", "))));
        }
        for (name, s) in tests {
            steps.push_str(&format!("test: {}\n", whose.len()));
            for x in &s {
                steps.push_str(&match x {
                    Step::Do(w) => format!("{w}\n"),
                    Step::See(w) => format!("see {w}\n"),
                    Step::Gone(w) => format!("gone {w}\n"),
                    Step::Again => "open again\n".into(),
                });
            }
            whose.push((file.clone(), name));
        }
    }
    let bad = |e: std::io::Error| e.to_string();
    fs::write(out.join("steps.txt"), &steps).map_err(bad)?;
    fs::create_dir_all(out.join("pictures")).map_err(bad)?;
    let r = android(home, app, out, &["try", "/app", "/out/steps.txt", "/out/pictures", "--out", "/out"], 900, stop)?;
    read_tried(&r, &whose, t);
    for (file, words) in &mut t.failed {
        let Some((_, s)) = f.get(file).and_then(|x| read_steps(x).0.into_iter().find(|x| crate::localai_build::which(words).ends_with(&format!("\u{201c}{}", x.0)))) else { continue };
        words.push_str(&counted(&s, words));
    }
    if !t.broken.is_empty() {
        t.broken.extend(android_docs(home, &t.broken.join("\n")));
        return Ok(());
    }
    let n = whose.len();
    for i in std::iter::once(0).chain(n.saturating_sub(4) + 1..=n) {
        if let Some(b) = take(out, &format!("pictures/{i}.png"), 20 << 20).filter(|b| !t.pictures.contains(b)) {
            t.pictures.push(b);
        }
    }
    Ok(())
}

/// What `android try` printed, as what's wrong with the app.
fn read_tried(r: &Ran, whose: &[(String, String)], t: &mut Tried) {
    if r.timed_out {
        t.broken.push("Trying it out took longer than 15 minutes: something in it never ends.".into());
        return;
    }
    let mine = |l: &str| -> Option<(String, String)> { whose.get(l.trim().parse::<usize>().ok()?).cloned() };
    let mut other = Vec::new();
    for l in r.printed.lines() {
        if l.strip_prefix("PASS ").and_then(mine).is_some() {
            t.passed += 1;
        } else if let Some(((file, name), why)) = l.strip_prefix("FAIL ").and_then(|x| x.split_once(':')).and_then(|(n, why)| Some((mine(n)?, why))) {
            t.failed.push((file, format!("Test \u{201c}{name}\u{201d}: {}", why.trim())));
        } else if let Some(w) = l.strip_prefix("! ") {
            t.looks.push(w.trim().to_string());
        } else if !l.trim().is_empty() {
            other.push(l);
        }
    }
    t.looks.truncate(5);
    if !r.ok {
        let mut s: String = other.join("\n");
        if s.trim().is_empty() {
            s = r.errors.trim().to_string();
        }
        t.broken.push(format!("It doesn't build or open:\n{}", java_mistakes(&s).chars().take(2800).collect::<String>()));
    }
}

/// Java's mistakes with each name it doesn't know said once and first: one
/// missing import can be behind twenty errors, and hides the next.
fn java_mistakes(all: &str) -> String {
    let start = |l: &str| l.contains(".java:") && l.contains(": error: ");
    let (mut head, mut blocks): (Vec<&str>, Vec<Vec<&str>>) = (Vec::new(), Vec::new());
    for l in all.lines() {
        if start(l) {
            blocks.push(vec![l]);
        } else if let Some(b) = blocks.last_mut() {
            b.push(l);
        } else {
            head.push(l);
        }
    }
    if blocks.len() < 2 {
        return all.to_string();
    }
    let (mut names, mut seen): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    let mut rest = Vec::new();
    for b in &blocks {
        let (at, what) = b[0].split_once(": error: ").unwrap_or(("", b[0]));
        let symbol = b.iter().find_map(|l| l.trim().strip_prefix("symbol:")).map(|x| x.split_whitespace().collect::<Vec<_>>().join(" "));
        let missing = symbol.clone().filter(|x| x.starts_with("class ")).or_else(|| (what.starts_with("package ") && what.ends_with(" does not exist")).then(|| what.trim_end_matches(" does not exist").to_string()));
        let same = missing.clone().unwrap_or_else(|| format!("{what} {}", symbol.unwrap_or_default()));
        if seen.contains(&same) {
            continue;
        }
        seen.push(same);
        match missing {
            // In the compiler's own words, which the guide's hints go by.
            Some(m) if m.starts_with("package ") => names.push(format!("- {m} does not exist (first at {at})")),
            Some(m) => names.push(format!("- symbol: {m} (first at {at})")),
            None => rest.push(b.join("\n")),
        }
    }
    let mut out = head.join("\n");
    if !names.is_empty() {
        names.truncate(16);
        out.push_str(&format!("\nNot known here, so each needs its import, or isn't in Android:\n{}\n", names.join("\n")));
    }
    out.push_str(&rest.join("\n"));
    out.trim().to_string()
}

/// The key a new app is signed with: this computer's own, always the same.
fn finish_native(home: &Path, p: &Project, f: &Files, stop: &AtomicBool) -> Result<PathBuf, String> {
    let (app, out) = lay_out_native(home, p, f)?;
    let r = android(home, &app, &out, &["build", "/app", "--out", "/out"], 600, stop)?;
    let apk = take(&out, "app.apk", 500 << 20).filter(|_| r.ok).ok_or_else(|| format!("The app couldn't be put together: {}", r.words().chars().take(600).collect::<String>()))?;
    let to = if p.made.is_empty() { build::folder(home, &p.id).join("out").join(format!("{}.apk", crate::localai_tools::slug(&p.name).split('_').filter(|x| !x.is_empty()).collect::<Vec<_>>().join("-"))) } else { PathBuf::from(&p.made) };
    fs::create_dir_all(to.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    crate::util::write_atomic(&to, &crate::localai_apk::sign_again(&apk, &crate::localai_apk::key(home)?)?, 0o644).map_err(|e| e.0)?;
    let _ = fs::remove_dir_all(work(home, p));
    Ok(to)
}

/// Its name for cargo, and the program's: from its number, never the model's words.
fn package(p: &Project) -> String {
    let id: String = p.id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>().to_lowercase();
    format!("forge-{id}")
}

pub fn app_id(p: &Project) -> String {
    format!("org.discoveryos.forge.{}", package(p).replace('-', "_"))
}

/// Cargo.toml may gain crates the kit has. Anything else in it could run
/// code of its own while building, or point outside.
fn cargo_ok(home: &Path, p: &Project, text: &str) -> Result<(), String> {
    let first = begin(home, p)?.remove("Cargo.toml").unwrap_or_default();
    let known: Vec<String> = localai_kit::ready(home).map(|k| k.crates().into_iter().map(|c| c.0).collect()).unwrap_or_default();
    let tidy = |t: &str| t.lines().map(|l| l.split('#').next().unwrap_or("").trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>();
    let (was, now) = (tidy(&first), tidy(text));
    let mut part = String::new();
    for l in &now {
        if l.starts_with('[') {
            part = l.clone();
        }
        if was.contains(l) {
            continue;
        }
        let name = l.split(['=', '.']).next().unwrap_or("").trim().trim_matches('"');
        if part != "[dependencies]" || !known.iter().any(|k| k == name) || ["path", "git", "registry", "package"].iter().any(|w| l.contains(&format!("{w} ")) || l.contains(&format!("{w}="))) {
            return Err(format!("Cargo.toml can only gain lines under [dependencies] for crates the kit has, not: {l}. The kit has: {}.", known.join(", ")));
        }
    }
    match was.iter().find(|l| !now.contains(l)) {
        Some(l) => Err(format!("This line must stay in Cargo.toml: {l}")),
        None => Ok(()),
    }
}

pub(crate) fn work(home: &Path, p: &Project) -> PathBuf {
    build::folder(home, &p.id).join("work")
}

/// Put the scratch folder in order: the app's files, the kit's lock file, and
/// the crates compiled already.
fn lay_out(home: &Path, p: &Project, f: &Files) -> Result<PathBuf, String> {
    let kit = localai_kit::ready(home).ok_or("The Rust kit isn't on this computer any more. Get it again in Forge's settings.")?;
    let (w, bad) = (work(home, p), |e: std::io::Error| format!("The app's scratch folder couldn't be made: {e}"));
    let app = w.join("app");
    // Whatever ran in the box may have put a link here.
    for d in [&w, &app] {
        if fs::symlink_metadata(d).is_ok_and(|m| !m.is_dir()) {
            fs::remove_file(d).map_err(bad)?;
        }
    }
    let lock = fs::read(app.join("Cargo.lock")).ok().filter(|_| fs::symlink_metadata(app.join("Cargo.lock")).is_ok_and(|m| m.is_file()));
    build::write_folder(&app, &f.iter().filter(|(n, _)| !n.starts_with("tests-")).map(|(n, t)| (n.clone(), t.clone())).collect())?;
    // Swept away with everything that isn't the app's.
    let lock = match lock {
        Some(l) => l,
        None => fs::read(kit.starter().join("Cargo.lock")).map_err(bad)?,
    };
    crate::util::write_atomic(&app.join("Cargo.lock"), &lock, 0o600).map_err(|e| e.0)?;
    if !w.join("target").exists() {
        if let Some(warm) = kit.warm() {
            warmed(&warm, &w);
        }
        fs::create_dir_all(w.join("target")).map_err(bad)?;
    }
    Ok(w)
}

/// The crates compiled already, whole or not at all: with half of one there,
/// the compiler takes it for finished and the app never builds again.
fn warmed(warm: &Path, w: &Path) {
    let (half, done) = (w.join("target.half"), w.join("target"));
    let _ = fs::remove_dir_all(&half).or_else(|_| fs::remove_file(&half));
    let whole = Command::new("cp").args(["-r", "--reflink=auto", "--preserve=timestamps"]).arg(warm).arg(&half).status().is_ok_and(|s| s.success());
    // On the drive before it has the name that says it is whole: a power cut
    // left the crates there by name only, and empty.
    crate::util::settle_on(w);
    if !whole || fs::rename(&half, &done).is_err() {
        let _ = fs::remove_dir_all(&half);
    }
}

/// A Rust file where a saved struct may gain a field later: without the line
/// this adds, the next version of an app couldn't read what the person had
/// entered in the one before, started empty and wrote that over it.
pub(crate) fn grows(text: &str) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::with_capacity(text.len() + 64);
    for (i, l) in lines.iter().enumerate() {
        out.push_str(l);
        let has = |w: &str| l.split(|c: char| !c.is_alphanumeric()).any(|x| x == w);
        if !(l.trim_start().starts_with("#[derive(") && l.trim_end().ends_with(")]") && has("Deserialize") && has("Default")) {
            continue;
        }
        let mut next = lines[i + 1..].iter().map(|x| x.trim());
        let mut set = false;
        let what = next.by_ref().find(|x| {
            set |= x.starts_with("#[serde(") && x.contains("default");
            !(x.starts_with("#[") || x.starts_with("//") || x.is_empty())
        });
        let named = what.is_some_and(|w| w.trim_start_matches("pub(crate) ").trim_start_matches("pub ").starts_with("struct ") && w.contains('{'));
        if named && !set {
            out.push_str(&l[..l.len() - l.trim_start().len()]);
            out.push_str("#[serde(default)]\n");
        }
    }
    out
}

/// A phone app's tables, and the number its database has.
fn kept_in(text: &str) -> Option<(Vec<String>, String)> {
    if !text.contains("extends SQLiteOpenHelper") {
        return None;
    }
    let bare: String = text.chars().filter(|c| !c.is_whitespace() && !"\"+".contains(*c)).collect();
    let mut tables: Vec<String> = bare.split("CREATETABLE").skip(1).filter_map(|t| t.split(';').next()).map(str::to_string).collect();
    tables.sort();
    tables.dedup();
    let given = bare.split("super(").nth(1)?.split(')').next()?.split(',').nth(3)?;
    // By name: what the name stands for.
    let number = bare.split(&format!("{given}=")).nth(1).filter(|_| !given.starts_with(|c: char| c.is_ascii_digit())).and_then(|x| x.split(';').next()).unwrap_or(given);
    Some((tables, number.to_string()))
}

/// Tables changed in an app that is in use, and the phone isn't told: its
/// tests begin with an empty phone and pass, and on the person's own it stops
/// at the first look into what they had entered.
pub(crate) fn forgets(before: &Files, now: &Files) -> Option<String> {
    now.iter().find_map(|(n, t)| {
        let (was, is) = (kept_in(before.get(n)?)?, kept_in(t)?);
        let idle = t.split("onUpgrade(").nth(1).and_then(|x| x.split_once('{')).is_some_and(|(_, b)| b.trim_start().starts_with('}'));
        (was.0 != is.0 && (was.1 == is.1 || idle)).then(|| {
            format!("The tables in {n} changed, and the app is in use: on the person's phone the database is there already, so onCreate never runs again. Raise the version number ({}) and bring the old tables up to date in onUpgrade (ALTER TABLE ... ADD COLUMN ... with a default, or CREATE TABLE for a new one), keeping everything they entered.", was.1)
        })
    })
}

/// The box the compiler runs in.
fn compiler(kit: &localai_kit::Kit, w: &Path) -> Sealed {
    let b = Sealed::default().read(&kit.root).write_as(w, Path::new(WORK)).at(&Path::new(WORK).join("app")).env("CARGO_TARGET_DIR", &format!("{WORK}/target")).seconds(LONGEST_BUILD).memory(8192);
    kit.env().iter().fold(b, |b, (k, v)| b.env(k, v))
}

/// What the compiler itself proposes for its errors, put in, and how many
/// errors there are. Only what it is sure of, and what can't change what the
/// app does once it builds: lifetimes, borrows, imports. Never "there is one
/// with a similar name", and nothing it has two answers for.
fn proposed(json: &str, f: &Files) -> (Left, Files) {
    let (mut errors, mut puts, mut step) = (0, std::collections::BTreeSet::new(), 0);
    for m in json.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).filter(|v| v["reason"] == "compiler-message").map(|v| v["message"].clone()) {
        if m["level"] != "error" || m["spans"].as_array().is_none_or(|s| s.is_empty()) {
            continue;
        }
        errors += 1;
        step = step.max(before_step(m["code"]["code"].as_str().unwrap_or("")));
        let one = m["children"].as_array().into_iter().flatten().find_map(|c| {
            let words = c["message"].as_str()?.to_lowercase();
            let safe = ["lifetime", "consider importing", "consider borrowing", "consider mutably borrowing", "to be mutable", "consider cloning", "dereferenc", "longer lived value"].iter().any(|w| words.contains(w)) && !words.contains("similar name");
            let mut all: Vec<(String, usize, usize, String)> = Vec::new();
            for s in c["spans"].as_array()?.iter().filter(|s| s["suggested_replacement"].is_string()) {
                if s["suggestion_applicability"] != "MachineApplicable" && !(safe && s["suggestion_applicability"] == "MaybeIncorrect") {
                    return None;
                }
                let (name, a, b) = (s["file_name"].as_str()?, s["byte_start"].as_u64()? as usize, s["byte_end"].as_u64()? as usize);
                f.get(name).filter(|t| name.ends_with(".rs") && t.get(a..b).is_some())?;
                all.push((name.into(), a, b, s["suggested_replacement"].as_str()?.into()));
            }
            all.sort();
            // Two for one place are two answers.
            (!all.is_empty() && all.windows(2).all(|w| w[0].0 != w[1].0 || w[0].2 <= w[1].1 && w[0].1 != w[1].1)).then_some(all)
        });
        let one = one.or_else(|| match m["code"]["code"].as_str() {
            Some("E0515" | "E0597") => lent(&m, f),
            Some("E0283") => into_twice(&m, f),
            _ => None,
        });
        puts.insert(one.unwrap_or_default());
    }
    let (mut out, mut taken): (Files, Vec<(String, usize, usize, String)>) = (f.clone(), Vec::new());
    for one in puts {
        if one.iter().all(|x| taken.iter().all(|y| x.0 != y.0 || x.2 < y.1 || y.2 < x.1)) {
            taken.extend(one);
        }
    }
    // From the end, so the places before stay true.
    taken.sort();
    for (name, a, b, with) in taken.into_iter().rev() {
        if let Some(t) = out.get_mut(&name) {
            t.replace_range(a..b, &with);
        }
    }
    ((step, errors), out)
}

/// A widget that was lent words made on the spot (`&typed`, `typed.as_str()`)
/// gets a copy of its own. The compiler has no proposal for it, and models
/// make this mistake in nearly every window; whether a copy fits there, the
/// next build says.
fn lent(m: &serde_json::Value, f: &Files) -> Option<Vec<(String, usize, usize, String)>> {
    let mut out = Vec::new();
    for s in m["spans"].as_array()?.iter().filter(|s| s["label"].as_str().is_some_and(|l| l.ends_with("is borrowed here") || l == "borrowed value does not live long enough")) {
        let (name, a, b) = (s["file_name"].as_str()?, s["byte_start"].as_u64()? as usize, s["byte_end"].as_u64()? as usize);
        let t = f.get(name)?;
        let what = t.get(a..b)?;
        // A name, or a field of one (`month.label`).
        let plain = |w: &str| !w.is_empty() && !w.starts_with("self") && w.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.');
        if let Some(w) = what.strip_prefix('&').filter(|w| plain(w)) {
            out.push((name.to_string(), a, b, format!("{w}.clone()")));
        } else if plain(what) && t[b..].starts_with(".as_str()") {
            out.push((name.to_string(), b, b + ".as_str()".len(), ".clone()".into()));
        }
    }
    (!out.is_empty()).then_some(out)
}

/// `.into()` handed to something that turns it into an element itself, so
/// nobody can tell what into: it goes.
fn into_twice(m: &serde_json::Value, f: &Files) -> Option<Vec<(String, usize, usize, String)>> {
    let s = m["spans"].as_array()?.iter().find(|s| s["is_primary"] == true)?;
    let (name, a, b) = (s["file_name"].as_str()?, s["byte_start"].as_u64()? as usize, s["byte_end"].as_u64()? as usize);
    let t = f.get(name)?;
    let taken = m["children"].as_array()?.iter().any(|c| c["message"].as_str().is_some_and(|w| w.contains("must implement `Into<")));
    let before = t.get(..a)?.strip_suffix('.')?.trim_end().len();
    (taken && t.get(a..b)? == "into" && t[b..].starts_with("()")).then(|| vec![(name.to_string(), before, b + 2, String::new())])
}

/// How far a build is from done: the steps the compiler still has before it,
/// then how many errors it stopped at. It looks for names first, then at
/// types, then at borrows, and tells of one step's errors only once those
/// before are gone: two borrows wrong is further than one name missing.
type Left = (u8, usize);

fn before_step(code: &str) -> u8 {
    match code {
        "E0405" | "E0407" | "E0412" | "E0422" | "E0423" | "E0424" | "E0425" | "E0426" | "E0428" | "E0432" | "E0433" | "E0531" | "E0532" | "E0573" | "E0574" | "E0583" => 3,
        // A lifetime that doesn't live long enough has no number.
        "" | "E0373" | "E0381" | "E0382" | "E0384" | "E0499" | "E0502" | "E0503" | "E0505" | "E0506" | "E0507" | "E0515" | "E0521" | "E0594" | "E0596" | "E0597" | "E0621" | "E0700" | "E0713" | "E0716" => 1,
        _ => 2,
    }
}

/// Crates the code uses and Cargo.toml doesn't name: Cargo.toml with the
/// kit's own line for each.
fn with_crates(json: &str, cargo: &str, line: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut lines: Vec<String> = json.split("unlinked crate `").skip(1).filter_map(|r| r.split('`').next()).filter(|n| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_')).filter_map(line).collect();
    lines.sort();
    lines.dedup();
    // Named there already: something else is wrong with it.
    lines.retain(|l| !cargo.lines().any(|c| c.split(['=', '.']).next().map(str::trim) == l.split(" =").next()));
    let at = cargo.find("[dependencies]\n").map(|i| i + "[dependencies]\n".len()).filter(|_| !lines.is_empty())?;
    Some(format!("{}{}\n{}", &cargo[..at], lines.join("\n"), &cargo[at..]))
}

/// An app that doesn't build, with what the compiler proposes put in, when
/// that gets it further. A model can think for half an hour about
/// what the compiler has written out already.
pub(crate) fn put_right(home: &Path, p: &Project, f: &Files, stop: &AtomicBool) -> Result<Option<Files>, String> {
    if p.kind != Kind::Cosmic || f.get("Cargo.toml").is_none_or(|t| cargo_ok(home, p, t).is_err()) {
        return Ok(None);
    }
    // A line for every crate comes as well, more than the box hands on.
    const JSON: &str = "cargo build --offline --quiet --message-format json > said.json; s=$?; grep -F '\"reason\":\"compiler-message\"' said.json; rm -f said.json; exit $s";
    let Some(kit) = localai_kit::ready(home) else { return Ok(None) };
    let (mut now, mut first, mut best) = (f.clone(), None, None);
    for _ in 0..6 {
        let w = lay_out(home, p, &now)?;
        let r = compiler(&kit, &w).run(&["sh", "-c", JSON], "", stop)?;
        if r.timed_out || stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        if r.ok {
            return Ok((now != *f).then_some(now));
        }
        // Always right to have, whatever comes to light behind it.
        if let Some(c) = with_crates(&r.printed, &now["Cargo.toml"], &|n| kit.crate_line(n)).filter(|c| cargo_ok(home, p, c).is_ok()) {
            now.insert("Cargo.toml".into(), c);
            (first, best) = (None, Some(((u8::MAX, 0), now.clone())));
            continue;
        }
        let (errors, next) = proposed(&r.printed, &now);
        // Broken off, or not the code's fault: nothing to count.
        if errors.1 == 0 {
            break;
        }
        let least = *first.get_or_insert(errors);
        if errors < best.as_ref().map_or(least, |b: &(Left, Files)| b.0) {
            best = Some((errors, now.clone()));
        }
        if next == now {
            break;
        }
        now = next;
    }
    Ok(best.map(|b| b.1))
}

/// Compile it. What the compiler said when it didn't work.
fn compile(home: &Path, p: &Project, f: &Files, stop: &AtomicBool) -> Result<Result<PathBuf, String>, String> {
    if let Err(e) = f.get("Cargo.toml").ok_or("Cargo.toml is missing".to_string()).and_then(|t| cargo_ok(home, p, t)) {
        return Ok(Err(e));
    }
    let kit = localai_kit::ready(home).ok_or("The Rust kit isn't on this computer any more. Get it again in Forge's settings.")?;
    let w = lay_out(home, p, f)?;
    let b = compiler(&kit, &w);
    let r = b.run(&["cargo", "build", "--offline", "--quiet", "--message-format", "short"], "", stop)?;
    if r.ok {
        return Ok(Ok(w.join("target/debug").join(package(p))));
    }
    if r.timed_out {
        return Ok(Err("Building took longer than 20 minutes.".into()));
    }
    // Once more with the long words: they say what to do about it.
    let long = b.run(&["cargo", "build", "--offline", "--quiet"], "", stop)?;
    Ok(Err(mistakes(&if long.ok { r } else { long })))
}

/// The compiler's first few mistakes, without its warnings.
fn mistakes(r: &Ran) -> String {
    let all = r.words();
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    let mut on = false;
    for l in all.lines() {
        if l.starts_with("error") || l.starts_with("warning") {
            on = l.starts_with("error") && !l.contains("could not compile") && !l.contains("aborting due to");
            if on {
                blocks.push(Vec::new());
            }
        }
        if let (true, Some(b)) = (on, blocks.last_mut()) {
            b.push(l);
        }
    }
    if blocks.is_empty() {
        return all.chars().take(1500).collect();
    }
    let more = blocks.len().saturating_sub(5);
    let mut s = blocks.iter().take(5).map(|b| b.iter().take(22).copied().collect::<Vec<_>>().join("\n").trim_end().chars().take(1300).collect::<String>()).collect::<Vec<_>>().join("\n\n");
    if more > 0 {
        s.push_str(&format!("\n\n({more} more like these; they often go away with the first.)"));
    }
    s
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Do(String),
    See(String),
    Gone(String),
    Again,
}

/// The tests in a steps file: each one's name and steps, and lines that
/// aren't any.
fn read_steps(text: &str) -> (Vec<(String, Vec<Step>)>, Vec<String>) {
    let (mut out, mut odd): (Vec<(String, Vec<Step>)>, Vec<String>) = (Vec::new(), Vec::new());
    for l in text.lines().map(|l| l.trim().trim_start_matches("- ").trim_matches('"')).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//")) {
        let low = l.to_lowercase();
        if low.starts_with("test:") || low.starts_with("test ") {
            out.push((l[5..].trim().to_string(), Vec::new()));
            continue;
        }
        let rest = |n: usize| l[n..].trim_start_matches(':').trim().trim_matches(['"', '\u{201c}', '\u{201d}']).to_string();
        let step = if low.starts_with("open again") {
            Step::Again
        } else if low.starts_with("see ") || low.starts_with("see:") {
            Step::See(rest(3))
        } else if low.starts_with("gone ") || low.starts_with("gone:") {
            Step::Gone(rest(4))
        } else if ["press ", "fill ", "key ", "at ", "wait "].iter().any(|w| low.starts_with(w)) || low == "home screen" {
            Step::Do(l.to_string())
        } else {
            odd.push(l.chars().take(80).collect());
            continue;
        };
        if out.is_empty() {
            out.push(("the app works".into(), Vec::new()));
        }
        if let Some(t) = out.last_mut() {
            t.1.push(step);
        }
    }
    (out, odd)
}

/// What a test looked for in vain is the hint in an empty field.
fn only_inside(e: &str, f: &Files) -> bool {
    let Some(w) = e.strip_prefix('\u{201c}').and_then(|e| e.split_once("\u{201d} should be in the window")).map(|x| x.0) else { return false };
    let one = |x: &str| ["text_input(", "search_input(", "secure_input("].iter().any(|k| x.contains(&format!("{k}\"{w}\"")));
    f.iter().any(|(n, x)| n.ends_with(".rs") && n != "src/main.rs" && one(x))
}

/// How often a test pressed the same thing before the step that didn't pass,
/// from three times on: a model reads five where it wrote four, and then
/// looks for the mistake in an app that is right.
fn counted(steps: &[Step], why: &str) -> String {
    let at: Vec<usize> = (0..steps.len())
        .filter(|i| match &steps[*i] {
            Step::See(w) => why.contains(&format!("\"see {w}\"")) || why.contains(&format!("\u{201c}{w}\u{201d} should be in")),
            Step::Gone(w) => why.contains(&format!("\"gone {w}\"")) || why.contains(&format!("\u{201c}{w}\u{201d} should be gone")),
            _ => false,
        })
        .collect();
    let [at] = at[..] else { return String::new() };
    let pressed: Vec<&str> = steps[..at].iter().filter_map(|s| if let Step::Do(w) = s { w.strip_prefix("press ") } else { None }).collect();
    let mut said: Vec<(&str, usize)> = Vec::new();
    for w in pressed {
        match said.iter_mut().find(|x| x.0 == w) {
            Some(x) => x.1 += 1,
            None => said.push((w, 1)),
        }
    }
    let l: Vec<String> = said.iter().filter(|x| x.1 > 2).map(|(w, n)| format!("\u{201c}{w}\u{201d} {n} times")).collect();
    if l.is_empty() {
        return String::new();
    }
    // What the test saw itself after that and is there now: nothing got lost.
    let now = why.split_once("On the screen: ").or_else(|| why.split_once("The window says: ")).map_or("", |x| x.1);
    let was = steps[..at].iter().filter_map(|s| if let Step::See(w) = s { Some(w.as_str()) } else { None }).filter(|w| w.chars().any(|c| c.is_ascii_digit()) && now.split(" | ").any(|x| x == *w)).next_back();
    let was = was.map(|w| format!(". That gave \u{201c}{w}\u{201d}, which the test saw itself (see {w}), and it is still there now, so nothing got lost. Is what the test expects right for exactly that many presses?")).unwrap_or_default();
    format!(".\n  Counted: before that the test pressed {}, not more{}", l.join(" and "), if was.is_empty() { "." } else { &was })
}

/// Is this there as words of its own? "Water" is gone when only "Watered
/// today" is left.
pub(super) fn whole(words: &str, w: &str) -> bool {
    let (t, w) = (words.to_lowercase(), w.to_lowercase());
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    !w.is_empty() && t.match_indices(&w).any(|(i, _)| !(letter(t[..i].chars().next_back()) && letter(w.chars().next())) && !(letter(t[i + w.len()..].chars().next()) && letter(w.chars().next_back())))
}

/// Do a test: each time something should be seen, the app is opened as it was
/// at the start of its session and everything up to there is done.
fn do_test(steps: &[Step], runs: &mut usize, run: &mut dyn FnMut(&[String], bool) -> Result<Result<String, String>, String>) -> Result<Result<(), String>, String> {
    let mut done: Vec<String> = Vec::new();
    let mut i = 0;
    let has = |words: &str, w: &str| words.to_lowercase().contains(&w.to_lowercase());
    while i <= steps.len() {
        match steps.get(i) {
            Some(Step::Do(s)) => done.push(s.clone()),
            other => {
                if *runs == 0 {
                    return Ok(Err("There are too many tests: keep 2 to 4 short ones for each piece.".into()));
                }
                *runs -= 1;
                // It counts as closed, with what it kept, only before "open again" and at the end.
                let mut j = i;
                while matches!(steps.get(j), Some(Step::See(_) | Step::Gone(_))) {
                    j += 1;
                }
                let closing = matches!(steps.get(j), Some(Step::Again));
                let words = match run(&done, closing)? {
                    Ok(w) => w,
                    Err(e) => return Ok(Err(e)),
                };
                let shown = || words.chars().take(300).collect::<String>();
                for s in &steps[i..j] {
                    match s {
                        // The side menu can be pressed but isn't among the
                        // words: what nothing says and can be pressed is there.
                        Step::See(w) if !has(&words, w) && run(&[done.clone(), vec![format!("press {w}")]].concat(), false)?.is_ok() => {}
                        Step::See(w) if !has(&words, w) => return Ok(Err(format!("\u{201c}{w}\u{201d} should be in the window and isn't. The window says: {}", shown()))),
                        Step::Gone(w) if whole(&words, w) => return Ok(Err(format!("\u{201c}{w}\u{201d} should be gone and is still in the window: {}", shown()))),
                        _ => {}
                    }
                }
                if closing {
                    done.clear();
                    i = j + 1;
                    continue;
                }
                if other.is_none() || j >= steps.len() {
                    break;
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    Ok(Ok(()))
}

/// Build it, open it, do every test, and take its picture.
pub(crate) fn try_out(home: &Path, p: &Project, f: &Files, stop: &AtomicBool) -> Result<Tried, String> {
    match p.kind {
        Kind::Native => return try_native(home, p, f, stop),
        Kind::Own => return build::own::try_out(home, p, f, stop),
        _ => {}
    }
    let mut t = Tried::default();
    let program = match compile(home, p, f, stop)? {
        Ok(b) => b,
        Err(e) => {
            t.broken.push(format!("It doesn't build:\n{e}"));
            let docs = localai_kit::ready(home).map(|k| k.find_docs(&e.lines().filter(|l| !l.contains("rustc --explain")).collect::<Vec<_>>().join("\n"))).unwrap_or_default();
            if !docs.is_empty() {
                let d: String = docs.iter().take(3).map(|(a, b)| format!("{a}\n{b}")).collect::<Vec<_>>().join("\n\n").chars().take(2200).collect();
                t.broken.push(format!("From the documentation, about names in there:\n{d}"));
            }
            return Ok(t);
        }
    };
    let w = work(home, p);
    let name = package(p);
    let bytes = take(&w, &format!("target/debug/{name}"), 1 << 30).ok_or("The built app isn't where it should be.")?;
    let _ = program;
    // The app itself sees neither its source nor the kit: only a folder of its own.
    let look = build::folder(home, &p.id).join("look");
    let _ = fs::remove_dir_all(&look);
    let bad = |e: std::io::Error| format!("The app couldn't be tried out: {e}");
    for d in ["bin", "run", "kept"] {
        fs::create_dir_all(look.join(d)).map_err(bad)?;
    }
    crate::util::write_atomic(&look.join("bin/app"), &bytes, 0o700).map_err(|e| e.0)?;
    drop(bytes);
    let once = |steps: &[String], size: &str, keep: bool| -> Result<Result<String, String>, String> {
        let run = look.join("run");
        let _ = fs::remove_dir_all(&run);
        fs::create_dir_all(&run).map_err(bad)?;
        let _ = Command::new("cp").arg("-rP").arg(look.join("kept")).arg(run.join("data")).status();
        let b = Sealed::default().read_as(&look.join("bin"), Path::new("/app")).write_as(&run, Path::new("/look")).env("APP_DATA", "/look/data").seconds(30).memory(2048);
        let mut words: Vec<&str> = vec!["/app/app", "--look", "/look/window.png", size];
        words.extend(steps.iter().map(String::as_str));
        let r = b.run(&words, "", stop)?;
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("stopped".into());
        }
        if r.timed_out {
            return Ok(Err("The app stopped answering (it took longer than 30 seconds).".into()));
        }
        if !r.ok {
            let e = r.errors.lines().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with("note:")).collect::<Vec<_>>().join(" ");
            return Ok(Err(e.trim_start_matches(&app_id(p)).trim_start_matches(": ").chars().take(700).collect()));
        }
        if keep {
            let _ = fs::remove_dir_all(look.join("kept"));
            fs::rename(run.join("data"), look.join("kept")).or_else(|_| fs::create_dir_all(look.join("kept"))).map_err(bad)?;
        }
        Ok(Ok(r.printed.trim().to_string()))
    };
    let fresh = || {
        let _ = fs::remove_dir_all(look.join("kept"));
        fs::create_dir_all(look.join("kept")).map_err(bad)
    };
    if let Err(e) = once(&[], "900x640", false)? {
        t.broken.push(format!("It closes as soon as it is opened: {e}"));
        return Ok(t);
    }
    let picture = |t: &mut Tried| {
        if let Some(b) = take(&look.join("run"), "window.png", 20 << 20) {
            if !t.pictures.contains(&b) {
                t.pictures.push(b);
            }
        }
    };
    picture(&mut t);
    const FIELDS: &str = "A field goes by the words beside or over it";
    let mut runs = RUNS;
    for (file, text) in f.iter().filter(|(n, _)| n.starts_with("tests-")) {
        let (tests, odd) = read_steps(text);
        if !odd.is_empty() {
            t.failed.push((file.clone(), format!("These lines aren't steps a test can do: {}", odd.iter().take(4).map(|l| format!("\u{201c}{l}\u{201d}")).collect::<Vec<_>>().join(", "))));
        }
        for (name, steps) in tests {
            fresh()?;
            match do_test(&steps, &mut runs, &mut |s, keep| {
                let mut s = s.to_vec();
                loop {
                    match once(&s, "900x640", keep)? {
                        Err(e) => match by_search(&s, &e, f) {
                            Some(other) => s = other,
                            None => return Ok(Err(e)),
                        },
                        ok => return Ok(ok),
                    }
                }
            })? {
                Ok(()) => t.passed += 1,
                Err(e) => {
                    // The words inside an empty field are gone once somebody
                    // types. Said once, however many tests trip over it.
                    let said = t.failed.iter().any(|(_, w)| w.contains(FIELDS));
                    let label = if e.contains("no field \"") && !e.contains("no field \"1") && !said { " (A field goes by the words beside or over it, not by its placeholder. A person needs those words too once it's filled in: `settings::item(\"Title\", text_input(\u{2026}))`, or a caption over it.)" } else { "" };
                    let list = if e.contains("\": nothing says \"") && f.iter().any(|(n, x)| n != "src/main.rs" && n.ends_with(".rs") && x.contains("dropdown(")) && !t.failed.iter().any(|(_, w)| w.contains(NO_LISTS)) { format!(" ({NO_LISTS})") } else { String::new() };
                    let hint = if only_inside(&e, f) { " (Those words are only inside an empty field, where a test can't see them and a person loses them on typing. Leave the app: let the test see the words beside the field.)" } else { "" };
                    t.failed.push((file.clone(), format!("Test \u{201c}{name}\u{201d}: {e}{}{label}{list}{hint}", counted(&steps, &e))))
                }
            }
            picture(&mut t);
        }
    }
    // The newest screens are the ones worth looking at.
    let n = t.pictures.len();
    if n > 6 {
        t.pictures.drain(1..n - 5);
    }
    let _ = fs::remove_dir_all(&look);
    Ok(t)
}

/// The finished program, taken out of the scratch folder; that goes, being
/// gigabytes, and is made again from the kit when the app changes.
pub(crate) fn finish(home: &Path, p: &Project, f: &Files, stop: &AtomicBool, aside: &mut String) -> Result<PathBuf, String> {
    match p.kind {
        Kind::Native => return finish_native(home, p, f, stop),
        Kind::Own => return build::own::finish(home, p, f, stop, aside),
        _ => {}
    }
    compile(home, p, f, stop)??;
    let w = work(home, p);
    let b = take(&w, &format!("target/debug/{}", package(p)), 1 << 30).ok_or("The built app isn't where it should be.")?;
    let to = build::folder(home, &p.id).join("out").join("app");
    fs::create_dir_all(to.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    crate::util::write_atomic(&to, &b, 0o755).map_err(|e| e.0)?;
    let _ = fs::remove_dir_all(w);
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_crates_are_whole_after_a_power_cut() {
        crate::util::power::cut(
            "warm",
            |m| {
                fs::create_dir_all(m.join("warm/deps")).unwrap();
                fs::create_dir_all(m.join("work")).unwrap();
                fs::write(m.join("warm/deps/a.rlib"), vec![b'a'; 9000]).unwrap();
            },
            |m| warmed(&m.join("warm"), &m.join("work")),
            |m| {
                if m.join("work/target").exists() {
                    assert_eq!(fs::metadata(m.join("work/target/deps/a.rlib")).unwrap().len(), 9000);
                }
            },
        );
    }

    #[test]
    fn compiled_crates_come_whole_or_not_at_all() {
        let d = std::env::temp_dir().join(format!("discovery-warm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("warm/deps")).unwrap();
        fs::write(d.join("warm/deps/a.rlib"), "whole").unwrap();
        // Left by a copy that was cut off.
        fs::create_dir_all(d.join("work/target.half/deps")).unwrap();
        fs::write(d.join("work/target.half/deps/b.rlib"), "ha").unwrap();
        // A copy that stops halfway: nothing may be written past 1 KB.
        fs::write(d.join("warm/deps/big.rlib"), vec![7; 4096]).unwrap();
        let small = Command::new("prlimit").args(["--fsize=1024", "--", std::env::current_exe().unwrap().to_str().unwrap(), "--exact", "localai_build_native::tests::half_a_copy", "--ignored"]).env("WARM_TEST", &d).output().unwrap();
        assert!(small.status.success(), "{small:?}");
        assert!(!d.join("work/target").exists() && !d.join("work/target.half").exists());
        warmed(&d.join("warm"), &d.join("work"));
        assert_eq!(fs::read(d.join("work/target/deps/big.rlib")).unwrap().len(), 4096);
        assert!(d.join("work/target/deps/a.rlib").exists() && !d.join("work/target/deps/b.rlib").exists());
        let _ = fs::remove_dir_all(&d);
    }

    /// Started by the test above, with little room.
    #[test]
    #[ignore]
    fn half_a_copy() {
        if let Some(d) = std::env::var_os("WARM_TEST").map(PathBuf::from) {
            warmed(&d.join("warm"), &d.join("work"));
        }
    }

    #[test]
    fn each_missing_java_name_is_said_once_and_first() {
        let e = |n: usize, c: &str| format!("src/forge/app/A.java:{n}: error: cannot find symbol\n  {c} x;\n  ^\n  symbol:   class {c}\n  location: class A\n");
        let all = format!("{}{}src/forge/app/A.java:90: error: ';' expected\n  int a\n       ^\n{}src/forge/app/B.java:3: error: package androidx.core does not exist\nimport androidx.core.X;\n", (1..30).map(|n| e(n, "Button")).collect::<String>(), e(40, "TextView"), e(95, "Button"));
        let s = java_mistakes(&all);
        assert!(s.len() < 500 && s.matches("class Button").count() == 1 && s.contains("- symbol: class TextView (first at src/forge/app/A.java:40)") && s.contains("- package androidx.core") && s.contains("';' expected\n  int a"), "{s}");
        let one = e(1, "Button");
        assert_eq!(java_mistakes(&one), one);
    }

    #[test]
    fn steps_are_read_and_done_like_a_person_would() {
        let (t, odd) = read_steps("test: add\npress Add\nfill Name = Milk\nsee Milk\ngone \"Nothing\"\nopen again\nsee Milk\n\nTest: two\nclick here\nsee x\n");
        assert!(t.len() == 2 && t[0].1.len() == 6 && odd == ["click here"], "{t:?} {odd:?}");
        let (five, _) = read_steps("test: five\npress Hat\npress Count\npress Count\npress Count\npress Count\nsee Row 5\npress Hat\nsee Done\n");
        assert_eq!(counted(&five[0].1, "\"see Done\": it isn't there. On the screen: Hat | Row 5 | Count"), ".\n  Counted: before that the test pressed \u{201c}Count\u{201d} 4 times, not more. That gave \u{201c}Row 5\u{201d}, which the test saw itself (see Row 5), and it is still there now, so nothing got lost. Is what the test expects right for exactly that many presses?");
        assert_eq!(counted(&t[0].1, "\"see Milk\": it isn't there"), "");
        // An app that keeps what was typed, if it was closed properly.
        let (mut kept, mut said) = (String::new(), Vec::new());
        let mut runs = 9;
        let r = do_test(&t[0].1, &mut runs, &mut |s, keep| {
            said.push(format!("{}{keep}", s.len()));
            let words = if s.is_empty() && kept.is_empty() { "Nothing yet".to_string() } else { format!("{kept} {}", if s.is_empty() { "" } else { "Milk" }) };
            if keep {
                kept = "Milk".into();
            }
            Ok(Ok(words))
        });
        assert!(r == Ok(Ok(())) && said == ["2true", "0false"], "{r:?} {said:?}");
        let mut nothing = |s: &[String], _: bool| Ok(if s.is_empty() { Ok("something".to_string()) } else { Err(format!("nothing says {}", s[0])) });
        let r = do_test(&t[1].1, &mut runs, &mut nothing);
        assert!(matches!(&r, Ok(Err(e)) if e.contains("The window says: something")), "{r:?}");
        // A place in the side menu is there when it can be pressed.
        let r = do_test(&[Step::See("Months".into())], &mut runs, &mut |s, _| if s == ["press Months"] { Ok(Ok("July".into())) } else { nothing(s, false) });
        assert_eq!(r, Ok(Ok(())));
    }

    #[test]
    fn time_can_pass_in_a_test_on_a_phone() {
        assert!(steps().contains("wait 5 minutes") && !STEPS.contains("wait:"));
        let (t, odd) = read_steps("test: timer\npress Start\nwait 5 minutes\nsee 0:05\nhome screen\nsee 5\n");
        assert!(odd.is_empty() && t[0].1.len() == 5 && matches!(&t[0].1[1], Step::Do(w) if w == "wait 5 minutes"));
    }

    #[test]
    fn a_color_of_the_app_is_never_see_through() {
        let ui = "        TypedValue v = new TypedValue();\n        c.getTheme().resolveAttribute(attr, v, true);\n        return v.data;\n";
        let new = any_color(ui);
        assert!(new.contains("if (!c.getTheme().resolveAttribute(attr, v, true)) return c.getColor(attr);") && any_color(&new) == new);
    }

    #[test]
    fn what_the_android_kit_says_is_read() {
        let whose = [("tests-01.txt".to_string(), "adds".to_string()), ("tests-02.txt".into(), "charts".into())];
        let mut t = Tried::default();
        read_tried(&Ran { printed: "PASS 0\nFAIL 1: \"Week\" isn't there. The screen says: Today\n! \"Add\" is small for a finger: make it 48dp or more\n".into(), ok: true, ..Default::default() }, &whose, &mut t);
        assert!(t.passed == 1 && t.failed.len() == 1 && t.failed[0].0 == "tests-02.txt" && t.failed[0].1.contains("Test \u{201c}charts\u{201d}: \"Week\"") && t.looks.len() == 1 && t.broken.is_empty(), "{t:?}");
        let mut t = Tried::default();
        read_tried(&Ran { printed: "src/forge/app/Ui.java:12: ';' expected\n".into(), ..Default::default() }, &whose, &mut t);
        assert!(t.broken[0].contains("Ui.java:12"));
    }

    #[test]
    fn only_the_first_mistakes_are_told() {
        let e = |n: usize| format!("error[E0425]: cannot find value `a{n}`\n --> src/app.rs:{n}:5\n");
        let r = Ran { errors: format!("warning: unused\n --> src/x.rs\n{}error: could not compile `x`\n", (0..7).map(e).collect::<String>()), ..Default::default() };
        let m = mistakes(&r);
        assert!(m.contains("a4") && !m.contains("a5") && m.contains("2 more") && !m.contains("unused") && !m.contains("could not"), "{m}");
    }

    #[test]
    fn a_changed_table_needs_its_upgrade() {
        let n = "src/forge/app/Store.java".to_string();
        let t = include_str!("../../../data/android-kit/starter/src/forge/app/Store.java").to_string();
        let f = |t: &str| Files::from([(n.clone(), t.to_string())]);
        let more = t.replace("text TEXT NOT NULL,", "text TEXT NOT NULL, \" + \n \"color TEXT,");
        let raised = more.replace("null, 1)", "null, 2)");
        assert!(more != t && raised != more);
        assert!(forgets(&f(&t), &f(&more)).unwrap().contains("Store.java"));
        assert!(forgets(&f(&t), &f(&raised)).is_some(), "onUpgrade does nothing");
        let whole = raised.replace("int to) {}", "int to) { if (from < 2) db.execSQL(\"ALTER TABLE notes ADD COLUMN color TEXT\"); }");
        assert!(whole != raised && forgets(&f(&t), &f(&whole)).is_none());
        // Other changes, other spacing, and a new database are no matter.
        assert!(forgets(&f(&t), &f(&t.replace("DESC", "ASC").replace("(id INTEGER", "( id  INTEGER"))).is_none());
        assert!(forgets(&Files::new(), &f(&t)).is_none());
        let named = |v: &str, t: &str| t.replace("null, 1)", "null, VERSION)").replace("    Store(Context", &format!("    static final int VERSION = {v};\n    Store(Context"));
        assert!(forgets(&f(&named("1", &t)), &f(&named("1", &more))).is_some());
        assert!(forgets(&f(&named("1", &t)), &f(&named("2", &whole.replace("null, 2)", "null, 1)")))).is_none());
    }

    #[test]
    fn a_saved_struct_may_gain_a_field() {
        let t = "#[derive(Serialize, Deserialize, Clone, Default)]\npub struct Plant {\n    name: String,\n}\n";
        let now = grows(t);
        assert_eq!(now, t.replace("pub struct", "#[serde(default)]\npub struct"));
        assert_eq!(grows(&now), now);
        for same in [
            "#[derive(Serialize, Deserialize)]\nstruct A {\n}\n",
            "#[derive(Clone, Default)]\nstruct A {\n}\n",
            "#[derive(Deserialize, Default)]\n#[serde(rename_all = \"lowercase\", default)]\nstruct A {\n}\n",
            "#[derive(Deserialize, Default)]\nenum A {\n    #[default]\n    B,\n}\n",
            "#[derive(Deserialize, Default)]\nstruct A(u32);\n",
            "#[derive(Deserialize, Default)]",
        ] {
            assert_eq!(grows(same), same);
        }
    }

    #[test]
    fn what_the_compiler_proposes_is_put_in() {
        let code = "fn row(&self, b: &Book) -> Vec<&str> {}\n";
        let f = Files::from([("src/app.rs".to_string(), code.to_string())]);
        let said = |level: &str, words: &str, how: &str, spans: &[(usize, usize, &str)]| {
            let spans: Vec<_> = spans.iter().map(|(a, b, w)| serde_json::json!({"file_name": "src/app.rs", "byte_start": a, "byte_end": b, "suggested_replacement": w, "suggestion_applicability": how})).collect();
            serde_json::json!({"reason": "compiler-message", "message": {"level": level, "message": "x", "spans": [{}], "children": [{"message": words, "spans": spans}]}}).to_string() + "\n"
        };
        let life = said("error", "consider introducing a named lifetime parameter", "MaybeIncorrect", &[(32, 32, "'a "), (18, 18, "'a "), (6, 6, "<'a>")]);
        // The same said twice is put in once; a warning isn't acted on.
        let (n, out) = proposed(&format!("{life}{life}{}", said("warning", "lifetime", "MachineApplicable", &[(0, 2, "")])), &f);
        assert_eq!((n, out["src/app.rs"].as_str()), ((1, 2), "fn row<'a>(&self, b: &'a Book) -> Vec<&'a str> {}\n"));
        for no in [
            said("error", "a function with a similar name exists", "MaybeIncorrect", &[(3, 6, "raw")]),
            said("error", "consider importing one of these", "MaybeIncorrect", &[(0, 0, "use a::B;\n"), (0, 0, "use c::B;\n")]),
            said("error", "use this", "HasPlaceholders", &[(3, 6, "raw")]),
            said("error", "use this", "MachineApplicable", &[(3, 600, "raw")]),
        ] {
            assert_eq!(proposed(&no, &f), ((1, 1), f.clone()), "{no}");
        }
    }

    /// One name missing, then two borrows that only show once it's there.
    #[test]
    fn a_later_step_counts_as_further() {
        let left = |codes: &[&str]| {
            let j: String = codes.iter().map(|c| serde_json::json!({"reason": "compiler-message", "message": {"level": "error", "code": {"code": c}, "spans": [{}], "children": []}}).to_string() + "\n").collect();
            proposed(&j, &Files::new()).0
        };
        assert!(left(&["E0716", "E0515"]) < left(&["E0425"]) && left(&["E0308"; 4]) < left(&["E0432"]));
        assert!(left(&["E0716"]) < left(&["E0716", "E0515"]) && left(&["E0425"]) < left(&["E0425", "E0308"]));
    }

    #[test]
    fn a_widget_gets_a_copy_of_words_made_on_the_spot() {
        let code = "text_input(\"Page\", &cur); text(typed.as_str()); text(&self.x)";
        let f = Files::from([("src/app.rs".to_string(), code.to_string())]);
        let said = |at: &str, len: usize| {
            let a = code.find(at).unwrap();
            serde_json::json!({"reason": "compiler-message", "message": {"level": "error", "code": {"code": "E0515"}, "children": [], "spans": [{"label": "returns a value"}, {"file_name": "src/app.rs", "byte_start": a, "byte_end": a + len, "label": "`x` is borrowed here"}]}}).to_string() + "\n"
        };
        let (_, out) = proposed(&(said("&cur", 4) + &said("typed", 5) + &said("&self.x", 7)), &f);
        assert_eq!(out["src/app.rs"], "text_input(\"Page\", cur.clone()); text(typed.clone()); text(&self.x)");
        // Words of a thing gone at the end of its loop.
        let f = Files::from([("src/app.rs".to_string(), "for m in s.clone() { text(m.label.as_str()) }".to_string())]);
        let gone = serde_json::json!({"reason": "compiler-message", "message": {"level": "error", "code": {"code": "E0597"}, "children": [], "spans": [{"file_name": "src/app.rs", "byte_start": 26, "byte_end": 33, "label": "borrowed value does not live long enough"}]}}).to_string();
        assert_eq!(proposed(&gone, &f).1["src/app.rs"], "for m in s.clone() { text(m.label.clone()) }");
    }

    #[test]
    fn an_into_too_many_goes() {
        let code = "x.control(section()\n    .add(a)\n    .into())\n    .more()";
        let f = Files::from([("src/app.rs".to_string(), code.to_string())]);
        let a = code.find("into").unwrap();
        let said = |note: &str| serde_json::json!({"reason": "compiler-message", "message": {"level": "error", "code": {"code": "E0283"}, "children": [{"message": note, "spans": []}], "spans": [{"file_name": "src/app.rs", "byte_start": a, "byte_end": a + 4, "is_primary": true}]}}).to_string();
        assert_eq!(proposed(&said("the type must implement `Into<Element<'_, Msg>>`"), &f).1["src/app.rs"], "x.control(section()\n    .add(a))\n    .more()");
        assert_eq!(proposed(&said("the type must implement `Sum`"), &f).1, f);
    }

    #[test]
    fn the_hint_in_an_empty_field_is_known() {
        let f = Files::from([("src/app.rs".to_string(), "row.push(text_input(\"Page number\", &self.page))".to_string())]);
        let e = |w: &str| format!("\u{201c}{w}\u{201d} should be in the window and isn't. The window says: Page");
        assert!(only_inside(&e("Page number"), &f) && !only_inside(&e("Page"), &f) && !only_inside("nothing says \"Page number\"", &f));
    }

    #[test]
    fn a_lone_search_field_goes_by_the_words_in_it() {
        assert!(STEPS.contains(IN_IT));
        let f = Files::from([("src/app.rs".to_string(), "x.push(text_input::search_input(\"Search books\", &s))".to_string())]);
        let steps: Vec<String> = ["press Add", "fill Search = mil = k"].map(String::from).to_vec();
        let e = |n: u8, w: &str| format!("\"fill {w} = mil\": no field \"{w}\". The window has {n} and says: Shelf");
        assert_eq!(by_search(&steps, &e(1, "Search"), &f).unwrap(), ["press Add", "fill 1 = mil = k"]);
        // More fields, or one that isn't for searching: it needs words beside it.
        assert!(by_search(&steps, &e(2, "Search"), &f).is_none() && by_search(&steps, &e(1, "Title"), &f).is_none());
    }

    #[test]
    fn a_crate_the_code_uses_is_named_in_cargo_toml() {
        let line = |n: &str| (n == "chrono" || n == "serde").then(|| format!("{n} = \"1\""));
        let said = "use of unresolved module or unlinked crate `chrono` … unlinked crate `chrono` … unlinked crate `rules` … unlinked crate `serde`";
        let cargo = "[package]\nname = \"x\"\n\n[dependencies]\nserde = { version = \"1\" }\n\n[workspace]\n";
        assert_eq!(with_crates(said, cargo, &line).unwrap(), cargo.replace("[dependencies]\n", "[dependencies]\nchrono = \"1\"\n"));
        assert_eq!(with_crates("unlinked crate `rules`", cargo, &line), None);
    }

    /// With the real kit, on a copy of an app that doesn't build:
    /// DISCOVERY_TRY_HOME=folder cargo test … put_right_for_real -- --ignored
    #[test]
    #[ignore]
    fn put_right_for_real() {
        let home = PathBuf::from(std::env::var("DISCOVERY_TRY_HOME").unwrap());
        let p = build::projects(&home).remove(0);
        let mut f = build::read_folder(&work(&home, &p).join("app"));
        f.remove("Cargo.lock");
        let t = std::time::Instant::now();
        let out = put_right(&home, &p, &f, &AtomicBool::new(false)).unwrap();
        println!("{:?}", t.elapsed());
        let out = out.unwrap_or_else(|| f.clone());
        for (n, x) in out.iter().filter(|(n, x)| f.get(*n) != Some(*x)) {
            for l in x.lines().filter(|l| !f[n].lines().any(|o| o == *l)) {
                println!("{n} + {l}");
            }
        }
        match compile(&home, &p, &out, &AtomicBool::new(false)).unwrap() {
            Ok(b) => println!("It builds: {}", b.display()),
            Err(e) => println!("{e}"),
        }
    }
}
