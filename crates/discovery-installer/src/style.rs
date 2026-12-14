//! The Frostline look (5.96, finished in 5.99): colours, fonts and widget
//! styles for every DiscoveryOS window. New screens use only what is here,
//! never colours of their own (see docs/DESIGN.md).

use iced::font::{Family, Weight};
use iced::overlay::menu;
use iced::widget::{button, checkbox, container, pick_list, progress_bar, scrollable, text, text_input, toggler};
use iced::{gradient, Background, Border, Color, Font, Gradient, Radians, Shadow, Theme, Vector};

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

// Frostline (5.96): dark slate, soft lit ice edges, frost only where it earns
// its place. Names kept from the Noctilucent look so every screen follows.
/// The darkest navy: text on aqua, and the page behind everything.
pub const VOID: Color = rgb(0x0F, 0x16, 0x26);
/// Window body (fl-bg-window).
pub const NAVY: Color = rgb(0x15, 0x1F, 0x32);
/// Inputs, wells and unpicked chips (fl-surface-sunken).
pub const SUNKEN: Color = rgb(0x17, 0x21, 0x36);
/// Solid cards and list groups (fl-surface-solid).
pub const CARD: Color = rgb(0x1F, 0x2B, 0x42);
/// Title bars, headers, dialogs, hover (fl-surface-raised).
pub const LIFT: Color = rgb(0x21, 0x2D, 0x44);
/// The side bar (fl-surface-sidebar).
pub const SIDEBAR: Color = rgb(0x1E, 0x25, 0x3B);
/// A selected row or the current page (fl-surface-selected).
pub const RAISED: Color = rgb(0x37, 0x48, 0x5C);
/// The warm tint for frost and hero cards (fl-surface-plum).
pub const PLUM: Color = rgb(0x30, 0x2D, 0x4E);
/// Plum-tinted navy under frosted things (fl-glass-fill).
pub const GLASS: Color = Color { r: 34.0 / 255.0, g: 40.0 / 255.0, b: 72.0 / 255.0, a: 0.56 };
pub const TEXT: Color = rgb(0xF0, 0xF4, 0xFA);
pub const TEXT2: Color = rgb(0xCA, 0xD4, 0xE5);
pub const MUTED: Color = rgb(0xA9, 0xB5, 0xC8);
pub const AQUA: Color = rgb(0xA8, 0xE4, 0xF2);
/// The top of the aqua button's gradient.
pub const AQUA_TOP: Color = rgb(0xC9, 0xF0, 0xF8);
pub const ICE: Color = rgb(0xD3, 0xEF, 0xF7);
pub const TEAL: Color = rgb(0x86, 0xDC, 0xCB);
pub const PERI: Color = rgb(0xBF, 0xD2, 0xFF);
pub const VIOLET: Color = rgb(0xB3, 0xA4, 0xE8);
pub const ROSE: Color = rgb(0xEF, 0xA8, 0xC8);
/// The rare notice colour.
pub const AMBER: Color = rgb(0xE9, 0xD2, 0x9C);
/// Alerts and danger: Frostline's rose (no reds).
pub const RED: Color = ROSE;
/// Good and done: Frostline's teal (no greens).
pub const GREEN: Color = TEAL;
/// App and setting tiles: dark tinted squares with an ice glyph and a lit
/// edge, as on the dock (Frostline's teal, blue, violet, rose and slate).
pub const TILE_TEAL: Color = rgb(0x2F, 0x5A, 0x5D);
pub const TILE_BLUE: Color = rgb(0x33, 0x50, 0x7E);
pub const TILE_VIOLET: Color = rgb(0x4A, 0x47, 0x77);
pub const TILE_ROSE: Color = rgb(0x6A, 0x45, 0x62);
pub const TILE_SLATE: Color = rgb(0x3A, 0x46, 0x60);
pub const TILES: [Color; 5] = [TILE_TEAL, TILE_BLUE, TILE_VIOLET, TILE_ROSE, TILE_SLATE];
/// Placeholder text in a field.
pub const FAINT_TEXT: Color = rgb(0x7F, 0x8B, 0xA0);
/// Ice at a given strength, for edges.
pub const fn ice_edge(a: f32) -> Color {
    ice(a)
}
const fn ice(a: f32) -> Color {
    Color { r: 0xD3 as f32 / 255.0, g: 0xEF as f32 / 255.0, b: 0xF7 as f32 / 255.0, a }
}
/// The 1px lit ice edge on every card, window and control (fl-edge-ice).
pub const EDGE: Color = ice(0.16);
/// Dividers inside a card, quiet hover fills (fl-edge-ice-soft).
pub const FAINT: Color = ice(0.10);
/// Outlines of inputs and quiet buttons.
pub const DIVIDER: Color = ice(0.22);

// Frostline type: Noto Sans (the desktop's own font from 5.96); the
// wordmark stays Space Grotesk.
pub const BODY: Font = Font::with_name("Noto Sans");
pub const BOLD: Font = Font { family: Family::Name("Noto Sans"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Headings: semibold Noto Sans.
pub const DISPLAY: Font = Font { family: Family::Name("Noto Sans"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Small signs Noto Sans lacks (● ○ ✓ −): Inter, which the apps carry inside.
pub const SYMBOL: Font = Font::with_name("Inter");
pub const SYMBOL_BOLD: Font = Font { family: Family::Name("Inter"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Kickers ("THIS COMPUTER"): Noto Sans Mono, small caps-style labels.
pub const KICKER: Font = Font { family: Family::Name("Noto Sans Mono"), weight: Weight::Medium, ..Font::DEFAULT };
/// The wordmark: Space Grotesk, medium for "Discovery" and light for "OS".
pub const WORD: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Medium, ..Font::DEFAULT };
pub const WORD_LIGHT: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Light, ..Font::DEFAULT };
pub const WORDMARK: Color = rgb(0xE6, 0xEC, 0xF8);

pub const R_S: f32 = 12.0;
pub const R_M: f32 = 16.0;

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

/// A Frostline kicker: one short label in small mono caps above a card's
/// title ("THIS COMPUTER"). Aqua for the card's own label, muted for a
/// section. Never a sentence.
pub fn kicker<'a>(label: &str, aqua: bool) -> text::Text<'a> {
    text(label.to_uppercase()).font(KICKER).size(11.5).color(if aqua { AQUA } else { MUTED })
}

/// A dark tinted tile with a lit edge and an ice glyph or initials inside.
pub fn app_tile(color: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(color.into()),
        border: border(ice(0.22), 1.0, radius),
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

/// Card shadow: navy, never black (fl-shadow-card).
pub const SHADOW_CARD: Shadow = Shadow { color: Color { r: 5.0 / 255.0, g: 9.0 / 255.0, b: 20.0 / 255.0, a: 0.30 }, offset: Vector { x: 0.0, y: 12.0 }, blur_radius: 28.0 };
/// Floating controls and pop-ups (fl-shadow-float).
pub const SHADOW_FLOAT: Shadow = Shadow { color: Color { r: 5.0 / 255.0, g: 9.0 / 255.0, b: 20.0 / 255.0, a: 0.45 }, offset: Vector { x: 0.0, y: 16.0 }, blur_radius: 40.0 };

/// Frost: the white sheen over the plum-tinted navy. iced has no backdrop
/// blur, so this is used only over the night-sky art and the desktop.
pub fn frost() -> Background {
    Background::Gradient(Gradient::Linear(
        gradient::Linear::new(Radians(2.79))
            .add_stop(0.0, Color { r: 0.24, g: 0.28, b: 0.40, a: 0.66 })
            .add_stop(0.44, Color { r: 0.15, g: 0.17, b: 0.30, a: 0.60 })
            .add_stop(1.0, GLASS),
    ))
}

/// The aqua button's fill: ice-bright at the top, aqua below.
pub fn aqua_fill(o: f32) -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(std::f32::consts::PI)).add_stop(0.0, alpha(AQUA_TOP, o)).add_stop(1.0, alpha(AQUA, o))))
}

/// Progress fill: teal to aqua.
pub fn progress_fill() -> Background {
    Background::Gradient(Gradient::Linear(gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2)).add_stop(0.0, TEAL).add_stop(1.0, AQUA)))
}

pub fn theme() -> Theme {
    Theme::custom(
        "Frostline".to_string(),
        iced::theme::Palette { background: NAVY, text: TEXT, primary: AQUA, success: GREEN, danger: RED },
    )
}

fn border(color: Color, width: f32, radius: f32) -> Border {
    Border { color, width, radius: radius.into() }
}

// ---------------------------------------------------------------- containers

pub fn window(_: &Theme) -> container::Style {
    container::Style { background: Some(NAVY.into()), text_color: Some(TEXT), ..Default::default() }
}

pub fn card(_: &Theme) -> container::Style {
    container::Style { background: Some(CARD.into()), border: border(EDGE, 1.0, R_M), shadow: SHADOW_CARD, ..Default::default() }
}

/// The one frosted card that sums up a screen (Frostline's hero): the white
/// sheen over plum-tinted navy, a lit edge and the card shadow.
pub fn hero_card(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(
            gradient::Linear::new(Radians(2.79))
                .add_stop(0.0, rgb(0x2E, 0x36, 0x55))
                .add_stop(0.44, rgb(0x26, 0x2B, 0x4A))
                .add_stop(1.0, PLUM),
        ))),
        border: border(EDGE, 1.0, 20.0),
        shadow: SHADOW_CARD,
        ..Default::default()
    }
}

pub fn inset(_: &Theme) -> container::Style {
    container::Style { background: Some(SUNKEN.into()), border: border(FAINT, 1.0, R_S), ..Default::default() }
}

pub fn note(_: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(AQUA, 0.08).into()),
        border: border(alpha(AQUA, 0.22), 1.0, R_S),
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

/// The one aqua button on a screen: an ice-to-aqua pill with a soft glow.
pub fn primary(_: &Theme, s: button::Status) -> button::Style {
    let glow = |a| Shadow { color: alpha(AQUA, a), offset: Vector::new(0.0, 4.0), blur_radius: 16.0 };
    match s {
        button::Status::Hovered | button::Status::Pressed => {
            button::Style { background: Some(ICE.into()), text_color: VOID, border: border(ICE, 1.0, 999.0), shadow: glow(0.30) }
        }
        button::Status::Disabled => pill(alpha(AQUA, 0.35), alpha(VOID, 0.8), Color::TRANSPARENT),
        button::Status::Active => button::Style { background: Some(aqua_fill(1.0)), text_color: VOID, border: border(AQUA_TOP, 1.0, 999.0), shadow: glow(0.22) },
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

/// The two large choices on the welcome screen.
pub fn choice_main(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    let glow = Shadow { color: alpha(AQUA, if hot { 0.30 } else { 0.20 }), offset: Vector::new(0.0, 6.0), blur_radius: 22.0 };
    button::Style { background: Some(if hot { ICE.into() } else { aqua_fill(1.0) }), text_color: VOID, border: border(AQUA_TOP, 1.0, R_M), shadow: glow }
}

pub fn choice(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if hot { LIFT } else { CARD }.into()),
        text_color: TEXT,
        border: border(if hot { ice(0.30) } else { EDGE }, 1.0, R_M),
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
        // Frostline chips: sunken when not picked, aqua when picked.
        button::Style {
            background: Some(if selected { AQUA } else if hot { LIFT } else { SUNKEN }.into()),
            text_color: if selected { VOID } else { TEXT2 },
            border: border(if selected { AQUA } else if hot { ice(0.30) } else { EDGE }, 1.0, 999.0),
            shadow: Shadow::default(),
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
    toggler::Style {
        background: if on { AQUA } else { SUNKEN },
        background_border_width: 1.0,
        background_border_color: if on { AQUA } else { DIVIDER },
        foreground: if on { VOID } else { MUTED },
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
            background: alpha(AQUA, 0.45),
            background_border_width: 1.0,
            background_border_color: alpha(AQUA, 0.45),
            foreground: VOID,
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
    // Frostline: solid, a 1.5px ice outline, rounded a third of the way
    // (radius 7 at the guide's 22px; the apps draw them 16-18px, so 6 keeps
    // them square rather than round); ticked shows an ice tick.
    checkbox::Style {
        background: if on { RAISED } else { SUNKEN }.into(),
        icon_color: ICE,
        border: border(if on { ICE } else { ice(0.55) }, 1.5, 5.5),
        text_color: Some(TEXT),
    }
}


pub fn meter(_: &Theme) -> progress_bar::Style {
    progress_bar::Style { background: ice(0.14).into(), bar: progress_fill(), border: border(Color::TRANSPARENT, 0.0, 999.0) }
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
        // Floating over the sky: frosted (Frostline's floating controls).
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
