//! The Moonglass look (5.115): colours, fonts and widget styles for every
//! DiscoveryOS window. New screens use only what is here, never colours of
//! their own (see docs/DESIGN.md). Moonglass follows Skyglass (5.114),
//! Northlight (5.101 to 5.113) and Frostline before it, with the same names,
//! so every screen moved over.
//!
//! Moonglass has three palettes, Selenite (the default), Moonstone and Holo.
//! They change only colours; `set_palette` switches them while the app runs,
//! and the palette's colours are functions (`a1()`, `soft()`...) for that.

use iced::font::{Family, Weight};
use iced::overlay::menu;
use iced::widget::{button, checkbox, container, pick_list, progress_bar, scrollable, slider, text, text_input, toggler};
use iced::{gradient, Background, Border, Color, Font, Gradient, Radians, Shadow, Theme, Vector};
use std::sync::atomic::{AtomicU8, Ordering};

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

// ---------------------------------------------------------------- palettes

/// One Moonglass palette: the standard's colour tokens (`--sk-*`).
#[derive(Debug, Clone, Copy)]
pub struct Pal {
    /// `selenite`, `moonstone` or `holo`, as `discovery look` names it.
    pub id: &'static str,
    pub name: &'static str,
    /// One line about it, as the standard has it.
    pub about: &'static str,
    pub sky_top: Color,
    pub sky: Color,
    /// The glow top left and bottom right, with their strength in `a`.
    pub glow1: Color,
    pub glow2: Color,
    pub ink: Color,
    pub a1: Color,
    pub a2: Color,
    pub a3: Color,
    pub soft: Color,
    /// The glass tint, `--sk-panel`.
    pub panel: [u8; 3],
    pub star: [u8; 3],
}

const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

pub const SELENITE: Pal = Pal {
    id: "selenite",
    name: "Selenite",
    about: "Mint and pink cooled toward silver and periwinkle.",
    sky_top: rgb(0x0A, 0x0D, 0x16),
    sky: rgb(0x06, 0x07, 0x0D),
    glow1: rgba(140, 230, 235, 0.12),
    glow2: rgba(220, 180, 255, 0.10),
    ink: rgb(0x0B, 0x0E, 0x1C),
    a1: rgb(0xBD, 0xF5, 0xEE),
    a2: rgb(0xB4, 0xC0, 0xFF),
    a3: rgb(0xE3, 0xC2, 0xF2),
    soft: rgb(0xD6, 0xF6, 0xF2),
    panel: [14, 18, 32],
    star: [232, 238, 255],
};

pub const MOONSTONE: Pal = Pal {
    id: "moonstone",
    name: "Moonstone",
    about: "Silver-white, periwinkle and soft violet.",
    sky_top: rgb(0x0A, 0x0E, 0x18),
    sky: rgb(0x05, 0x07, 0x0D),
    glow1: rgba(150, 190, 255, 0.13),
    glow2: rgba(210, 200, 255, 0.09),
    ink: rgb(0x0A, 0x10, 0x20),
    a1: rgb(0xD8, 0xE8, 0xFF),
    a2: rgb(0xA9, 0xC4, 0xFF),
    a3: rgb(0xC9, 0xB8, 0xFF),
    soft: rgb(0xDC, 0xE7, 0xFF),
    panel: [12, 18, 34],
    star: [225, 235, 255],
};

pub const HOLO: Pal = Pal {
    id: "holo",
    name: "Holo",
    about: "Mint, lilac and pink pearl.",
    sky_top: rgb(0x0B, 0x0C, 0x14),
    sky: rgb(0x07, 0x08, 0x0D),
    glow1: rgba(120, 255, 220, 0.11),
    glow2: rgba(255, 150, 220, 0.11),
    ink: rgb(0x0D, 0x0B, 0x18),
    a1: rgb(0x9F, 0xFF, 0xE6),
    a2: rgb(0xC3, 0xB5, 0xFF),
    a3: rgb(0xFF, 0xC2, 0xE6),
    soft: rgb(0xCF, 0xFF, 0xF2),
    panel: [16, 18, 30],
    star: [240, 240, 255],
};

/// The three palettes, Selenite first (the default). Offer no others.
pub const PALETTES: [Pal; 3] = [SELENITE, MOONSTONE, HOLO];

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// The palette in use.
pub fn pal() -> &'static Pal {
    &PALETTES[(CURRENT.load(Ordering::Relaxed) as usize).min(2)]
}

/// Switches the palette by its id; anything else is Selenite.
pub fn set_palette(id: &str) {
    let i = PALETTES.iter().position(|p| p.id == id).unwrap_or(0);
    CURRENT.store(i as u8, Ordering::Relaxed);
}

/// Takes the palette from the person's desktop (`discovery look`), so the
/// apps and the desktop match. Selenite where the desktop has none of them.
pub fn load_palette() {
    let id = std::env::var_os("HOME").map(|h| discovery_core::look::palette(std::path::Path::new(&h))).unwrap_or("selenite");
    set_palette(id);
}

/// The palette's first colour, where the gradient starts.
pub fn a1() -> Color {
    pal().a1
}
/// The palette's second colour: "on" and "current", focus, the spark.
pub fn a2() -> Color {
    pal().a2
}
/// The palette's third colour, where the gradient ends.
pub fn a3() -> Color {
    pal().a3
}
/// Soft accent text: links, the current page's icon, quiet actions (`sk-btn-text`).
pub fn soft() -> Color {
    pal().soft
}
/// Ink: text on palette fills.
pub fn ink() -> Color {
    pal().ink
}

/// Mixes `b` into `a` by `k` (0 is all `a`), in sRGB as the standard's CSS does.
pub fn mix(a: Color, b: Color, k: f32) -> Color {
    Color { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k, a: 1.0 }
}

fn panel_c() -> Color {
    let p = pal().panel;
    rgb(p[0], p[1], p[2])
}

// Moonglass: a night sky with orbits and passing comets, everything on
// Frosted Satin glass, and one pearl ribbon of the palette (first colour to
// third, left to right) for the main action, progress, the current choice and
// the screen headline. docs/DESIGN.md sums up the standard.
/// The night behind everything (sky, Selenite).
pub const VOID: Color = rgb(0x06, 0x07, 0x0D);
/// Window body: the sky's top.
pub const NAVY: Color = rgb(0x0A, 0x0D, 0x16);
/// Inputs, wells and unpicked chips: glass a little darker than a card.
pub const SUNKEN: Color = rgb(0x0E, 0x11, 0x1C);
/// Solid glass where one is needed (pop-ups, rows that are buttons).
pub const CARD: Color = rgb(0x14, 0x17, 0x23);
/// Dialogs, menus, hover.
pub const LIFT: Color = rgb(0x1D, 0x20, 0x2E);
/// The side bar: the window's own sky.
pub const SIDEBAR: Color = rgb(0x09, 0x0B, 0x14);
/// A selected row or the current page: the glass highlight (`sk-ind`).
pub const RAISED: Color = rgb(0x2B, 0x2E, 0x3A);
pub const TEXT: Color = rgb(0xFF, 0xFF, 0xFF);
/// Secondary text: Moonglass muted, soft blue-grey.
pub const TEXT2: Color = rgb(0xC6, 0xCD, 0xE0);
pub const MUTED: Color = rgb(0xC6, 0xCD, 0xE0);
/// Glyphs on tiles and the moon on Home's ring.
pub const ICE: Color = rgb(0xF4, 0xF6, 0xFF);
/// Status: good.
pub const TEAL: Color = rgb(0x9F, 0xFF, 0xE6);
/// Status: close.
#[allow(dead_code)]
pub const NEAR: Color = rgb(0xC3, 0xD4, 0xFF);
/// Status: behind, and danger.
pub const ROSE: Color = rgb(0xFF, 0xB0, 0xC8);
/// The rare notice colour (Moonglass has none; kept for warnings).
pub const AMBER: Color = rgb(0xE9, 0xD2, 0x9C);
/// Alerts and danger: rose (no reds).
pub const RED: Color = ROSE;
/// Good and done: status mint (no greens).
pub const GREEN: Color = TEAL;
/// App and setting tiles: the palette's colours a fifth strong on the glass,
/// with a light glyph and a hairline edge (app initials in the picker).
/// Home's tiles use `ICON_TILE`.
pub const TILE_TEAL: Color = rgb(0x31, 0x3F, 0x49);
pub const TILE_BLUE: Color = rgb(0x2F, 0x35, 0x4D);
pub const TILE_VIOLET: Color = rgb(0x39, 0x35, 0x4A);
pub const TILE_ROSE: Color = rgb(0x3E, 0x32, 0x42);
pub const TILE_SLATE: Color = rgb(0x26, 0x2A, 0x3A);
pub const TILES: [Color; 5] = [TILE_TEAL, TILE_BLUE, TILE_VIOLET, TILE_ROSE, TILE_SLATE];
/// The small glass square an icon sits in.
pub const ICON_TILE: Color = rgb(0x1E, 0x21, 0x30);
/// Placeholder text in a field: muted, as the standard has it.
pub const FAINT_TEXT: Color = MUTED;

/// White at the strength the standard gives (`rgba(255,255,255,a)` over the
/// dark glass), for iced: the GPU blends in linear light, where white at a
/// few percent reads far brighter than in the standard's CSS, so the strength
/// is worked out again for that.
pub fn ice(a: f32) -> Color {
    let lin = ((a + (1.0 - a) * 0.075).powf(2.2) - 0.0057).clamp(0.0, 1.0);
    Color { r: 1.0, g: 1.0, b: 1.0, a: lin }
}
/// The glass edge at a given strength (as in the standard's CSS).
pub fn ice_edge(a: f32) -> Color {
    ice(a)
}
/// The hairline edge on glass: white at 21%.
pub const EDGE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.056 };
/// Lines between rows (`--sk-line`, 12%), quiet hover fills.
pub const FAINT: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.021 };
/// Outlines of inputs, chips and toggles (30%).
pub const DIVIDER: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.10 };
/// The inner line, 6 inside every card (10%).
pub const INNER: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.019 };

// Moonglass type: Bai Jamjuree for everything, 600 for headlines and
// numbers, 400 to 600 for the rest. The wordmark stays Space Grotesk (it is
// the logo). The apps carry the fonts inside.
pub const FAMILY: &str = "Bai Jamjuree";
pub const BODY: Font = Font::with_name(FAMILY);
pub const BOLD: Font = Font { family: Family::Name(FAMILY), weight: Weight::Semibold, ..Font::DEFAULT };
#[allow(dead_code)]
pub const MEDIUM: Font = Font { family: Family::Name(FAMILY), weight: Weight::Medium, ..Font::DEFAULT };
/// Card titles and headings: 600.
pub const DISPLAY: Font = Font { family: Family::Name(FAMILY), weight: Weight::Semibold, ..Font::DEFAULT };
/// The screen headline: 600 (drawn in the palette by `aurora_title`).
pub const HEADLINE: Font = Font { family: Family::Name(FAMILY), weight: Weight::Semibold, ..Font::DEFAULT };
/// Large numbers (a clock, a percentage): 600.
pub const LIGHT: Font = Font { family: Family::Name(FAMILY), weight: Weight::Semibold, ..Font::DEFAULT };
/// Small signs (● ○ ✓ −), which Bai Jamjuree does not have: the few of
/// Inter's that the apps use, carried inside them (InterSymbols).
pub const SYMBOL: Font = Font::with_name("Inter");
pub const SYMBOL_BOLD: Font = Font { family: Family::Name("Inter"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Kickers ("THIS COMPUTER"): 600, small caps.
pub const KICKER: Font = Font { family: Family::Name(FAMILY), weight: Weight::Semibold, ..Font::DEFAULT };
/// The wordmark: Space Grotesk, medium for "Discovery" and light for "OS".
pub const WORD: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Medium, ..Font::DEFAULT };
pub const WORD_LIGHT: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Light, ..Font::DEFAULT };
pub const WORDMARK: Color = rgb(0xE6, 0xEC, 0xF8);

/// Moonglass corners: 22 for cards and fields, pills for buttons, chips and
/// toggles, 9 for checkboxes. (The standard's 34 for sheets has no use
/// here: our apps have no bottom sheets.)
pub const R_S: f32 = 22.0;
pub const R_M: f32 = 22.0;
pub const R_CHECK: f32 = 9.0;

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

/// Glass for hover (`hot`) or at rest, worked out over the sky as one solid
/// colour, since iced has no backdrop blur.
pub fn breath(hot: bool) -> Color {
    if hot { LIFT } else { CARD }
}

/// The faint track a bar, ring or slider runs in (`--sk-track`, 14%).
pub const TRACK: Color = rgb(0x2A, 0x2C, 0x36);

/// A kicker: one short label in small caps above a title ("THIS COMPUTER"),
/// 11 high with 0.16em between letters (`sk-kicker`). Soft accent for the
/// screen's own label, muted for a section. Never a sentence. iced's text has
/// no letter spacing, so it is drawn into a picture once.
pub fn kicker<'a, M: 'a>(label: &str, aqua: bool) -> iced::Element<'a, M> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    type Made = Option<(iced::widget::image::Handle, f32, f32)>;
    thread_local! {
        static MADE: RefCell<HashMap<(String, [u8; 3]), Made>> = RefCell::new(HashMap::new());
    }
    let up = label.to_uppercase();
    let c = if aqua { soft() } else { MUTED };
    let rgb = [(c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8];
    let made = MADE.with(|m| {
        m.borrow_mut()
            .entry((up.clone(), rgb))
            .or_insert_with(|| {
                crate::textimg::rasterize_tracked(crate::textimg::BAI_SEMIBOLD, &up, 22.0, 0.16, rgb)
                    .ok()
                    .map(|(w, h, px)| (iced::widget::image::Handle::from_rgba(w, h, px), w as f32 / 2.0, h as f32 / 2.0))
            })
            .clone()
    });
    match made {
        Some((h, w, ht)) => iced::widget::image(h).width(w).height(ht).into(),
        None => text(up).font(KICKER).size(11.0).color(c).into(),
    }
}

/// The palette's three colours as sRGB bytes, for pictures drawn by hand.
pub fn stops() -> [[u8; 3]; 3] {
    let b = |c: Color| [(c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8];
    [b(a1()), b(a2()), b(a3())]
}

/// The screen headline in the palette (`sk-h1 sk-aurora-text`): Bai
/// Jamjuree 600 drawn into a picture once per palette, as iced's text takes
/// only one colour.
pub fn aurora_title<'a, M: 'a>(label: &str, size: f32) -> iced::Element<'a, M> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    type Made = Option<(iced::widget::image::Handle, f32, f32)>;
    thread_local! {
        static MADE: RefCell<HashMap<(String, u32, &'static str), Made>> = RefCell::new(HashMap::new());
    }
    // Drawn at twice the size, so it stays sharp on high-density screens and
    // with Larger text.
    let made = MADE.with(|m| {
        m.borrow_mut()
            .entry((label.to_string(), (size * 10.0) as u32, pal().id))
            .or_insert_with(|| {
                crate::textimg::rasterize_aurora(crate::textimg::BAI_SEMIBOLD, label, size * 2.0, stops())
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
        border: border(ice(0.21), 1.0, radius),
        text_color: Some(ICE),
        ..Default::default()
    }
}

/// Scroll bars: a slim pill on no rail, brighter while used.
pub fn scroll(_: &Theme, s: scrollable::Status) -> scrollable::Style {
    let (hot_v, hot_h) = match s {
        scrollable::Status::Hovered { is_vertical_scrollbar_hovered: v, is_horizontal_scrollbar_hovered: h } => (v, h),
        scrollable::Status::Dragged { is_vertical_scrollbar_dragged: v, is_horizontal_scrollbar_dragged: h } => (v, h),
        scrollable::Status::Active => (false, false),
    };
    let rail = |hot: bool| scrollable::Rail {
        background: None,
        border: border(Color::TRANSPARENT, 0.0, 999.0),
        scroller: scrollable::Scroller { color: ice(if hot { 0.42 } else { 0.22 }), border: border(Color::TRANSPARENT, 0.0, 999.0) },
    };
    scrollable::Style { container: container::Style::default(), vertical_rail: rail(hot_v), horizontal_rail: rail(hot_h), gap: None }
}

/// Shadow under glass (`0 18px 44px rgba(0,0,0,.45)`).
pub const SHADOW_CARD: Shadow = Shadow { color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.45 }, offset: Vector { x: 0.0, y: 18.0 }, blur_radius: 44.0 };
/// Floating controls and pop-ups.
pub const SHADOW_FLOAT: Shadow = Shadow { color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.55 }, offset: Vector { x: 0.0, y: 20.0 }, blur_radius: 48.0 };

/// The window: the palette's sky, top to bottom, with its faint glow from
/// the top left and the bottom right (the full backdrop, with stars and
/// orbits, is `fx::backdrop`). `o` makes it see-through over the desktop.
pub fn glass(o: f32) -> Background {
    let p = pal();
    let g1 = mix(p.sky_top, alpha(p.glow1, 1.0), p.glow1.a);
    let g2 = mix(p.sky, alpha(p.glow2, 1.0), p.glow2.a);
    Background::Gradient(Gradient::Linear(
        gradient::Linear::new(Radians(2.62))
            .add_stop(0.0, alpha(g1, o))
            .add_stop(0.30, alpha(p.sky_top, o))
            .add_stop(0.65, alpha(p.sky, o))
            .add_stop(1.0, alpha(g2, o)),
    ))
}

/// The three colours of Frosted Satin over the sky, top left to bottom
/// right: the white sheen (13% fading to 3% by the middle) over the glass
/// tint (55% to 66%), worked out as solid colours.
fn satin() -> [Color; 3] {
    let p = pal();
    let pc = panel_c();
    let w = Color::WHITE;
    let mid = mix(p.sky_top, p.sky, 0.5);
    [mix(mix(p.sky_top, pc, 0.55), w, 0.126), mix(mix(mid, pc, 0.60), w, 0.027), mix(mix(p.sky, pc, 0.66), w, 0.027)]
}

/// A frosted card on the sky (Frosted Satin), with the glare passing over it
/// once as its screen opens while motion is on (`fx::with_glare`).
pub fn card_glass() -> Background {
    let [a, b, c] = satin();
    let base = [(0.0, a), (0.5, b), (1.0, c)];
    Background::Gradient(Gradient::Linear(crate::fx::with_glare(gradient::Linear::new(Radians(2.62)), &base)))
}

/// Frost: the sky a little see-through. iced has no backdrop blur, so this
/// is used only over the night-sky art and the desktop.
pub fn frost() -> Background {
    glass(0.86)
}

/// The palette gradient, first colour to third, left to right, with the
/// shimmer crossing it while motion is on: for the main button.
pub fn aurora_fill() -> Background {
    let base = [(0.0, a1()), (0.5, a2()), (1.0, a3())];
    Background::Gradient(Gradient::Linear(crate::fx::with_shimmer(gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2)), &base)))
}

/// The palette gradient without the shimmer (edges, outlines).
pub fn aurora_plain() -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2)).add_stop(0.0, a1()).add_stop(0.5, a2()).add_stop(1.0, a3())))
}

/// The palette on a slant (135 degrees), for small squares such as a ticked box.
pub fn aurora_diag() -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(2.356)).add_stop(0.0, a1()).add_stop(0.5, a2()).add_stop(1.0, a3())))
}

/// A lit fill in the soft accent (kept for older callers): light at the top.
pub fn aqua_fill(o: f32) -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(std::f32::consts::PI)).add_stop(0.0, alpha(mix(soft(), Color::WHITE, 0.4), o)).add_stop(1.0, alpha(soft(), o))))
}

/// Progress fill: the palette, holding still (5.118: a shimmer on every bar
/// and picked chip kept the window redrawing; only the main button keeps it,
/// as in Lumen).
pub fn progress_fill() -> Background {
    aurora_plain()
}

/// A card wrapped in the gradient edge (`sk-edge`): put the card inside a
/// container with this style and 1.5 of padding. For the one card that
/// matters most on a screen.
pub fn aurora_edge(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(aurora_plain()), border: border(Color::TRANSPARENT, 0.0, radius), shadow: SHADOW_CARD, ..Default::default() }
}

/// The card inside `aurora_edge`.
pub fn edge_inner(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(card_glass()), border: border(Color::TRANSPARENT, 0.0, radius - 1.5), text_color: Some(TEXT), ..Default::default() }
}

pub fn theme() -> Theme {
    Theme::custom(
        format!("Moonglass {}", pal().name),
        iced::theme::Palette { background: NAVY, text: TEXT, primary: a2(), success: GREEN, danger: RED },
    )
}

fn border(color: Color, width: f32, radius: f32) -> Border {
    Border { color, width, radius: radius.into() }
}

// ---------------------------------------------------------------- containers

/// The window: the sky.
#[allow(dead_code)]
pub fn window(_: &Theme) -> container::Style {
    container::Style { background: Some(glass(1.0)), text_color: Some(TEXT), ..Default::default() }
}

/// Nothing of its own: for windows that draw `fx::backdrop` behind them.
pub fn clear(_: &Theme) -> container::Style {
    container::Style { background: None, text_color: Some(TEXT), ..Default::default() }
}

/// A group of rows or a tile: Frosted Satin with a hairline edge, 22
/// corners. Wrap it in `fx::lined` for the inner line.
pub fn card(_: &Theme) -> container::Style {
    container::Style { background: Some(card_glass()), border: border(EDGE, 1.0, R_S), shadow: SHADOW_CARD, ..Default::default() }
}

/// The hero card that sums up a screen (`sk-hero`): the same glass.
pub fn hero_card(_: &Theme) -> container::Style {
    container::Style { background: Some(card_glass()), border: border(EDGE, 1.0, R_S), shadow: SHADOW_CARD, ..Default::default() }
}

pub fn inset(_: &Theme) -> container::Style {
    container::Style { background: Some(SUNKEN.into()), border: border(FAINT, 1.0, R_S), ..Default::default() }
}

pub fn note(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(soft(), 0.025).into()),
        border: border(alpha(soft(), 0.18), 1.0, R_S),
        text_color: Some(TEXT2),
        ..Default::default()
    }
}

pub fn warn(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(AMBER, 0.04).into()),
        border: border(alpha(AMBER, 0.32), 1.0, R_S),
        text_color: Some(AMBER),
        ..Default::default()
    }
}


pub fn chip_erase(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(RED, 0.04).into()),
        border: border(alpha(RED, 0.45), 1.0, 999.0),
        text_color: Some(RED),
        ..Default::default()
    }
}

pub fn chip_safe(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(GREEN, 0.035).into()),
        border: border(alpha(GREEN, 0.35), 1.0, 999.0),
        text_color: Some(GREEN),
        ..Default::default()
    }
}

pub fn chip_hint(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(soft(), 0.035).into()),
        border: border(alpha(soft(), 0.4), 1.0, 999.0),
        text_color: Some(soft()),
        ..Default::default()
    }
}

pub fn line(_: &Theme) -> container::Style {
    container::Style { background: Some(FAINT.into()), ..Default::default() }
}

// ---------------------------------------------------------------- buttons
//
// Pressing never flashes a box: a pressed button looks as it does under the
// pointer.

fn pill(bg: Color, fg: Color, edge: Color) -> button::Style {
    button::Style { background: Some(bg.into()), text_color: fg, border: border(edge, 1.0, 999.0), shadow: Shadow::default() }
}

/// The glow under a palette fill (`0 10px 30px`, the second colour).
fn glow(a: f32) -> Shadow {
    Shadow { color: alpha(a2(), a), offset: Vector { x: 0.0, y: 10.0 }, blur_radius: 30.0 }
}

/// The one main button on a screen: the palette gradient with dark ink, the
/// shimmer crossing it, and a soft glow under it (`sk-btn-primary`).
pub fn primary(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Disabled => pill(TRACK, alpha(TEXT, 0.5), Color::TRANSPARENT),
        button::Status::Hovered | button::Status::Pressed => {
            button::Style { background: Some(aurora_fill()), text_color: ink(), border: border(Color::TRANSPARENT, 0.0, 999.0), shadow: glow(0.42) }
        }
        button::Status::Active => button::Style { background: Some(aurora_fill()), text_color: ink(), border: border(Color::TRANSPARENT, 0.0, 999.0), shadow: glow(0.32) },
    }
}

/// Danger: a rose tint, not a solid red.
pub fn danger(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Hovered | button::Status::Pressed => pill(alpha(ROSE, 0.12), TEXT, alpha(ROSE, 0.75)),
        button::Status::Disabled => pill(alpha(ROSE, 0.03), alpha(ROSE, 0.5), alpha(ROSE, 0.25)),
        button::Status::Active => pill(alpha(ROSE, 0.06), ROSE, alpha(ROSE, 0.55)),
    }
}

/// The second action: a glass pill with a light edge (`sk-btn-glass`,
/// white at 60% round it).
pub fn plain(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Hovered | button::Status::Pressed => pill(LIFT, TEXT, ice(0.8)),
        button::Status::Disabled => pill(Color::TRANSPARENT, alpha(TEXT, 0.45), DIVIDER),
        button::Status::Active => pill(CARD, TEXT, ice(0.6)),
    }
}

/// A quiet action in the soft accent (`sk-btn-text`).
pub fn link(_: &Theme, s: button::Status) -> button::Style {
    let fg = if matches!(s, button::Status::Hovered | button::Status::Pressed) { TEXT } else { soft() };
    button::Style { background: None, text_color: fg, border: Border::default(), shadow: Shadow::default() }
}

/// The two large choices on the welcome screen. The main one sits inside an
/// `aurora_edge` (22 corners, 1.5 padding), so it has no edge of its own.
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

/// A selectable row (a drive). `selected` gives it the second colour round
/// it, with the spark when it was just picked.
pub fn row_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        let disabled = matches!(s, button::Status::Disabled);
        button::Style {
            background: Some(if selected { RAISED } else if hot { LIFT } else { CARD }.into()),
            text_color: if disabled { alpha(TEXT, 0.5) } else { TEXT },
            border: border(
                if selected { a2() } else if hot { ice(0.36) } else { EDGE },
                1.0,
                R_M,
            ),
            shadow: if selected { crate::fx::spark_shadow() } else { Shadow::default() },
        }
    }
}

/// A chip that can be picked (`sk-chip`): a glass pill with a light edge, or
/// the palette gradient (still) with ink once picked, sparking as it is picked.
pub fn pick(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        if selected {
            return button::Style { background: Some(aurora_plain()), text_color: ink(), border: border(Color::TRANSPARENT, 0.0, 999.0), shadow: crate::fx::spark_shadow() };
        }
        button::Style {
            background: Some(if hot { LIFT } else { CARD }.into()),
            text_color: TEXT,
            border: border(if hot { ice(0.5) } else { DIVIDER }, 1.0, 999.0),
            shadow: Shadow::default(),
        }
    }
}

// ---------------------------------------------------------------- inputs

/// A field (`sk-field`): glass with a hairline edge, the second colour round
/// it while typing.
pub fn input(_: &Theme, s: text_input::Status) -> text_input::Style {
    let edge = match s {
        text_input::Status::Focused => a2(),
        text_input::Status::Hovered => ice(0.4),
        _ => EDGE,
    };
    text_input::Style {
        background: CARD.into(),
        border: border(edge, 1.0, R_S),
        icon: TEXT2,
        placeholder: FAINT_TEXT,
        value: TEXT,
        selection: alpha(a2(), 0.40),
    }
}

/// A toggle (`sk-switch`). iced fills a switch with one colour, so "on" is
/// the palette's second colour (the middle of the gradient) with a white
/// knob; off is a light hairline on the glass.
pub fn switch(_: &Theme, s: toggler::Status) -> toggler::Style {
    let on = matches!(s, toggler::Status::Active { is_toggled: true } | toggler::Status::Hovered { is_toggled: true });
    toggler::Style {
        background: if on { a2() } else { CARD },
        background_border_width: 1.0,
        background_border_color: if on { a2() } else { DIVIDER },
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
            background: alpha(a2(), 0.45),
            background_border_width: 1.0,
            background_border_color: alpha(a2(), 0.45),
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
    // Rounded squares, 9 corners (never circles): a light hairline when
    // empty, the palette with a dark tick when ticked (`sk-check`).
    checkbox::Style {
        background: if on { aurora_diag() } else { ice(0.06).into() },
        icon_color: ink(),
        border: border(if on { Color::TRANSPARENT } else { ice(0.55) }, if on { 0.0 } else { 1.5 }, R_CHECK),
        text_color: Some(TEXT),
    }
}


/// Progress (`sk-bar`): the palette, shimmering, on a faint track. Give it
/// a height of 6.
pub fn meter(_: &Theme) -> progress_bar::Style {
    progress_bar::Style { background: TRACK.into(), bar: progress_fill(), border: border(Color::TRANSPARENT, 0.0, 999.0) }
}

/// Sliders (`sk-range`): the palette up to a white knob with a soft halo;
/// empty to the right of the knob.
pub fn slide(_: &Theme, s: slider::Status) -> slider::Style {
    let hot = matches!(s, slider::Status::Hovered | slider::Status::Dragged);
    slider::Style {
        rail: slider::Rail { backgrounds: (aurora_plain(), TRACK.into()), width: 8.0, border: border(Color::TRANSPARENT, 0.0, 4.0) },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: if hot { 14.0 } else { 13.0 } },
            background: TEXT.into(),
            border_width: 6.0,
            border_color: ice(0.18),
        },
    }
}

pub fn select(_: &Theme, s: pick_list::Status) -> pick_list::Style {
    let edge = match s {
        pick_list::Status::Opened => a2(),
        pick_list::Status::Hovered => ice(0.4),
        pick_list::Status::Active => EDGE,
    };
    pick_list::Style {
        text_color: TEXT,
        placeholder_color: MUTED,
        handle_color: TEXT2,
        background: CARD.into(),
        border: border(edge, 1.0, R_S),
    }
}

/// An open list: sheet glass, the picked line on the glass highlight.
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

/// An app card. Picked ones get the second colour round them.
pub fn app_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(if selected { RAISED } else if hot { LIFT } else { CARD }.into()),
            text_color: TEXT,
            border: border(if selected { a2() } else if hot { ice(0.36) } else { EDGE }, 1.0, R_S),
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
        background: Some(if on { aurora_diag() } else { Color::TRANSPARENT.into() }),
        border: border(if on { Color::TRANSPARENT } else { MUTED }, 1.5, 999.0),
        ..Default::default()
    }
}

pub fn chip(_: &Theme) -> container::Style {
    container::Style { background: Some(CARD.into()), border: border(DIVIDER, 1.0, 999.0), ..Default::default() }
}

/// A quiet round button (remove a pick).
pub fn ghost(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: if hot { Some(ice(0.1).into()) } else { None },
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
        background: Some(CARD.into()),
        border: border(if highlight { a2() } else { EDGE }, 1.0, 9.0),
        ..Default::default()
    }
}

/// One stretch of the picture of a drive.
pub fn seg(color: Color, hollow: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(if hollow { alpha(color, 0.06) } else { color }.into()),
        border: border(if hollow { alpha(color, 0.55) } else { Color::TRANSPARENT }, 1.0, 5.0),
        ..Default::default()
    }
}

/// A small coloured word in front of a line: Erase, Shrink, Add, Keep.
pub fn word_tag(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(alpha(color, 0.06).into()),
        border: border(alpha(color, 0.5), 1.0, 6.0),
        text_color: Some(color),
        ..Default::default()
    }
}

/// The buttons that sit on the night-sky header.
pub fn header_button(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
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
