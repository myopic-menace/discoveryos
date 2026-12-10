//! The Noctilucent look: colours, fonts and widget styles.

use iced::font::{Family, Weight};
use iced::overlay::menu;
use iced::widget::{button, checkbox, container, pick_list, progress_bar, text_input, toggler};
use iced::{gradient, Background, Border, Color, Font, Gradient, Radians, Shadow, Theme, Vector};

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

pub const VOID: Color = rgb(0x0F, 0x16, 0x26);
pub const NAVY: Color = rgb(0x17, 0x21, 0x36);
pub const CARD: Color = rgb(0x26, 0x2E, 0x45);
pub const RAISED: Color = rgb(0x36, 0x45, 0x64);
pub const DIVIDER: Color = rgb(0x43, 0x54, 0x6B);
pub const TEXT: Color = rgb(0xF0, 0xF4, 0xFA);
pub const TEXT2: Color = rgb(0xCA, 0xD4, 0xE5);
pub const MUTED: Color = rgb(0xA9, 0xB5, 0xCA);
pub const AQUA: Color = rgb(0xA8, 0xE4, 0xF2);
pub const ICE: Color = rgb(0xD3, 0xEF, 0xF7);
pub const TEAL: Color = rgb(0x86, 0xDC, 0xCB);
pub const PERI: Color = rgb(0xBF, 0xD2, 0xFF);
pub const VIOLET: Color = rgb(0xB3, 0xA4, 0xE8);
pub const ROSE: Color = rgb(0xEF, 0xA8, 0xC8);
pub const AMBER: Color = rgb(0xF2, 0xD3, 0xA0);
pub const RED: Color = rgb(0xFF, 0xA0, 0x9A);
pub const GREEN: Color = rgb(0x5E, 0xDB, 0x8C);
pub const EDGE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.12 };
pub const FAINT: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 };

pub const BODY: Font = Font::with_name("Inter");
pub const BOLD: Font = Font { family: Family::Name("Inter"), weight: Weight::Semibold, ..Font::DEFAULT };
/// Headings.
pub const DISPLAY: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Medium, ..Font::DEFAULT };
/// The wordmark: Space Grotesk, medium for "Discovery" and light for "OS".
pub const WORD: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Medium, ..Font::DEFAULT };
pub const WORD_LIGHT: Font = Font { family: Family::Name("Space Grotesk"), weight: Weight::Light, ..Font::DEFAULT };
pub const WORDMARK: Color = rgb(0xE6, 0xEC, 0xF8);

pub const R_S: f32 = 8.0;
pub const R_M: f32 = 16.0;

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

pub fn theme() -> Theme {
    Theme::custom(
        "Noctilucent".to_string(),
        iced::theme::Palette { background: NAVY, text: TEXT, primary: AQUA, success: GREEN, danger: RED },
    )
}

fn border(color: Color, width: f32, radius: f32) -> Border {
    Border { color, width, radius: radius.into() }
}

pub fn aurora() -> Background {
    Background::Gradient(Gradient::Linear(
        gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2))
            .add_stop(0.0, TEAL)
            .add_stop(0.25, AQUA)
            .add_stop(0.5, PERI)
            .add_stop(0.75, VIOLET)
            .add_stop(1.0, ROSE),
    ))
}

// ---------------------------------------------------------------- containers

pub fn window(_: &Theme) -> container::Style {
    container::Style { background: Some(NAVY.into()), text_color: Some(TEXT), ..Default::default() }
}

pub fn card(_: &Theme) -> container::Style {
    container::Style { background: Some(CARD.into()), border: border(EDGE, 1.0, R_M), ..Default::default() }
}

pub fn inset(_: &Theme) -> container::Style {
    container::Style { background: Some(VOID.into()), border: border(FAINT, 1.0, R_S), ..Default::default() }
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

pub fn primary(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Hovered | button::Status::Pressed => pill(ICE, VOID, ICE),
        button::Status::Disabled => pill(alpha(AQUA, 0.35), alpha(VOID, 0.8), Color::TRANSPARENT),
        button::Status::Active => pill(AQUA, VOID, AQUA),
    }
}

pub fn danger(_: &Theme, s: button::Status) -> button::Style {
    let dark = Color::from_rgb8(0x2A, 0x10, 0x16);
    match s {
        button::Status::Hovered | button::Status::Pressed => pill(Color::from_rgb8(0xFF, 0xB7, 0xB2), dark, RED),
        button::Status::Disabled => pill(alpha(RED, 0.35), alpha(dark, 0.8), Color::TRANSPARENT),
        button::Status::Active => pill(RED, dark, RED),
    }
}

pub fn plain(_: &Theme, s: button::Status) -> button::Style {
    match s {
        button::Status::Hovered | button::Status::Pressed => pill(FAINT, TEXT, DIVIDER),
        button::Status::Disabled => pill(Color::TRANSPARENT, alpha(TEXT, 0.4), alpha(DIVIDER, 0.5)),
        button::Status::Active => pill(Color::TRANSPARENT, TEXT, DIVIDER),
    }
}

pub fn link(_: &Theme, s: button::Status) -> button::Style {
    let fg = if matches!(s, button::Status::Hovered | button::Status::Pressed) { ICE } else { AQUA };
    button::Style { background: None, text_color: fg, border: Border::default(), shadow: Shadow::default() }
}

/// The two large choices on the welcome screen.
pub fn choice_main(_: &Theme, s: button::Status) -> button::Style {
    let bg = if matches!(s, button::Status::Hovered | button::Status::Pressed) { ICE } else { AQUA };
    button::Style { background: Some(bg.into()), text_color: VOID, border: border(bg, 1.0, R_M), shadow: Shadow::default() }
}

pub fn choice(_: &Theme, s: button::Status) -> button::Style {
    let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if hot { RAISED } else { CARD }.into()),
        text_color: TEXT,
        border: border(if hot { alpha(AQUA, 0.45) } else { EDGE }, 1.0, R_M),
        shadow: Shadow::default(),
    }
}

/// A selectable row (a drive). `selected` gives it the accent outline.
pub fn row_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        let disabled = matches!(s, button::Status::Disabled);
        button::Style {
            background: Some(if selected { RAISED } else { CARD }.into()),
            text_color: if disabled { alpha(TEXT, 0.5) } else { TEXT },
            border: border(
                if selected { AQUA } else if hot { alpha(AQUA, 0.45) } else { EDGE },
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
        button::Style {
            background: Some(if selected { RAISED } else { VOID }.into()),
            text_color: if selected { TEXT } else { TEXT2 },
            border: border(if selected { AQUA } else if hot { alpha(AQUA, 0.45) } else { DIVIDER }, 1.0, 999.0),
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
        background: VOID.into(),
        border: border(edge, 1.0, R_S),
        icon: TEXT2,
        placeholder: Color::from_rgb8(0x7C, 0x8A, 0xA3),
        value: TEXT,
        selection: alpha(AQUA, 0.35),
    }
}

pub fn switch(_: &Theme, s: toggler::Status) -> toggler::Style {
    let on = matches!(s, toggler::Status::Active { is_toggled: true } | toggler::Status::Hovered { is_toggled: true });
    toggler::Style {
        background: if on { AQUA } else { VOID },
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
    checkbox::Style {
        background: if on { AQUA } else { VOID }.into(),
        icon_color: VOID,
        border: border(if on { AQUA } else { MUTED }, 1.5, 5.0),
        text_color: Some(TEXT),
    }
}


pub fn meter(_: &Theme) -> progress_bar::Style {
    progress_bar::Style { background: VOID.into(), bar: aurora(), border: border(DIVIDER, 1.0, 999.0) }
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
        background: VOID.into(),
        border: border(edge, 1.0, R_S),
    }
}

pub fn dropdown(_: &Theme) -> menu::Style {
    menu::Style {
        background: CARD.into(),
        border: border(DIVIDER, 1.0, R_S),
        text_color: TEXT,
        selected_text_color: VOID,
        selected_background: AQUA.into(),
    }
}

// ---------------------------------------------------------------- app picker

/// An app card. Picked ones get the accent outline.
pub fn app_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let hot = matches!(s, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(if selected { RAISED } else { VOID }.into()),
            text_color: TEXT,
            border: border(if selected { alpha(AQUA, 0.7) } else if hot { alpha(AQUA, 0.45) } else { Color { a: 0.08, ..Color::WHITE } }, 1.0, 12.0),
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
    container::Style { background: Some(VOID.into()), border: border(DIVIDER, 1.0, 999.0), ..Default::default() }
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
            background: Some(if selected { RAISED } else if hot { CARD } else { VOID }.into()),
            text_color: TEXT,
            border: border(if selected { AQUA } else { Color::TRANSPARENT }, 1.0, R_S),
            shadow: Shadow::default(),
        }
    }
}

/// One key in the picture of the keyboard's top row.
pub fn keycap(highlight: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(VOID.into()),
        border: border(if highlight { AQUA } else { Color { a: 0.14, ..Color::WHITE } }, 1.0, 9.0),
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
        button::Style {
            background: Some(if on { alpha(AQUA, 0.18) } else if hot { alpha(TEXT, 0.10) } else { alpha(VOID, 0.55) }.into()),
            text_color: if on { AQUA } else { TEXT2 },
            border: border(if on { alpha(AQUA, 0.6) } else { EDGE }, 1.0, 999.0),
            shadow: Shadow { color: Color::TRANSPARENT, offset: Vector::ZERO, blur_radius: 0.0 },
        }
    }
}

/// A box for the detailed log.
pub fn log_box(_: &Theme) -> container::Style {
    container::Style { background: Some(VOID.into()), border: border(EDGE, 1.0, R_S), text_color: Some(TEXT2), ..Default::default() }
}
