//! Keyboard layouts: the list to choose from, and the matching text-console keymap.

use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct KeyLayout {
    pub layout: String,
    pub variant: String,
    pub name: String,
}

impl KeyLayout {
    pub fn us() -> KeyLayout {
        KeyLayout { layout: "us".into(), variant: String::new(), name: "English (US)".into() }
    }
    pub fn key(&self) -> String {
        if self.variant.is_empty() { self.layout.clone() } else { format!("{}:{}", self.layout, self.variant) }
    }
}

impl std::fmt::Display for KeyLayout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

/// Parse xkeyboard-config's `evdev.lst`.
pub fn parse_lst(text: &str) -> Vec<KeyLayout> {
    let mut section = "";
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(s) = t.strip_prefix('!') {
            section = match s.trim() {
                "layout" => "layout",
                "variant" => "variant",
                _ => "",
            };
            continue;
        }
        if t.is_empty() || section.is_empty() {
            continue;
        }
        let Some((code, rest)) = t.split_once(char::is_whitespace) else { continue };
        let rest = rest.trim();
        if section == "layout" {
            if code == "custom" {
                continue;
            }
            out.push(KeyLayout { layout: code.into(), variant: String::new(), name: rest.into() });
        } else if let Some((layout, name)) = rest.split_once(':') {
            out.push(KeyLayout { layout: layout.trim().into(), variant: code.into(), name: name.trim().into() });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.dedup_by(|a, b| a.layout == b.layout && a.variant == b.variant);
    out
}

/// The keyboards most people look for, offered as one-tap choices:
/// (layout, variant, short label).
pub const COMMON: &[(&str, &str, &str)] = &[
    ("us", "", "English (US)"),
    ("us", "colemak", "Colemak"),
    ("us", "colemak_dh", "Colemak-DH"),
    ("us", "dvorak", "Dvorak"),
    ("gb", "", "English (UK)"),
    ("fr", "", "French (AZERTY)"),
    ("be", "", "Belgian (AZERTY)"),
    ("de", "", "German (QWERTZ)"),
    ("es", "", "Spanish"),
    ("latam", "", "Spanish (Latin America)"),
    ("ca", "", "Canadian French"),
    ("it", "", "Italian"),
    ("pt", "", "Portuguese"),
    ("br", "", "Portuguese (Brazil)"),
];

/// The one-tap choices that exist on this system, with their labels.
pub fn common(all: &[KeyLayout]) -> Vec<(KeyLayout, &'static str)> {
    COMMON
        .iter()
        .filter_map(|(l, v, label)| all.iter().find(|k| k.layout == *l && k.variant == *v).map(|k| (k.clone(), *label)))
        .collect()
}

/// The languages offered as buttons: (layout, label). Everything else is
/// reached through "More".
pub const FAMILIES: &[(&str, &str)] =
    &[("us", "English (US)"), ("gb", "English (UK)"), ("fr", "French"), ("de", "German"), ("es", "Spanish")];

/// Ways of typing offered as buttons under a language, where it has them:
/// (variant, label).
pub const STYLES: &[(&str, &str)] =
    &[("colemak", "Colemak"), ("colemak_dh", "Colemak-DH"), ("dvorak", "Dvorak"), ("workman", "Workman"), ("bepo", "B\u{c9}PO"), ("neo", "Neo 2")];

const QWERTY: [&str; 10] = ["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"];

/// What the ten keys of the top letter row type, for the layouts offered as
/// buttons. Used to draw a small picture so a layout can be recognised.
pub fn top_row(layout: &str, variant: &str) -> Option<[&'static str; 10]> {
    Some(match (layout, variant) {
        (_, "colemak") => ["Q", "W", "F", "P", "G", "J", "L", "U", "Y", ";"],
        (_, "colemak_dh") => ["Q", "W", "F", "P", "B", "J", "L", "U", "Y", ";"],
        ("us" | "gb", "dvorak") => ["'", ",", ".", "P", "Y", "F", "G", "C", "R", "L"],
        ("us", "workman") => ["Q", "D", "R", "W", "B", "J", "F", "U", "P", ";"],
        ("fr", "bepo") => ["B", "\u{c9}", "P", "O", "\u{c8}", "^", "V", "D", "L", "J"],
        ("de", "neo") => ["X", "V", "L", "C", "W", "K", "H", "G", "F", "Q"],
        ("us" | "gb" | "es" | "latam" | "it" | "pt" | "br" | "ca" | "nl" | "se" | "no" | "dk" | "fi" | "pl", "") => QWERTY,
        ("fr" | "be", "") => ["A", "Z", "E", "R", "T", "Y", "U", "I", "O", "P"],
        ("de" | "ch" | "at" | "cz" | "hu", "") => ["Q", "W", "E", "R", "T", "Z", "U", "I", "O", "P"],
        _ => return None,
    })
}

/// Which keys of a top row differ from a standard English keyboard.
pub fn differs_from_qwerty(row: &[&str; 10]) -> [bool; 10] {
    let mut out = [false; 10];
    for i in 0..10 {
        out[i] = row[i] != QWERTY[i];
    }
    out
}

/// The name of a language's standard layout, by its first six letters.
pub fn standard_label(layout: &str) -> String {
    match top_row(layout, "") {
        Some(row) => format!("Standard ({})", row[..6].concat()),
        None => "Standard".to_string(),
    }
}

/// The styles to offer for one language: its standard layout first, then
/// the well-known alternatives that exist for it on this system.
pub fn styles_for(all: &[KeyLayout], layout: &str) -> Vec<(KeyLayout, String)> {
    let mut out = Vec::new();
    if let Some(base) = all.iter().find(|k| k.layout == layout && k.variant.is_empty()) {
        out.push((base.clone(), standard_label(layout)));
    }
    for (variant, label) in STYLES {
        if let Some(k) = all.iter().find(|k| k.layout == layout && k.variant == *variant) {
            out.push((k.clone(), label.to_string()));
        }
    }
    out
}

/// Extra words people type that the official names leave out.
fn also_known_as(k: &KeyLayout) -> &'static str {
    match (k.layout.as_str(), k.variant.as_str()) {
        ("us", "") => "american qwerty usa united states",
        ("gb", "") => "british qwerty united kingdom england",
        ("fr", "") | ("be", "") => "azerty",
        ("de", "") | ("ch", "") | ("at", "") => "qwertz",
        ("fr", v) if v.starts_with("bepo") => "bépo",
        ("latam", _) => "mexico mexican",
        ("br", _) => "brazilian",
        ("jp", _) => "nihongo",
        _ => "",
    }
}

/// Find keyboards by what someone would type: every word has to appear in
/// the name, in the short code ("us", "colemak") or in a common nickname.
/// The plainest matches come first.
pub fn search<'a>(all: &'a [KeyLayout], query: &str) -> Vec<&'a KeyLayout> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(|w| w.to_string()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, &KeyLayout)> = Vec::new();
    for k in all {
        let name = k.name.to_lowercase();
        let hay = format!("{name} {} {} {}", k.layout, k.variant.replace('_', "-"), also_known_as(k));
        if !words.iter().all(|w| hay.contains(w.as_str())) {
            continue;
        }
        // Names (or nicknames) that start with the first word come first,
        // and a language's standard layout comes before its variations.
        let starts = format!("{name} {}", also_known_as(k)).split(|c: char| !c.is_alphanumeric()).any(|part| part.starts_with(words[0].as_str()));
        let rank = if starts { 0 } else { 4 } + u8::from(!k.variant.is_empty());
        hits.push((rank, k));
    }
    // Ties go to the English (US) family, then to the shortest name.
    hits.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then((a.1.layout != "us").cmp(&(b.1.layout != "us")))
            .then(a.1.name.len().cmp(&b.1.name.len()))
            .then(a.1.name.cmp(&b.1.name))
    });
    hits.into_iter().map(|(_, k)| k).collect()
}

pub fn load_layouts() -> Vec<KeyLayout> {
    for p in ["/usr/share/X11/xkb/rules/evdev.lst", "/usr/share/X11/xkb/rules/base.lst"] {
        if let Ok(t) = fs::read_to_string(p) {
            let v = parse_lst(&t);
            if !v.is_empty() {
                return v;
            }
        }
    }
    vec![KeyLayout::us()]
}

/// Console keymaps whose names can't be worked out from the desktop layout's.
/// Each types the same letters and digits as the layout it stands for (UK
/// Colemak has none of its own: only a few symbols differ).
const CONSOLE_NAMES: [(&str, &str, &str); 9] = [
    ("us", "colemak_dh", "mod-dh-ansi-us"),
    ("us", "colemak_dh_iso", "mod-dh-iso-us"),
    ("gb", "colemak", "colemak"),
    ("gb", "colemak_dh", "mod-dh-iso-uk"),
    ("gb", "dvorak", "dvorak-uk"),
    ("de", "neo", "neo"),
    ("de", "dvorak", "dvorak-de"),
    ("es", "dvorak", "dvorak-es"),
    ("latam", "dvorak", "dvorak-la"),
];

/// Pick the text-console keymap that best matches a desktop layout, using
/// systemd's conversion table and the keymaps that are actually installed.
pub fn console_keymap(layout: &str, variant: &str, model_map: &str, installed: &dyn Fn(&str) -> bool) -> String {
    let mut exact = None;
    let mut by_layout = None;
    for line in model_map.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = t.split_whitespace().collect();
        if f.len() < 4 {
            continue;
        }
        let (keymap, lay, var) = (f[0], f[1], f[3]);
        // The table lists several layouts separated by commas for some keymaps; use the first.
        let lay = lay.split(',').next().unwrap_or(lay);
        let var = if var == "-" { "" } else { var.split(',').next().unwrap_or(var) };
        if lay == layout {
            if var == variant && exact.is_none() {
                exact = Some(keymap.to_string());
            }
            if var.is_empty() && by_layout.is_none() {
                by_layout = Some(keymap.to_string());
            }
        }
    }
    let mut candidates: Vec<String> = Vec::new();
    if let Some(k) = exact {
        candidates.push(k);
    }
    if let Some((_, _, k)) = CONSOLE_NAMES.iter().find(|(l, v, _)| *l == layout && *v == variant) {
        candidates.push(k.to_string());
    }
    if !variant.is_empty() {
        candidates.push(format!("{layout}-{variant}"));
        if layout == "us" {
            candidates.push(variant.to_string());
        }
    }
    if let Some(k) = by_layout {
        candidates.push(k);
    }
    candidates.push(layout.to_string());
    candidates.into_iter().find(|k| installed(k)).unwrap_or_else(|| "us".to_string())
}

fn keymap_names(dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            keymap_names(&p, out);
        } else if let Some(n) = p.file_name().and_then(|n| n.to_str()) {
            if let Some(i) = n.find(".map") {
                out.push(n[..i].to_string());
            }
        }
    }
}

/// Console keymap for the running system's data files (or those under `root`).
pub fn console_keymap_on(root: &Path, layout: &str, variant: &str) -> String {
    let map = fs::read_to_string(root.join("usr/share/systemd/kbd-model-map")).unwrap_or_default();
    let mut names = Vec::new();
    keymap_names(&root.join("usr/share/kbd/keymaps"), &mut names);
    keymap_names(&root.join("usr/share/keymaps"), &mut names);
    console_keymap(layout, variant, &map, &|k| names.iter().any(|n| n == k))
}

/// /etc/vconsole.conf: read by the text console and by the unlock screen.
pub fn vconsole_conf(keymap: &str, layout: &str, variant: &str) -> String {
    let mut s = format!("KEYMAP={keymap}\nXKBLAYOUT={layout}\n");
    if !variant.is_empty() {
        s.push_str(&format!("XKBVARIANT={variant}\n"));
    }
    s
}

/// The layout and variant the unlock screen types with: XKBLAYOUT and
/// XKBVARIANT from /etc/vconsole.conf (the first of each when several are listed).
pub fn xkb_from_vconsole(text: &str) -> Option<(String, String)> {
    let value = |key: &str| {
        text.lines().rev().find_map(|l| l.trim().strip_prefix(key).and_then(|v| v.strip_prefix('='))).map(|v| v.trim().trim_matches('"').split(',').next().unwrap_or("").trim().to_string())
    };
    let layout = value("XKBLAYOUT").filter(|l| !l.is_empty())?;
    Some((layout, value("XKBVARIANT").unwrap_or_default()))
}

/// The key that types v, by its number (Linux's KEY_ codes), so that Ctrl + V
/// can be pressed for a program. The number belongs to the key's place: on a
/// Workman keyboard the place of an English V is C, and Ctrl + C is no paste.
/// Taken from the layouts in xkeyboard-config.
pub fn v_key(layout: &str, variant: &str) -> u32 {
    match (layout, variant) {
        ("us", "dvorak-r") => 51,
        ("fr", "dvorak") => 22,
        (_, v) if v.contains("dvorak") || v.starts_with("dvp") => 52,
        ("us", v) if v.starts_with("workman") || v == "colemak_dh_ortho" => 48,
        ("fr", v) if v.starts_with("bepo") => 22,
        ("fr", "ergol_iso") => 46,
        ("de", "neo") => 17,
        ("lv", "ergonomic") => 21,
        ("lt", "ratise") => 49,
        ("tr", "e") => 40,
        ("tr", "f") | (_, "ku_f" | "crh_f") => 46,
        ("pt" | "br", v) if v.starts_with("nativo") => 50,
        _ => 47,
    }
}

/// The person's keyboard as COSMIC keeps it (the first one, when there are
/// several), else the one the computer was set up with.
pub fn in_use(home: &Path) -> (String, String) {
    let first = |t: &str, key: &str| t.split_once(key).and_then(|(_, r)| r.split('"').nth(1)).map(|v| v.split(',').next().unwrap_or("").trim().to_string());
    let cosmic = fs::read_to_string(home.join(".config/cosmic/com.system76.CosmicComp/v1/xkb_config")).ok();
    cosmic
        .and_then(|t| Some((first(&t, "layout:").filter(|l| !l.is_empty())?, first(&t, "variant:").unwrap_or_default())))
        .or_else(|| xkb_from_vconsole(&fs::read_to_string("/etc/vconsole.conf").ok()?))
        .unwrap_or_default()
}

/// vconsole.conf with its KEYMAP set to `keymap`, or None when it already is.
/// Every other line stays as it was.
pub fn with_console_keymap(text: &str, keymap: &str) -> Option<String> {
    let mut maps = text.lines().filter_map(|l| l.trim().strip_prefix("KEYMAP="));
    let current = maps.next().map(|v| v.trim().trim_matches('"').to_string());
    if current.as_deref() == Some(keymap) && maps.next().is_none() {
        return None;
    }
    let mut out = String::new();
    let mut done = false;
    for line in text.lines() {
        if line.trim().starts_with("KEYMAP=") {
            if !done {
                out.push_str(&format!("KEYMAP={keymap}\n"));
                done = true;
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !done {
        out = format!("KEYMAP={keymap}\n{out}");
    }
    Some(out)
}

/// Keep the text console typing the same letters as the unlock screen and
/// the desktop (5.87). Both read XKBLAYOUT/XKBVARIANT, but the plain text
/// password prompt, shown when the designed unlock screen is not, reads
/// KEYMAP. Desktop settings that go through systemd-localed can rewrite
/// KEYMAP to "us" while the layout stays Colemak, and then a right password
/// is refused at that prompt. Returns (old, new) when vconsole.conf at
/// `root` was changed.
pub fn sync_console_keymap(root: &Path) -> Option<(String, String)> {
    let path = root.join("etc/vconsole.conf");
    let text = fs::read_to_string(&path).ok()?;
    let (layout, variant) = xkb_from_vconsole(&text)?;
    let wanted = console_keymap_on(root, &layout, &variant);
    // No better match than plain US for a layout that is not plain US: leave
    // whatever was chosen alone rather than guess.
    if wanted == "us" && !(layout == "us" && variant.is_empty()) {
        return None;
    }
    let old = text.lines().rev().find_map(|l| l.trim().strip_prefix("KEYMAP=")).unwrap_or("").trim().trim_matches('"').to_string();
    // Only the language's standard keymap was found, not one for this way of
    // typing: a keymap someone picked for it is the better one.
    if !variant.is_empty() && !["", "us"].contains(&old.as_str()) && wanted == console_keymap_on(root, &layout, "") {
        return None;
    }
    let new = with_console_keymap(&text, &wanted)?;
    crate::util::write_atomic(&path, new.as_bytes(), 0o644).ok()?;
    Some((old, wanted))
}

/// The name people know a layout by ("English (Colemak-DH)"), from the
/// keyboard list of the system at `root`.
pub fn name_on(root: &Path, layout: &str, variant: &str) -> Option<String> {
    let text = fs::read_to_string(root.join("usr/share/X11/xkb/rules/evdev.lst")).ok()?;
    let all = parse_lst(&text);
    all.iter().find(|k| k.layout == layout && k.variant == variant).map(|k| k.name.clone())
}

/// The words for the unlock screen's keyboard label of the system at
/// `root`: what its unlock screen really types with, by name.
pub fn unlock_label_on(root: &Path) -> Option<String> {
    let conf = fs::read_to_string(root.join("etc/vconsole.conf")).ok()?;
    let (layout, variant) = xkb_from_vconsole(&conf)?;
    let name = name_on(root, &layout, &variant)
        .or_else(|| name_on(Path::new("/"), &layout, &variant))
        .unwrap_or_else(|| if variant.is_empty() { layout.clone() } else { format!("{layout} ({variant})") });
    Some(format!("Keyboard: {name}"))
}

/// COSMIC's keyboard setting, in its own file format.
pub fn cosmic_xkb_config(layout: &str, variant: &str) -> String {
    format!(
        "(\n    rules: \"\",\n    model: \"\",\n    layout: \"{layout}\",\n    variant: \"{variant}\",\n    options: None,\n    repeat_delay: 600,\n    repeat_rate: 25,\n)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LST: &str = "! model\n  pc105 Generic 105-key PC\n\n! layout\n  us              English (US)\n  fr              French\n  custom          A user-defined custom Layout\n\n! variant\n  colemak         us: English (Colemak)\n  dvorak          us: English (Dvorak)\n  azerty          fr: French (AZERTY)\n  bepo            fr: French (BEPO)\n\n! option\n  grp Switching to another layout\n";

    #[test]
    fn the_v_key_is_where_the_keyboard_has_it() {
        for (l, v, n) in [("us", "", 47), ("fr", "", 47), ("us", "colemak", 47), ("us", "colemak_dh", 47), ("us", "dvorak", 52), ("us", "workman", 48), ("fr", "bepo", 22), ("de", "neo", 17), ("tr", "f", 46)] {
            assert_eq!(v_key(l, v), n, "{l} {v}");
        }
        let home = std::env::temp_dir().join(format!("discovery-in-use-{}", std::process::id()));
        let p = home.join(".config/cosmic/com.system76.CosmicComp/v1/xkb_config");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, cosmic_xkb_config("us,ru", "workman,")).unwrap();
        assert_eq!(in_use(&home), ("us".into(), "workman".into()));
        fs::write(&p, cosmic_xkb_config("de", "")).unwrap();
        assert_eq!(in_use(&home), ("de".into(), String::new()));
        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn console_keymap_follows_the_layout() {
        let localed = "# Written by systemd-localed(8)\nKEYMAP=us\nXKBLAYOUT=us\nXKBVARIANT=colemak\n";
        assert_eq!(with_console_keymap(localed, "colemak").unwrap(), "# Written by systemd-localed(8)\nKEYMAP=colemak\nXKBLAYOUT=us\nXKBVARIANT=colemak\n");
        assert_eq!(with_console_keymap("KEYMAP=colemak\nXKBLAYOUT=us\n", "colemak"), None);
        assert_eq!(with_console_keymap("XKBLAYOUT=us\n", "us").unwrap(), "KEYMAP=us\nXKBLAYOUT=us\n");
        let dir = std::env::temp_dir().join(format!("discovery-kbd-{}", std::process::id()));
        fs::create_dir_all(dir.join("etc")).unwrap();
        fs::create_dir_all(dir.join("usr/share/kbd/keymaps/i386/colemak")).unwrap();
        fs::create_dir_all(dir.join("usr/share/kbd/keymaps/i386/qwerty")).unwrap();
        fs::write(dir.join("usr/share/kbd/keymaps/i386/colemak/colemak.map.gz"), b"").unwrap();
        fs::write(dir.join("usr/share/kbd/keymaps/i386/qwerty/us.map.gz"), b"").unwrap();
        fs::write(dir.join("etc/vconsole.conf"), localed).unwrap();
        assert_eq!(sync_console_keymap(&dir), Some(("us".into(), "colemak".into())));
        assert!(fs::read_to_string(dir.join("etc/vconsole.conf")).unwrap().contains("KEYMAP=colemak\n"));
        assert_eq!(sync_console_keymap(&dir), None);
        // No keymap is known for this one: the one picked for it is kept,
        // not replaced by the plain UK one. KEYMAP=us is still brought closer.
        fs::write(dir.join("usr/share/kbd/keymaps/i386/qwerty/uk.map.gz"), b"").unwrap();
        fs::create_dir_all(dir.join("usr/share/systemd")).unwrap();
        fs::write(dir.join("usr/share/systemd/kbd-model-map"), "uk gb pc105 - x\n").unwrap();
        fs::write(dir.join("etc/vconsole.conf"), "KEYMAP=\"mac-uk\"\nXKBLAYOUT=gb\nXKBVARIANT=mac\n").unwrap();
        assert_eq!(sync_console_keymap(&dir), None);
        fs::write(dir.join("etc/vconsole.conf"), "KEYMAP=us\nXKBLAYOUT=gb\nXKBVARIANT=mac\n").unwrap();
        assert_eq!(sync_console_keymap(&dir), Some(("us".into(), "uk".into())));
        // A layout with no console keymap at all is left alone.
        fs::write(dir.join("etc/vconsole.conf"), "KEYMAP=us\nXKBLAYOUT=xx\n").unwrap();
        assert_eq!(sync_console_keymap(&dir), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn top_rows() {
        assert_eq!(top_row("us", "colemak").unwrap().concat(), "QWFPGJLUY;");
        assert_eq!(differs_from_qwerty(&top_row("us", "colemak").unwrap()), [false, false, true, true, true, true, true, true, true, true]);
        assert_eq!(differs_from_qwerty(&top_row("fr", "").unwrap())[..3], [true, true, false]);
        assert!(differs_from_qwerty(&top_row("gb", "").unwrap()).iter().all(|d| !d));
        assert_eq!(top_row("ru", ""), None);
        assert_eq!(standard_label("ru"), "Standard");
    }

    #[test]
    fn finding_a_keyboard() {
        let all = match std::fs::read_to_string("/usr/share/X11/xkb/rules/evdev.lst") {
            Ok(t) => parse_lst(&t),
            Err(_) => return, // no keyboard list on this machine
        };
        let first = |q: &str| search(&all, q).first().map(|k| k.key()).unwrap_or_default();
        assert_eq!(first("colemak"), "us:colemak");
        assert_eq!(first("Colemak DH"), "us:colemak_dh");
        assert_eq!(first("dvorak"), "us:dvorak");
        assert_eq!(first("azerty"), "fr");
        assert_eq!(first("qwertz"), "de");
        assert_eq!(first("french"), "fr");
        assert_eq!(first("bepo"), "fr:bepo");
        assert!(search(&all, "zzzz").is_empty());
        assert!(search(&all, "  ").is_empty());
        let us: Vec<String> = styles_for(&all, "us").into_iter().map(|(_, l)| l).collect();
        assert_eq!(us, vec!["Standard (QWERTY)", "Colemak", "Colemak-DH", "Dvorak", "Workman"]);
        let fr: Vec<String> = styles_for(&all, "fr").into_iter().map(|(_, l)| l).collect();
        assert_eq!(fr[0], "Standard (AZERTY)");
        assert!(fr.iter().any(|l| l.starts_with("B")) && !fr.contains(&"Colemak".to_string()), "{fr:?}");
        assert_eq!(styles_for(&all, "de")[0].1, "Standard (QWERTZ)");
        for (layout, _) in FAMILIES {
            assert!(!styles_for(&all, layout).is_empty(), "{layout} has no standard layout");
        }
        let labels: Vec<&str> = common(&all).iter().map(|(_, l)| *l).collect();
        assert!(labels.contains(&"Colemak") && labels.contains(&"French (AZERTY)"), "{labels:?}");
    }

    #[test]
    fn list() {
        let v = parse_lst(LST);
        assert_eq!(v.len(), 6);
        let c = v.iter().find(|k| k.variant == "colemak").unwrap();
        assert_eq!((c.layout.as_str(), c.name.as_str()), ("us", "English (Colemak)"));
        assert!(v.iter().any(|k| k.layout == "fr" && k.variant == "azerty"));
        assert!(!v.iter().any(|k| k.layout == "custom"));
        assert_eq!(c.key(), "us:colemak");
    }

    #[test]
    fn keymaps() {
        let map = "# comment\nus us pc105+inet - terminate:ctrl_alt_bksp\nfr fr pc105 - terminate:ctrl_alt_bksp\nfr-latin9 fr pc105 latin9 terminate:ctrl_alt_bksp\ndvorak us pc105+inet dvorak terminate:ctrl_alt_bksp\nde-latin1 de pc105 - x\n";
        let have = |k: &str| ["us", "fr", "fr-latin9", "dvorak", "colemak", "de-latin1", "fr-bepo"].contains(&k);
        assert_eq!(console_keymap("us", "", map, &have), "us");
        assert_eq!(console_keymap("us", "dvorak", map, &have), "dvorak");
        assert_eq!(console_keymap("us", "colemak", map, &have), "colemak");
        assert_eq!(console_keymap("fr", "azerty", map, &have), "fr");
        assert_eq!(console_keymap("fr", "bepo", map, &have), "fr-bepo");
        assert_eq!(console_keymap("de", "", map, &have), "de-latin1");
        assert_eq!(console_keymap("xx", "yy", map, &have), "us");
        // Colemak-DH and Neo go by other names on the text console.
        let named = |k: &str| have(k) || ["mod-dh-ansi-us", "neo"].contains(&k);
        assert_eq!(console_keymap("us", "colemak_dh", map, &named), "mod-dh-ansi-us");
        assert_eq!(console_keymap("de", "neo", map, &named), "neo");
        assert_eq!(console_keymap("us", "colemak_dh", map, &have), "us", "not installed: as before");
    }

    #[test]
    fn unlock_screen_layout() {
        assert_eq!(xkb_from_vconsole("KEYMAP=colemak\nXKBLAYOUT=us\nXKBVARIANT=colemak_dh\n"), Some(("us".into(), "colemak_dh".into())));
        assert_eq!(xkb_from_vconsole("KEYMAP=fr\nXKBLAYOUT=\"fr,us\"\n"), Some(("fr".into(), String::new())));
        assert_eq!(xkb_from_vconsole("KEYMAP=us\n"), None);
    }

    #[test]
    fn duplicate_keymaps_cannot_override_the_sync() {
        let old = "KEYMAP=colemak\n# keep this\nKEYMAP=us\nXKBLAYOUT=us\nXKBVARIANT=colemak\n";
        let new = with_console_keymap(old, "colemak").unwrap();
        assert_eq!(new, "KEYMAP=colemak\n# keep this\nXKBLAYOUT=us\nXKBVARIANT=colemak\n");
        assert!(with_console_keymap(&new, "colemak").is_none());
        assert_eq!(xkb_from_vconsole("XKBLAYOUT=us\nXKBLAYOUT=fr\n"), Some(("fr".into(), String::new())));
    }

    #[test]
    fn files() {
        assert_eq!(vconsole_conf("colemak", "us", "colemak"), "KEYMAP=colemak\nXKBLAYOUT=us\nXKBVARIANT=colemak\n");
        assert_eq!(vconsole_conf("fr", "fr", ""), "KEYMAP=fr\nXKBLAYOUT=fr\n");
        assert!(cosmic_xkb_config("us", "colemak").contains("layout: \"us\",\n    variant: \"colemak\","));
    }
}
