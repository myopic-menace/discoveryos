//! The Northlight look (5.101): colours, fonts and widget styles for every
//! DiscoveryOS window. New screens use only what is here, never colours of
//! their own (see docs/DESIGN.md). Northlight follows Frostline (5.96 to 5.100):
//! the same names, so every screen moved over with it.

use iced::font::{Family, Weight};
use iced::overlay::menu;
use iced::widget::{button, checkbox, container, pick_list, progress_bar, scrollable, slider, text, text_input, toggler};
use iced::{gradient, Background, Border, Color, Font, Gradient, Radians, Shadow, Theme, Vector};

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

// Northlight (5.101), the "Open" style: blue frosted window glass over the
// night, no boxes where space will do, hairline edges, a soft teal for what
// is on, and the thick aurora (teal, blue, violet, in full colour) only on
// rings, sliders and progress.
/// The night behind everything, and text on teal.
pub const VOID: Color = rgb(0x07, 0x0B, 0x15);
/// Window body: the middle of the blue glass (see `window`).
pub const NAVY: Color = rgb(0x13, 0x1A, 0x2E);
/// Inputs, wells and unpicked chips.
pub const SUNKEN: Color = rgb(0x10, 0x16, 0x2A);
/// Solid surfaces where one is needed (pop-ups, rows that are buttons).
pub const CARD: Color = rgb(0x18, 0x21, 0x38);
/// Dialogs, menus, hover.
pub const LIFT: Color = rgb(0x1F, 0x2A, 0x42);
/// The side bar: the window's own glass (Open: no panel of its own).
pub const SIDEBAR: Color = rgb(0x16, 0x1D, 0x33);
/// A selected row or the current page.
pub const RAISED: Color = rgb(0x26, 0x32, 0x50);
pub const TEXT: Color = rgb(0xEE, 0xF3, 0xFA);
pub const TEXT2: Color = rgb(0xC5, 0xCF, 0xDD);
pub const MUTED: Color = rgb(0xAA, 0xB6, 0xC6);
/// The soft teal accent: action, the current page, things that are on.
pub const AQUA: Color = rgb(0x8D, 0xE3, 0xD4);
/// A lighter teal, for the top of a lit control.
pub const AQUA_TOP: Color = rgb(0xBF, 0xF1, 0xE8);
/// The aurora's own teal, where the thick aurora starts (full colour).
pub const AURORA_TEAL: Color = rgb(0x5E, 0xE9, 0xD4);
/// Glyphs on tiles and the point of light on a control.
pub const ICE: Color = rgb(0xDF, 0xF9, 0xFF);
/// Good and done (the sleep-stage teal).
pub const TEAL: Color = rgb(0x58, 0xD8, 0xC5);
/// Aurora blue.
pub const PERI: Color = rgb(0x7A, 0xA7, 0xFF);
/// Aurora violet.
pub const VIOLET: Color = rgb(0xA7, 0x8B, 0xFA);
pub const ROSE: Color = rgb(0xEF, 0xA8, 0xC8);
/// The rare notice colour.
pub const AMBER: Color = rgb(0xE9, 0xD2, 0x9C);
/// Alerts and danger: rose (no reds).
pub const RED: Color = ROSE;
/// Good and done: teal (no greens).
pub const GREEN: Color = TEAL;
/// App and setting tiles: dark tints of the aurora with an ice glyph and a
/// hairline edge.
pub const TILE_TEAL: Color = rgb(0x1F, 0x43, 0x4F);
pub const TILE_BLUE: Color = rgb(0x24, 0x38, 0x6A);
pub const TILE_VIOLET: Color = rgb(0x38, 0x2F, 0x66);
pub const TILE_ROSE: Color = rgb(0x50, 0x33, 0x52);
pub const TILE_SLATE: Color = rgb(0x28, 0x33, 0x4E);
pub const TILES: [Color; 5] = [TILE_TEAL, TILE_BLUE, TILE_VIOLET, TILE_ROSE, TILE_SLATE];
/// Placeholder text in a field.
pub const FAINT_TEXT: Color = rgb(0x7F, 0x8C, 0xA0);
/// The glass edge at a given strength.
pub const fn ice_edge(a: f32) -> Color {
    ice(a)
}
const fn ice(a: f32) -> Color {
    Color { r: 0xAD as f32 / 255.0, g: 0xCD as f32 / 255.0, b: 0xFC as f32 / 255.0, a }
}
/// The hairline edge on windows, pop-ups and controls.
pub const EDGE: Color = ice(0.18);
/// Lines between rows, quiet hover fills.
pub const FAINT: Color = ice(0.09);
/// Outlines of inputs and quiet buttons.
pub const DIVIDER: Color = ice(0.24);

// Northlight type: Sora for everything you read, Michroma (wide caps) for the
// small labels; the wordmark stays Space Grotesk. The apps carry both inside.
pub const BODY: Font = Font::with_name("Sora");
pub const BOLD: Font = Font { family: Family::Name("Sora"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Headings: Sora, regular (Open: bigger and lighter, not bolder).
pub const DISPLAY: Font = Font::with_name("Sora");
/// Large light numbers (a clock, a percentage).
pub const LIGHT: Font = Font { family: Family::Name("Sora"), weight: Weight::Light, ..Font::DEFAULT };
/// Small signs Sora lacks (● ○ ✓ −): Inter, which the apps carry inside.
pub const SYMBOL: Font = Font::with_name("Inter");
pub const SYMBOL_BOLD: Font = Font { family: Family::Name("Inter"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Kickers ("THIS COMPUTER"): Michroma, small wide caps.
pub const KICKER: Font = Font::with_name("Michroma");
/// The wordmark: Space Grotesk, medium for "Discovery" and light for "OS".
pub const WORD: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Medium, ..Font::DEFAULT };
pub const WORD_LIGHT: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Light, ..Font::DEFAULT };
pub const WORDMARK: Color = rgb(0xE6, 0xEC, 0xF8);

pub const R_S: f32 = 12.0;
pub const R_M: f32 = 16.0;

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

/// A breath of light on the glass, for Open's barely-there groups: a lighter
/// blue at a low strength (`hot` a little more, for hover). Not white:
/// the GPU renderer blends in linear light, where even a few percent of white
/// reads as grey.
pub fn breath(hot: bool) -> Color {
    alpha(rgb(0x2A, 0x36, 0x55), if hot { 0.75 } else { 0.40 })
}

/// The faint track a bar or slider runs in.
pub const TRACK: Color = rgb(0x22, 0x2B, 0x45);

/// A kicker: one short label in Michroma's wide caps above a title ("THIS
/// COMPUTER"). Teal for the screen's own label, muted for a section. Never a
/// sentence.
pub fn kicker<'a>(label: &str, aqua: bool) -> text::Text<'a> {
    text(label.to_uppercase()).font(KICKER).size(10.0).color(if aqua { AQUA } else { MUTED })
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

/// The blue window glass, softly lit from the top left (152 degrees
/// in CSS).
pub fn glass(o: f32) -> Background {
    Background::Gradient(Gradient::Linear(
        gradient::Linear::new(Radians(2.65))
            .add_stop(0.0, alpha(rgb(0x20, 0x2B, 0x42), o))
            .add_stop(0.24, alpha(rgb(0x1B, 0x24, 0x3B), o))
            .add_stop(0.52, alpha(rgb(0x13, 0x1A, 0x2E), o))
            .add_stop(1.0, alpha(rgb(0x0E, 0x14, 0x27), o)),
    ))
}

/// Frost: the window glass, a little see-through. iced has no backdrop blur,
/// so this is used only over the night-sky art and the desktop.
pub fn frost() -> Background {
    glass(0.82)
}

/// The thick aurora: teal into blue into violet, left to right.
pub fn aurora_fill() -> Background {
    Background::Gradient(Gradient::Linear(
        gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2)).add_stop(0.0, AURORA_TEAL).add_stop(0.55, PERI).add_stop(1.0, VIOLET),
    ))
}

/// A lit teal fill (a pressed or chosen control): light at the top.
pub fn aqua_fill(o: f32) -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(std::f32::consts::PI)).add_stop(0.0, alpha(AQUA_TOP, o)).add_stop(1.0, alpha(AQUA, o))))
}

/// Progress fill: the thick aurora.
pub fn progress_fill() -> Background {
    aurora_fill()
}

/// The soft teal glow around something that is on: `a` strong, reaching
/// `blur` out. Keep it close and faint: the GPU renderer blends in linear
/// light, so a wide glow reads as a haze rather than light.
pub fn glow(a: f32, blur: f32) -> Shadow {
    Shadow { color: alpha(AQUA, a), offset: Vector::ZERO, blur_radius: blur }
}

pub fn theme() -> Theme {
    Theme::custom(
        "Northlight".to_string(),
        iced::theme::Palette { background: NAVY, text: TEXT, primary: AQUA, success: GREEN, danger: RED },
    )
}

fn border(color: Color, width: f32, radius: f32) -> Border {
    Border { color, width, radius: radius.into() }
}

// ---------------------------------------------------------------- containers

/// The window: blue glass.
pub fn window(_: &Theme) -> container::Style {
    container::Style { background: Some(glass(1.0)), text_color: Some(TEXT), ..Default::default() }
}

/// Open: a group of rows is barely a box, a breath of light and a hairline,
/// so the window's glass carries the screen.
pub fn card(_: &Theme) -> container::Style {
    container::Style { background: Some(breath(false).into()), border: border(FAINT, 1.0, 20.0), ..Default::default() }
}

/// The one card that sums up a screen: the window glass, lit from the top
/// left, with a hairline edge and a soft shadow.
pub fn hero_card(_: &Theme) -> container::Style {
    container::Style { background: Some(glass(1.0)), border: border(EDGE, 1.0, 24.0), shadow: SHADOW_CARD, ..Default::default() }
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

/// The one main button on a screen: a lit teal ring on the glass, as the
/// switches on the desktop's widget are (Open: no filled buttons).
pub fn primary(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Hovered | button::Status::Pressed => button::Style { background: Some(alpha(AQUA, 0.20).into()), text_color: TEXT, border: border(AQUA, 1.5, 999.0), shadow: glow(0.22, 10.0) },
        button::Status::Disabled => pill(Color::TRANSPARENT, alpha(TEXT, 0.45), alpha(AQUA, 0.30)),
        button::Status::Active => button::Style { background: Some(alpha(AQUA, 0.10).into()), text_color: TEXT, border: border(AQUA, 1.5, 999.0), shadow: glow(0.12, 8.0) },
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

pub fn plain(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Hovered | button::Status::Pressed => pill(FAINT, TEXT, DIVIDER),
        button::Status::Disabled => pill(Color::TRANSPARENT, alpha(TEXT, 0.4), FAINT),
        button::Status::Active => pill(Color::TRANSPARENT, TEXT, DIVIDER),
    }
}

pub fn link(_: &Theme, s: button::Status) -> button::Style {
    let fg = if matches!(s, button::Status::Hovered | button::Status::Pressed) { ICE } else { AQUA };
    button::Style { background: None, text_color: fg, border: Border::default(), shadow: Shadow::default() }
}

/// The two large choices on the welcome screen: the main one lit teal.
pub fn choice_main(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style { background: Some(alpha(AQUA, if hot { 0.20 } else { 0.10 }).into()), text_color: TEXT, border: border(AQUA, 1.5, R_M), shadow: if hot { glow(0.22, 10.0) } else { glow(0.12, 8.0) } }
}

pub fn choice(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(breath(hot).into()),
        text_color: TEXT,
        border: border(if hot { ice(0.30) } else { EDGE }, 1.0, R_M),
        shadow: Shadow::default(),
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
                if selected { AQUA } else if hot { ice(0.30) } else { EDGE },
                1.0,
                R_M,
            ),
            shadow: Shadow { color: Color::TRANSPARENT, offset: Vector::ZERO, blur_radius: 0.0 },
        }
    }
}

/// An app that can be ticked.
pub fn pick(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        // Chips: a hairline when not picked, a lit teal ring when picked.
        button::Style {
            background: Some(if selected { alpha(AQUA, 0.12) } else if hot { FAINT } else { Color::TRANSPARENT }.into()),
            text_color: if selected { TEXT } else { TEXT2 },
            border: border(if selected { AQUA } else if hot { ice(0.30) } else { DIVIDER }, 1.0, 999.0),
            shadow: if selected { glow(0.10, 6.0) } else { Shadow::default() },
        }
    }
}

// ---------------------------------------------------------------- inputs

pub fn input(_: &Theme, s: text_input::Status) -> text_input::Style {
    let edge = match s {
        text_input::Status::Focused => AQUA,
        text_input::Status::Hovered => alpha(AQUA, 0.45),
        _ => DIVIDER,
    };
    text_input::Style {
        background: SUNKEN.into(),
        border: border(edge, 1.0, R_S),
        icon: TEXT2,
        placeholder: FAINT_TEXT,
        value: TEXT,
        selection: alpha(AQUA, 0.35),
    }
}

pub fn switch(_: &Theme, s: toggler::Status) -> toggler::Style {
    let on = matches!(s, toggler::Status::Active { is_toggled: true } | toggler::Status::Hovered { is_toggled: true });
    // On: a lit teal track with a bright knob, as the desktop widget's
    // switches; off: a hairline on the glass.
    toggler::Style {
        background: if on { alpha(AQUA, 0.30) } else { Color::TRANSPARENT },
        background_border_width: if on { 1.5 } else { 1.0 },
        background_border_color: if on { AQUA } else { DIVIDER },
        foreground: if on { ICE } else { MUTED },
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
            background: alpha(AQUA, 0.15),
            background_border_width: 1.5,
            background_border_color: alpha(AQUA, 0.45),
            foreground: alpha(ICE, 0.7),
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
    // Rounded squares (never circles): a hairline when empty, a lit teal
    // outline with a teal tick when ticked.
    checkbox::Style {
        background: if on { alpha(AQUA, 0.12) } else { Color::TRANSPARENT }.into(),
        icon_color: AQUA,
        border: border(if on { AQUA } else { ice(0.55) }, 1.5, 5.5),
        text_color: Some(TEXT),
    }
}


/// Progress: the thick aurora on a faint track. Give it a height of 5 to 7.
pub fn meter(_: &Theme) -> progress_bar::Style {
    progress_bar::Style { background: TRACK.into(), bar: progress_fill(), border: border(Color::TRANSPARENT, 0.0, 999.0) }
}

/// Sliders: the thick aurora up to a bright knob with a violet halo.
pub fn slide(_: &Theme, s: slider::Status) -> slider::Style {
    let hot = matches!(s, slider::Status::Hovered | slider::Status::Dragged);
    slider::Style {
        rail: slider::Rail {
            backgrounds: (aurora_fill(), TRACK.into()),
            width: 6.0,
            border: border(Color::TRANSPARENT, 0.0, 3.0),
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: if hot { 10.0 } else { 9.0 } },
            background: rgb(0xF4, 0xF1, 0xFF).into(),
            border_width: 3.0,
            border_color: alpha(VIOLET, 0.40),
        },
    }
}

pub fn select(_: &Theme, s: pick_list::Status) -> pick_list::Style {
    let edge = match s {
        pick_list::Status::Opened => AQUA,
        pick_list::Status::Hovered => alpha(AQUA, 0.45),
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
            border: border(if selected { alpha(AQUA, 0.7) } else if hot { ice(0.30) } else { EDGE }, 1.0, 12.0),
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
        border: border(if highlight { AQUA } else { EDGE }, 1.0, 9.0),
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
            background: Some(if on { Background::Color(alpha(RAISED, 0.9)) } else if hot { Background::Color(alpha(LIFT, 0.85)) } else { frost() }),
            text_color: if on { TEXT } else { TEXT2 },
            border: border(if on { ice(0.45) } else { EDGE }, 1.0, 999.0),
            shadow: Shadow { color: Color::TRANSPARENT, offset: Vector::ZERO, blur_radius: 0.0 },
        }
    }
}

/// A box for the detailed log.
pub fn log_box(_: &Theme) -> container::Style {
    container::Style { background: Some(SUNKEN.into()), border: border(EDGE, 1.0, R_S), text_color: Some(TEXT2), ..Default::default() }
}
