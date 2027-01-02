//! Questions about DiscoveryOS itself: "how do I go back to the version
//! before?", "where do I change what my mouse buttons do?". No model knows
//! this system, and a small one makes up menus. The app looks in the guide
//! on this computer and in the list of commands, and puts what it finds with
//! the question, as `localai_manual` does for a program's options.
use crate::localai_read::plain;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const GUIDE: &str = "/usr/share/doc/discovery/guide.html";
/// About how long a passage is, and how much goes with one question.
const PASSAGE: usize = 620;
const MOST: usize = 2_400;

struct Passage {
    /// The headings it stands under.
    under: String,
    text: String,
    /// Its words in their order, those that say nothing left out, in pairs.
    pairs: HashSet<(String, String)>,
    /// How often each word is in it; one in the heading counts three times.
    words: HashMap<String, f32>,
    long: f32,
}

pub struct Guide {
    all: Vec<Passage>,
    /// In how many passages a word is.
    seen: HashMap<String, f32>,
}

/// Everyday words and what the guide says for them.
const SAME: [(&str, &str); 75] = [
    ("airpod", "headphone bluetooth"),
    ("chrome", "store install"),
    ("exe", "windows program bottles"),
    ("split", "side tiling"),
    ("user", "user account"),
    ("encrypted", "encryption encrypted password"),
    ("friend", "remote help"),
    ("remotely", "remote help"),
    ("internet", "wifi network online"),
    ("wireless", "wifi"),
    ("laptop", "computer"),
    ("pc", "computer"),
    ("machine", "computer"),
    ("background", "wallpaper"),
    ("revert", "back undo"),
    ("rollback", "back undo"),
    ("roll", "back"),
    ("previous", "back earlier"),
    ("older", "earlier back"),
    ("uninstall", "remove"),
    ("delete", "remove"),
    ("deleted", "restore history earlier copy"),
    ("recover", "restore history earlier copy"),
    ("lost", "restore history"),
    ("program", "app"),
    ("software", "app"),
    ("application", "app"),
    ("slow", "slow busiest power"),
    ("full", "space free"),
    ("storage", "space drive"),
    ("disk", "drive space"),
    ("ssd", "drive"),
    ("clean", "space clear"),
    ("broken", "fix repair"),
    ("broke", "fix undo back"),
    ("boot", "start startup"),
    ("bios", "firmware"),
    ("login", "sign"),
    ("log", "sign"),
    ("finger", "fingerprint"),
    ("mic", "microphone"),
    ("sound", "sound audio"),
    ("audio", "sound"),
    ("headset", "headphone bluetooth"),
    ("earbud", "headphone bluetooth"),
    ("television", "tv hotspot"),
    ("tv", "tv hotspot jellyfin"),
    ("talk", "dictation dictate"),
    ("speech", "dictation dictate"),
    ("voice", "dictation voice microphone"),
    ("shortcut", "shortcut key keyboard"),
    ("hotkey", "shortcut key"),
    ("screenshot", "screenshot print"),
    ("phone", "phone hotspot"),
    ("tether", "hotspot tethering"),
    ("apk", "android"),
    ("theme", "look appearance"),
    ("font", "font text"),
    ("dark", "dark appearance"),
    ("bright", "brightness"),
    ("colour", "color look"),
    ("exe", "windows"),
    ("virus", "apparmor firewall"),
    ("encrypt", "lock luks password"),
    ("encrypted", "lock luks password"),
    ("version", "version build"),
    ("drain", "power busiest"),
    ("won", "refuse"),
    ("stick", "iso write"),
    ("bigger", "scaling larger"),
    ("battery", "power"),
    ("newest", "latest upgrade"),
    ("support", "help report"),
    ("crash", "crash report"),
    ("model", "model"),
];

/// Words that say nothing about what is asked.
const EMPTY: [&str; 96] = [
    "a", "an", "the", "i", "me", "my", "mine", "you", "your", "it", "its", "is", "are", "was", "be", "been", "do", "does", "did", "done", "can", "could", "would", "should", "will", "how", "what", "where", "when", "why", "which",
    "who", "there", "here", "this", "that", "these", "to", "of", "in", "on", "at", "for", "from", "with", "without", "and", "or", "if", "so", "as", "by", "about", "into", "out", "up", "get", "got", "have", "has", "had", "want", "need",
    "make", "way", "some", "any", "all", "one", "please", "tell", "show", "discovery", "discoveryos", "os", "just", "not", "no", "t", "s", "m", "ve", "re", "am", "we", "our", "go", "use", "using", "like", "something", "thing", "anything",
    "someone", "new", "than",
];

/// The words of a text, each in one form: "updates", "updating" and "update"
/// are one.
fn words(t: &str) -> Vec<String> {
    plain(t).replace("wi-fi", "wifi").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(stem).collect()
}

fn stem(w: &str) -> String {
    let cut = |w: &str, end: &str| w.strip_suffix(end).filter(|b| b.len() > 3).map(str::to_string);
    let mut w = w.to_string();
    if !w.ends_with("ss") && !w.ends_with("us") && w.len() > 3 {
        w = w.strip_suffix('s').map(str::to_string).unwrap_or(w);
    }
    for end in ["ly", "ing", "ed", "e"] {
        if let Some(b) = cut(&w, end) {
            let twice = b.len() > 4 && b.as_bytes()[b.len() - 1] == b.as_bytes()[b.len() - 2] && !b.ends_with("ll") && !b.ends_with("ss");
            w = if twice { b[..b.len() - 1].to_string() } else { b };
            break;
        }
    }
    w
}

/// Words that stand beside each other: "lock the screen" is not any screen
/// and any lock.
fn pairs(t: &str) -> HashSet<(String, String)> {
    let w: Vec<String> = plain(t).replace("wi-fi", "wifi").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !EMPTY.contains(w)).map(stem).collect();
    w.windows(2).map(|p| (p[0].clone(), p[1].clone())).collect()
}

fn super_heads(under: &str) -> HashSet<(String, String)> {
    pairs(under.rsplit(" \u{203a} ").next().unwrap_or(""))
}

/// The guide's text in passages, each with the headings it stands under.
fn read(html: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut heads: [String; 4] = Default::default();
    let (mut now, mut block) = (String::new(), String::new());
    let body = html.split_once("<body>").map_or(html, |x| x.1);
    let (mut rest, mut code) = (body, false);
    let under = |h: &[String; 4]| h[1..].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" \u{203a} ");
    while let Some(at) = rest.find('<') {
        now.push_str(&rest[..at]);
        let Some(end) = rest[at..].find('>') else { break };
        let tag = &rest[at + 1..at + end];
        rest = &rest[at + end + 1..];
        let name = tag.trim_start_matches('/').split([' ', '\n']).next().unwrap_or("");
        match name {
            "pre" => code = !tag.starts_with('/'),
            "code" if !code => now.push('`'),
            "td" | "th" if tag.starts_with('/') => now.push_str(": "),
            "h1" | "h2" | "h3" | "h4" | "p" | "li" | "tr" | "ul" | "ol" | "table" | "hr" | "blockquote" | "div" => {}
            _ => continue,
        }
        if matches!(name, "code" | "td" | "th") {
            continue;
        }
        let said = tidy(&now);
        now.clear();
        if let Some(n) = name.strip_prefix('h').and_then(|n| n.parse::<usize>().ok()) {
            if tag.starts_with('/') {
                out.push((under(&heads), std::mem::take(&mut block)));
                // "8.2 Go back versions" goes without its number.
                let bare = said.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ').to_string();
                heads[n - 1] = bare;
                heads[n..].iter_mut().for_each(String::clear);
            }
            continue;
        }
        if said.is_empty() {
            continue;
        }
        // Each line of these two lists is an answer by itself.
        let lines = name == "tr" && ["Quick reference card", "Glossary"].contains(&heads[1].as_str());
        if lines || block.len() + said.len() > PASSAGE {
            out.push((under(&heads), std::mem::take(&mut block)));
        }
        block.push_str(&said);
        block.push('\n');
    }
    out.push((under(&heads), block));
    // The list of contents only names what comes later.
    out.retain(|(u, t)| !t.trim().is_empty() && !u.starts_with("Contents") && !u.starts_with("Status") && !u.starts_with("Building a new ISO"));
    out
}

fn tidy(t: &str) -> String {
    let t = t.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    t.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(':').to_string()
}

impl Guide {
    fn new(html: &str) -> Guide {
        let mut list = read(html);
        // The commands, a line each: "  discovery back            Go back ..."
        for l in crate::HELP.lines() {
            if let Some((c, what)) = l.strip_prefix("  ").and_then(|l| l.trim().split_once("  ")) {
                list.push(("Commands".into(), format!("`{}`: {}", c.trim(), what.trim())));
            }
        }
        let mut seen: HashMap<String, f32> = HashMap::new();
        let all: Vec<Passage> = list
            .into_iter()
            .map(|(under, text)| {
                let mut w: HashMap<String, f32> = HashMap::new();
                for x in words(&text) {
                    *w.entry(x).or_default() += 1.0;
                }
                for x in words(under.rsplit(" \u{203a} ").next().unwrap_or("")) {
                    *w.entry(x).or_default() += 2.0;
                }
                for x in w.keys() {
                    *seen.entry(x.clone()).or_default() += 1.0;
                }
                let long = w.values().sum();
                let mut pairs = pairs(&text);
                pairs.extend(super_heads(&under));
                Passage { under, text, pairs, words: w, long }
            })
            .collect();
        Guide { all, seen }
    }

    /// The passages that go with a question, the best first.
    fn find(&self, ask: &str) -> Vec<(&Passage, f32)> {
        let empty: HashSet<&str> = EMPTY.into_iter().collect();
        let mut want: HashMap<String, f32> = HashMap::new();
        for w in plain(ask).replace("wi-fi", "wifi").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !empty.contains(w)) {
            // Nearly every second page speaks of Local AI.
            want.insert(stem(w), if ["local", "ai"].contains(&w) { 0.4 } else { 1.0 });
            let one = w.strip_suffix('s').unwrap_or(w);
            for (_, more) in SAME.iter().filter(|(k, _)| *k == w || *k == one) {
                for m in more.split(' ') {
                    want.entry(stem(m)).or_insert(0.6);
                }
            }
        }
        let mut beside = pairs(ask);
        beside.remove(&("local".into(), "ai".into()));
        let n = self.all.len() as f32;
        let middle = self.all.iter().map(|p| p.long).sum::<f32>() / n.max(1.0);
        let mut out: Vec<(&Passage, f32)> = self
            .all
            .iter()
            .map(|p| {
                let s: f32 = want
                    .iter()
                    .filter_map(|(w, much)| {
                        let k = *p.words.get(w)?;
                        let rare = ((n - self.seen[w] + 0.5) / (self.seen[w] + 0.5) + 1.0).ln();
                        Some(much * rare * k * 2.2 / (k + 1.2 * (0.25 + 0.75 * p.long / middle)))
                    })
                    .sum();
                (p, s + 2.5 * beside.intersection(&p.pairs).count() as f32)
            })
            .filter(|x| x.1 > 3.0)
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        let best = out.first().map_or(0.0, |x| x.1);
        out.retain(|x| x.1 > best * 0.5);
        out
    }

    fn said(&self, ask: &str) -> Option<String> {
        let mut out = String::new();
        let mut from: HashMap<&str, usize> = HashMap::new();
        for (p, _) in self.find(ask).into_iter().take(12) {
            // Two from one place are enough, except from the short lists.
            let k = from.entry(&p.under).or_default();
            *k += 1;
            if *k > 2 && p.text.len() > 200 {
                continue;
            }
            let one = format!("[{}]\n{}\n", p.under, p.text.trim());
            if !out.is_empty() && out.len() + one.len() > MOST {
                continue;
            }
            out.push_str(&one);
        }
        (!out.is_empty()).then_some(out)
    }
}

/// Is this about the computer it is asked on, or about DiscoveryOS?
fn about_this(ask: &str) -> bool {
    if ask.len() > 400 {
        return false;
    }
    let t = format!(" {} ", plain(ask).replace("wi-fi", "wifi").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let has = |l: &[&str]| l.iter().any(|w| t.contains(&format!(" {w} ")));
    // Somebody else's system, or another device.
    if has(&["iphone", "ipad", "macbook", "mac", "chromebook", "on windows", "in windows", "ubuntu", "fedora", "bazzite", "excel", "word", "photoshop", "car", "fridge", "android phone", "pixel", "galaxy", "playstation", "xbox"]) && !has(&["discoveryos", "ground control"]) {
        return false;
    }
    let asks = ask.contains('?')
        || ["how ", "how's ", "where", "what", "which", "why", "can ", "could ", "can i", "can you tell", "is there", "is it", "do i", "does", "i can't", "i cant", "i cannot", "my ", "help", "is my", "is this", "there is no", "there s no", "no sound", "are my"].iter().any(|w| t.trim_start().starts_with(&plain(w).replace('\'', " ")))
        || has(&["doesn t work", "don t work", "isn t working", "not working", "won t", "stopped working", "broken", "fails", "failed", "error", "aren t", "can t", "didn t", "is slow", "so slow", "keeps", "drains", "blurry", "is loud", "so loud", "frozen", "freezes", "crashes", "is missing", "is gone", "disappeared"]);
    if !asks {
        return false;
    }
    if has(&["discoveryos", "discovery os", "ground control", "local ai", "cosmic", "duskfall", "pacman", "flatpak", "flathub", "aur", "forge"]) {
        return true;
    }
    let here = has(&["this computer", "my computer", "the computer", "this laptop", "my laptop", "the laptop", "this pc", "my pc", "my machine", "this machine", "this system", "my system", "the system"]);
    // What a computer has, and a home, a job or a body has not.
    let topic = has(&[
        "wifi", "bluetooth", "printer", "printers", "scanner", "wallpaper", "screenshot", "screenshots", "dark mode", "firmware", "bios", "usb", "usb stick", "fingerprint", "fingerprint reader", "pin unlock", "secure boot", "unlock screen", "lock screen",
        "sign in screen", "launcher", "panel", "dock", "workspace", "workspaces", "tiling", "dictation", "dictate", "microphone", "mouse", "mouse buttons", "keyboard", "keyboard layout", "colemak", "hotspot", "tv hotspot", "jellyfin", "kiwix", "disk space",
        "drive", "hard drive", "ssd", "backup", "backups", "back up my", "back up files", "back up this", "an app", "apps", "app permissions", "permissions", "terminal", "sudo", "steam", "proton", "controller", "android app", "android apps", "apk", "waydroid", "distrobox", "updates", "an update", "the update", "last update", "an upgrade",
        "package", "packages", "snapshot", "icons", "mouse pointer", "cursor", "monitor", "monitors", "second screen", "refresh rate", "vpn", "firewall", "swap", "hibernate", "battery", "charge limit", "webcam", "smart card", "cac", "scheduler",
        "windows program", "windows programs", "exe", "install chrome", "a browser", "no sound", "the sound", "speakers", "airpods", "headphones", "headset", "second user", "another user", "user account", "encrypted", "side by side", "split screen", "two windows", "zip file", "zip files", "files with my phone", "photos from my phone", "from my phone", "roll back", "remotely", "fan is loud", "fan is so loud", "fans are loud", "fan so loud", "while asleep", "night light", "blue light", "my password", "my screen",
        "remote help", "bug report", "report a bug", "startup menu", "recovery", "reinstall", "factory reset", "external drive", "deleted file", "older version", "previous version", "earlier version", "offline", "zen", "keyring", "sleep mode", "file history",
    ]);
    here || topic
}

fn guide() -> Option<&'static Guide> {
    static IT: OnceLock<Option<Guide>> = OnceLock::new();
    IT.get_or_init(|| {
        let p = std::env::var_os("DISCOVERY_GUIDE").map_or_else(|| PathBuf::from(GUIDE), PathBuf::from);
        load(&p)
    })
    .as_ref()
}

fn load(p: &Path) -> Option<Guide> {
    std::fs::read_to_string(p).ok().map(|h| Guide::new(&h)).filter(|g| g.all.len() > 50)
}

/// What the guide says about a question, to go with it.
pub fn beside(ask: &str) -> Option<String> {
    with(guide()?, ask)
}

/// The same for `discovery ask`, which is only ever asked about this computer.
pub fn for_ask(ask: &str) -> Option<String> {
    (ask.len() <= 400).then(|| guide()?.said(ask)).flatten()
}

/// What the answer's line of steps says.
pub fn note() -> crate::localai::ToolNote {
    crate::localai::ToolNote { name: "guide".into(), words: "Looked in the guide of DiscoveryOS".into(), ..Default::default() }
}

fn with(g: &Guide, ask: &str) -> Option<String> {
    let said = about_this(ask).then(|| g.said(ask))??;
    Some(format!(
        "(From the app, not the person: this computer runs DiscoveryOS, and its guide says the following. If it fits what they ask, answer from it in your own few words, with the names of pages, buttons and commands exactly as written here. Name no menu, button or command for DiscoveryOS that isn't here; if it isn't here, say that the guide doesn't tell. If they ask about something else, leave this out.)\n{}",
        said.trim_end()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here() -> Guide {
        load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/guide.html")).unwrap()
    }

    /// Everyday questions, and words that must be in what goes with them.
    const ASKED: [(&str, &str); 86] = [
        ("How do I go back to the previous version?", "discovery back"),
        ("The last update broke something, what now?", "discovery back"),
        ("how do i undo installing a package", "discovery undo"),
        ("I deleted a file by accident, can I get it back? It was on my laptop", "discovery restore"),
        ("How do I back up my files to a USB drive?", "Back up your files"),
        ("where do I change what my mouse buttons do?", "Mouse buttons"),
        ("How can I change the wallpaper?", "Wallpaper"),
        ("How do I take a screenshot?", "Print Screen"),
        ("how do I turn on dark mode", "Appearance"),
        ("My printer isn't showing up, what do I do?", "Print Settings"),
        ("How do I update this computer?", "Updates"),
        ("How do I get the newest DiscoveryOS build?", "Upgrade now"),
        ("Can I use my fingerprint to sign in on this computer?", "discovery fingerprint on"),
        ("How do I unlock my laptop with a PIN?", "pin-unlock"),
        ("what is secure boot and should I turn it on", "Secure Boot"),
        ("My drive is full, how do I free up disk space?", "Free up space"),
        ("How do I install an app?", "COSMIC Store"),
        ("how do i remove an app", "remove"),
        ("How do I install Android apps?", "Android"),
        ("Can I open an apk file on this computer?", "APK"),
        ("How do I let an Android app see my Documents folder on this computer?", "Share a folder"),
        ("How do I watch Jellyfin on my TV without a router?", "TV hotspot"),
        ("How do I start dictation?", "Super + H"),
        ("The microphone doesn't work", "Microphone"),
        ("How do I stop updates from using my phone hotspot?", "hotspot-updates"),
        ("How do I connect my bluetooth headphones?", "Bluetooth"),
        ("How do I set up a second hard drive?", "/mnt/"),
        ("Can I restart into Windows from here? My computer has both", "Restart into Windows"),
        ("How do I change the unlock screen?", "unlock-screen"),
        ("What does Ground Control do?", "Ground Control"),
        ("How do I keep the screen from tiling windows?", "Super + Y"),
        ("How do I lock the screen on this computer?", "Super + L"),
        ("How can I let someone help me remotely with my computer?", "Remote help"),
        ("How do I report a bug in DiscoveryOS?", "Report a bug"),
        ("Where do I add a model in Local AI?", "Settings \u{203a} Models"),
        ("How do I move Local AI's models to another drive?", "Where models are kept"),
        ("Can Local AI see my files?", "Your folders"),
        ("How do I use Local AI from my phone?", "SimpleX"),
        ("How do I stop an app from using the camera on this computer?", "App permissions"),
        ("How do I install something from the AUR?", "aur install"),
        ("How do I run an Ubuntu program on DiscoveryOS?", "ubuntu"),
        ("My laptop's battery drains fast, what is using it?", "discovery power"),
        ("The computer won't start after an update, what do I do?", "Space"),
        ("How do I get a fresh start on this computer but keep my files?", "discovery reset"),
        ("How do I move to a new computer with all my files? This laptop is old", "Bring your files back"),
        ("how do I install apps on a computer without internet", "Apps on a USB drive"),
        ("What is the shortcut for Local AI?", "Super + Shift + A"),
        ("How do I update the firmware of my laptop?", "Firmware from the computer's maker"),
        ("Steam games say compatibility tool failed on my computer", "discovery fix steam"),
        ("How do I change the icons?", "Icons"),
        ("how do I keep this version of the system for good", "discovery pin"),
        ("How do I make Local AI run something every Friday?", "Schedules"),
        ("can local ai make pictures", "Settings \u{203a} Pictures"),
        ("The apps I picked aren't showing up on my computer", "discovery apps"),
        ("pacman won't install anything", "pacman refuses"),
        ("How do I make a USB stick to install DiscoveryOS on another computer?", "Impression"),
        ("Can I make the text bigger on my computer?", "scaling"),
        ("Where can I see what changed in DiscoveryOS?", "Guide and what's new"),
        ("Can I hibernate my laptop?", "Hibernate isn't set up"),
        ("I forgot my drive password, what can I do on this laptop?", "There's no recovery"),
        ("what happens if the power goes out during an update", "power cut"),
        ("Which version of DiscoveryOS do I have?", "discovery about"),
        ("how to connect my airpods", "Settings \u{203a} Bluetooth"),
        ("my wifi keeps dropping on this laptop", "Fix my computer"),
        ("how do I set up my printer", "print window by itself"),
        ("how do I take a screenshot", "Print Screen"),
        ("can I run windows programs here", "Bottles"),
        ("how do I install chrome", "COSMIC Store"),
        ("how do I uninstall an app", "Uninstall"),
        ("there is no sound from my speakers", "Sound"),
        ("how do I add a second user", "Settings \u{203a} Users"),
        ("is my laptop encrypted", "encrypted"),
        ("battery drains fast while asleep", "Sleep"),
        ("fan is loud on this laptop", "fan"),
        ("how do I see two windows side by side", "Super + Y"),
        ("how do I let someone help me remotely", "Set up remote help"),
        ("how do I report a problem with discoveryos", "Help and guide \u{203a} Report a bug"),
        ("how do I open a zip file", "Extract"),
        ("how do I get photos from my phone", "appears in Files"),
        ("how do I make local ai forget something", "Memory and taste"),
        ("which model should I use in local ai", "Quick on this computer"),
        ("local ai is slow", "Quick on this computer"),
        ("how do I stop local ai from going online", "Offline only"),
        ("can I roll back two versions", "discovery back 2"),
        ("how do I move discoveryos to a new computer", "Bring your files back"),
        ("how do I make my dock smaller", "Desktop \u{203a} Panel"),
    ];

    #[test]
    fn everyday_questions_get_the_right_part_of_the_guide() {
        let g = here();
        let mut missed = Vec::new();
        for (ask, has) in ASKED {
            let s = with(&g, ask).unwrap_or_default();
            if !s.split_once(")\n").is_some_and(|x| x.1.contains(has)) {
                let heads: Vec<&str> = s.lines().filter(|l| l.starts_with('[')).collect();
                missed.push(format!("{ask}\n    wanted {has}, got {heads:?}"));
            }
        }
        println!("{} of {} right\n{}", ASKED.len() - missed.len(), ASKED.len(), missed.join("\n"));
        assert!(missed.len() <= 1, "{}", missed.join("\n"));
    }

    #[test]
    fn other_questions_go_without_it() {
        let g = here();
        for no in [
            "Who wrote Middlemarch?",
            "How do I update my resume?",
            "What should I cook tonight?",
            "How do I take a screenshot on my iPhone?",
            "Write an apology to my neighbor for the noise",
            "How do I freeze a row in Excel?",
            "What is the capital of Peru?",
            "Turn on dark mode",
            "How do I back up a trailer into a narrow driveway?",
            "How do I get a red wine stain out of a shirt?",
            "Is it going to rain tomorrow?",
            "how many cups are in 2 liters",
            "Summarize the document I attached",
            "Help from a friend moving house, what should I offer?",
            "How do I split the screen door?",
            "Who is the fan favorite on the show?",
            "How do I change my Netflix password?",
        ] {
            assert_eq!(with(&g, no), None, "{no}");
        }
        assert!(with(&g, "How do I go back to the previous version?").is_some_and(|s| s.len() < 3_200));
    }
}
