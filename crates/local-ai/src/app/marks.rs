//! An answer's Markdown, and the small marks used in more than one place.

use super::*;
use cosmic::iced::widget::{column, row};
use cosmic::iced::border;
use cosmic::iced::Font;

/// A project's own colour, one of six from the desktop's palette.
pub(super) fn project_dot<'a>(color: u8, size: f32) -> Element<'a, Msg> {
    ui::dot(size, move |t| {
        let p = &t.cosmic().palette;
        [p.accent_green, p.accent_blue, p.accent_yellow, p.accent_purple, p.accent_orange, p.accent_pink][color as usize % 6].into()
    })
}

pub(super) fn tool_icon(k: &str) -> &'static str {
    match k {
        "search" => "web-browser-symbolic",
        "library" => "accessories-dictionary-symbolic",
        "files" => "folder-symbolic",
        "code" => "text-html-symbolic",
        "pictures" => "image-x-generic-symbolic",
        "weather" => "weather-few-clouds-symbolic",
        "memory" => "user-bookmarks-symbolic",
        "time" => "appointment-soon-symbolic",
        "today" => "x-office-calendar-symbolic",
        "skills" => "edit-symbolic",
        "notes" => "text-x-generic-symbolic",
        "fix" => "preferences-system-symbolic",
        "computer" => "computer-symbolic",
        "terminal" => "utilities-terminal-symbolic",
        _ => "weather-clear-night-symbolic",
    }
}

const UP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#232323" fill-rule="evenodd" d="M1 6.500h3V14H1zM5.200 6.600 8.300 1h.4c1.100 0 1.900 1 1.700 2.100L9.900 5.700h3.500c1 0 1.800.9 1.600 1.900l-1 5.100c-.2.800-.8 1.300-1.600 1.300H5.200zm1.500.4v5.500h5.600l1-5.300H8.100l.8-4.200z"/></svg>"##;
const DOWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#232323" fill-rule="evenodd" transform="rotate(180 8 8)" d="M1 6.500h3V14H1zM5.200 6.600 8.300 1h.4c1.100 0 1.900 1 1.700 2.100L9.900 5.700h3.500c1 0 1.800.9 1.600 1.900l-1 5.100c-.2.800-.8 1.300-1.600 1.300H5.200zm1.500.4v5.500h5.600l1-5.300H8.100l.8-4.200z"/></svg>"##;

/// A small thumb under an answer; lit when chosen. COSMIC has no such icon.
pub(super) fn thumb<'a>(up: bool, on: bool, m: Msg) -> Element<'a, Msg> {
    let h = cosmic::widget::icon::from_svg_bytes(if up { UP } else { DOWN }).symbolic(true);
    ui::icon_of(h, if up { "A good answer" } else { "Not a good answer" }, on, Some(m))
}

/// A turn's Markdown. Your own questions keep their line breaks, as typed.
pub(super) fn md_parse(m: &Turn) -> Vec<markdown::Item> {
    markdown::parse(&if m.user { ai::hard_breaks(&m.text) } else { discovery_core::localai_math::plain(&m.text) }).collect()
}

/// In the colours the desktop has at the moment.
fn md_style() -> markdown::Style {
    let theme = theme::active();
    let c = theme.cosmic();
    let on = Color::from(c.on_bg_color());
    markdown::Style {
        font: cosmic::font::default(),
        inline_code_highlight: cosmic::iced::advanced::text::Highlight { background: on.scale_alpha(0.1).into(), border: border::rounded(4) },
        inline_code_padding: [0, 3].into(),
        inline_code_color: on,
        inline_code_font: cosmic::font::mono(),
        code_block_font: cosmic::font::mono(),
        link_color: c.accent_text_color().into(),
    }
}

/// An answer's Markdown, with a Copy button on every code block.
pub(super) fn md_view<'a>(items: &'a [markdown::Item], msg: usize, copied: Option<usize>) -> Element<'a, Msg> {
    let st = md_style();
    let mut c = Column::new().spacing(10);
    for (k, it) in items.iter().enumerate() {
        // Code blocks' Copy keys sit above every message number, so copying a
        // block never also says "Copied" under another message (and back).
        c = c.push(md_item(it, st, msg, CODE_KEYS + msg * 1000 + k + 1, copied));
    }
    c.into()
}

/// The key of a block inside another (a list, a quote).
fn inner_key(key: usize, n: usize, j: usize) -> usize {
    key.wrapping_mul(31).wrapping_add(n * 7 + j + 1)
}

fn bullet(b: &markdown::Bullet) -> (&[markdown::Item], Option<bool>) {
    match b {
        markdown::Bullet::Point { items } => (items, None),
        markdown::Bullet::Task { items, done } => (items, Some(*done)),
    }
}

/// The code of the block whose Copy button was pressed.
pub(super) fn code_text(items: &[markdown::Item], msg: usize, wanted: usize) -> Option<String> {
    fn find(it: &markdown::Item, key: usize, wanted: usize) -> Option<String> {
        match it {
            markdown::Item::CodeBlock { code, .. } if key == wanted => Some(code.trim_end().to_string()),
            markdown::Item::List { bullets, .. } => bullets.iter().enumerate().find_map(|(n, b)| bullet(b).0.iter().enumerate().find_map(|(j, x)| find(x, inner_key(key, n, j), wanted))),
            markdown::Item::Quote(items) => items.iter().enumerate().find_map(|(j, x)| find(x, inner_key(key, 0, j), wanted)),
            _ => None,
        }
    }
    items.iter().enumerate().find_map(|(i, it)| find(it, CODE_KEYS + msg * 1000 + i + 1, wanted))
}

fn md_text<'a>(t: &markdown::Text, st: markdown::Style) -> rich::SelRich<'a, String, Msg> {
    rich::rich(t.spans(st).to_vec()).size(px(READ)).line_height(1.45).on_link(Msg::Link)
}

fn md_item<'a>(it: &'a markdown::Item, st: markdown::Style, msg: usize, key: usize, copied: Option<usize>) -> Element<'a, Msg> {
    let many = |items: &'a [markdown::Item], n: usize| {
        let mut c = Column::new().spacing(6);
        for (j, x) in items.iter().enumerate() {
            c = c.push(md_item(x, st, msg, inner_key(key, n, j), copied));
        }
        c
    };
    match it {
        markdown::Item::Heading(level, t) => {
            let size = match level {
                markdown::HeadingLevel::H1 => 22.0,
                markdown::HeadingLevel::H2 => 19.0,
                _ => 17.0,
            };
            // Its words ask for the plain weight themselves.
            let spans = t.spans(markdown::Style { font: cosmic::font::semibold(), ..st }).to_vec();
            rich::rich(spans).size(px(size)).font(cosmic::font::semibold()).on_link(Msg::Link).into()
        }
        markdown::Item::Paragraph(t) => md_text(t, st).into(),
        markdown::Item::CodeBlock { language, code, .. } => {
            let words = if copied == Some(key) { "Copied" } else { "Copy" };
            let top = row![small(language.clone().unwrap_or_default()).width(Length::Fill), quiet(words, Some(Msg::CopyBlock(msg, key)))].align_y(Alignment::Center);
            // Long lines wrap rather than scroll sideways, so a drag can select across the whole chat.
            let code: Vec<cosmic::iced::advanced::text::Span<'_, String, Font>> = vec![cosmic::iced::advanced::text::Span::new(code.trim_end())];
            let code = rich::rich(code).font(cosmic::font::mono()).size(px(13.0)).wrapping(cosmic::iced::widget::text::Wrapping::WordOrGlyph);
            container(column![top, code].spacing(4)).width(Length::Fill).padding(ui::sides(4.0, 8.0, 12.0, 12.0)).class(theme::Container::Secondary).into()
        }
        markdown::Item::List { start, bullets } => {
            let mut col = Column::new().spacing(6);
            for (n, b) in bullets.iter().enumerate() {
                let (items, done) = bullet(b);
                // As high as a line of its words, so that it stands beside the first one.
                let high = px(READ) * 1.45;
                let mark: Element<Msg> = match (start, done) {
                    (_, Some(true)) => symbol("object-select-symbolic", 16, Tone::Good),
                    (_, Some(false)) => ui::dot_open(12.0),
                    (Some(s), None) => ui::one_line(body(format!("{}.", s + n as u64)).size(px(READ)).line_height(1.45)).into(),
                    (None, None) => container(ui::dot(5.0, |t| Color::from(t.cosmic().on_bg_color()))).padding(ui::sides(0.0, 0.0, 0.0, 4.0)).into(),
                };
                // Room for the widest number of this list, and no more.
                let last = start.map(|s| (s + bullets.len() as u64).to_string().len()).unwrap_or(1);
                col = col.push(row![container(mark).width(px(if last > 2 { 34.0 } else { 22.0 })).height(high).align_y(Alignment::Center), many(items, n)].spacing(6));
            }
            col.into()
        }
        markdown::Item::Quote(items) => row![container(Space::new().width(3).height(Length::Fill)).class(theme::Container::custom(|t| container::Style { background: Some(Color::from(t.cosmic().accent.base).into()), ..Default::default() })), many(items, 0)].spacing(12).height(Length::Shrink).into(),
        markdown::Item::Rule => ui::rule(),
        markdown::Item::Image { alt, .. } => md_text(alt, st).into(),
        markdown::Item::Table { columns, rows } => {
            // Every column as wide as the others: the words wrap inside.
            // Numbers stand at the right when the table says so.
            let sides: Vec<Alignment> = columns.iter().map(|c| match c.alignment as u8 { 2 => Alignment::Center, 3 => Alignment::End, _ => Alignment::Start }).collect();
            let line = |cells: Vec<&'a [markdown::Item]>| {
                let cells = cells.into_iter().enumerate().map(|(n, c)| container(many(c, 0)).width(Length::FillPortion(1)).align_x(sides.get(n).copied().unwrap_or(Alignment::Start)).into());
                row(cells).spacing(12).padding([6, 12])
            };
            let mut t = column![line(columns.iter().map(|c| c.header.as_slice()).collect())];
            for r in rows {
                t = t.push(ui::rule()).push(line(r.cells.iter().map(|c| c.as_slice()).collect()));
            }
            container(t).padding([4, 0]).width(Length::Fill).class(theme::Container::Secondary).into()
        }
    }
}

/// "Tuesday, December 22".
pub(super) fn util_day(now: i64) -> String {
    discovery_core::util::fmt_time(now, "%A, %B %-d", true)
}
