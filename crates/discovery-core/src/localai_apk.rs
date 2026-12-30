//! Android apps out of pages Local AI made (build 5.138), with no Android
//! tools and no internet: a small ready-made app (tools/android-shell)
//! gets the page, a name and an icon put into it, and is signed here with a
//! key made on this computer the first time. The same key signs every app
//! made here, so a newer version installs over the older one and keeps what
//! was entered. The app works offline and can use the phone through
//! window.Phone (assets/android/phone.js). The ready-made app can do
//! everything; what a page doesn't use is taken out of its manifest, so an
//! app asks only for its own, and only when it's needed.

use crate::localai;
use crate::localai_doc::{esc, zip};
use crate::localai_page as page;
use crate::util;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SHELL: &[u8] = include_bytes!("../assets/android-shell.apk");

/// What makes window.Phone in the app, and the made-up phone behind it while a page is tried in a browser.
const PHONE: &str = include_str!("../assets/android/phone.js");

macro_rules! base {
    () => {
        "Save it with save_file as name.apk, the content being one self-contained HTML page made for a phone held upright (it becomes a real Android app that works offline; nothing from the internet). Finish every feature: no placeholders. Buttons at least 48px tall, the main action within thumb's reach, a tab bar at the bottom if there's more than one screen, everything the person enters kept in localStorage at once. `<title>` is the app's name (short), `<meta name=\"theme-color\" content=\"#...\">` its icon's color, and `<link rel=\"icon\" href=\"data:image/svg+xml,...\">` a simple white icon. Anything counted per day starts again when the date changes. Pick a look that suits the subject: two or three colors, one clear focus, no emoji as icons. The app can use the phone through window.Phone, always behind `if (window.Phone)`; permissions are asked for by themselves. Phone.remind(id, title, text, timeInMs, daily) rings a notification even when closed, Phone.cancelReminder(id), Phone.vibrate(ms), Phone.share(text), Phone.saveFile(name, text), Phone.keepScreenOn(true). Browser notifications don't exist there."
    };
}

/// How to write a page that becomes an app, for the model: everything in short.
pub const HOW: &str = concat!(
    base!(),
    " These give promises, so await them in a try: Phone.pick('photo' or 'audio' or 'book' or 'any', many) and Phone.photo() (camera) give files kept in the app, {id, name, type, size, url, small}, whose url works in img and audio; Phone.files(), Phone.forget(id); await Phone.book(file) opens EPUB, text and PDF; Phone.songs(), Phone.music.play(songs, index) plays with the screen off, Phone.music.on(state => ...); Phone.where() gives {lat, lon}; Phone.steps() gives {today, days}; Phone.health('sleep' or 'weight' or 'heart', days); Phone.apps(), Phone.openApp(id), Phone.becomeHome(); Phone.backup(), Phone.restore(). A home screen widget: Phone.widget(() => ({title, number, lines, buttons: [{id, text}]})) and Phone.onWidget(id => ...). Not possible: Android Auto, watches, recording a route or reading other apps' notifications while closed; say so if asked."
);

/// One ability of the phone: the words an ask for it has, and how it's used.
pub struct Part {
    pub name: &'static str,
    pub words: &'static [&'static str],
    pub how: &'static str,
}

pub const PARTS: &[Part] = &[
    Part {
        name: "files",
        words: &["photo", "picture", "camera", "image", "file", "scan", "receipt", "journal", "diary", "gallery", "document", "attach", "import", "video"],
        how: "PHOTOS AND FILES. `const [f] = await Phone.pick('photo')` lets the person choose one (kinds: photo, video, audio, book, any; add `true` for several; an empty list if they back out). `const f = await Phone.photo()` takes one with the camera (null if they back out). The file is copied into the app and stays: {id, name, type, size, added, url, small}. Show it with `<img src=f.small>` in lists and f.url when large; read it with `await (await fetch(f.url)).text()`. Keep f.id with your own data, never the file's contents in localStorage. `await Phone.files()` lists all, newest first; `await Phone.forget(f.id)` deletes one; `await Phone.keep('name.txt', textOrBlob)` keeps something the app made; Phone.share(f) and Phone.saveFile('name.jpg', f) hand one on. For a live camera picture use navigator.mediaDevices.getUserMedia.",
    },
    Part {
        name: "books",
        words: &["book", "read", "epub", "pdf", "novel", "library", "pattern", "chart", "comic", "manual"],
        how: "BOOKS AND PDFS. `const [f] = await Phone.pick('book')`, then `const b = await Phone.book(f.id)`: {kind, title, author, cover, count, parts} where parts are the chapters' names. Numbers start at 0. If b.kind is 'text' (EPUB, text): `el.innerHTML = await b.html(i)` shows part i, safe to insert, pictures included; in it `a[data-part]` links go to that part. If b.kind is 'pages' (PDF): `img.src = b.picture(i, 1080)` shows page i, 1080 wide; ask for 2000 when zoomed in. `await b.text(i)` gives the plain words of part i for searching. Handle both kinds. Files stay in the app, so on the next start `await Phone.files()` lists them; keep the place read (part and scroll) in localStorage by f.id.",
    },
    Part {
        name: "music",
        words: &["music", "song", "audio", "podcast", "play", "sound", "album", "radio", "listen", "mp3", "playlist"],
        how: "MUSIC. `const songs = await Phone.songs()` gives the phone's music: {id, title, artist, album, track, year, seconds, added, url, cover} (cover is a picture's address; add onerror to hide it when there is none). `Phone.music.play(list, index, {at: 0, repeat: false, speed: 1})` plays on with the screen off, with buttons in the notification, on the lock screen and on headphones, and goes to the next song by itself; list is songs, or files from `Phone.pick('audio', true)`. Then Phone.music.pause(), resume(), next(), previous(), seek(seconds), stop(). For shuffle, mix the list yourself before play. Never use <audio> for this. `Phone.music.on(s => ...)` hears every change and each second: {playing, id, title, artist, album, index, count, at, length}, at and length in seconds; draw the player from it only. On start call `await Phone.music.state()` for the same: it still knows what played last, and Phone.music.resume() goes on from there.",
    },
    Part {
        name: "widget",
        words: &["widget", "home screen", "glance"],
        how: "HOME SCREEN WIDGET. Call once when the page starts: `Phone.widget(() => ({title: 'Water', number: '3 of 8', progress: 3/8, lines: ['Next at 14:00', {id: 'milk', text: 'Buy milk', done: false}], buttons: [{id: 'add', text: '+1'}, {id: 'open', text: 'Open', open: true}], color: '#1F6FB2'}))`. Leave out what you don't need. The function must build it fresh from the saved data (localStorage), because it is called again after every change, after midnight and when the app is left. Up to 8 lines, 4 buttons; short words. `Phone.onWidget(id => { ... })` is told which button or line was pressed: change and save the data there; the widget is then filled in again by itself. It runs without the app being opened, so it must not wait for a tap, alert or animation. Also `picture: canvas.toDataURL()` for a small chart and `every: 30` to fill it in every 30 minutes. A button in the app may call `await Phone.addWidget()`, which offers to put it on the home screen. There is one widget per app.",
    },
    Part {
        name: "place",
        words: &["location", "where", "gps", "weather", "map", "near", "distance", "walk", "run", "parked", "compass"],
        how: "WHERE THE PHONE IS. `const p = await Phone.where()` gives {lat, lon, accuracy (meters), time}. For following along while the app is open, navigator.geolocation.watchPosition works as in a browser, with Phone.keepScreenOn(true). It stops when the app is closed. There are no maps without the internet: draw distance and direction instead.",
    },
    Part {
        name: "health",
        words: &["step", "health", "sleep", "weight", "heart", "pulse", "fitness", "activity", "walk"],
        how: "STEPS AND HEALTH. `const s = await Phone.steps()` gives {today, days: [{date: '2026-12-29', steps}]}, oldest first; the phone may start counting only at the first call, so an empty or short list is normal. `await Phone.health('sleep', 30)` gives [{date, value}] for each of the last 30 days that has any, from Health Connect: sleep in hours, weight in kilograms, steps, or heart (beats a minute, with low and high). It rejects when the person says no or the phone is older than Android 14: say so in the page and let them type it in instead. It only reads.",
    },
    Part {
        name: "home",
        words: &["launcher", "home screen", "app drawer", "installed apps", "open apps", "start screen"],
        how: "BEING THE HOME SCREEN. `await Phone.apps()` gives [{id, name, icon}] sorted by name, icon being a picture's address; `await Phone.openApp(id)` opens one; `Phone.appInfo(id)` opens its settings, where it can be removed. `await Phone.isHome()` and, from a button, `await Phone.becomeHome()`, which asks the person. Phone.onHome(() => ...) hears the home button: close menus and go to the first screen. Phone.onApps(() => ...) hears that apps were added or removed: ask for the list again. Leave html and body without a background color to see the person's wallpaper, with white words that have a soft shadow. Other apps' widgets can't be shown in it.",
    },
    Part {
        name: "backup",
        words: &["backup", "back up", "restore", "export", "transfer", "new phone"],
        how: "BACKUP. `await Phone.backup()` saves everything in localStorage and all kept files as one file, where the person chooses (false if they back out). `await Phone.restore()` asks for such a file, puts it all back instead of what is there now, and starts the page again: ask first. What's in IndexedDB isn't included, so keep data in localStorage and files with Phone.keep.",
    },
];

/// How to write this one: the basics, and in full only what the ask needs.
/// With nothing special asked for, everything in short.
pub fn how_for(ask: &str) -> String {
    let low = format!(" {}", ask.to_lowercase().replace(|c: char| !c.is_alphanumeric(), " "));
    let hit: Vec<&str> = PARTS.iter().filter(|p| p.words.iter().any(|w| low.contains(&format!(" {w}")))).map(|p| p.how).collect();
    if hit.is_empty() {
        return HOW.to_string();
    }
    format!("{} What gives an answer is awaited, in a try: it rejects with a sentence to show.\n\n{}", base!(), hit.join("\n\n"))
}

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

/// A made-up phone, put before the page while it is looked over: it gives
/// made-up photos, books, songs, steps and apps. Phone.pretend is for tests:
/// `.shown` is the widget as last filled in, `.press(id)` presses a button on
/// it, `.refuse(true)` says no to every permission, `.calls` is what was asked.
pub const PRETEND: &str = concat!("<script>", include_str!("../assets/android/pretend.js"), include_str!("../assets/android/phone.js"), "</script>");

/// Everything window.Phone has. `true`: it answers later, so it is awaited.
const NAMES: &[(&str, bool)] = &[
    ("remind", false), ("cancelReminder", false), ("vibrate", false), ("share", false), ("keepScreenOn", false), ("saveFile", true),
    ("pick", true), ("photo", true), ("files", true), ("keep", true), ("forget", true), ("book", true), ("songs", true), ("music", false),
    ("widget", false), ("onWidget", false), ("addWidget", true), ("where", true), ("steps", true), ("health", true),
    ("apps", true), ("openApp", true), ("appInfo", true), ("becomeHome", true), ("isHome", true), ("onHome", false), ("onApps", false),
    ("backup", true), ("restore", true), ("pretend", false),
];
const MUSIC: &[&str] = &["play", "pause", "resume", "next", "previous", "seek", "stop", "state", "on"];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The name at the start of `t`, after a dot: ".pick(", "?.pick(", "['pick'](".
fn member(t: &str) -> Option<(&str, &str)> {
    let t = t.trim_start();
    let t = t.strip_prefix("?.").or_else(|| t.strip_prefix('.')).map(str::trim_start).or_else(|| t.strip_prefix("['")).or_else(|| t.strip_prefix("[\""))?;
    let end = t.find(|c| !is_word(c)).unwrap_or(t.len());
    (end > 0).then(|| (&t[..end], t[end..].trim_start_matches("']").trim_start_matches("\"]")))
}

/// One use of Phone in a page: what stands before it, the name, what follows.
struct Use<'a> {
    before: &'a str,
    name: &'a str,
    after: &'a str,
}

/// Every Phone.something, and whether Phone is also handed on under another
/// name, where what's asked of it can't be seen.
fn uses(html: &str) -> (Vec<Use<'_>>, bool) {
    let (mut out, mut handed) = (Vec::new(), false);
    for (i, _) in html.match_indices("Phone") {
        let (before, after) = (&html[..i], &html[i + 5..]);
        if before.ends_with(is_word) || after.starts_with(is_word) {
            continue;
        }
        let before = before.trim_end_matches("window.").trim_end_matches("globalThis.").trim_end();
        if let Some((name, after)) = member(after) {
            out.push(Use { before, name, after });
            continue;
        }
        let given = before.ends_with('=') && !before.ends_with("==") && !before.ends_with("!=");
        // init(window.Phone), but not if (window.Phone)
        let to = before.strip_suffix('(').is_some_and(|b| b.trim_end().ends_with(is_word) && !["if", "while", "Boolean"].iter().any(|w| b.trim_end().ends_with(w)));
        handed |= given || to || after.trim_start().starts_with('[');
    }
    (out, handed)
}

fn has_word(html: &str, w: &str) -> bool {
    html.match_indices(w).any(|(i, _)| !html[..i].ends_with(is_word) && !html[i + w.len()..].starts_with(is_word))
}

/// What the page needs of the phone, by the names the manifest's list uses.
fn needs(html: &str, internet: bool) -> Vec<&'static str> {
    let (all, handed) = uses(html);
    let asks = |n: &str| all.iter().any(|u| u.name == n) || (handed && has_word(html, n));
    let any = |l: &[&str]| l.iter().any(|n| asks(n));
    let kind = |k: &str| asks("health") && ["'", "\"", "`"].iter().any(|q| html.contains(&format!("{q}{k}{q}")));
    // The live camera and microphone go by the browser's own name.
    let (mut camera, mut microphone) = (false, false);
    for (i, _) in html.match_indices("getUserMedia") {
        let near: String = html[i..].chars().take(200).collect();
        let (v, a) = (near.contains("video"), near.contains("audio"));
        camera |= v || !a;
        microphone |= a || !v;
    }
    [
        ("internet", internet),
        ("remind", asks("remind")),
        ("vibrate", asks("vibrate")),
        ("music", asks("music")),
        ("songs", asks("songs")),
        ("camera", camera),
        ("microphone", microphone),
        ("place", asks("where") || html.contains("geolocation")),
        ("steps", asks("steps") || kind("steps")),
        ("sleep", kind("sleep")),
        ("weight", kind("weight")),
        ("heart", kind("heart")),
        ("widget", any(&["widget", "onWidget", "addWidget"])),
        ("home", any(&["becomeHome", "isHome", "onHome"])),
        ("apps", any(&["apps", "openApp"])),
        ("files", any(&["photo", "share"])),
    ]
    .into_iter()
    .filter(|x| x.1)
    .map(|x| x.0)
    .collect()
}

/// Calls to Phone that can't work, said so a model can put them right.
pub fn problems(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut say = |s: String| if out.len() < 6 && !out.contains(&s) { out.push(s) };
    let (all, handed) = uses(html);
    for u in &all {
        let called = u.after.trim_start().starts_with('(') || u.after.trim_start().starts_with("?.(");
        let Some((_, later)) = NAMES.iter().find(|n| n.0 == u.name) else {
            if called {
                let names: Vec<&str> = NAMES.iter().map(|n| n.0).filter(|n| *n != "pretend").collect();
                say(format!("Phone.{}() doesn't exist. Phone has: {}.", u.name, names.join(", ")));
            }
            continue;
        };
        if u.name == "music" {
            match member(u.after) {
                Some((m, r)) if r.trim_start().starts_with('(') && !MUSIC.contains(&m) => say(format!("Phone.music.{m}() doesn't exist. Phone.music has: {}.", MUSIC.join(", "))),
                Some(("state", r)) if r.trim_start().starts_with('(') && stored(u.before, r) => say("Phone.music.state() answers later: write `await Phone.music.state()` in an async function.".into()),
                _ => {}
            }
        } else if *later && called && stored(u.before, u.after) {
            say(format!("Phone.{0}() answers later: write `await Phone.{0}(...)` in an async function.", u.name));
        }
    }
    let has = |n: &str| all.iter().any(|u| u.name == n) || handed;
    if has("onWidget") && !has("widget") {
        say("Nothing fills the home screen widget in: call Phone.widget(() => ({title, number, lines, buttons})) when the page starts.".into());
    }
    if !has("onWidget") && has("widget") && html.contains("buttons") && all.iter().any(|u| u.name == "widget" && u.after.chars().take(600).collect::<String>().contains("buttons")) {
        say("The widget's buttons do nothing: add Phone.onWidget(id => { ... }) that changes the saved data.".into());
    }
    out
}

/// Is a promise put away as if it were the answer? `x = Phone.pick('photo')`
fn stored(before: &str, call: &str) -> bool {
    if !before.ends_with('=') || before.ends_with("==") {
        return false;
    }
    // x = Phone.files().then(...) is fine.
    let mut deep = 0;
    for (i, c) in call.char_indices() {
        match c {
            '(' => deep += 1,
            ')' => {
                deep -= 1;
                if deep == 0 {
                    return !call[i + 1..].trim_start().starts_with('.');
                }
            }
            _ => {}
        }
    }
    false
}

/// What each part of the shell's manifest is for. What isn't here is always kept.
fn part_of(tag: &str, name: &str) -> Option<&'static [&'static str]> {
    let name = name.strip_prefix("android.permission.").or_else(|| name.strip_prefix("app.discovery.shell.")).unwrap_or(name);
    Some(match (tag, name) {
        ("queries", _) => &["apps"],
        ("uses-permission", "INTERNET") => &["internet"],
        ("uses-permission", "POST_NOTIFICATIONS" | "RECEIVE_BOOT_COMPLETED" | "SCHEDULE_EXACT_ALARM" | "USE_EXACT_ALARM") | ("receiver", "Reminders") => &["remind"],
        ("uses-permission", "VIBRATE") => &["vibrate"],
        ("uses-permission", "FOREGROUND_SERVICE" | "FOREGROUND_SERVICE_MEDIA_PLAYBACK" | "WAKE_LOCK") | ("service", "Music") => &["music"],
        ("uses-permission", "READ_MEDIA_AUDIO" | "READ_EXTERNAL_STORAGE") => &["songs"],
        ("uses-permission", "CAMERA") => &["camera"],
        ("uses-permission", "RECORD_AUDIO" | "MODIFY_AUDIO_SETTINGS") => &["microphone"],
        ("uses-permission", "ACCESS_COARSE_LOCATION" | "ACCESS_FINE_LOCATION") => &["place"],
        ("uses-permission", "ACTIVITY_RECOGNITION" | "health.READ_STEPS") => &["steps"],
        ("uses-permission", "health.READ_SLEEP") => &["sleep"],
        ("uses-permission", "health.READ_WEIGHT") => &["weight"],
        ("uses-permission", "health.READ_HEART_RATE") => &["heart"],
        ("activity-alias", "WhyHealth") => &["steps", "sleep", "weight", "heart"],
        ("activity-alias", "Home") => &["home"],
        ("receiver", "Widget") | ("activity-alias", "Press") => &["widget"],
        ("provider", "Handout") => &["files"],
        _ => return None,
    })
}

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
    let needs = needs(&html, a.internet);
    // Before the page's own scripts, but after the rule that closes it to the internet.
    let at = start(&html);
    html.insert_str(at, &format!("<script>{PHONE}</script>"));
    for (n, b) in &mut files {
        if n == "AndroidManifest.xml" {
            *b = manifest(b, &app_id(file), &a.name, code, &needs).ok_or("the app shell's manifest is damaged")?;
        } else if n.ends_with("/back.png") {
            *b = icon(&a);
        }
    }
    files.push(("assets/index.html".into(), html.into_bytes()));
    sign(&zip(&files, true), &key(home)?)
}

/// Where the page starts, after its doctype and the rule of a sealed page.
fn start(html: &str) -> usize {
    use crate::localai_make::SEALED;
    let t = html.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let mut at = html.len() - t.len();
    if t.get(..9).is_some_and(|d| d.eq_ignore_ascii_case("<!doctype")) {
        at += t.find('>').map_or(0, |e| e + 1);
    }
    if html[at..].starts_with(SEALED) { at + SEALED.len() } else { at }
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

/// Android's packed manifest, with this app's id, name and version put in and
/// what it doesn't need taken out. Its words all sit in one list at the
/// start; the rest points into it.
fn manifest(b: &[u8], id: &str, name: &str, code: u32, needs: &[&str]) -> Option<Vec<u8>> {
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
    let was = words.clone();
    let mut hits = 0;
    for w in &mut words {
        let new = match w.as_str() {
            "app.discovery.placeholder" => id.to_string(),
            "ShellAppName" => name.to_string(),
            "app.discovery.placeholder.files" => format!("{id}.files"),
            "9.9.9" => format!("1.{code}"),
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
    let mut kept: Vec<u8> = Vec::new();
    // How deep inside something left out, and what is left out still has a name in the list.
    let mut out_of = 0;
    while at + 8 <= rest.len() {
        let len = u32_at(&rest, at + 4)?;
        if u16_at(&rest, at)? == 0x102 {
            let ext = at + 16;
            let (first, size, count) = (ext + u16_at(&rest, ext + 8)?, u16_at(&rest, ext + 10)?, u16_at(&rest, ext + 12)?);
            let mut called = "";
            for k in 0..count {
                let a = first + k * size;
                if ids.get(u32_at(&rest, a + 4)?) == Some(&0x0101_0003) {
                    called = was.get(u32_at(&rest, a + 16)?).map_or("", |w| w.as_str());
                }
                if ids.get(u32_at(&rest, a + 4)?) == Some(&0x0101_021b) {
                    rest.get_mut(a + 16..a + 20)?.copy_from_slice(&code.to_le_bytes());
                }
            }
            let tag = was.get(u32_at(&rest, ext + 4)?)?;
            if out_of > 0 || part_of(tag, called).is_some_and(|p| !p.iter().any(|x| needs.contains(x))) {
                out_of += 1;
            }
        }
        if len < 8 {
            return None;
        }
        if out_of == 0 {
            kept.extend(rest.get(at..at + len)?);
        } else if u16_at(&rest, at)? == 0x103 {
            out_of -= 1;
        }
        at += len;
    }
    let rest = kept;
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
pub(crate) fn key(home: &Path) -> Result<(PathBuf, PathBuf), String> {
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

/// Sign an app that may be signed already, with this key.
pub(crate) fn sign_again(apk: &[u8], key: &(PathBuf, PathBuf)) -> Result<Vec<u8>, String> {
    let end = apk.len().checked_sub(22).filter(|e| apk[*e..].starts_with(&[0x50, 0x4b, 5, 6])).ok_or("This isn't a whole app.")?;
    let list = u32_at(apk, end + 16).filter(|l| *l <= end).ok_or("no list in the app")?;
    let had = if list >= 24 && &apk[list - 16..list] == b"APK Sig Block 42" { u32_at(apk, list - 24).ok_or("a broken signature")? + 8 } else { 0 };
    let from = list.checked_sub(had).ok_or("a broken signature")?;
    let mut bare = [&apk[..from], &apk[list..]].concat();
    let at = bare.len() - 6;
    bare[at..at + 4].copy_from_slice(&(from as u32).to_le_bytes());
    sign(&bare, key)
}

/// A sum as 64 small hex digits.
pub(crate) fn sum_of(b: &[u8]) -> String {
    sha256(&[b]).iter().map(|x| format!("{x:02x}")).collect()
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
        assert!(has("local.discovery.appplantcare") && has("Plant Care & Co"));
        // It asks nothing of the phone, so it asks for nothing.
        assert!(!parts(&m).iter().any(|(t, _)| matches!(t.as_str(), "uses-permission" | "receiver" | "service" | "provider" | "queries" | "activity-alias")), "{:?}", parts(&m));
        // Another version is signed with the same key.
        let before = fs::read(d.join(".local/share/discovery/local-ai/android-key/cert.der")).ok();
        make(&d, &f, PAGE).unwrap();
        assert_eq!(before, fs::read(d.join(".local/share/discovery/local-ai/android-key/cert.der")).ok());
        if std::env::var_os("DISCOVERY_KEEP_APK").is_none() {
            let _ = fs::remove_dir_all(&d);
        }
    }

    /// The manifest's tags with their names, as Android would read them.
    fn parts(b: &[u8]) -> Vec<(String, String)> {
        let start = 8 + u32_at(b, 28).unwrap();
        let word = |i: usize| {
            let at = start + u32_at(b, 36 + 4 * i).unwrap();
            String::from_utf16_lossy(&(0..u16_at(b, at).unwrap()).map(|k| u16_at(b, at + 2 + 2 * k).unwrap() as u16).collect::<Vec<_>>())
        };
        let (mut out, mut at, mut deep) = (Vec::new(), 8 + u32_at(b, 12).unwrap(), 0);
        while at < b.len() {
            match u16_at(b, at).unwrap() {
                0x102 => {
                    deep += 1;
                    let first = at + 16 + u16_at(b, at + 24).unwrap();
                    let name = (0..u16_at(b, at + 28).unwrap()).map(|k| first + k * 20).find(|a| word(u32_at(b, a + 4).unwrap()) == "name").map(|a| word(u32_at(b, a + 16).unwrap()));
                    out.push((word(u32_at(b, at + 20).unwrap()), name.unwrap_or_default()));
                }
                0x103 => deep -= 1,
                _ => {}
            }
            at += u32_at(b, at + 4).unwrap();
        }
        assert_eq!((deep, at, u32_at(b, 4).unwrap()), (0, b.len(), b.len()));
        out
    }

    /// Every permission and part of the shell belongs to something a page can
    /// ask for: a new one can't slip into every app.
    #[test]
    fn an_app_asks_only_for_what_it_uses() {
        let shell = unzip(SHELL).unwrap().into_iter().find(|f| f.0 == "AndroidManifest.xml").unwrap().1;
        let of = |page: &str| -> Vec<String> {
            let m = manifest(&shell, "local.discovery.appx", "X", 7, &needs(page, about(page, Path::new("x.apk")).internet)).unwrap();
            parts(&m).into_iter().filter(|(t, _)| t != "action" && t != "category" && t != "intent").map(|(_, n)| n.rsplit('.').next().unwrap().to_string()).filter(|n| !n.is_empty() && !["Main", "any", "microphone", "location"].contains(&n.as_str())).collect()
        };
        for (t, n) in parts(&shell) {
            assert!(!matches!(t.as_str(), "uses-permission" | "receiver" | "service" | "provider" | "queries" | "activity-alias") || part_of(&t, &n).is_some(), "{t} {n} has no place in part_of");
        }
        assert_eq!(of("<p>Phone: 555"), Vec::<String>::new());
        assert_eq!(of("<script>if (window.Phone) Phone.vibrate(20)</script>"), ["VIBRATE"]);
        assert_eq!(of("<script>window.Phone?.remind('a','b','c',1)</script>"), ["POST_NOTIFICATIONS", "RECEIVE_BOOT_COMPLETED", "SCHEDULE_EXACT_ALARM", "USE_EXACT_ALARM", "Reminders"]);
        assert_eq!(of("<script>Phone.music.play(await Phone.songs(), 0)</script>"), ["FOREGROUND_SERVICE", "FOREGROUND_SERVICE_MEDIA_PLAYBACK", "WAKE_LOCK", "READ_MEDIA_AUDIO", "READ_EXTERNAL_STORAGE", "Music"]);
        assert_eq!(of("<script>const h = await Phone.health('sleep', 7)</script>"), ["READ_SLEEP", "WhyHealth"]);
        assert_eq!(of("<script>Phone.widget(() => ({title: 'x'}))</script>"), ["Press", "Widget", "provider"]);
        assert_eq!(of("<script>await Phone.photo()</script>"), ["Handout"]);
        assert_eq!(of("<script>navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment' } })</script>"), ["CAMERA"]);
        // Under another name it can't be seen what is asked, so the words count.
        assert_eq!(of("<script>const P = window.Phone; P.where()</script>"), ["ACCESS_COARSE_LOCATION", "ACCESS_FINE_LOCATION"]);
        assert_eq!(of("<script>const { photo } = window.Phone || {}</script>"), ["Handout"]);
        assert_eq!(of("<meta name=\"internet\" content=\"weather\">"), ["INTERNET"]);
        let m = manifest(&shell, "local.discovery.appx", "X", 7, &["files"]).unwrap();
        assert!(String::from_utf16_lossy(&m.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).contains("local.discovery.appx.files"));
    }

    #[test]
    fn calls_that_cannot_work_are_named() {
        let p = |s: &str| problems(&format!("<script>{s}</script>"));
        assert!(p("if (window.Phone) { const s = await Phone.steps(); Phone.files().then(show); Phone.music.play(l, 0) }").is_empty());
        assert!(p("const l = Phone.files().then(x => x.length);").is_empty());
        assert!(problems("<p>Phone. Call us: (555) 010</p>").is_empty());
        assert!(p("Phone.notify('x')")[0].starts_with("Phone.notify() doesn't exist"));
        assert!(p("Phone.music.shuffle()")[0].contains("Phone.music.shuffle()"));
        assert!(p("const f = Phone.pick('photo');")[0].contains("await Phone.pick"));
        assert!(p("Phone.widget(() => ({ buttons: [{ id: 'a' }] }))")[0].contains("onWidget"));
        assert!(p("Phone.onWidget(id => add())")[0].contains("Phone.widget("));
    }

    #[test]
    fn the_guide_has_what_the_ask_needs() {
        assert_eq!(how_for("a tip calculator"), HOW);
        let h = how_for("Make me a music player with a home screen widget");
        assert!(h.contains("MUSIC.") && h.contains("HOME SCREEN WIDGET.") && !h.contains("STEPS AND HEALTH."));
        assert!(how_for("An EPUB reader").contains("BOOKS AND PDFS."));
        for p in PARTS {
            assert!(p.how.len() < 1500, "{} is long", p.name);
            // What it teaches exists.
            assert_eq!(problems(p.how).into_iter().filter(|x| x.contains("doesn't exist")).collect::<Vec<_>>(), Vec::<String>::new(), "{}", p.name);
        }
        assert_eq!(problems(HOW), Vec::<String>::new());
    }

    /// The names here, in phone.js and in pretend.js are the same.
    #[test]
    fn the_phone_has_all_its_names() {
        for (n, _) in NAMES.iter().filter(|n| n.0 != "pretend") {
            assert!(PHONE.contains(&format!("\n    {n}: ")), "{n} isn't in phone.js");
        }
        for m in MUSIC {
            assert!(PHONE.contains(&format!(" {m}: ")), "music.{m} isn't in phone.js");
        }
        assert!(!PHONE.contains("</script") && !PRETEND[8..PRETEND.len() - 9].contains("</script"));
    }

    /// The page comes to its script after the rule that closes it.
    #[test]
    fn a_sealed_page_stays_sealed() {
        use crate::localai_make::SEALED;
        let html = format!("<!DOCTYPE html>{SEALED}<html><head></head></html>");
        assert_eq!(&html[..start(&html)], format!("<!DOCTYPE html>{SEALED}"));
        assert_eq!(start("\u{feff} <p>"), 4);
    }

    /// The made-up phone does what the real one does (a browser is needed).
    #[test]
    fn a_page_can_be_tried_without_a_phone() {
        if !page::available() {
            eprintln!("skipped: no browser here");
            return;
        }
        let html = format!("{PRETEND}{}", r#"<!doctype html><html><head><title>T</title></head><body><h1>Trying it out</h1><script>
        (async () => {
          let glasses = 0, r = [];
          Phone.widget(() => ({ title: 'Water', number: glasses }));
          Phone.onWidget(id => { if (id === 'add') glasses++; });
          Phone.pretend.press('add');
          const [f] = await Phone.pick('book'), b = await Phone.book(f);
          r.push(b.title, b.parts[1], (await b.html(0)).includes('<img'), (await Phone.pick('photo', true)).length, (await Phone.songs()).length > 3);
          await Phone.keep('a.txt', 'words');
          r.push(await (await fetch((await Phone.files())[0].url)).text(), Phone.pretend.shown.number);
          Phone.pretend.refuse();
          await Phone.steps().catch(e => r.push(e.message.slice(0, 27)));
          setTimeout(() => { throw new Error('tried: ' + r.join('|')); });
        })().catch(e => setTimeout(() => { throw e; }));
        </script></body></html>"#);
        let l = page::look(&html, page::Size::Phone).unwrap();
        assert!(l.problems.iter().any(|p| p.contains("tried: A Sample Book|The garden|true|2|true|words|1|The person didn't allow it.")), "{:?}", l.problems);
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
