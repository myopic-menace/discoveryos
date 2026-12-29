//! Which keys to press for some words on the person's own keyboard layout.
//!
//! ydotool presses keys by their place, and its `type` believes every
//! keyboard is a US one: on Colemak "hello" came out as "hkuuy", and Ctrl + S
//! was Ctrl + R. Here the keyboard's own map (libxkbcommon, the one COSMIC
//! uses) is asked which key gives which letter, for any layout there is.

use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::Path;
use xkbcommon_dl as xkb;

const SHIFT: u16 = 42;

/// The person's keyboard: its layout, variant and options ("ctrl:nocaps").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Board {
    pub layout: String,
    pub variant: String,
    pub options: String,
}

impl Board {
    pub fn in_use(home: &Path) -> Board {
        let (layout, variant) = crate::keyboard::in_use(home);
        let cosmic = fs::read_to_string(home.join(".config/cosmic/com.system76.CosmicComp/v1/xkb_config")).unwrap_or_default();
        Board { layout, variant, options: options_in(&cosmic) }
    }

    /// Is it a US keyboard, the only one ydotool can type on by itself?
    pub fn is_us(&self) -> bool {
        matches!(self.layout.as_str(), "" | "us") && self.variant.is_empty()
    }
}

/// The options in COSMIC's keyboard settings: `options: Some("ctrl:nocaps"),`.
fn options_in(t: &str) -> String {
    let Some((_, rest)) = t.split_once("options:") else { return String::new() };
    let line = rest.lines().next().unwrap_or("");
    line.split('"').nth(1).unwrap_or("").to_string()
}

/// Every letter the keyboard can type, with the keys to hold for it.
#[derive(Debug, Clone, Default)]
pub struct Keys {
    letters: HashMap<char, (u16, Vec<u16>)>,
    /// Letters as the keys give them with nothing held: for Ctrl + S.
    plain: HashMap<char, u16>,
}

/// The keys that type something, by their numbers (Linux's KEY_ codes): the
/// four rows, the space bar, and the extra key beside the left Shift.
fn typing_keys() -> impl Iterator<Item = u16> {
    (2..=13).chain(16..=27).chain(30..=41).chain(43..=53).chain([57, 86, 89, 124])
}

impl Keys {
    /// None without libxkbcommon, or for a layout it doesn't know. `caps`:
    /// Caps Lock is on.
    pub fn of(b: &Board, caps: bool) -> Option<Keys> {
        let lib = xkb::xkbcommon_option()?;
        let c = |s: &str| CString::new(s).ok();
        let layout = c(if b.layout.is_empty() { "us" } else { &b.layout })?;
        let (variant, options, none) = (c(&b.variant)?, c(&b.options)?, c("")?);
        let names = xkb::xkb_rule_names { rules: none.as_ptr(), model: none.as_ptr(), layout: layout.as_ptr(), variant: variant.as_ptr(), options: options.as_ptr() };
        let mut out = Keys::default();
        // Safety: libxkbcommon's own calls, each result checked before it is
        // used, and everything given back at the end. The names outlive them.
        unsafe {
            let context = (lib.xkb_context_new)(xkb::xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            if context.is_null() {
                return None;
            }
            let map = (lib.xkb_keymap_new_from_names)(context, &names, xkb::xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS);
            if map.is_null() {
                (lib.xkb_context_unref)(context);
                return None;
            }
            let state = (lib.xkb_state_new)(map);
            if !state.is_null() {
                let mask = |name: &[u8]| {
                    let i = (lib.xkb_keymap_mod_get_index)(map, name.as_ptr().cast());
                    if i < 32 { 1u32 << i } else { 0 }
                };
                let (shift, third, lock) = (mask(b"Shift\0"), mask(b"Mod5\0"), mask(b"Lock\0"));
                let locked = if caps { lock } else { 0 };
                let code = |k: u16| u32::from(k) + 8;
                // The key that is AltGr here (ISO_Level3_Shift).
                let altgr = [100u16, 58, 43, 86].into_iter().find(|k| (lib.xkb_state_key_get_one_sym)(state, code(*k)) == 0xfe03);
                let mut ways = vec![(0, vec![]), (shift, vec![SHIFT])];
                if let Some(a) = altgr.filter(|_| third > 0) {
                    ways.push((third, vec![a]));
                    ways.push((shift | third, vec![SHIFT, a]));
                }
                for (held, keys) in &ways {
                    (lib.xkb_state_update_mask)(state, *held, 0, locked, 0, 0, 0);
                    for k in typing_keys() {
                        let ch = char::from_u32((lib.xkb_state_key_get_utf32)(state, code(k))).filter(|c| !c.is_control());
                        if let Some(ch) = ch {
                            out.letters.entry(ch).or_insert_with(|| (k, keys.clone()));
                        }
                    }
                }
                // Shortcuts go by the letter on the key, Caps Lock or not.
                (lib.xkb_state_update_mask)(state, 0, 0, 0, 0, 0, 0);
                for k in typing_keys() {
                    if let Some(ch) = char::from_u32((lib.xkb_state_key_get_utf32)(state, code(k))).filter(|c| !c.is_control()) {
                        out.plain.entry(ch).or_insert(k);
                    }
                }
                (lib.xkb_state_unref)(state);
            }
            (lib.xkb_keymap_unref)(map);
            (lib.xkb_context_unref)(context);
        }
        (!out.letters.is_empty()).then_some(out)
    }

    /// Presses for some words, as ydotool's `key` takes them, one entry for
    /// each letter. None when a letter isn't on this keyboard.
    pub fn presses(&self, text: &str) -> Option<Vec<Vec<String>>> {
        text.chars()
            .map(|c| {
                let (key, held): (u16, &[u16]) = match c {
                    '\n' => (28, &[]),
                    '\t' => (15, &[]),
                    c => self.letters.get(&c).map(|(k, h)| (*k, h.as_slice()))?,
                };
                let down = held.iter().chain([&key]).map(|k| format!("{k}:1"));
                let up = [&key].into_iter().chain(held.iter().rev()).map(|k| format!("{k}:0"));
                Some(down.chain(up).collect())
            })
            .collect()
    }

    /// Where a key of a US keyboard is on this one, for shortcuts: S for
    /// Ctrl + S. A letter this keyboard lacks (Russian) keeps its place, as
    /// apps themselves take it.
    pub fn place(&self, us: u16) -> u16 {
        let Some(ch) = us_letter(us) else { return us };
        self.plain.get(&ch).copied().or_else(|| self.letters.get(&ch).map(|(k, _)| *k)).unwrap_or(us)
    }
}

/// What a key of a US keyboard says, unshifted.
fn us_letter(code: u16) -> Option<char> {
    let row = |first: u16, s: &str| code.checked_sub(first).and_then(|i| s.chars().nth(i.into()));
    match code {
        2..=13 => row(2, "1234567890-="),
        16..=27 => row(16, "qwertyuiop[]"),
        30..=41 => row(30, "asdfghjkl;'`"),
        43..=53 => row(43, "\\zxcvbnm,./"),
        _ => None,
    }
}

/// Is Caps Lock on? Its light says so.
pub fn caps_lock() -> bool {
    fs::read_dir("/sys/class/leds").into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().ends_with("::capslock")).any(|e| fs::read_to_string(e.path().join("brightness")).is_ok_and(|b| b.trim() != "0"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Type the presses on a keyboard of that layout and read what comes out.
    fn typed(b: &Board, presses: &[Vec<String>], caps: bool) -> String {
        let back: HashMap<(u16, Vec<u16>), char> = {
            let k = Keys::of(b, caps).unwrap();
            k.letters.into_iter().map(|(c, k)| (k, c)).collect()
        };
        let mut held: Vec<u16> = vec![];
        let mut out = String::new();
        for p in presses.iter().flatten() {
            let (k, d) = p.split_once(':').unwrap();
            let k: u16 = k.parse().unwrap();
            if d == "0" {
                held.retain(|h| *h != k);
            } else if let Some(c) = back.get(&(k, held.clone())) {
                out.push(*c);
            } else {
                held.push(k);
            }
        }
        assert!(held.is_empty(), "a key stayed down: {held:?}");
        out
    }

    fn board(layout: &str, variant: &str) -> Board {
        Board { layout: layout.into(), variant: variant.into(), options: String::new() }
    }

    #[test]
    fn words_are_typed_right_on_any_layout() {
        if Keys::of(&board("us", ""), false).is_none() {
            eprintln!("no libxkbcommon or keyboard maps here");
            return;
        }
        let words = "Hello, 48 comics: $191.52 (isn't it?) C:\\new ~/x_y {a|b} <c@d.org> #1 & 50% + \"q\" = `z`; [w]^2*3/4-!";
        for (l, v) in [("us", ""), ("us", "colemak"), ("us", "colemak_dh"), ("us", "dvorak"), ("us", "workman"), ("gb", "colemak"), ("gb", ""), ("ca", "eng")] {
            let k = Keys::of(&board(l, v), false).unwrap();
            assert_eq!(typed(&board(l, v), &k.presses(words).unwrap_or_else(|| panic!("{l} {v}")), false), words, "{l} {v}");
        }
        // Accents are dead keys there, and the letters are right all the same.
        for (l, v, w) in [("de", "", "Größe: 5 €?"), ("fr", "", "Où est l'été, à 9h?"), ("fr", "bepo", "Ça va, élève?"), ("de", "neo", "Schöne Grüße {1}")] {
            assert_eq!(typed(&board(l, v), &Keys::of(&board(l, v), false).unwrap().presses(w).unwrap_or_else(|| panic!("{l} {v}")), false), w, "{l} {v}");
        }
        // The known places: H is under N's neighbour on QWERTY, E under K.
        let colemak = Keys::of(&board("us", "colemak"), false).unwrap();
        assert_eq!(colemak.presses("eE\n").unwrap(), [vec!["37:1", "37:0"], vec!["42:1", "37:1", "37:0", "42:0"], vec!["28:1", "28:0"]]);
        // A letter that isn't on the keyboard: the clipboard's work.
        assert!(colemak.presses("日本").is_none() && Keys::of(&board("ru", ""), false).unwrap().presses("hello").is_none());
        // Caps Lock left on doesn't turn the words round.
        let on = Keys::of(&board("us", "colemak"), true).unwrap();
        assert_eq!(on.presses("eE").unwrap(), [vec!["42:1", "37:1", "37:0", "42:0"], vec!["37:1", "37:0"]]);
        assert!(Keys::of(&board("no-such", ""), false).is_none());
    }

    #[test]
    fn shortcuts_press_the_letter_not_its_place() {
        let Some(us) = Keys::of(&board("us", ""), false) else { return };
        for code in typing_keys().filter(|k| us_letter(*k).is_some()) {
            assert_eq!(us.place(code), code);
        }
        let c = Keys::of(&board("us", "colemak"), true).unwrap();
        // S, T, F and A on Colemak; Z, X, C and V stay.
        assert_eq!([31, 20, 33, 30, 44, 45, 46, 47].map(|k| c.place(k)), [32, 33, 18, 30, 44, 45, 46, 47]);
        // Enter, Ctrl, arrows: the same everywhere.
        assert_eq!([28, 29, 103, 125].map(|k| c.place(k)), [28, 29, 103, 125]);
        assert_eq!(Keys::of(&board("us", "dvorak"), false).unwrap().place(47), 52);
        // Digits need Shift on a French keyboard, but Ctrl + 1 is that key.
        assert_eq!(Keys::of(&board("fr", ""), false).unwrap().place(2), 2);
        assert_eq!(Keys::of(&board("ru", ""), false).unwrap().place(46), 46);
    }

    #[test]
    fn the_keyboards_options_are_read() {
        assert_eq!(options_in("(\n    layout: \"us\",\n    options: Some(\"ctrl:nocaps,compose:ralt\"),\n    repeat_delay: 600,\n)"), "ctrl:nocaps,compose:ralt");
        assert_eq!(options_in("(\n    options: None,\n    x: \"no\",\n)"), "");
        assert!(board("", "").is_us() && board("us", "").is_us() && !board("us", "colemak").is_us() && !board("gb", "").is_us());
    }
}
