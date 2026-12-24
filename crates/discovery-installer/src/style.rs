//! The Duskfall look (5.120, 2.0 since 5.121, 2.1 since 5.129): colours, fonts and widget styles for every
//! DiscoveryOS window. New screens use only what is here, never colours of
//! their own (see docs/DESIGN.md). Duskfall follows Moonglass (5.115),
//! Skyglass (5.114), Northlight (5.101 to 5.113) and Frostline before it,
//! with the same names, so every screen moved over.
//!
//! Duskfall has one palette and no theme picker. The palette is still a
//! value (`pal()`, `a1()`, `soft()`...) so drawings keyed on it stay as they
//! were written.

use std::sync::atomic::{AtomicBool, Ordering};
use iced::font::{Family, Weight};
use iced::overlay::menu;
use iced::widget::{button, checkbox, container, pick_list, progress_bar, scrollable, slider, text, text_input, toggler};
use iced::{gradient, Background, Border, Color, Font, Gradient, Radians, Shadow, Theme, Vector};

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

// ---------------------------------------------------------------- the palette

/// Duskfall's colour tokens (`--sk-*` in the standard).
#[derive(Debug, Clone, Copy)]
pub struct Pal {
    pub id: &'static str,
    pub ink: Color,
    pub a1: Color,
    pub a2: Color,
    pub a3: Color,
    pub soft: Color,
}

/// Duskfall 2.0: the one palette (the same colours as 1.1).
pub const DUSKFALL: Pal = Pal {
    id: "duskfall",
    ink: rgb(0x06, 0x0A, 0x14),
    a1: rgb(0xBA, 0xF8, 0xF0),
    a2: rgb(0xB4, 0xC0, 0xFF),
    a3: rgb(0xE4, 0xC0, 0xF4),
    soft: rgb(0xD6, 0xF6, 0xF2),
};

/// A backdrop: its colours from top to bottom, each at its share of the height.
#[derive(Debug, PartialEq)]
pub struct Sky {
    pub id: &'static str,
    pub stops: &'static [(f32, Color)],
}

/// The dusk fade behind every window (`.sk-backdrop`): sky top, dusk blue at
/// 55%, true black.
pub static SKY: Sky = Sky { id: "dusk", stops: &[(0.0, NAVY), (0.55, rgb(0x14, 0x1F, 0x38)), (1.0, VOID)] };

/// The palette in use: always Duskfall (the standard has no theme picker).
pub fn pal() -> &'static Pal {
    &DUSKFALL
}

/// Accent 1, where the gradient starts.
pub fn a1() -> Color {
    pal().a1
}
/// Accent 2: "on" and "current", focus.
pub fn a2() -> Color {
    pal().a2
}
/// Accent 3, where the gradient ends.
pub fn a3() -> Color {
    pal().a3
}
/// Soft accent text: links, the current page's icon (`--sk-soft`).
pub fn soft() -> Color {
    pal().soft
}
/// Ink: text on the gradient.
pub fn ink() -> Color {
    pal().ink
}

/// Mixes `b` into `a` by `k` (0 is all `a`), in sRGB as the standard's CSS does.
pub fn mix(a: Color, b: Color, k: f32) -> Color {
    Color { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k, a: 1.0 }
}

// Duskfall: a quiet dusk fade behind everything, soft raised surfaces lit
// from the top left, and one sweep of colour (accent 1 to 3, left to right)
// kept for primary actions, key numbers, active markers and data.
/// The bottom of the backdrop: true black.
pub const VOID: Color = rgb(0x00, 0x01, 0x03);
/// Window body where one solid colour is needed: the sky's top.
pub const NAVY: Color = rgb(0x04, 0x09, 0x1A);
/// Inputs and wells: the raised surface (fields are raised too).
pub const SUNKEN: Color = rgb(0x0A, 0x0E, 0x18);
/// Solid raised surface where one is needed (rows that are buttons, pop-ups),
/// with the sheen worked in.
pub const CARD: Color = rgb(0x10, 0x14, 0x1E);
/// Dialogs, menus, hover: the sheet surface (`--sk-glass-sheet`, 9,13,25 at
/// 96%, with the sheen).
pub const LIFT: Color = rgb(0x15, 0x19, 0x24);
/// The side bar: open on the backdrop.
pub const SIDEBAR: Color = rgb(0x04, 0x09, 0x1A);
/// A selected row or the current page: the raised surface, a little lighter
/// (`sk-ind`, white at 12%).
pub const RAISED: Color = rgb(0x1B, 0x1F, 0x29);
/// Content text, `#F4F6FA`.
pub const TEXT: Color = rgb(0xF4, 0xF6, 0xFA);
/// Secondary text, `#AEB6CC`.
pub const TEXT2: Color = rgb(0xAE, 0xB6, 0xCC);
pub const MUTED: Color = rgb(0xAE, 0xB6, 0xCC);
/// Secondary text straight on the art (`--sk-text-art`).
pub const ON_ART: Color = rgb(0xDD, 0xE4, 0xF6);
/// Secondary text on frosted glass and the glass side bar (`--sk-muted-frost`).
pub const ON_FROST: Color = rgb(0xCB, 0xD3, 0xE8);
/// The tint of frosted glass, under its sheen (see `art.rs`).
pub const GLASS: Color = rgb(0x09, 0x0D, 0x1B);
/// The card's sheen, from its top left to its bottom right (2.1).
pub const SHEEN: [Color; 2] = [rgb(0xD6, 0xE2, 0xFF), rgb(0xA0, 0xAA, 0xE6)];
/// The card's solid fill where nothing can be blurred behind it (2.1's
/// fallback): the installer's cards over Star Path.
pub const CARD_SOLID: Color = rgb(0x0E, 0x14, 0x24);
/// The side bar's outline, from the top left (`--sk-outline`).
pub const OUTLINE: [Color; 3] = [Color::WHITE, rgb(0xE3, 0xEA, 0xFF), rgb(0xF3, 0xEB, 0xFF)];
/// Glyphs on tiles.
pub const ICE: Color = rgb(0xF4, 0xF6, 0xFA);
/// Status: good, mint.
pub const TEAL: Color = rgb(0x9F, 0xFF, 0xE6);
/// Status: close, blue.
pub const NEAR: Color = rgb(0xC3, 0xD4, 0xFF);
/// Status: behind or error, rose.
pub const ROSE: Color = rgb(0xFF, 0xB0, 0xC8);
/// Notes and warnings. Duskfall has three status colours only, so a note is
/// "close" (blue), always with words or a shape beside it.
pub const AMBER: Color = NEAR;
/// Alerts and danger: rose (no reds).
pub const RED: Color = ROSE;
/// Good and done: status mint (no greens).
pub const GREEN: Color = TEAL;
/// App and setting tiles: all the raised surface now (Duskfall's tiles are
/// raised, not tinted); the names are kept for callers.
pub const TILE_TEAL: Color = rgb(0x14, 0x18, 0x23);
pub const TILE_BLUE: Color = TILE_TEAL;
pub const TILE_VIOLET: Color = TILE_TEAL;
pub const TILE_ROSE: Color = TILE_TEAL;
pub const TILE_SLATE: Color = TILE_TEAL;
pub const TILES: [Color; 5] = [TILE_TEAL, TILE_BLUE, TILE_VIOLET, TILE_ROSE, TILE_SLATE];
/// Placeholder text in a field: muted, as the standard has it.
pub const FAINT_TEXT: Color = MUTED;

/// White at the strength the standard gives (`rgba(255,255,255,a)` over the
/// dark surface), for iced: the GPU blends in linear light, where white at a
/// few percent reads far brighter than in the standard's CSS, so the strength
/// is worked out again for that.
pub fn ice(a: f32) -> Color {
    let lin = ((a + (1.0 - a) * 0.075).powf(2.2) - 0.0057).clamp(0.0, 1.0);
    Color { r: 1.0, g: 1.0, b: 1.0, a: lin }
}
/// Black at the strength the standard gives, for iced's linear blending
/// (black over a colour darkens it less in linear light than in sRGB).
pub fn shade(a: f32) -> Color {
    Color { r: 0.0, g: 0.0, b: 0.0, a: (1.0 - (1.0 - a).powf(2.2)).clamp(0.0, 1.0) }
}
/// The edge at a given strength (as in the standard's CSS).
pub fn ice_edge(a: f32) -> Color {
    ice(a)
}
/// Duskfall surfaces have no outline (`border: 1px solid transparent`); the
/// inset light and shade (`fx::lined`) give them their edge. Kept for the few
/// controls that need a hairline: white at 10%.
pub const EDGE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.020 };
/// The card's faint outline (2.1): 1 wide inside the edge, white at 13%.
pub const OUTLINE_FAINT: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.0226 };
/// Lines between rows (`--sk-line`, 10%), quiet hover fills.
pub const FAINT: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.020 };
/// Outlines of chips and the off switch (22 to 30%).
pub const DIVIDER: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.085 };

// Duskfall type: Jost. 300 for numbers, 400 for titles and body, 500 to 600
// for labels and actions. Headings, labels and buttons are uppercase with
// 0.16em between letters, which "Jost Tracked" carries (iced's text has no
// letter spacing). The apps carry the fonts inside.
pub const FAMILY: &str = "Jost";
pub const TRACKED: &str = "Jost Tracked";
pub const BODY: Font = Font::with_name(FAMILY);
/// Labels and emphasis: 600.
pub const BOLD: Font = Font { family: Family::Name(FAMILY), weight: Weight::Semibold, ..Font::DEFAULT };
pub const MEDIUM: Font = Font { family: Family::Name(FAMILY), weight: Weight::Medium, ..Font::DEFAULT };
/// Card titles in sentence case ("You're up to date"): 400, as the standard's titles.
pub const DISPLAY: Font = Font { family: Family::Name(FAMILY), weight: Weight::Normal, ..Font::DEFAULT };
/// The page title (`sk-h1`): 400, uppercase, tracked.
pub const HEADLINE: Font = Font { family: Family::Name(TRACKED), weight: Weight::Normal, ..Font::DEFAULT };
/// Numbers (a clock, a percentage, a metric): 300.
pub const LIGHT: Font = Font { family: Family::Name(FAMILY), weight: Weight::Light, ..Font::DEFAULT };
/// Small signs (● ○ ✓ ✗), which Jost does not have: the few of Inter's
/// that the apps use, carried inside them (InterSymbols).
pub const SYMBOL: Font = Font::with_name("Inter");
pub const SYMBOL_BOLD: Font = Font { family: Family::Name("Inter"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Kickers ("THIS COMPUTER", `sk-kicker`): 600, uppercase, tracked.
pub const KICKER: Font = Font { family: Family::Name(TRACKED), weight: Weight::Medium, ..Font::DEFAULT };
/// Card headings (`sk-h2`): 400, uppercase, tracked.
pub const CARD_HEAD: Font = Font { family: Family::Name(TRACKED), weight: Weight::Medium, ..Font::DEFAULT };
/// Button labels (`sk-btn`): 600, uppercase, tracked.
pub const ACTION: Font = Font { family: Family::Name(TRACKED), weight: Weight::Semibold, ..Font::DEFAULT };
/// The wordmark: "DISCOVERYOS" in tracked Jost, as the standard's example.
pub const WORD: Font = Font { family: Family::Name(TRACKED), weight: Weight::Normal, ..Font::DEFAULT };
pub const WORDMARK: Color = TEXT;

/// Duskfall corners: 22 for cards, large panels and sheet tops (`R_S`,
/// `R_M`), 12 for buttons, fields, chips, tiles and side bar rows (`R_BTN`),
/// 7 on checkboxes. Icon buttons and icon badges are round; toasts and pill
/// rows use full radii.
pub const R_S: f32 = 22.0;
pub const R_M: f32 = 22.0;
pub const R_BTN: f32 = 12.0;
/// Buttons are pills (2.1).
pub const R_PILL: f32 = 999.0;
pub const R_CHECK: f32 = 7.0;

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

/// The faint track a bar, ring or slider runs in (`--sk-track`, white 16%).
pub const TRACK: Color = rgb(0x2A, 0x2E, 0x39);

/// The size of a card's or section's title (2.1).
pub const TITLE: f32 = 12.5;

/// A card's or section's title (2.1): one short label in wide capitals, 12.5
/// high, 500, with 0.16em between letters, in mint. Never a sentence.
pub fn kicker<'a, M: 'a>(label: &str, _aqua: bool) -> iced::Element<'a, M> {
    text(label.to_uppercase()).font(KICKER).size(TITLE).color(soft()).into()
}

/// A button's label (`sk-btn`): 600, uppercase, tracked. `size` 15 for the
/// standard's full buttons, smaller inside dense rows.
pub fn label<'a>(s: &str, size: f32) -> iced::widget::Text<'a> {
    text(s.to_uppercase()).font(ACTION).size(size)
}

/// The page title (`sk-h1`): 400, uppercase, 0.16em between letters, in
/// the content colour. Duskfall keeps the gradient for actions, key numbers,
/// markers and data, so the title is plain.
pub fn aurora_title<'a, M: 'a>(label: &str, size: f32) -> iced::Element<'a, M> {
    text(label.to_uppercase()).font(HEADLINE).size(size).color(TEXT).into()
}

/// A raised tile with a light glyph or initials inside (`sk-tile`).
pub fn app_tile(color: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(color.into()), border: border(Color::TRANSPARENT, 0.0, radius), text_color: Some(ICE), shadow: SHADOW_CONTACT, ..Default::default() }
}

/// The round badge behind a card's or row's icon (`sk-badge`): white at 10%.
pub fn badge(_: &Theme) -> container::Style {
    container::Style { background: Some(ice(0.10).into()), border: border(Color::TRANSPARENT, 0.0, 999.0), text_color: Some(TEXT), ..Default::default() }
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
        scroller: scrollable::Scroller { color: ice(if hot { 0.35 } else { 0.16 }), border: border(Color::TRANSPARENT, 0.0, 999.0) },
    };
    scrollable::Style { container: container::Style::default(), vertical_rail: rail(hot_v), horizontal_rail: rail(hot_h), gap: None }
}

/// The cast shadow under a raised surface (`8px 11px 19px -3px #000000CF`).
/// The upper light and the contact shadow are drawn by `fx::lined`.
pub const SHADOW_CARD: Shadow = Shadow { color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.97 }, offset: Vector { x: 8.0, y: 11.0 }, blur_radius: 17.0 };
/// The contact shadow (`2px 4px 6px #00000061`), for small raised things.
pub const SHADOW_CONTACT: Shadow = Shadow { color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.65 }, offset: Vector { x: 2.0, y: 4.0 }, blur_radius: 6.0 };
/// Sheets, menus and dialogs: the same cast shadow.
pub const SHADOW_FLOAT: Shadow = SHADOW_CARD;

/// The raised surface's own fill: `#050810` at 38% over the backdrop. iced
/// has no backdrop blur, but the backdrop is a smooth fade, which a blur
/// leaves as it is, so the fill is see-through and the fade shows through it
/// as the standard's blur would. 0.42 here is 38% in sRGB: the GPU blends in
/// linear light.
pub const PANEL: Color = Color { r: 9.0 / 255.0, g: 13.0 / 255.0, b: 27.0 / 255.0, a: 0.52 };

/// A raised surface (`sk-glass`, Soft Raised): the see-through fill. The
/// sheen, the upper light, the contact shadow and the inset edges come from
/// `fx::lined`; the cast shadow is the style's.
pub fn card_glass() -> Background {
    if on_scene() { CARD_SOLID.into() } else { PANEL.into() }
}

/// A raised surface lit a little: under the pointer (0.06) or picked (0.12).
fn lifted(k: f32) -> Background {
    if on_scene() { mix(CARD_SOLID, a2(), k).into() } else { alpha(mix(GLASS, Color::WHITE, k * 1.6), 0.62).into() }
}

static ON_SCENE: AtomicBool = AtomicBool::new(false);

/// The window has a picture behind every page (the installer's Star Path):
/// its surfaces are nearly solid, as iced cannot blur what is behind them.
pub fn set_on_scene() {
    ON_SCENE.store(true, Ordering::Relaxed);
}

pub fn on_scene() -> bool {
    ON_SCENE.load(Ordering::Relaxed)
}

/// The side bar's Outline Glass (`--sk-frost-nav`): a wash of the three
/// accents over `GLASS`, nearly solid as iced cannot blur what passes behind.
/// Put it in `art::outlined` for its outline.
pub fn nav_glass(_: &Theme) -> container::Style {
    let wash = |c: Color, k: f32| alpha(mix(GLASS, c, k), 0.95);
    let fill = gradient::Linear::new(Radians(std::f32::consts::PI))
        .add_stop(0.0, wash(rgb(0x8F, 0xE0, 0xDE), 0.16))
        .add_stop(0.5, wash(rgb(0x93, 0xA0, 0xF2), 0.13))
        .add_stop(1.0, wash(rgb(0xCB, 0xA2, 0xEA), 0.16));
    container::Style { background: Some(Background::Gradient(Gradient::Linear(fill))), border: border(Color::TRANSPARENT, 0.0, R_S), text_color: Some(TEXT), ..Default::default() }
}

/// The end of that bar where more pages lie past it: its glass, clearing
/// toward the middle, under an arrow.
pub fn bar_end(left: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        let glass = mix(GLASS, rgb(0x93, 0xA0, 0xF2), 0.13);
        let (from, to) = (alpha(glass, 1.0), alpha(glass, 0.0));
        let stops = if left { [(0.0, from), (0.6, from), (1.0, to)] } else { [(0.0, to), (0.4, from), (1.0, from)] };
        let fill = stops.into_iter().fold(gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2)), |g, (at, c)| g.add_stop(at, c));
        button::Style { background: Some(Background::Gradient(Gradient::Linear(fill))), text_color: if hot { a1() } else { TEXT }, border: border(Color::TRANSPARENT, 0.0, R_S), shadow: Shadow::default() }
    }
}

/// The sheet surface (`--sk-glass-sheet`): nearly opaque, for menus, pop-ups
/// and dialogs, which sit over other content.
pub fn frost() -> Background {
    LIFT.into()
}

/// The accent gradient (`--sk-aurora`), accent 1 to 3, left to right: for
/// the main button. Still: Duskfall has no shimmer.
pub fn aurora_fill() -> Background {
    aurora_plain()
}

/// The accent gradient (edges, bars, markers).
pub fn aurora_plain() -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2)).add_stop(0.0, a1()).add_stop(0.55, a2()).add_stop(1.0, a3())))
}

/// The same from top to bottom, for the side bar's marker.
pub fn aurora_down() -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(std::f32::consts::PI)).add_stop(0.0, a1()).add_stop(0.55, a2()).add_stop(1.0, a3())))
}

/// The accent gradient on a slant (135 degrees, `--sk-aurora-diag`), for
/// small squares such as a ticked box.
pub fn aurora_diag() -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(2.356)).add_stop(0.0, a1()).add_stop(0.55, a2()).add_stop(1.0, a3())))
}

/// Progress fill (`sk-bar > i`): the accent gradient.
pub fn progress_fill() -> Background {
    aurora_plain()
}

/// The card that matters most on a screen. Duskfall has no gradient edge
/// (no outlines, no decorative stripes), so this is the raised surface as
/// any card; the content says it matters. Put the card inside with 0 padding.
pub fn aurora_edge(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: None, border: border(Color::TRANSPARENT, 0.0, radius), ..Default::default() }
}

pub fn theme() -> Theme {
    Theme::custom("Duskfall".to_string(), iced::theme::Palette { background: NAVY, text: TEXT, primary: a2(), success: GREEN, danger: RED })
}

fn border(color: Color, width: f32, radius: f32) -> Border {
    Border { color, width, radius: radius.into() }
}

// ---------------------------------------------------------------- containers

/// Nothing of its own: for windows that draw `fx::backdrop` behind them.
pub fn clear(_: &Theme) -> container::Style {
    container::Style { background: None, text_color: Some(TEXT), ..Default::default() }
}

/// A group of rows or a tile: the raised surface, 22 corners, no outline.
/// Wrap it in `fx::lined` for the sheen, light and edges.
pub fn card(_: &Theme) -> container::Style {
    container::Style { border: border(Color::TRANSPARENT, 0.0, R_S), ..Default::default() }
}

/// The hero card that sums up a screen (`sk-hero`): the same surface.
pub fn hero_card(t: &Theme) -> container::Style {
    card(t)
}

/// A well inside a card (a log, a code): the raised surface's solid fallback.
pub fn inset(_: &Theme) -> container::Style {
    container::Style { background: Some(alpha(VOID, 0.35).into()), border: border(Color::TRANSPARENT, 0.0, R_BTN), ..Default::default() }
}

/// A note: the raised surface with its words; a dot or a word says what it is.
pub fn note(_: &Theme) -> container::Style {
    container::Style { background: Some(card_glass()), border: border(OUTLINE_FAINT, 1.0, R_S), text_color: Some(TEXT2), shadow: SHADOW_CARD }
}

/// A warning: the raised surface, the words in the "close" blue.
pub fn warn(_: &Theme) -> container::Style {
    container::Style { background: Some(card_glass()), border: border(alpha(AMBER, 0.30), 1.0, R_S), text_color: Some(AMBER), shadow: SHADOW_CARD }
}

pub fn chip_erase(_: &Theme) -> container::Style {
    container::Style { background: Some(alpha(RED, 0.06).into()), border: border(alpha(RED, 0.45), 1.0, R_BTN), text_color: Some(RED), ..Default::default() }
}

pub fn chip_safe(_: &Theme) -> container::Style {
    container::Style { background: Some(alpha(GREEN, 0.05).into()), border: border(alpha(GREEN, 0.35), 1.0, R_BTN), text_color: Some(GREEN), ..Default::default() }
}

pub fn chip_hint(_: &Theme) -> container::Style {
    container::Style { background: Some(ice(0.09).into()), border: border(OUTLINE_FAINT, 1.0, R_BTN), text_color: Some(soft()), ..Default::default() }
}

pub fn line(_: &Theme) -> container::Style {
    container::Style { background: Some(FAINT.into()), ..Default::default() }
}

// ---------------------------------------------------------------- buttons
//
// Pressing never flashes a box: a pressed button looks as it does under the
// pointer (Duskfall's press is a slight swell, `fx::pop`).

fn flat(bg: Option<Background>, fg: Color, edge: Color, radius: f32, shadow: Shadow) -> button::Style {
    button::Style { background: bg, text_color: fg, border: border(edge, if edge.a > 0.0 { 1.0 } else { 0.0 }, radius), shadow }
}

/// The glow under the main button (`0 10px 26px`, accent 2 at 45%).
fn glow(a: f32) -> Shadow {
    Shadow { color: alpha(a2(), a), offset: Vector { x: 0.0, y: 10.0 }, blur_radius: 26.0 }
}

/// The one main button on a screen (`sk-btn-primary`): the accent gradient
/// with dark ink, 12 corners, and its soft accent glow. Use `label` for the
/// words: uppercase, tracked, 600.
pub fn primary(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Disabled => flat(Some(TRACK.into()), alpha(TEXT, 0.5), Color::TRANSPARENT, R_PILL, Shadow::default()),
        // The glow is drawn by `fx::glow_under` where the button sits; iced
        // gives gradient fills no shadow of their own.
        button::Status::Hovered | button::Status::Pressed => flat(Some(aurora_fill()), ink(), Color::TRANSPARENT, R_PILL, glow(0.45)),
        button::Status::Active => flat(Some(aurora_fill()), ink(), Color::TRANSPARENT, R_PILL, glow(0.32)),
    }
}

/// Danger: rose words and a rose edge on the surface, not a solid red.
pub fn danger(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Hovered | button::Status::Pressed => flat(Some(alpha(ROSE, 0.12).into()), TEXT, alpha(ROSE, 0.75), R_PILL, Shadow::default()),
        button::Status::Disabled => flat(Some(alpha(ROSE, 0.03).into()), alpha(ROSE, 0.5), alpha(ROSE, 0.25), R_PILL, Shadow::default()),
        button::Status::Active => flat(Some(alpha(ROSE, 0.06).into()), ROSE, alpha(ROSE, 0.55), R_PILL, Shadow::default()),
    }
}

/// The second action (`sk-btn-glass`): white at 8% with an edge of white at
/// 40%, 12 corners.
pub fn plain(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Hovered | button::Status::Pressed => flat(Some(ice(0.14).into()), TEXT, ice(0.55), R_PILL, Shadow::default()),
        button::Status::Disabled => flat(None, alpha(TEXT, 0.45), ice(0.18), R_PILL, Shadow::default()),
        button::Status::Active => flat(Some(ice(0.08).into()), TEXT, ice(0.40), R_PILL, Shadow::default()),
    }
}

/// A quiet action (`sk-btn-text`): muted words, the content colour under the pointer.
pub fn link(_: &Theme, s: button::Status) -> button::Style {
    let fg = if matches!(s, button::Status::Hovered | button::Status::Pressed) { TEXT } else { soft() };
    button::Style { background: None, text_color: fg, border: Border::default(), shadow: Shadow::default() }
}

/// The two large choices on the welcome screen: raised surfaces.
pub fn choice_main(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    flat(Some(if hot { lifted(0.06) } else { card_glass() }), TEXT, OUTLINE_FAINT, R_M, SHADOW_CARD)
}

pub fn choice(t: &Theme, s: button::Status) -> button::Style {
    choice_main(t, s)
}

/// A selectable row (a drive). `selected` lifts it (`sk-ind`, white at 12%)
/// with accent 2 round it.
pub fn row_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        let disabled = matches!(s, button::Status::Disabled);
        flat(
            Some(if selected { lifted(0.12) } else if hot { lifted(0.06) } else { card_glass() }),
            if disabled { alpha(TEXT, 0.5) } else { TEXT },
            if selected { a2() } else { OUTLINE_FAINT },
            R_M,
            SHADOW_CARD,
        )
    }
}

/// The lettering of a chip: 600 once picked (`sk-chip[aria-pressed]`).
pub fn pick_font(selected: bool) -> Font {
    if selected { BOLD } else { BODY }
}

/// A small tile that can be picked (an app category): as `row_card`, with a
/// tile's 12 corners.
pub fn tile_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |t, s| {
        let b = row_card(selected)(t, s);
        button::Style { border: Border { radius: R_BTN.into(), ..b.border }, ..b }
    }
}

/// A chip that can be picked (`sk-chip`): white at 9% with an edge of white
/// at 22%, 12 corners; once picked, accent 1 to 3 with ink, 600.
pub fn pick(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        if selected {
            return flat(
                Some(Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2)).add_stop(0.0, a1()).add_stop(1.0, a3())))),
                ink(),
                Color::TRANSPARENT,
                R_BTN,
                Shadow::default(),
            );
        }
        flat(Some(ice(if hot { 0.14 } else { 0.09 }).into()), TEXT, if hot { ice(0.28) } else { OUTLINE_FAINT }, R_BTN, Shadow::default())
    }
}

// ---------------------------------------------------------------- inputs

/// A field (`sk-glass sk-field`): the raised surface, 12 corners, accent 2
/// round it while typing (keyboard focus stays visible).
pub fn input(_: &Theme, s: text_input::Status) -> text_input::Style {
    let edge = match s {
        text_input::Status::Focused => a2(),
        text_input::Status::Hovered => ice(0.28),
        _ => ice(0.14),
    };
    text_input::Style { background: CARD.into(), border: border(edge, 1.0, R_BTN), icon: TEXT2, placeholder: FAINT_TEXT, value: TEXT, selection: alpha(a2(), 0.40) }
}

/// A toggle (`sk-switch`): white knob; on, periwinkle into lilac (iced fills
/// a switch with one colour, so the middle of the two); off, a muted track
/// with a light edge.
pub fn switch(_: &Theme, s: toggler::Status) -> toggler::Style {
    let on = matches!(s, toggler::Status::Active { is_toggled: true } | toggler::Status::Hovered { is_toggled: true });
    toggler::Style {
        background: if on { mix(a2(), a3(), 0.5) } else { ice(0.12) },
        background_border_width: 1.0,
        background_border_color: if on { mix(a2(), a3(), 0.5) } else { ice(0.30) },
        foreground: Color::WHITE,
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
            background: alpha(mix(a2(), a3(), 0.5), 0.45),
            background_border_width: 1.0,
            background_border_color: alpha(mix(a2(), a3(), 0.5), 0.45),
            foreground: alpha(Color::WHITE, 0.7),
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
    // Rounded squares, 7 corners (`sk-check`): white at 6% with an edge of
    // white at 50% when empty, the diagonal gradient with an ink tick when ticked.
    checkbox::Style {
        background: if on { aurora_diag() } else { ice(0.06).into() },
        icon_color: ink(),
        border: border(if on { Color::TRANSPARENT } else { ice(0.50) }, if on { 0.0 } else { 1.5 }, R_CHECK),
        text_color: Some(TEXT),
    }
}

/// How tall a progress bar is (2.1).
pub const BAR: f32 = 6.0;

/// Progress (`sk-bar`): the accent gradient on a faint track, fully round.
/// Give it a height of `BAR`.
pub fn meter(_: &Theme) -> progress_bar::Style {
    progress_bar::Style { background: ice(0.16).into(), bar: progress_fill(), border: border(Color::TRANSPARENT, 0.0, 999.0) }
}

/// Sliders (`sk-range`): the gradient only before the white thumb (26 wide,
/// with a halo of white at 14%), the track after it.
pub fn slide(_: &Theme, s: slider::Status) -> slider::Style {
    let hot = matches!(s, slider::Status::Hovered | slider::Status::Dragged);
    slider::Style {
        rail: slider::Rail { backgrounds: (aurora_plain(), TRACK.into()), width: 8.0, border: border(Color::TRANSPARENT, 0.0, 9.0) },
        handle: slider::Handle { shape: slider::HandleShape::Circle { radius: 13.0 }, background: Color::WHITE.into(), border_width: if hot { 7.0 } else { 6.0 }, border_color: ice(0.14) },
    }
}

pub fn select(_: &Theme, s: pick_list::Status) -> pick_list::Style {
    let edge = match s {
        pick_list::Status::Opened => a2(),
        pick_list::Status::Hovered => ice(0.28),
        pick_list::Status::Active => ice(0.14),
    };
    pick_list::Style { text_color: TEXT, placeholder_color: MUTED, handle_color: TEXT2, background: CARD.into(), border: border(edge, 1.0, R_BTN) }
}

/// An open list: the sheet surface, the picked line lifted.
pub fn dropdown(_: &Theme) -> menu::Style {
    menu::Style { background: LIFT.into(), border: border(Color::TRANSPARENT, 0.0, R_BTN), text_color: TEXT, selected_text_color: TEXT, selected_background: RAISED.into() }
}

// ---------------------------------------------------------------- app picker

/// An app card: the raised surface; a picked one is lifted with accent 2 round it.
pub fn app_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        flat(
            Some(if selected { lifted(0.12) } else if hot { lifted(0.06) } else { card_glass() }),
            TEXT,
            if selected { a2() } else { OUTLINE_FAINT },
            R_S,
            SHADOW_CONTACT,
        )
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
        border: border(if on { Color::TRANSPARENT } else { ice(0.50) }, 1.5, 999.0),
        ..Default::default()
    }
}

pub fn chip(_: &Theme) -> container::Style {
    container::Style { background: Some(ice(0.09).into()), border: border(OUTLINE_FAINT, 1.0, R_BTN), ..Default::default() }
}

/// A quiet round button (`sk-icon-btn`, remove a pick).
pub fn ghost(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style { background: if hot { Some(ice(0.12).into()) } else { None }, text_color: if hot { TEXT } else { MUTED }, border: border(Color::TRANSPARENT, 0.0, 999.0), shadow: Shadow::default() }
}

/// A row in a list of search results.
pub fn result_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        flat(Some(if selected { lifted(0.12) } else if hot { lifted(0.06) } else { card_glass() }), TEXT, Color::TRANSPARENT, R_BTN, Shadow::default())
    }
}

/// One key in the picture of the keyboard's top row.
pub fn keycap(highlight: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(CARD.into()), border: border(if highlight { a2() } else { ice(0.14) }, 1.0, 7.0), shadow: SHADOW_CONTACT, ..Default::default() }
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
    move |_| container::Style { background: Some(alpha(color, 0.06).into()), border: border(alpha(color, 0.5), 1.0, 6.0), text_color: Some(color), ..Default::default() }
}

/// The small buttons on the installer's top bar (Online, Larger text).
pub fn header_button(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        flat(Some(ice(if on { 0.12 } else if hot { 0.12 } else { 0.07 }).into()), TEXT, ice(if on { 0.40 } else { 0.28 }), R_PILL, Shadow::default())
    }
}

/// A box for the detailed log.
pub fn log_box(_: &Theme) -> container::Style {
    container::Style { background: Some(alpha(VOID, 0.45).into()), border: border(Color::TRANSPARENT, 0.0, R_BTN), text_color: Some(TEXT2), ..Default::default() }
}

/// The dot of a list, drawn: the font's own is so small and high that it
/// looks like dust. `line` is the height of a line of the text beside it.
pub fn bullet<'a, M: 'a>(line: f32, color: Color) -> iced::Element<'a, M> {
    let dot = container(iced::widget::Space::new(5, 5)).style(move |_: &Theme| container::Style { background: Some(color.into()), border: iced::border::rounded(2.5), ..Default::default() });
    container(dot).width(18).height(line).padding(iced::Padding { left: 3.0, ..iced::Padding::ZERO }).align_y(iced::alignment::Vertical::Center).into()
}
