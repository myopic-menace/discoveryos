//! A sign, a flyer, a notice: a few words, large, on one sheet to print and
//! hang up. Drawn as an infographic it was sent back for having no numbers
//! and no chart, three times over.

use crate::localai_doc::{self as doc, plain, spans, Block};

pub const HOW: &str = "Call save_file with a name ending in .pdf (or .png if they want a picture) and only the words that go on it, in Markdown: `# ` and the few words that catch the eye, then one line each for when and where, in **bold**, then the rest as short lines or bullets. The app draws them large on one sheet. Say everything once. No table, no emoji, no sources, and nothing they didn't tell you.";

pub const CERTIFICATE: &str = "Call save_file with a name ending in .pdf and only the words that go on it, in Markdown, each on its own line with an empty line between: `# Certificate of ...`, `This certifies that`, the person's name alone in **bold**, one sentence that says what for and when, and last a line `Signature: ____   Date: ____`, with the name of who signs under it if they gave one. The app draws the frame. Say everything once: no headings, no list, no table, nothing in [brackets], and nothing they didn't tell you.";

/// A certificate or a diploma to be made.
pub fn certificate(text: &str) -> bool {
    let q = format!(" {} ", text.to_lowercase());
    ["certificate", "diploma"].iter().any(|w| q.contains(w)) && [" make ", " create ", " design ", " need ", " want ", " write ", " print", "can you do "].iter().any(|w| q.contains(w)) && !["birth certificate", "ssl", "tls", "gift certificate", "certificate error", "https"].iter().any(|w| q.contains(w))
}

/// Do they want something to hang up or hand out, with a few words on it?
pub fn asked(text: &str) -> bool {
    let q = format!(" {} ", text.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == ':')).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let has = |w: &[&str]| w.iter().any(|w| q.contains(w));
    if !has(&[" make ", " create ", " design ", " print", " need ", " want ", " draw ", " write "]) || has(&[" infographic", " chart", " web page", " website", " slides"]) {
        return false;
    }
    has(&[" hang up", " hang it", " a sign for ", " a sign that ", " a sign to ", " a sign with ", " a sign saying ", " sale sign", " door sign", " a notice ", " to put up "])
        || has(&[" poster", " flyer", " flier", " invitation"]) && has(&[" sale", " party", " lost ", " missing ", " open house", " concert", " meeting", " wedding", " birthday", " class", " event", " club", " lessons", " wanted", " for hire", " reward", " am ", " pm ", "am ", "pm ", " o clock", " invite", " fair ", " festival", " potluck", " barbecue", " bbq"])
}

fn without_emoji(t: &str) -> String {
    t.chars().filter(|c| !matches!(*c as u32, 0x2190..=0x2bff | 0xfe00..=0xfe0f | 0x1f000..=0x1ffff | 0x200d)).collect()
}

/// The sheet, `w` by `h` pixels. None for one with more on it than a sign has.
pub fn html(title: &str, text: &str, w: u32, h: u32) -> Option<String> {
    let text: String = without_emoji(text).lines().filter(|l| !["icon:", "style:", "source:", "sources:"].iter().any(|k| l.trim().to_lowercase().starts_with(k))).map(|l| format!("{}\n", l.trim_end())).collect();
    // Each line is one of its own on a sign.
    let text = text.lines().map(|l| if l.trim().is_empty() || l.starts_with(['-', '*', '#', '>', '|']) && !l.starts_with("**") { format!("{l}\n") } else { format!("{l}\n\n") }).collect::<String>();
    let (mut top, mut big, mut rest, mut items, mut size) = (String::new(), String::new(), String::new(), Vec::new(), 0);
    let mut long = 1;
    let mut later = false;
    for b in doc::read(&text) {
        match &b {
            Block::Heading(_, l) | Block::Para(l) | Block::Centered(l) | Block::Quote(l) => {
                let t = plain(l).trim().to_string();
                if t.is_empty() || !t.chars().any(char::is_alphanumeric) {
                    continue;
                }
                size += t.len();
                if top.is_empty() {
                    long = t.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(1).max(t.chars().count().div_ceil(3));
                    top = format!("<h1>{}</h1>", spans(l));
                } else if matches!(b, Block::Heading(..)) {
                    later = true;
                    rest += &format!("<p class=\"h\">{}</p>", spans(l));
                } else if !later && l.iter().all(|r| r.bold || r.text.trim().is_empty()) {
                    big += &format!("<p>{}</p>", doc::esc(&t));
                } else {
                    rest += &format!("<p>{}</p>", spans(l));
                }
            }
            Block::Item(_, _, l) => {
                size += plain(l).len();
                items.push(format!("<span>{}</span>", spans(l)));
                if items.len() == 1 {
                    rest.push('\u{1}');
                }
            }
            Block::Rule => {}
            _ => return None,
        }
    }
    if top.is_empty() || size > 480 || items.len() > 10 {
        return None;
    }
    rest = rest.replace('\u{1}', &format!("<p class=\"i\">{}</p>", items.join("")));
    let font = ((w as f64 - 150.0) / (long as f64 * 0.62)).clamp(44.0, 150.0);
    Some(format!("<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title><style>*{{box-sizing:border-box;margin:0}}html,body{{width:{w}px;background:#fff}}main{{width:{w}px;height:{h}px;padding:26px}}section{{height:100%;border:10px solid #1f4e79;border-radius:18px;padding:44px 40px;display:flex;flex-direction:column;align-items:center;justify-content:space-evenly;text-align:center;font-family:'Inter','Noto Sans','Liberation Sans','DejaVu Sans',sans-serif;color:#16222e}}h1,p{{text-wrap:balance}}h1{{font-size:{font:.0}px;line-height:1.04;font-weight:800;color:#1f4e79;letter-spacing:-.01em}}div{{display:flex;flex-direction:column;gap:16px;align-items:center}}.w p{{font-size:46px;font-weight:700;line-height:1.2}}.r p{{font-size:32px;line-height:1.3}}.r .h{{font-weight:700}}.i{{display:flex;flex-wrap:wrap;justify-content:center;gap:12px 14px}}.i span{{border:3px solid #1f4e79;border-radius:12px;padding:6px 22px;font-size:34px;font-weight:600}}</style></head><body><main><section>{top}{}{}</section></main></body></html>", doc::esc(title), if big.is_empty() { String::new() } else { format!("<div class=\"w\">{big}</div>") }, if rest.is_empty() { String::new() } else { format!("<div class=\"r\">{rest}</div>") }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_and_what_isnt_one() {
        for yes in ["Make a picture I can print and hang up: Garage sale, Saturday", "I need a flyer for my guitar lessons", "Design a poster for our lost cat, reward $50", "Make me a sign for the door: back at 3 PM", "Make an invitation to Mila's birthday party"] {
            assert!(asked(yes), "{yes}");
        }
        for no in ["Make a poster about how heat pumps work", "What is a sign of the flu?", "Write a letter I can sign", "Make an infographic about our club"] {
            assert!(!asked(no), "{no}");
        }
    }

    #[test]
    fn a_sign_is_large_and_whole() {
        let t = "# Garage Sale\n**Saturday, January 16, 9 AM to 2 PM**\n\u{1f4cd} **14 Mill Road**\n\n## What we have\n- \u{1f6e0} Tools\n- Books\n- Toys\n\nCome by!\n\nSources: you\n";
        let h = html("sale", t, 816, 1056).unwrap();
        assert!(h.contains("<h1>Garage Sale</h1><div class=\"w\"><p>Saturday, January 16, 9 AM to 2 PM</p><p>14 Mill Road</p></div>") && h.contains("<span>Tools</span><span>Books</span>") && h.contains("<p>Come by!</p>") && !h.contains("Sources") && !h.contains('\u{1f6e0}'), "{h}");
        assert!(html("x", "# A\n\n| a | b |\n|---|---|\n| 1 | 2 |\n", 816, 1056).is_none());
        if crate::localai_page::available() {
            let b = crate::localai_page::pdf(&h, Some(816)).unwrap();
            if let Ok(d) = std::env::var("KEEP_CERT") { std::fs::write(d, b).unwrap(); }
        }
    }
}
