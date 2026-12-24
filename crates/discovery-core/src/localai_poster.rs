//! Infographics from plain words (build 5.137). The model writes sections in
//! Markdown, as for a slide deck; this draws them as one tall page: big
//! numbers, numbered steps, cards, charts to scale and line icons. Small
//! models write the words well and draw badly, so the drawing is done here.

use crate::localai_doc::{esc, load_picture, plain, spans, Line};
use crate::localai_slides::{self as slides, Chart, Slide, STYLES};
use std::path::PathBuf;

/// How to write one, for the model.
pub const HOW: &str = "Call save_file with a name ending in .png (or .pdf to print) and the infographic as its content, in Markdown: it's drawn for you, with icons and charts. The first line may be `style: clean` (or dark, warm, forest). Then `# Headline` that says the finding in under 10 words, and one short line under it. Then 4 to 6 sections, each starting `## Short heading` with a line `Icon: name` under it and ONE of these: up to 3 lines like `Number: 3x | more heat than the electricity used`; numbered steps `1. ...` (up to 5, under 15 words each); 2 or 3 `### Heading` parts, each with its own `Icon:` line and a sentence; up to 5 short bullets; a chart: ```chart bar (or column, line, pie), then `title: ...`, optional `unit: %`, then one line for each bar with its own name, like `Heat pump: 1200`, then ```. Use at least one chart or number section, and different kinds. End with `Source: ...` if the facts came from one. Icons: home, sun, snow, flame, drop, bolt, leaf, wind, money, clock, heart, people, check, warning, chart, gear, book, food, phone, car, globe, lock, star, pin, tool, battery, arrow, idea. Only use numbers you're sure of. No emoji.";

/// Line drawings in a 24 by 24 square.
const ICONS: [(&str, &str); 28] = [
    ("home", "M3 11l9-8 9 8M5 9.5V20h14V9.5M10 20v-6h4v6"),
    ("sun", "M12 8a4 4 0 100 8 4 4 0 000-8M12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.4 1.4M17.6 17.6L19 19M5 19l1.4-1.4M17.6 6.4L19 5"),
    ("snow", "M12 2v20M3.3 7l17.4 10M20.7 7L3.3 17M9 3.5l3 2.5 3-2.5M9 20.5l3-2.5 3 2.5"),
    ("flame", "M12 2c1 4 6 6 6 12a6 6 0 01-12 0c0-2.500 1-4 2.500-5.500 0 2 1 3 2 3C11.500 9 10 6 12 2z"),
    ("drop", "M12 3c4 5 6 8 6 11a6 6 0 01-12 0c0-3 2-6 6-11z"),
    ("bolt", "M13 2L5 14h6l-1 8 8-12h-6l1-8z"),
    ("leaf", "M5 19C4 10 9 4 20 4c0 11-6 16-14 14M4 21c2-5 5-8 9-10"),
    ("wind", "M3 9h11a3 3 0 10-3-3M3 14h15a3 3 0 11-3 3M3 19h6"),
    ("money", "M3 6h18v12H3zM12 9.500a2.500 2.500 0 100 5 2.500 2.500 0 000-5M6.500 12h.01M17.500 12h.01"),
    ("clock", "M12 3a9 9 0 100 18 9 9 0 000-18M12 7v5l3.500 2"),
    ("heart", "M12 20C5 15 3 12 3 8.500A4.500 4.500 0 0112 7a4.500 4.500 0 019 1.500C21 12 19 15 12 20z"),
    ("people", "M9 5a3 3 0 100 6 3 3 0 000-6M3 20c0-4 2.500-6 6-6s6 2 6 6M16 5.500a3 3 0 010 5.500M17.500 14.500c2.500.700 3.500 2.700 3.500 5.500"),
    ("check", "M12 3a9 9 0 100 18 9 9 0 000-18M8 12.500l2.800 2.800L16 9.500"),
    ("warning", "M12 4l9 16H3zM12 10v4.500M12 17.300v.01"),
    ("chart", "M4 4v16h16M8.500 16v-4M12.500 16V8M16.500 16v-6"),
    ("gear", "M12 9a3 3 0 100 6 3 3 0 000-6M12 5a7 7 0 100 14 7 7 0 000-14M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M5 19l2-2M17 7l2-2"),
    ("book", "M12 6c-2-1.500-5-2-9-2v14c4 0 7 .500 9 2 2-1.500 5-2 9-2V4c-4 0-7 .500-9 2zM12 6v14"),
    ("food", "M6 3v7a2.500 2.500 0 005 0V3M8.500 3v18M17 21v-7h-2.500c0-6 1-10 2.500-11z"),
    ("phone", "M7 2.500h10v19H7zM11 18.500h2"),
    ("car", "M4 16v-4l2-5.500h12l2 5.500v4zM4 12h16M7 16v2.500M17 16v2.500"),
    ("globe", "M12 3a9 9 0 100 18 9 9 0 000-18M3 12h18M12 3c5 5.500 5 12.500 0 18M12 3c-5 5.500-5 12.500 0 18"),
    ("lock", "M5 11h14v10H5zM8 11V7.500a4 4 0 018 0V11M12 15v2.500"),
    ("star", "M12 3l2.700 5.900 6.300.700-4.700 4.300 1.300 6.300L12 17l-5.600 3.200 1.300-6.300L3 9.600l6.300-.700z"),
    ("pin", "M12 2.500a7 7 0 017 7c0 5-7 12-7 12s-7-7-7-12a7 7 0 017-7M12 7a2.500 2.500 0 100 5 2.500 2.500 0 000-5"),
    ("tool", "M14.500 6.500a4.500 4.500 0 016-3l-3 3 .500 2.500 2.500.500 2.500-2.500a4.500 4.500 0 01-6 5.500L8 21.500 3.500 17l9-9z"),
    ("battery", "M3 8h15v8H3zM21 11v2M6.500 11v2M10 11v2M13.500 11v2"),
    ("arrow", "M4 12h16M14 6l6 6-6 6"),
    ("idea", "M9 18h6M10 21h4M12 3a6 6 0 00-3.500 10.900c.500.400.500 1.100.500 1.600h6c0-.500 0-1.200.500-1.600A6 6 0 0012 3"),
];

/// Other words for them.
const ALSO: [(&str, &str); 30] = [
    ("house", "home"), ("fire", "flame"), ("heat", "flame"), ("cold", "snow"), ("water", "drop"), ("energy", "bolt"), ("electric", "bolt"), ("power", "bolt"), ("plant", "leaf"), ("nature", "leaf"), ("eco", "leaf"), ("air", "wind"), ("fan", "wind"), ("dollar", "money"), ("cost", "money"), ("saving", "money"), ("time", "clock"), ("health", "heart"), ("person", "people"), ("community", "people"), ("alert", "warning"), ("graph", "chart"), ("setting", "gear"), ("process", "gear"), ("meal", "food"), ("world", "globe"), ("earth", "globe"), ("location", "pin"), ("repair", "tool"), ("light", "idea"),
];

fn icon(name: &str) -> Option<&'static str> {
    let n = name.trim().to_lowercase();
    let find = |k: &str| ICONS.iter().find(|i| i.0 == k).map(|i| i.1);
    find(&n).or_else(|| ICONS.iter().find(|i| n.contains(i.0)).map(|i| i.1)).or_else(|| ALSO.iter().find(|a| n.contains(a.0)).and_then(|a| find(a.1)))
}

fn drawn(name: &str, size: u32) -> String {
    icon(name).map(|d| format!("<svg width=\"{size}\" height=\"{size}\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.7\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"{d}\"/></svg>")).unwrap_or_default()
}

#[derive(Default)]
struct Part {
    slide: Slide,
    icon: String,
    /// The icon of each ### heading.
    icons: Vec<String>,
}

fn read(text: &str) -> (String, Vec<Part>, String) {
    let (mut style, mut source, mut parts, mut code) = ("clean".to_string(), String::new(), Vec::<(Part, String)>::new(), false);
    for l in text.lines() {
        let t = l.trim();
        let low = t.trim_start_matches(['-', '*', ' ']).to_ascii_lowercase();
        if t.starts_with("```") {
            // A fence round the whole of it isn't part of it.
            if !code && !low.contains("chart") {
                continue;
            }
            code = !code;
        } else if !code {
            if let Some(v) = low.strip_prefix("style:").filter(|_| parts.is_empty()) {
                if let Some(k) = STYLES.iter().find(|k| v.contains(k.0)) {
                    style = k.0.into();
                }
                continue;
            }
            if t.len() >= 3 && t.bytes().all(|b| b == b'-') {
                continue;
            }
            if let Some(v) = low.strip_prefix("source:").or(low.strip_prefix("sources:")).or(low.strip_prefix("**source:**")) {
                source = t[t.len() - v.len()..].trim().to_string();
                continue;
            }
            if let Some(h) = t.strip_prefix("## ").or(t.strip_prefix("# ")) {
                parts.push((Part::default(), format!("# {h}\n")));
                continue;
            }
            if let (Some(v), Some(p)) = (low.strip_prefix("icon:"), parts.last_mut()) {
                let v = v.trim_matches(['*', '`', ' ']).to_string();
                match p.0.icons.last_mut() {
                    Some(i) => *i = v,
                    None => p.0.icon = v,
                }
                continue;
            }
            if let (true, Some(p)) = (t.starts_with("### "), parts.last_mut()) {
                p.0.icons.push(String::new());
            }
        }
        if parts.is_empty() && !t.is_empty() {
            parts.push(Default::default());
        }
        if let Some(p) = parts.last_mut() {
            p.1.push_str(l);
            p.1.push('\n');
        }
    }
    let parts = parts
        .into_iter()
        .flat_map(|(p, text)| {
            let mut s = slides::read(&text).slides.into_iter();
            let first = Part { slide: s.next().unwrap_or_default(), ..p };
            // What didn't fit with the rest goes on under the same heading.
            std::iter::once(first).chain(s.map(|slide| Part { slide: Slide { title: Vec::new(), ..slide }, ..Default::default() }))
        })
        .collect();
    (style, parts, source)
}

pub(crate) fn amount(n: f64, unit: &str) -> String {
    // Money has two places or none: $12.50, not $12.5.
    let money = matches!(unit.trim(), "$" | "\u{20ac}" | "\u{a3}");
    let t = if n.fract().abs() < 1e-9 { format!("{n:.0}") } else if money { format!("{n:.2}") } else { format!("{n:.1}") };
    let (whole, rest) = t.split_once('.').map_or((t.as_str(), String::new()), |(a, b)| (a, format!(".{b}")));
    let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |d| ("-", d));
    let mut w = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            w.push(',');
        }
        w.push(c);
    }
    match unit.trim() {
        u @ ("$" | "\u{20ac}" | "\u{a3}") => format!("{sign}{u}{w}{rest}"),
        "%" => format!("{sign}{w}{rest}%"),
        "" => format!("{sign}{w}{rest}"),
        u => format!("{sign}{w}{rest} {}", esc(u)),
    }
}

/// A chart as a drawing, every length to scale from zero.
fn chart(c: &Chart) -> String {
    let top = c.rows.iter().flat_map(|r| r.1.iter()).fold(0.0f64, |a, b| a.max(b.abs())).max(1e-9);
    let title = if c.title.is_empty() { String::new() } else { format!("<h4>{}</h4>", esc(&c.title)) };
    let key = |names: &mut dyn Iterator<Item = (usize, String)>| names.map(|(i, n)| format!("<span><i class=\"a{}\"></i>{n}</span>", i % 6 + 1)).collect::<String>();
    let many = c.series.len() > 1;
    let legend = if many && c.kind != "pie" { format!("<div class=\"key\">{}</div>", key(&mut c.series.iter().enumerate().map(|(i, s)| (i, esc(s))))) } else { String::new() };
    // Below zero: bars only, in a colour of their own.
    let below = c.rows.iter().any(|r| r.1.iter().any(|v| *v < 0.0));
    let colour = |s: usize, v: f64| if v < 0.0 && !many { 2 } else { s % 6 + 1 };
    match c.kind.as_str() {
        "pie" if !below => {
            let sum: f64 = c.rows.iter().map(|r| r.1[0].max(0.0)).sum::<f64>().max(1e-9);
            let round = 2.0 * std::f64::consts::PI * 80.0;
            let (mut at, mut x) = (0.0, String::new());
            for (i, r) in c.rows.iter().enumerate() {
                let part = r.1[0].max(0.0) / sum * round;
                x.push_str(&format!("<circle class=\"s{}\" cx=\"110\" cy=\"110\" r=\"80\" fill=\"none\" stroke-width=\"46\" stroke-dasharray=\"{:.2} {:.2}\" stroke-dashoffset=\"{:.2}\" transform=\"rotate(-90 110 110)\"/>", i % 6 + 1, (part - 2.0).max(0.5), round - (part - 2.0).max(0.5), -at));
                at += part;
            }
            format!("{title}<div class=\"pie\"><svg width=\"380\" height=\"380\" viewBox=\"0 0 220 220\">{x}</svg><div class=\"key tall\">{}</div></div>", key(&mut c.rows.iter().enumerate().map(|(i, r)| (i, format!("{} <b>{}</b>", esc(&r.0), amount(r.1[0], &c.unit))))))
        }
        "line" if c.rows.len() > 2 && !below => {
            let (w, h) = (880.0, 320.0);
            let xy = |i: usize, v: f64| (20.0 + i as f64 * (w - 40.0) / (c.rows.len() - 1) as f64, h - 10.0 - v.max(0.0) / top * (h - 60.0));
            let mut x = format!("<path class=\"base\" d=\"M0 {0}H{w}\"/>", h - 10.0);
            for s in 0..c.series.len() {
                let pts: Vec<String> = c.rows.iter().enumerate().map(|(i, r)| { let p = xy(i, r.1[s]); format!("{:.1} {:.1}", p.0, p.1) }).collect();
                x.push_str(&format!("<path class=\"s{}\" fill=\"none\" stroke-width=\"6\" stroke-linejoin=\"round\" stroke-linecap=\"round\" d=\"M{}\"/>", s % 6 + 1, pts.join("L")));
                // The first, the last and the highest are named; the line says the rest.
                let end = c.rows.len() - 1;
                let high = (0..=end).max_by(|a, b| c.rows[*a].1[s].total_cmp(&c.rows[*b].1[s])).filter(|i| !many && *i > end / 6 && *i < end - end / 6);
                if let Some((px, py)) = high.map(|i| xy(i, c.rows[i].1[s])) {
                    x.push_str(&format!("<circle class=\"f{}\" cx=\"{px:.1}\" cy=\"{py:.1}\" r=\"9\"/><text x=\"{px:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>", s % 6 + 1, py - 20.0, amount(top, &c.unit)));
                }
                for (i, next) in [(0, 1), (end, end - 1)] {
                    let (px, mut py) = xy(i, c.rows[i].1[s]);
                    let dot = py;
                    // The line goes up from here: the number goes under it, where there is room.
                    if !many && c.rows[next].1[s] > c.rows[i].1[s] && py < h - 60.0 {
                        py += 62.0;
                    }
                    x.push_str(&format!("<circle class=\"f{}\" cx=\"{px:.1}\" cy=\"{dot:.1}\" r=\"9\"/><text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"{}\">{}</text>", s % 6 + 1, if i == 0 { 0.0 } else { w }, py - 20.0, if i == 0 { "start" } else { "end" }, amount(c.rows[i].1[s], &c.unit)));
                }
            }
            // As many names under it as fit beside each other.
            let long = c.rows.iter().map(|r| r.0.chars().count()).max().unwrap_or(1) as f64 * 14.0 + 26.0;
            let step = c.rows.len().div_ceil(((w / long) as usize).clamp(2, 7));
            let last = c.rows.len() - 1;
            for (i, r) in c.rows.iter().enumerate().filter(|(i, _)| i % step == 0 && (*i == 0 || last - i >= step) || *i == last) {
                x.push_str(&format!("<text class=\"q\" x=\"{:.1}\" y=\"{}\" text-anchor=\"{}\">{}</text>", if i == 0 { 0.0 } else if i == last { w } else { xy(i, 0.0).0 }, h + 26.0, if i == 0 { "start" } else if i == last { "end" } else { "middle" }, esc(&r.0)));
            }
            format!("{title}{legend}<svg class=\"line\" width=\"{w}\" height=\"{}\" viewBox=\"0 0 {w} {}\">{x}</svg>", h + 40.0, h + 40.0)
        }
        "column" if !below && c.rows.len() <= 7 && c.rows.iter().all(|r| r.0.chars().count() <= 14) => {
            let x: String = c.rows.iter().map(|r| {
                let bars: String = r.1.iter().enumerate().map(|(s, v)| format!("<div class=\"col\"><b>{}</b><div class=\"a{}\" style=\"height:{:.0}px\"></div></div>", amount(*v, &c.unit), s % 6 + 1, (v.abs() / top * 260.0).max(3.0))).collect();
                format!("<div><div class=\"cols\">{bars}</div><p>{}</p></div>", esc(&r.0))
            }).collect();
            format!("{title}{legend}<div class=\"columns\">{x}</div>")
        }
        _ => {
            let x: String = c.rows.iter().map(|r| {
                let bars: String = r.1.iter().enumerate().map(|(s, v)| format!("<div class=\"bar\"><div class=\"a{}\" style=\"width:{:.1}%\"></div><b>{}</b></div>", colour(s, *v), (v.abs() / top * 80.0).max(0.6), amount(*v, &c.unit))).collect();
                format!("<p>{}</p>{bars}", esc(&r.0))
            }).collect();
            format!("{title}{legend}<div class=\"bars\">{x}</div>")
        }
    }
}

fn lines(ls: &[Line], tag: &str) -> String {
    ls.iter().map(|l| format!("<{tag}>{}</{tag}>", spans(l))).collect()
}

/// The page to take the picture of, and what to put right.
pub fn html(text: &str, picture: &dyn Fn(&str) -> Option<PathBuf>) -> Result<(String, Vec<String>), String> {
    let (style, parts, source) = read(text);
    if parts.len() < 2 {
        return Err(format!("An infographic needs a headline and sections. {HOW}"));
    }
    // A second heading with nothing under it is the line under the headline.
    let mut parts = parts;
    let bare = |s: &Slide| *s == Slide { title: s.title.clone(), ..Default::default() };
    if parts.len() > 3 && bare(&parts[0].slide) && bare(&parts[1].slide) {
        let sub = parts.remove(1).slide.title;
        parts[0].slide.paras.push(sub);
    }
    let mut problems = Vec::new();
    let c = STYLES.iter().find(|k| k.0 == style).unwrap_or(&STYLES[0]).1;
    let head = &parts[0].slide;
    let mut x = format!("<header>{}<div><h1>{}</h1>{}{}</div></header>", if icon(&parts[0].icon).is_some() { format!("<div class=\"mark\">{}</div>", drawn(&parts[0].icon, 96)) } else { String::new() }, spans(&head.title), lines(&head.paras, "p"), lines(&head.items.iter().map(|i| i.2.clone()).collect::<Vec<_>>(), "p"));
    // Numbers or a chart straight under the headline still count.
    let rest = Part { slide: Slide { title: Vec::new(), paras: Vec::new(), items: Vec::new(), ..head.clone() }, icons: parts[0].icons.clone(), ..Default::default() };
    let mut seen_big = false;
    for (n, p) in std::iter::once(&rest).chain(&parts[1..]).enumerate() {
        let s = &p.slide;
        let mut b = String::new();
        if !s.title.is_empty() {
            let i = drawn(&p.icon, 44);
            b.push_str(&format!("<h2>{}{}</h2>", if i.is_empty() { String::new() } else { format!("<span class=\"mark\">{i}</span>") }, spans(&s.title)));
        }
        // Short lines one after another are a list, marked or not.
        if s.paras.len() > 1 && s.paras.iter().all(|l| plain(l).chars().count() < 130) {
            b.push_str(&format!("<ul>{}</ul>", lines(&s.paras, "li")));
        } else {
            b.push_str(&lines(&s.paras, "p"));
        }
        if !s.numbers.is_empty() {
            seen_big = true;
            let longest = s.numbers.iter().map(|x| x.0.chars().count()).max().unwrap_or(1) as f64;
            let across = s.numbers.len().min(3) as f64;
            let size = ((900.0 / across - 56.0) / (longest * 0.6)).clamp(34.0, 104.0);
            let cards: String = s.numbers.iter().map(|(v, w)| format!("<div class=\"card\"><strong style=\"font-size:{size:.0}px\">{}</strong><p>{}</p></div>", esc(v), esc(w))).collect();
            b.push_str(&format!("<div class=\"cards n{}\">{cards}</div>", s.numbers.len().min(3)));
        }
        if !s.columns.is_empty() {
            let n = if s.columns.len() == 4 { 2 } else { s.columns.len().min(3) };
            let cards: String = s.columns.iter().enumerate().map(|(i, c)| {
                let one = c.1.len() == 1;
                let body: String = c.1.iter().map(|x| if one { format!("<p>{}</p>", spans(&x.2)) } else { format!("<li>{}</li>", spans(&x.2)) }).collect();
                format!("<div class=\"card\">{}<h3>{}</h3>{}</div>", drawn(p.icons.get(i).map_or("", String::as_str), 64), spans(&c.0), if one { body } else { format!("<ul>{body}</ul>") })
            }).collect();
            b.push_str(&format!("<div class=\"cards n{n}\">{cards}</div>"));
        }
        if !s.items.is_empty() {
            let steps = s.items.iter().all(|i| i.1.is_some());
            let li: String = s.items.iter().map(|i| format!("<li>{}</li>", spans(&i.2))).collect();
            b.push_str(&if steps { format!("<ol>{li}</ol>") } else { format!("<ul>{li}</ul>") });
        }
        if let Some(c) = &s.chart {
            seen_big = true;
            b.push_str(&chart(c));
        }
        if !s.table.is_empty() {
            let row = |r: &Vec<Line>, t: &str| format!("<tr>{}</tr>", r.iter().map(|c| format!("<{t}>{}</{t}>", spans(c))).collect::<String>());
            b.push_str(&format!("<table>{}{}</table>", row(&s.table[0], "th"), s.table[1..].iter().map(|r| row(r, "td")).collect::<String>()));
        }
        if !s.quote.is_empty() {
            b.push_str(&format!("<blockquote>{}</blockquote>", spans(&s.quote)));
        }
        if let Some((name, alt)) = &s.picture {
            match picture(name).and_then(|p| load_picture(&p)) {
                Some((bytes, kind)) => b.push_str(&format!("<img alt=\"{}\" src=\"data:image/{};base64,{}\">", esc(alt), if kind == "jpg" { "jpeg" } else { kind }, crate::localai::base64(&bytes))),
                None => problems.push(format!("The picture {name} isn't in this chat. Make it first with make_picture, or leave it out.")),
            }
        }
        if b.is_empty() {
            continue;
        }
        if n > 0 && !s.title.is_empty() && b.ends_with("</h2>") {
            problems.push(format!("The section \u{201c}{}\u{201d} has nothing under its heading.", plain(&s.title)));
        }
        let words: usize = s.items.iter().map(|i| plain(&i.2)).chain(s.paras.iter().map(|l| plain(l))).map(|t| t.split_whitespace().count()).sum();
        if words > 90 {
            problems.push(format!("The section \u{201c}{}\u{201d} has {words} words: say it in under 50, or show it as numbers or a chart.", plain(&s.title)));
        }
        x.push_str(&format!("<section>{b}</section>"));
    }
    if !seen_big {
        problems.push("It has no number and no chart: add a section with `Number:` lines or a chart, if there are figures you're sure of.".into());
    }
    if !source.is_empty() {
        x.push_str(&format!("<footer>Source: {}</footer>", spans(&crate::localai_doc::inline(&source))));
    }
    let accents: String = (0..6).map(|i| format!(".a{0}{{background:#{1}}}.s{0}{{stroke:#{1}}}.f{0}{{fill:#{1}}}", i + 1, c[4 + i])).collect();
    Ok((
        format!(
            "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{}</title><style>\
            *{{box-sizing:border-box}}body{{margin:0;width:1080px;background:#{bg};color:#{fg};font:28px/1.42 'Noto Sans','Open Sans','Liberation Sans',sans-serif}}\
            header{{background:#{top};color:#fff;padding:76px 72px 68px;display:flex;gap:44px;align-items:center}}header .mark{{color:#fff;opacity:.92;flex:none;line-height:0}}\
            h1{{font-size:76px;line-height:1.08;margin:0;letter-spacing:-.015em;text-wrap:balance}}header p{{font-size:34px;line-height:1.35;margin:22px 0 0;opacity:.86}}\
            section{{padding:52px 72px}}section:nth-of-type(even){{background:#{card}}}section>p{{margin:0 0 24px;max-width:880px}}section>:last-child{{margin-bottom:0}}\
            h2{{font-size:46px;line-height:1.15;margin:0 0 30px;display:flex;align-items:center;gap:22px}}h2 .mark{{flex:none;width:76px;height:76px;border-radius:50%;background:#{a1};color:#{on};display:flex;align-items:center;justify-content:center}}\
            h3{{font-size:32px;line-height:1.2;margin:0 0 10px}}h4{{font-size:28px;margin:0 0 20px;color:#{quiet}}}\
            .cards{{display:grid;gap:26px}}.n1{{grid-template-columns:1fr}}.n2{{grid-template-columns:1fr 1fr}}.n3{{grid-template-columns:repeat(3,1fr)}}\
            .card{{background:#{card};border-radius:22px;padding:32px 28px;min-width:0;overflow-wrap:anywhere}}section:nth-of-type(even) .card{{background:#{bg}}}.card p{{margin:0}}.card svg{{color:#{a1};display:block;margin:0 0 18px}}.card strong{{display:block;line-height:1.05;color:#{a1};letter-spacing:-.02em;margin:0 0 12px;white-space:nowrap}}.card ul{{font-size:26px}}\
            ul,ol{{list-style:none;margin:0;padding:0}}li{{position:relative;padding-left:44px;margin:0 0 16px}}li:last-child{{margin:0}}ul li:before{{content:'';position:absolute;left:6px;top:.5em;width:14px;height:14px;border-radius:50%;background:#{a2}}}\
            ol{{counter-reset:n}}ol li{{padding:10px 0 26px 98px;margin:0;min-height:98px;counter-increment:n}}ol li:before{{content:counter(n);position:absolute;left:0;top:0;width:66px;height:66px;border-radius:50%;background:#{a1};color:#{on};font-weight:700;font-size:32px;display:flex;align-items:center;justify-content:center;z-index:1}}ol li:not(:last-child):after{{content:'';position:absolute;left:31px;top:66px;bottom:0;width:4px;background:#{a1};opacity:.3}}ol li:last-child{{padding-bottom:0;min-height:66px}}\
            .bars p{{margin:20px 0 8px}}.bars p:first-child{{margin-top:0}}.bar{{display:flex;align-items:center;gap:18px;margin:0 0 6px}}.bar div{{height:50px;border-radius:0 8px 8px 0}}.bar b,.col b{{white-space:nowrap}}\
            .columns{{display:flex;gap:28px;align-items:flex-end}}.columns>div{{flex:1;text-align:center;min-width:0}}.columns p{{margin:14px 0 0;font-size:26px}}.cols{{display:flex;gap:8px;align-items:flex-end;justify-content:center;border-bottom:3px solid #{quiet}}}.col{{flex:1;max-width:150px}}.col div{{border-radius:8px 8px 0 0;margin-top:6px}}\
            .pie{{display:flex;align-items:center;gap:60px}}.pie svg{{flex:none}}.key{{display:flex;flex-wrap:wrap;gap:10px 32px;margin:0 0 20px}}.key.tall{{flex-direction:column;gap:18px;margin:0}}.key i{{display:inline-block;width:24px;height:24px;border-radius:6px;margin-right:14px;vertical-align:-3px}}\
            .line{{display:block;overflow:visible}}.line text{{font-size:28px;font-weight:700;fill:#{fg};paint-order:stroke;stroke:#{bg};stroke-width:10px;stroke-linejoin:round}}section:nth-of-type(even) .line text{{stroke:#{card}}}.line .q{{font-weight:400;font-size:24px;fill:#{quiet}}}.base{{stroke:#{quiet};stroke-width:2}}\
            table{{border-collapse:collapse;width:100%;font-size:26px}}th{{text-align:left;border-bottom:4px solid #{a1}}}th,td{{padding:14px 12px}}td{{border-bottom:1px solid #{quiet}55}}\
            blockquote{{margin:0;padding-left:32px;border-left:8px solid #{a2};font-size:40px;line-height:1.3}}img{{display:block;width:100%;border-radius:22px}}footer{{padding:30px 72px 44px;font-size:22px;color:#{quiet}}}{accents}</style></head><body>{x}</body></html>",
            esc(&plain(&head.title)),
            bg = c[0], fg = c[1], card = c[2], quiet = c[3], a1 = c[4], a2 = c[5], top = c[10], on = if style == "dark" { c[0] } else { "FFFFFF" },
        ),
        problems,
    ))
}

/// Is this written the way HOW says, whatever fence is round it?
pub fn is_one(text: &str) -> bool {
    text.lines().filter(|l| l.trim_start().starts_with("## ")).count() >= 2 && text.lines().any(|l| l.trim_start().starts_with("# "))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const PUMP: &str = "style: clean\n# A heat pump gives 3 times the heat for the same power\nIt moves heat from outside instead of making it.\nIcon: home\n\n## How it works\nIcon: gear\n1. Outside, a cold liquid soaks up warmth from the air, even in winter.\n2. A compressor squeezes it, which makes it hot.\n3. Indoors, it gives that heat to your rooms.\n4. It cools down and goes around again.\n\n## Electricity for the same warmth\nIcon: bolt\n```chart bar\ntitle: To deliver 12,000 kWh of heat in a year\nunit: kWh\nElectric heater: 12000\nHeat pump: 4000\n```\n\n## In numbers\nIcon: chart\nNumber: 3x | heat out for power in\nNumber: 67% | less electricity\nNumber: 1 | machine for heating and cooling\n\n## Good to know\nIcon: idea\n### Cold days\nIcon: snow\nIt still works below freezing, with a little less gain.\n### Summer\nIcon: sun\nThe same machine runs backwards and cools.\n### Best with\nIcon: home\nA home that's well insulated.\n\nSource: Made-up numbers for a test";

    #[test]
    fn sections_become_drawings() {
        let (h, p) = html(PUMP, &|_| None).unwrap();
        assert_eq!(p, Vec::<String>::new());
        for w in ["<ol><li>Outside", "12,000 kWh", "67%", "cards n3", "Source: Made-up", "width:26.7%"] {
            assert!(h.contains(w), "{w} in {h}");
        }
        assert_eq!(h.matches("<section>").count(), 4);
        assert!(!h.contains("Icon:") && is_one(PUMP));
        if let Some(d) = std::env::var_os("DISCOVERY_KEEP_DECK") {
            let all = format!("{PUMP}\n## Years\n```chart line\nunit: %\n2020: 10\n2021: 14\n2022: 22\n2023: 31\n```\n## Share\n```chart pie\nunit: %\nGas: 50\nOil: 20\nPumps: 30\n```\n## Costs\n```chart column\nunit: $\nA: 10\nB: 30\n```\n- one\n- two");
            for (n, t) in [("poster", PUMP.to_string()), ("charts", all.replace("style: clean", "style: dark"))] {
                std::fs::write(PathBuf::from(&d).join(format!("{n}.html")), html(&t, &|_| None).unwrap().0).unwrap();
            }
        }
    }

    #[test]
    fn odd_text_is_said_and_never_stops_it() {
        assert!(html("just words", &|_| None).is_err());
        // Letters that change length in lower case don't cut the source's first ones off.
        let (h, _) = html("# A\n## B\n- x\n\nSource: \u{1e9e}\u{1e9e} \u{130}zmir \u{2126}hm", &|_| None).unwrap();
        assert!(h.contains("Source: \u{1e9e}\u{1e9e} \u{130}zmir \u{2126}hm"), "{h}");
        let (_, p) = html("# A\n## B\n## C\n- x\n```chart pie\nx\n```\n```", &|_| None).unwrap();
        assert!(p[0].contains("nothing under"), "{p:?}");
        for t in ["# \n## \n### \nIcon:", "```\n# A\n## B\nNumber:\n```", "# A\n## B\n```chart line\na: 0\nb: 0\nc: 0"] {
            let _ = html(t, &|_| None);
        }
    }
}
