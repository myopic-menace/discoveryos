//! The Skyglass look (5.114): colours, fonts and widget styles for every
//! DiscoveryOS window. New screens use only what is here, never colours of
//! their own (see docs/DESIGN.md). Skyglass follows Northlight (5.101 to 5.113)
//! and Frostline before it, with the same names, so every screen moved over.

use iced::font::{Family, Weight};
use iced::overlay::menu;
use iced::widget::{button, checkbox, container, pick_list, progress_bar, scrollable, slider, text, text_input, toggler};
use iced::{gradient, Background, Border, Color, Font, Gradient, Radians, Shadow, Theme, Vector};

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

// Skyglass (5.114): a dark sky with a faint blue glow top left and violet
// bottom right, everything on frosted glass, and one ribbon of aurora light
// (mint, blue, violet, always in that order) for the main action, progress,
// the current choice and the screen headline. The standard itself is
// docs/Skyglass-Standard.html; these are its tokens for iced.
/// The night behind everything (sky).
pub const VOID: Color = rgb(0x05, 0x08, 0x14);
/// Ink: text on aurora fills.
pub const INK: Color = rgb(0x04, 0x10, 0x1F);
/// Window body: the sky's top (see `window`).
pub const NAVY: Color = rgb(0x08, 0x0C, 0x1C);
/// Inputs, wells and unpicked chips.
pub const SUNKEN: Color = rgb(0x0C, 0x11, 0x26);
/// Solid glass where one is needed (pop-ups, rows that are buttons).
pub const CARD: Color = rgb(0x13, 0x19, 0x33);
/// Dialogs, menus, hover.
pub const LIFT: Color = rgb(0x1A, 0x21, 0x40);
/// The side bar: the window's own sky.
pub const SIDEBAR: Color = rgb(0x0A, 0x0F, 0x22);
/// A selected row or the current page: the glass highlight.
pub const RAISED: Color = rgb(0x24, 0x2B, 0x4A);
pub const TEXT: Color = rgb(0xFF, 0xFF, 0xFF);
/// Secondary text: Skyglass muted, soft blue-grey.
pub const TEXT2: Color = rgb(0xC6, 0xCF, 0xE6);
pub const MUTED: Color = rgb(0xC6, 0xCF, 0xE6);
/// Soft mint: links, the current page's icon, quiet actions (`sk-btn-text`).
pub const AQUA: Color = rgb(0x9F, 0xE8, 0xD2);
/// A lighter mint, for the top of a lit control.
pub const AQUA_TOP: Color = rgb(0xCF, 0xF5, 0xEA);
/// The aurora's mint, where the aurora starts.
pub const AURORA_TEAL: Color = rgb(0x35, 0xE0, 0xA6);
/// Glyphs on tiles and the moon on Home's ring.
pub const ICE: Color = rgb(0xF2, 0xF6, 0xFF);
/// Status: good (mint).
pub const TEAL: Color = rgb(0x7F, 0xEB, 0xC6);
/// Aurora blue, and status "close".
pub const PERI: Color = rgb(0x6F, 0xA8, 0xFF);
/// Status: close.
#[allow(dead_code)]
pub const NEAR: Color = rgb(0x9C, 0xC3, 0xFF);
/// Aurora violet.
pub const VIOLET: Color = rgb(0xA9, 0x8B, 0xFF);
/// Status: behind, and danger.
pub const ROSE: Color = rgb(0xFF, 0xA9, 0xC4);
/// The rare notice colour (Skyglass has none; kept for warnings).
pub const AMBER: Color = rgb(0xE9, 0xD2, 0x9C);
/// Alerts and danger: rose (no reds).
pub const RED: Color = ROSE;
/// Good and done: status mint (no greens).
pub const GREEN: Color = TEAL;
/// App and setting tiles: dark tints of the aurora with a light glyph and a
/// hairline edge (app initials in the picker). Home's tiles use `ICON_TILE`.
pub const TILE_TEAL: Color = rgb(0x17, 0x3B, 0x47);
pub const TILE_BLUE: Color = rgb(0x1C, 0x2F, 0x63);
pub const TILE_VIOLET: Color = rgb(0x30, 0x27, 0x63);
pub const TILE_ROSE: Color = rgb(0x48, 0x2B, 0x4F);
pub const TILE_SLATE: Color = rgb(0x20, 0x29, 0x48);
pub const TILES: [Color; 5] = [TILE_TEAL, TILE_BLUE, TILE_VIOLET, TILE_ROSE, TILE_SLATE];
/// The small glass square an icon sits in (`ri` in the mock-ups).
pub const ICON_TILE: Color = rgb(0x1D, 0x23, 0x40);
/// Placeholder text in a field.
pub const FAINT_TEXT: Color = rgb(0x9A, 0xA4, 0xC2);
/// The glass edge at a given strength.
pub const fn ice_edge(a: f32) -> Color {
    ice(a)
}
const fn ice(a: f32) -> Color {
    Color { r: 0xE6 as f32 / 255.0, g: 0xEC as f32 / 255.0, b: 0xFF as f32 / 255.0, a }
}
/// The hairline edge on windows, pop-ups and controls.
pub const EDGE: Color = ice(0.14);
/// Lines between rows, quiet hover fills.
pub const FAINT: Color = ice(0.07);
/// Outlines of inputs and quiet buttons.
pub const DIVIDER: Color = ice(0.22);

// Skyglass type: Sora 600 and 700 for headlines and numbers, Inter 400 to 600
// for everything else. The wordmark stays Space Grotesk. The apps carry them inside.
pub const BODY: Font = Font::with_name("Inter");
pub const BOLD: Font = Font { family: Family::Name("Inter"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Card titles and headings: Sora 600.
pub const DISPLAY: Font = Font { family: Family::Name("Sora"), weight: Weight::Semibold, ..Font::DEFAULT };
/// The screen headline: Sora 700 (drawn in the aurora by `aurora_title`).
pub const HEADLINE: Font = Font { family: Family::Name("Sora"), weight: Weight::Bold, ..Font::DEFAULT };
/// Large numbers (a clock, a percentage): Sora 600.
pub const LIGHT: Font = Font { family: Family::Name("Sora"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Small signs (● ○ ✓ −): Inter.
pub const SYMBOL: Font = Font::with_name("Inter");
pub const SYMBOL_BOLD: Font = Font { family: Family::Name("Inter"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Kickers ("THIS COMPUTER"): Inter 600, small caps.
pub const KICKER: Font = Font { family: Family::Name("Inter"), weight: Weight::Semibold, ..Font::DEFAULT };
/// The wordmark: Space Grotesk, medium for "Discovery" and light for "OS".
pub const WORD: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Medium, ..Font::DEFAULT };
pub const WORD_LIGHT: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Light, ..Font::DEFAULT };
pub const WORDMARK: Color = rgb(0xE6, 0xEC, 0xF8);

/// Skyglass corners: 14 for cards and fields, pills for buttons and chips.
pub const R_S: f32 = 14.0;
pub const R_M: f32 = 14.0;

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

/// Group glass (Skyglass's frosted card, worked out over the sky, since iced
/// has no backdrop blur): `hot` a little lighter, for hover. Opaque on
/// purpose: the GPU renderer blends in linear light, where white at a few
/// percent reads as grey.
pub fn breath(hot: bool) -> Color {
    if hot { rgb(0x1A, 0x21, 0x40) } else { rgb(0x10, 0x16, 0x2E) }
}

/// The faint track a bar, ring or slider runs in.
pub const TRACK: Color = rgb(0x22, 0x29, 0x45);

/// A kicker: one short label in small caps above a title ("THIS COMPUTER").
/// Soft mint for the screen's own label, muted for a section. Never a sentence.
pub fn kicker<'a>(label: &str, aqua: bool) -> text::Text<'a> {
    text(spaced(&label.to_uppercase())).font(KICKER).size(11.0).color(if aqua { AQUA } else { MUTED })
}

/// iced has no letter spacing: a hair space between letters stands in for
/// Skyglass's 0.16em.
fn spaced(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && c != ' ' {
            out.push('\u{200A}');
        }
        out.push(c);
    }
    out
}

/// The screen headline in the aurora (`sk-h1 sk-aurora-text`): Sora 700
/// drawn into a picture once, as iced's text takes only one colour.
pub fn aurora_title<'a, M: 'a>(label: &str, size: f32) -> iced::Element<'a, M> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static MADE: RefCell<HashMap<(String, u32), Option<(iced::widget::image::Handle, f32, f32)>>> = RefCell::new(HashMap::new());
    }
    // Drawn at twice the size, so it stays sharp on high-density screens and
    // with Larger text.
    let made = MADE.with(|m| {
        m.borrow_mut()
            .entry((label.to_string(), (size * 10.0) as u32))
            .or_insert_with(|| {
                crate::textimg::rasterize_aurora(crate::textimg::SORA_BOLD, label, size * 2.0)
                    .ok()
                    .map(|(w, h, px)| (iced::widget::image::Handle::from_rgba(w, h, px), w as f32 / 2.0, h as f32 / 2.0))
            })
            .clone()
    });
    match made {
        Some((h, w, ht)) => iced::widget::image(h).width(w).height(ht).into(),
        None => text(label.to_string()).font(HEADLINE).size(size).color(TEXT).into(),
    }
}

/// Title case for headings and buttons ("Ready for Today"): small words stay
/// small unless they come first, and words with capitals or digits inside
/// (names, versions) are left as they are.
pub fn title_case(s: &str) -> String {
    const SMALL: [&str; 16] = ["a", "an", "and", "as", "at", "but", "by", "for", "in", "of", "on", "or", "the", "to", "via", "with"];
    let mut out = String::with_capacity(s.len());
    for (i, w) in s.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let keep = w.chars().skip(1).any(|c| c.is_uppercase() || c.is_ascii_digit()) || w.contains('.') || w.contains('/');
        if keep || (i > 0 && SMALL.contains(&w)) {
            out.push_str(w);
            continue;
        }
        let mut cs = w.chars();
        if let Some(f) = cs.next() {
            out.extend(f.to_uppercase());
            out.push_str(cs.as_str());
        }
    }
    out
}

/// A dark tinted tile with a hairline edge and an ice glyph or initials inside.
pub fn app_tile(color: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(color.into()),
        border: border(ice(0.20), 1.0, radius),
        text_color: Some(ICE),
        ..Default::default()
    }
}

/// Scroll bars: a slim ice pill on no rail, brighter while used.
pub fn scroll(_: &Theme, s: scrollable::Status) -> scrollable::Style {
    let (hot_v, hot_h) = match s {
        scrollable::Status::Hovered { is_vertical_scrollbar_hovered: v, is_horizontal_scrollbar_hovered: h } => (v, h),
        scrollable::Status::Dragged { is_vertical_scrollbar_dragged: v, is_horizontal_scrollbar_dragged: h } => (v, h),
        scrollable::Status::Active => (false, false),
    };
    let rail = |hot: bool| scrollable::Rail {
        background: None,
        border: border(Color::TRANSPARENT, 0.0, 999.0),
        scroller: scrollable::Scroller { color: ice(if hot { 0.42 } else { 0.20 }), border: border(Color::TRANSPARENT, 0.0, 999.0) },
    };
    scrollable::Style { container: container::Style::default(), vertical_rail: rail(hot_v), horizontal_rail: rail(hot_h), gap: None }
}

/// Shadow under a raised surface: the night, deep and soft.
pub const SHADOW_CARD: Shadow = Shadow { color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.32 }, offset: Vector { x: 0.0, y: 14.0 }, blur_radius: 32.0 };
/// Floating controls and pop-ups.
pub const SHADOW_FLOAT: Shadow = Shadow { color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.50 }, offset: Vector { x: 0.0, y: 20.0 }, blur_radius: 48.0 };

/// The window: the Skyglass sky, a faint blue glow from the top left and a
/// faint violet one at the bottom right (150 degrees in CSS). `o` makes it
/// see-through over the desktop.
pub fn glass(o: f32) -> Background {
    Background::Gradient(Gradient::Linear(
        gradient::Linear::new(Radians(2.62))
            .add_stop(0.0, alpha(rgb(0x12, 0x1B, 0x45), o))
            .add_stop(0.30, alpha(rgb(0x0A, 0x10, 0x28), o))
            .add_stop(0.62, alpha(rgb(0x06, 0x09, 0x18), o))
            .add_stop(1.0, alpha(rgb(0x11, 0x0E, 0x2E), o)),
    ))
}

/// A frosted card on the sky: white sheen from the top left fading at the
/// middle, over the glass tint (worked out as solid colours, see `breath`).
pub fn card_glass() -> Background {
    Background::Gradient(Gradient::Linear(
        gradient::Linear::new(Radians(2.62)).add_stop(0.0, rgb(0x23, 0x2A, 0x48)).add_stop(0.5, rgb(0x12, 0x18, 0x31)).add_stop(1.0, rgb(0x0E, 0x13, 0x2A)),
    ))
}

/// Frost: the sky a little see-through. iced has no backdrop blur, so this
/// is used only over the night-sky art and the desktop.
pub fn frost() -> Background {
    glass(0.86)
}

/// The aurora: mint into blue into violet, left to right.
pub fn aurora_fill() -> Background {
    Background::Gradient(Gradient::Linear(
        gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2)).add_stop(0.0, AURORA_TEAL).add_stop(0.5, PERI).add_stop(1.0, VIOLET),
    ))
}

/// The aurora on a slant (135 degrees), for small squares such as a ticked box.
pub fn aurora_diag() -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(2.356)).add_stop(0.0, AURORA_TEAL).add_stop(0.5, PERI).add_stop(1.0, VIOLET)))
}

/// A lit mint fill (kept for older callers): light at the top.
pub fn aqua_fill(o: f32) -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(std::f32::consts::PI)).add_stop(0.0, alpha(AQUA_TOP, o)).add_stop(1.0, alpha(AQUA, o))))
}

/// Progress fill: the aurora.
pub fn progress_fill() -> Background {
    aurora_fill()
}

/// A card wrapped in an aurora edge (`sk-edge`): put the card inside a
/// container with this style and 1.5 of padding. For the one card that
/// matters most on a screen.
pub fn aurora_edge(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(aurora_fill()), border: border(Color::TRANSPARENT, 0.0, radius), shadow: SHADOW_CARD, ..Default::default() }
}

/// The card inside `aurora_edge`.
pub fn edge_inner(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(card_glass()), border: border(Color::TRANSPARENT, 0.0, radius - 1.5), text_color: Some(TEXT), ..Default::default() }
}

pub fn theme() -> Theme {
    Theme::custom(
        "Skyglass".to_string(),
        iced::theme::Palette { background: NAVY, text: TEXT, primary: PERI, success: GREEN, danger: RED },
    )
}

fn border(color: Color, width: f32, radius: f32) -> Border {
    Border { color, width, radius: radius.into() }
}

// ---------------------------------------------------------------- containers

/// The window: the sky.
pub fn window(_: &Theme) -> container::Style {
    container::Style { background: Some(glass(1.0)), text_color: Some(TEXT), ..Default::default() }
}

/// A group of rows or a tile: frosted glass with a hairline edge, 14 corners.
pub fn card(_: &Theme) -> container::Style {
    container::Style { background: Some(card_glass()), border: border(EDGE, 1.0, R_S), shadow: SHADOW_CARD, ..Default::default() }
}

/// The hero card that sums up a screen: the same glass, a little more shadow.
pub fn hero_card(_: &Theme) -> container::Style {
    container::Style { background: Some(card_glass()), border: border(EDGE, 1.0, R_S), shadow: SHADOW_FLOAT, ..Default::default() }
}

pub fn inset(_: &Theme) -> container::Style {
    container::Style { background: Some(SUNKEN.into()), border: border(FAINT, 1.0, R_S), ..Default::default() }
}

pub fn note(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(AQUA, 0.06).into()),
        border: border(alpha(AQUA, 0.24), 1.0, R_S),
        text_color: Some(TEXT2),
        ..Default::default()
    }
}

pub fn warn(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(AMBER, 0.08).into()),
        border: border(alpha(AMBER, 0.32), 1.0, R_S),
        text_color: Some(AMBER),
        ..Default::default()
    }
}


pub fn chip_erase(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(RED, 0.08).into()),
        border: border(alpha(RED, 0.45), 1.0, 999.0),
        text_color: Some(RED),
        ..Default::default()
    }
}

pub fn chip_safe(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(GREEN, 0.07).into()),
        border: border(alpha(GREEN, 0.35), 1.0, 999.0),
        text_color: Some(GREEN),
        ..Default::default()
    }
}

pub fn chip_hint(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(AQUA, 0.07).into()),
        border: border(alpha(AQUA, 0.4), 1.0, 999.0),
        text_color: Some(AQUA),
        ..Default::default()
    }
}

pub fn line(_: &Theme) -> container::Style {
    container::Style { background: Some(FAINT.into()), ..Default::default() }
}

// ---------------------------------------------------------------- buttons

fn pill(bg: Color, fg: Color, edge: Color) -> button::Style {
    button::Style { background: Some(bg.into()), text_color: fg, border: border(edge, 1.0, 999.0), shadow: Shadow::default() }
}

/// The one main button on a screen: the aurora fill with dark ink and a soft
/// blue glow under it (`sk-btn-primary`).
pub fn primary(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Disabled => pill(TRACK, alpha(TEXT, 0.5), Color::TRANSPARENT),
        button::Status::Hovered | button::Status::Pressed => {
            button::Style { background: Some(aurora_fill()), text_color: INK, border: border(alpha(TEXT, 0.35), 1.0, 999.0), shadow: Shadow { color: alpha(PERI, 0.45), offset: Vector { x: 0.0, y: 6.0 }, blur_radius: 22.0 } }
        }
        button::Status::Active => button::Style { background: Some(aurora_fill()), text_color: INK, border: border(Color::TRANSPARENT, 0.0, 999.0), shadow: Shadow { color: alpha(PERI, 0.32), offset: Vector { x: 0.0, y: 6.0 }, blur_radius: 18.0 } },
    }
}

/// Danger: a rose tint, not a solid red.
pub fn danger(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Hovered | button::Status::Pressed => pill(alpha(ROSE, 0.26), TEXT, alpha(ROSE, 0.75)),
        button::Status::Disabled => pill(alpha(ROSE, 0.06), alpha(ROSE, 0.5), alpha(ROSE, 0.25)),
        button::Status::Active => pill(alpha(ROSE, 0.16), ROSE, alpha(ROSE, 0.55)),
    }
}

/// The second action: a glass pill with a light edge (`sk-btn-glass`).
pub fn plain(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Hovered | button::Status::Pressed => pill(LIFT, TEXT, alpha(TEXT, 0.75)),
        button::Status::Disabled => pill(Color::TRANSPARENT, alpha(TEXT, 0.45), FAINT),
        button::Status::Active => pill(CARD, TEXT, alpha(TEXT, 0.55)),
    }
}

pub fn link(_: &Theme, s: button::Status) -> button::Style {
    let fg = if matches!(s, button::Status::Hovered | button::Status::Pressed) { ICE } else { AQUA };
    button::Style { background: None, text_color: fg, border: Border::default(), shadow: Shadow::default() }
}

/// The two large choices on the welcome screen. The main one sits inside an
/// `aurora_edge` (14 corners, 1.5 padding), so it has no edge of its own.
pub fn choice_main(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style { background: Some(if hot { breath(true).into() } else { card_glass() }), text_color: TEXT, border: border(Color::TRANSPARENT, 0.0, R_M - 1.5), shadow: Shadow::default() }
}

pub fn choice(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if hot { breath(true).into() } else { card_glass() }),
        text_color: TEXT,
        border: border(if hot { ice(0.36) } else { EDGE }, 1.0, R_M),
        shadow: SHADOW_CARD,
    }
}

/// A selectable row (a drive). `selected` gives it the accent outline.
pub fn row_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        let disabled = matches!(s, button::Status::Disabled);
        button::Style {
            background: Some(if selected { RAISED } else if hot { LIFT } else { CARD }.into()),
            text_color: if disabled { alpha(TEXT, 0.5) } else { TEXT },
            border: border(
                if selected { PERI } else if hot { ice(0.36) } else { EDGE },
                1.0,
                R_M,
            ),
            shadow: Shadow { color: Color::TRANSPARENT, offset: Vector::ZERO, blur_radius: 0.0 },
        }
    }
}

/// A chip that can be picked: a hairline pill, or the aurora with ink once
/// picked (`sk-chip`).
pub fn pick(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        if selected {
            return button::Style { background: Some(aurora_fill()), text_color: INK, border: border(Color::TRANSPARENT, 0.0, 999.0), shadow: Shadow::default() };
        }
        button::Style {
            background: Some(if hot { LIFT } else { SUNKEN }.into()),
            text_color: TEXT,
            border: border(if hot { ice(0.45) } else { DIVIDER }, 1.0, 999.0),
            shadow: Shadow::default(),
        }
    }
}

// ---------------------------------------------------------------- inputs

pub fn input(_: &Theme, s: text_input::Status) -> text_input::Style {
    let edge = match s {
        text_input::Status::Focused => PERI,
        text_input::Status::Hovered => alpha(PERI, 0.55),
        _ => DIVIDER,
    };
    text_input::Style {
        background: SUNKEN.into(),
        border: border(edge, 1.0, R_S),
        icon: TEXT2,
        placeholder: FAINT_TEXT,
        value: TEXT,
        selection: alpha(PERI, 0.40),
    }
}

pub fn switch(_: &Theme, s: toggler::Status) -> toggler::Style {
    let on = matches!(s, toggler::Status::Active { is_toggled: true } | toggler::Status::Hovered { is_toggled: true });
    // On: Skyglass blue, the middle of the aurora (iced fills a switch with
    // one colour), with a white knob; off: a light hairline on the glass.
    toggler::Style {
        background: if on { PERI } else { CARD },
        background_border_width: 1.0,
        background_border_color: if on { PERI } else { alpha(TEXT, 0.32) },
        foreground: TEXT,
        foreground_border_width: 0.0,
        foreground_border_color: Color::TRANSPARENT,
    }
}

/// A switch that may be waiting (while a password command runs): iced's
/// "disabled" state does not say whether the switch is on, so it was drawn
/// as off. This keeps the on colour, dimmed, until it can be used again.
pub fn switch_showing(on: bool) -> impl Fn(&Theme, toggler::Status) -> toggler::Style {
    move |t, s| match s {
        toggler::Status::Disabled if on => toggler::Style {
            background: alpha(PERI, 0.45),
            background_border_width: 1.0,
            background_border_color: alpha(PERI, 0.45),
            foreground: alpha(TEXT, 0.7),
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
        },
        _ => switch(t, s),
    }
}

pub fn tick(_: &Theme, s: checkbox::Status) -> checkbox::Style {
    let on = matches!(
        s,
        checkbox::Status::Active { is_checked: true } | checkbox::Status::Hovered { is_checked: true } | checkbox::Status::Disabled { is_checked: true }
    );
    // Rounded squares (never circles): a light hairline when empty, the
    // aurora with a dark tick when ticked (`sk-check`).
    checkbox::Style {
        background: if on { aurora_diag() } else { Color::TRANSPARENT.into() },
        icon_color: INK,
        border: border(if on { Color::TRANSPARENT } else { alpha(TEXT, 0.55) }, if on { 0.0 } else { 1.5 }, 8.0),
        text_color: Some(TEXT),
    }
}


/// Progress: the thick aurora on a faint track. Give it a height of 5 to 7.
pub fn meter(_: &Theme) -> progress_bar::Style {
    progress_bar::Style { background: TRACK.into(), bar: progress_fill(), border: border(Color::TRANSPARENT, 0.0, 999.0) }
}

/// Sliders: the aurora up to a white knob with a soft white halo; empty to the
/// right of the knob (`sk-range`).
pub fn slide(_: &Theme, s: slider::Status) -> slider::Style {
    let hot = matches!(s, slider::Status::Hovered | slider::Status::Dragged);
    slider::Style {
        rail: slider::Rail { backgrounds: (aurora_fill(), TRACK.into()), width: 8.0, border: border(Color::TRANSPARENT, 0.0, 4.0) },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: if hot { 13.0 } else { 12.0 } },
            background: TEXT.into(),
            border_width: 5.0,
            border_color: alpha(TEXT, 0.18),
        },
    }
}

pub fn select(_: &Theme, s: pick_list::Status) -> pick_list::Style {
    let edge = match s {
        pick_list::Status::Opened => PERI,
        pick_list::Status::Hovered => alpha(PERI, 0.55),
        pick_list::Status::Active => DIVIDER,
    };
    pick_list::Style {
        text_color: TEXT,
        placeholder_color: MUTED,
        handle_color: TEXT2,
        background: SUNKEN.into(),
        border: border(edge, 1.0, R_S),
    }
}

pub fn dropdown(_: &Theme) -> menu::Style {
    menu::Style {
        background: LIFT.into(),
        border: border(EDGE, 1.0, R_S),
        text_color: TEXT,
        selected_text_color: TEXT,
        selected_background: RAISED.into(),
    }
}

// ---------------------------------------------------------------- app picker

/// An app card. Picked ones get the accent outline.
pub fn app_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(if selected { RAISED } else if hot { LIFT } else { CARD }.into()),
            text_color: TEXT,
            border: border(if selected { PERI } else if hot { ice(0.36) } else { EDGE }, 1.0, R_S),
            shadow: Shadow::default(),
        }
    }
}

/// The coloured square holding an app's initials, or a category's icon.
pub fn tile(color: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(color.into()), border: border(Color::TRANSPARENT, 0.0, radius), text_color: Some(VOID), ..Default::default() }
}

/// A small outlined label such as "Rust".
pub fn tag(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { border: border(alpha(color, 0.45), 1.0, 999.0), text_color: Some(color), ..Default::default() }
}

/// The round mark on an app card.
pub fn tick_mark(on: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(if on { AQUA } else { Color::TRANSPARENT }.into()),
        border: border(if on { AQUA } else { MUTED }, 1.5, 999.0),
        ..Default::default()
    }
}

pub fn chip(_: &Theme) -> container::Style {
    container::Style { background: Some(SUNKEN.into()), border: border(EDGE, 1.0, 999.0), ..Default::default() }
}

/// A quiet round button (remove a pick).
pub fn ghost(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: if hot { Some(FAINT.into()) } else { None },
        text_color: if hot { TEXT } else { MUTED },
        border: border(Color::TRANSPARENT, 0.0, 999.0),
        shadow: Shadow::default(),
    }
}

/// A row in a list of search results.
pub fn result_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(if selected { RAISED } else if hot { LIFT } else { CARD }.into()),
            text_color: TEXT,
            border: border(if selected { ice(0.30) } else { Color::TRANSPARENT }, 1.0, R_S),
            shadow: Shadow::default(),
        }
    }
}

/// One key in the picture of the keyboard's top row.
pub fn keycap(highlight: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(SUNKEN.into()),
        border: border(if highlight { PERI } else { EDGE }, 1.0, 9.0),
        ..Default::default()
    }
}

/// One stretch of the picture of a drive.
pub fn seg(color: Color, hollow: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(if hollow { alpha(color, 0.10) } else { color }.into()),
        border: border(if hollow { alpha(color, 0.55) } else { Color::TRANSPARENT }, 1.0, 5.0),
        ..Default::default()
    }
}

/// A small coloured word in front of a line: Erase, Shrink, Add, Keep.
pub fn word_tag(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(alpha(color, 0.12).into()),
        border: border(alpha(color, 0.5), 1.0, 6.0),
        text_color: Some(color),
        ..Default::default()
    }
}

/// The buttons that sit on the night-sky header.
pub fn header_button(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        // Floating over the sky: the window glass, a little see-through.
        button::Style {
            background: Some(if on { Background::Color(RAISED) } else if hot { Background::Color(LIFT) } else { Background::Color(CARD) }),
            text_color: TEXT,
            border: border(if on { ice(0.45) } else { DIVIDER }, 1.0, 999.0),
            shadow: Shadow { color: Color::TRANSPARENT, offset: Vector::ZERO, blur_radius: 0.0 },
        }
    }
}

/// A box for the detailed log.
pub fn log_box(_: &Theme) -> container::Style {
    container::Style { background: Some(SUNKEN.into()), border: border(EDGE, 1.0, R_S), text_color: Some(TEXT2), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::title_case;

    #[test]
    fn title_case_keeps_small_words_names_and_numbers() {
        assert_eq!(title_case("set up your account"), "Set Up Your Account");
        assert_eq!(title_case("back up your files"), "Back Up Your Files");
        assert_eq!(title_case("guide and what's new"), "Guide and What's New");
        assert_eq!(title_case("install DiscoveryOS"), "Install DiscoveryOS");
        assert_eq!(title_case("build 5.114 is ready"), "Build 5.114 Is Ready");
        assert_eq!(title_case("a look at the drive"), "A Look at the Drive");
    }
}
