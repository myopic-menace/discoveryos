//! Text that isn't written in UTF-8 (5.161): older web pages, mail and files
//! from Windows. A page in Russian or Japanese came out as rows of wrong
//! letters, and a text file saved as "Unicode" by Windows couldn't be added.

/// The older Western letters of Windows, also what pages that say
/// ISO-8859-1 mean by it.
const WESTERN: &str = "CP1252";

/// What a page or a mail calls its letters, as the system's own converter
/// knows them. Browsers take the wider Windows kin for several of them.
fn known_as(charset: &str) -> Option<String> {
    let c = charset.trim().trim_matches(['"', '\'']).to_ascii_uppercase();
    if c.is_empty() || c.len() > 40 || !c.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b)) {
        return None;
    }
    Some(
        match c.as_str() {
            "ISO-8859-1" | "ISO8859-1" | "ISO_8859-1" | "LATIN1" | "LATIN-1" | "US-ASCII" | "ASCII" | "WINDOWS-1252" | "X-CP1252" => WESTERN,
            "ISO-8859-9" | "LATIN5" => "CP1254",
            "GB2312" | "GBK" | "X-GBK" | "GB_2312-80" | "CP936" => "GB18030",
            "SHIFT_JIS" | "SHIFT-JIS" | "X-SJIS" | "SJIS" | "MS_KANJI" => "CP932",
            "KS_C_5601-1987" | "EUC-KR" | "KSC5601" => "CP949",
            "BIG5" | "X-X-BIG5" => "BIG5-HKSCS",
            "ISO-8859-8-I" => "ISO-8859-8",
            "UTF8" => "UTF-8",
            // Without a mark at the start, the kind Windows writes.
            "UTF-16" | "UNICODE" => "UTF-16LE",
            _ => return Some(c),
        }
        .to_string(),
    )
}

/// The text these bytes are in `charset`, a mark in place of each byte that
/// is nothing in it. None when nobody knows such letters.
pub fn decode(bytes: &[u8], charset: &str) -> Option<String> {
    let name = known_as(charset)?;
    if name == "UTF-8" {
        return Some(String::from_utf8_lossy(bytes).into_owned());
    }
    let (to, from) = (c"UTF-8", std::ffi::CString::new(name).ok()?);
    // SAFETY: both names end in a zero; the answer is checked before use.
    let cd = unsafe { libc::iconv_open(to.as_ptr(), from.as_ptr()) };
    if cd as isize == -1 {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len() + bytes.len() / 2);
    let mut buf = [0u8; 8192];
    let mut at = bytes.as_ptr() as *mut libc::c_char;
    let mut left = bytes.len();
    loop {
        let (mut o, mut room) = (buf.as_mut_ptr() as *mut libc::c_char, buf.len());
        // SAFETY: `at` and `left` stay within `bytes` (iconv only reads
        // there and moves both together), `o` and `room` within `buf`.
        let r = unsafe { libc::iconv(cd, &mut at, &mut left, &mut o, &mut room) };
        let why = std::io::Error::last_os_error().raw_os_error();
        out.extend_from_slice(&buf[..buf.len() - room]);
        if r != usize::MAX {
            break;
        }
        if why == Some(libc::E2BIG) {
            continue;
        }
        // A byte that is no letter here, or one cut off at the end.
        out.extend_from_slice("\u{fffd}".as_bytes());
        if left <= 1 {
            break;
        }
        // SAFETY: at least one more byte is left after this one.
        at = unsafe { at.add(1) };
        left -= 1;
    }
    // SAFETY: opened above and not used again.
    unsafe { libc::iconv_close(cd) };
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// The text of a file that says nothing about its letters.
pub fn text(bytes: &[u8]) -> String {
    let by_mark = match bytes {
        [0xef, 0xbb, 0xbf, rest @ ..] => Some((rest, "UTF-8")),
        [0xff, 0xfe, rest @ ..] => Some((rest, "UTF-16LE")),
        [0xfe, 0xff, rest @ ..] => Some((rest, "UTF-16BE")),
        _ => None,
    };
    if let Some(t) = by_mark.and_then(|(rest, cs)| decode(rest, cs)) {
        return t;
    }
    let t = String::from_utf8_lossy(bytes);
    // Not one letter beyond the plain ones is right: it isn't UTF-8 with a
    // bad spot in it, it is the older kind.
    if t.contains('\u{fffd}') && !t.chars().any(|c| !c.is_ascii() && c != '\u{fffd}') {
        if let Some(w) = decode(bytes, WESTERN) {
            return w;
        }
    }
    t.into_owned()
}

/// Two bytes a letter, as Windows saves "Unicode" text: full of zeros, but
/// not a file of another kind.
pub fn wide(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff])
}

/// A web page's text: UTF-8 when it is, else what the page itself names.
pub fn page(bytes: &[u8]) -> String {
    if wide(bytes) || std::str::from_utf8(bytes).is_ok() {
        return text(bytes);
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
    let named = head.split("charset=").skip(1).map(|r| r.trim_start_matches(['"', '\'', ' ']).split(|c: char| !(c.is_ascii_alphanumeric() || "-_.:".contains(c))).next().unwrap_or("")).find(|n| !n.is_empty());
    match named {
        Some("utf-8" | "utf8") | None => text(bytes),
        Some(n) => decode(bytes, n).unwrap_or_else(|| text(bytes)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_every_kind_are_read() {
        // "Привет, мир", "日本語のページ", "中文网页", "Žluťoučký kůň".
        let ru = b"<html><head><meta charset=\"windows-1251\"></head>\xcf\xf0\xe8\xe2\xe5\xf2, \xec\xe8\xf0";
        assert!(page(ru).ends_with("Привет, мир"), "{}", page(ru));
        let jp = b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=Shift_JIS\">\x93\xfa\x96\x7b\x8c\xea\x82\xcc\x83\x79\x81\x5b\x83\x57";
        assert!(page(jp).ends_with("日本語のページ"), "{}", page(jp));
        let cn = b"<meta charset=gb2312>\xd6\xd0\xce\xc4\xcd\xf8\xd2\xb3";
        assert!(page(cn).ends_with("中文网页"), "{}", page(cn));
        assert_eq!(decode(b"\xaelu\xbbou\xe8k\xfd k\xf9\xf2", "iso-8859-2").unwrap(), "Žluťoučký kůň");
        // Windows' own marks, and pages that say the older name for them.
        assert_eq!(text(b"\x93caf\xe9\x94 \x96 5 \x80"), "\u{201c}café\u{201d} \u{2013} 5 €");
        assert!(page(b"<meta charset=iso-8859-1>caf\xe9 \x96 cr\xe8me").ends_with("café \u{2013} crème"));
        // UTF-8 stays, also when the page says otherwise or has a bad spot.
        assert!(page("<meta charset=iso-8859-1>café".as_bytes()).ends_with("café"));
        assert_eq!(text(b"caf\xc3\xa9 \xff ok"), "café \u{fffd} ok");
        // Rubbish: marks in its place, never an end that isn't reached.
        assert_eq!(decode(b"a\xff\xffb\x81", "Shift_JIS").unwrap().chars().next(), Some('a'));
        assert_eq!(decode(b"", "Shift_JIS").unwrap(), "");
        assert_eq!(decode(b"abc", "no-such-letters"), None);
        assert_eq!(decode(b"abc", "UTF-8//IGNORE"), None);
        // Longer than one round of the converter.
        assert_eq!(decode(&b"\xcf".repeat(50_000), "windows-1251").unwrap().chars().count(), 50_000);
    }

    #[test]
    fn windows_text_files_are_read() {
        let utf16: Vec<u8> = [0xff, 0xfe].into_iter().chain("Größe\r\n12 €".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(text(&utf16), "Größe\r\n12 €");
        assert_eq!(text("\u{feff}name,city".as_bytes()), "name,city");
        let d = std::env::temp_dir().join(format!("discovery-letters-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        for (name, bytes, has) in [("wide.txt", &utf16[..], "Größe"), ("old.csv", b"name,city\nJos\xe9,M\xe1laga", "José,Málaga")] {
            let f = d.join(name);
            std::fs::write(&f, bytes).unwrap();
            let t = crate::localai::index_text(&f, &stop).map_err(|e| e.words());
            assert!(t.as_ref().is_ok_and(|t| t.contains(has)), "{name}: {t:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
