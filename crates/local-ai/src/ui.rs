//! The parts both of Local AI's windows are made of, all of them COSMIC's
//! own: words in the theme's colours, buttons, rows in a card and menus.
//! Words follow the Text size picked in Settings; nothing else is scaled.

use cosmic::iced::widget::text::{LineHeight, Wrapping};
use cosmic::iced::{Alignment, Color, Length, Padding};
use cosmic::theme;
use cosmic::widget::text_editor::{self, text_editor};
use cosmic::widget::{self, button, column, icon, list, row, settings, text_input, tooltip};
use cosmic::Theme;
use std::sync::atomic::{AtomicU32, Ordering};

pub type El<'a, M> = cosmic::Element<'a, M>;
pub type Words<'a> = widget::Text<'a, Theme, cosmic::Renderer>;

/// The Text size of Settings, in tenths.
#[cfg(not(test))]
static TENTHS: AtomicU32 = AtomicU32::new(10);
#[cfg(not(test))]
fn tenths() -> &'static AtomicU32 {
    &TENTHS
}
/// Each test has its own, so that one in large words doesn't change the others.
#[cfg(test)]
fn tenths() -> &'static AtomicU32 {
    thread_local!(static TENTHS: &'static AtomicU32 = Box::leak(Box::new(AtomicU32::new(10))));
    TENTHS.with(|t| *t)
}

pub fn set_text_size(scale: f32) {
    tenths().store((scale * 10.0).round().clamp(5.0, 30.0) as u32, Ordering::Relaxed);
}
/// A size of words, at the Text size picked.
pub fn px(size: f32) -> f32 {
    size * tenths().load(Ordering::Relaxed) as f32 / 10.0
}
/// A width that words need: more with larger ones, never less than this.
pub fn room(width: f32) -> f32 {
    px(width).max(width)
}

/// What a line of text or an icon says by its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Warn,
    Bad,
    Accent,
}

impl Tone {
    pub fn color(self, t: &Theme) -> Option<Color> {
        let c = t.cosmic();
        match self {
            Tone::Plain => None,
            Tone::Good => Some(c.success_text_color().into()),
            Tone::Warn => Some(c.warning_text_color().into()),
            Tone::Bad => Some(c.destructive_text_color().into()),
            Tone::Accent => Some(c.accent_text_color().into()),
        }
    }

    fn class(self) -> theme::Text {
        fn style(t: &Theme, tone: Tone) -> cosmic::iced::widget::text::Style {
            cosmic::iced::widget::text::Style { color: tone.color(t), ..Default::default() }
        }
        theme::Text::Custom(match self {
            Tone::Plain => |t| style(t, Tone::Plain),
            Tone::Good => |t| style(t, Tone::Good),
            Tone::Warn => |t| style(t, Tone::Warn),
            Tone::Bad => |t| style(t, Tone::Bad),
            Tone::Accent => |t| style(t, Tone::Accent),
        })
    }
}

/// Words in a colour that means something.
pub trait Toned {
    fn tone(self, t: Tone) -> Self;
}

impl Toned for Words<'_> {
    fn tone(self, t: Tone) -> Self {
        self.class(t.class())
    }
}

fn sized<'a>(s: impl Into<String>, size: f32, line: f32) -> Words<'a> {
    widget::text(s.into()).size(px(size)).line_height(LineHeight::Absolute(px(line).into())).wrapping(Wrapping::WordOrGlyph)
}

pub fn body<'a>(s: impl Into<String>) -> Words<'a> {
    sized(s, 14.0, 20.0)
}
/// Words to be read rather than looked at, as big as an answer's.
pub fn reading<'a>(s: impl Into<String>) -> Words<'a> {
    sized(s, 15.0, 22.0)
}
/// The smaller words under a title.
pub fn small<'a>(s: impl Into<String>) -> Words<'a> {
    sized(s, 12.0, 17.0)
}
pub fn bold<'a>(s: impl Into<String>) -> Words<'a> {
    body(s).font(cosmic::font::semibold())
}
pub fn title<'a>(s: impl Into<String>) -> Words<'a> {
    sized(s, 24.0, 36.0).font(cosmic::font::bold())
}

/// Cut off with an ellipsis rather than going on to a second line.
pub fn one_line(w: Words<'_>) -> Words<'_> {
    w.wrapping(Wrapping::None).ellipsize(cosmic::iced::widget::text::Ellipsize::End(cosmic::iced::advanced::text::EllipsizeHeightLimit::Lines(1)))
}

fn fit<'a, M: Clone + 'static>(b: button::TextButton<'a, M>, m: Option<M>) -> button::TextButton<'a, M> {
    b.on_press_maybe(m).font_size(px(14.0) as u16).line_height(px(20.0) as u16).height(Length::Fixed(px(32.0).max(32.0)))
}

/// The one button a page or card is there for.
pub fn go<'a, M: Clone + 'static>(label: impl Into<String>, m: Option<M>) -> El<'a, M> {
    fit(button::suggested(label.into()), m).into()
}
pub fn btn<'a, M: Clone + 'static>(label: impl Into<String>, m: Option<M>) -> El<'a, M> {
    fit(button::standard(label.into()), m).into()
}
/// A quiet button, for what is rarely wanted.
pub fn quiet<'a, M: Clone + 'static>(label: impl Into<String>, m: Option<M>) -> El<'a, M> {
    fit(button::text(label.into()), m).into()
}
pub fn danger<'a, M: Clone + 'static>(label: impl Into<String>, m: Option<M>) -> El<'a, M> {
    fit(button::destructive(label.into()), m).into()
}

/// A symbol and words that lead somewhere or open something, in line with
/// what stands above and below them.
pub fn link<'a, M: Clone + 'static>(name: &'static str, label: impl Into<String>, m: M) -> El<'a, M> {
    let r = row::with_capacity(2).spacing(6).align_y(Alignment::Center).push(symbol(name, 16, Tone::Accent)).push(body(label).tone(Tone::Accent));
    button::custom(r).class(plain()).padding([6, 0]).on_press(m).into()
}

/// The same with only words.
pub fn flush<'a, M: Clone + 'static>(label: impl Into<String>, m: M) -> El<'a, M> {
    button::custom(body(label).tone(Tone::Accent)).class(plain()).padding([6, 0]).on_press(m).into()
}

fn handle(name: &'static str) -> icon::Handle {
    icon::from_name(name).size(16).symbolic(true).handle()
}

/// A button with a symbol in front of its words, lit while `on`.
pub fn with_icon<'a, M: Clone + 'static>(name: &'static str, label: impl Into<String>, on: bool, m: Option<M>) -> El<'a, M> {
    let label = label.into();
    let b = if on { button::suggested(label) } else { button::text(label) };
    fit(b.leading_icon(handle(name)), m).into()
}

/// One of a few choices, or one of several that can be on together.
pub fn pick<'a, M: Clone + 'static>(label: impl Into<String>, on: bool, m: Option<M>) -> El<'a, M> {
    let label = label.into();
    fit(if on { button::suggested(label) } else { button::standard(label) }, m).into()
}

/// A button that is only a symbol, with its name for the pointer and for
/// screen readers.
pub fn icon_btn<'a, M: Clone + 'static>(name: &'static str, what: &'static str, on: bool, m: Option<M>) -> El<'a, M> {
    icon_of(handle(name), what, on, m)
}

/// The same with a drawing of our own. COSMIC draws a chosen one like any
/// other, so this lights it up: what is on can be seen.
pub fn icon_of<'a, M: Clone + 'static>(icon: icon::Handle, what: &'static str, on: bool, m: Option<M>) -> El<'a, M> {
    fn lit(focused: bool, t: &Theme) -> button::Style {
        let c = t.cosmic();
        let accent = Color::from(c.accent_text_color());
        let mut s = button::Style::new();
        s.border_radius = c.corner_radii.radius_xl.into();
        s.background = Some(accent.scale_alpha(0.18).into());
        (s.icon_color, s.text_color) = (Some(accent), Some(accent));
        if focused {
            (s.outline_width, s.outline_color) = (2.0, c.accent.base.into());
        }
        s
    }
    let mut b = button::icon(icon).selected(on).name(what).on_press_maybe(m);
    if on {
        b = b.class(theme::Button::Custom { active: Box::new(lit), disabled: Box::new(|t| lit(false, t)), hovered: Box::new(lit), pressed: Box::new(lit) });
    }
    tooltip(b, small(what), tooltip::Position::Top).into()
}

pub fn symbol<'a, M: 'static>(name: &'static str, size: u16, tone: Tone) -> El<'a, M> {
    let i = icon::from_name(name).size(size).symbolic(true).icon();
    match tone {
        Tone::Plain => i.into(),
        _ => i.class(theme::Svg::custom(move |t: &Theme| widget::svg::Style { color: tone.color(t) })).into(),
    }
}

/// A coloured dot: a project's, or how something stands.
pub fn dot<'a, M: 'static>(size: f32, color: impl Fn(&Theme) -> Color + 'a) -> El<'a, M> {
    widget::container(widget::Space::new().width(size).height(size))
        .class(theme::Container::custom(move |t| widget::container::Style { background: Some(color(t).into()), border: cosmic::iced::border::rounded(size / 2.0), ..Default::default() }))
        .into()
}

/// A ring: something on a list that is still to do.
pub fn dot_open<'a, M: 'static>(size: f32) -> El<'a, M> {
    widget::container(widget::Space::new().width(size).height(size))
        .class(theme::Container::custom(move |t| widget::container::Style {
            border: cosmic::iced::Border { color: Color::from(t.cosmic().on_bg_color()).scale_alpha(0.6), width: 1.5, radius: 3.0.into() },
            ..Default::default()
        }))
        .into()
}

/// A symbol and words on one line.
pub fn said<'a, M: 'static>(name: &'static str, tone: Tone, words: Words<'a>) -> El<'a, M> {
    row::with_capacity(2).spacing(8).align_y(Alignment::Center).push(symbol(name, 16, tone)).push(words.tone(tone)).into()
}

/// Buttons beside each other, going on to the next line when they don't fit.
pub fn buttons<'a, M: Clone + 'static>(list: Vec<El<'a, M>>) -> El<'a, M> {
    row::with_children(list).spacing(theme::spacing().space_xxs).align_y(Alignment::Center).wrap().into()
}

/// The buttons that end a card, on its right.
pub fn ending<'a, M: Clone + 'static>(list: Vec<El<'a, M>>) -> El<'a, M> {
    let r = row::with_children(list).spacing(theme::spacing().space_xxs).align_y(Alignment::Center).wrap().align_x(Alignment::End);
    widget::container(r).width(Length::Fill).align_x(Alignment::End).into()
}

#[cfg(test)]
const HINT: usize = 30;

/// A one-line box to type in. Its hint has to fit: COSMIC lets a long one go
/// on to a second line, and the box then cuts both in half.
pub fn field<'a, M: Clone + 'static>(hint: impl Into<String>, value: &'a str) -> text_input::TextInput<'a, M> {
    let hint = hint.into();
    #[cfg(test)]
    assert!(hint.chars().count() <= HINT, "too long to fit in a small window: {hint}");
    text_input::text_input(hint, value).size(px(14.0)).width(Length::Fill)
}
/// A box for more than one line, in the same frame as `field`. COSMIC's own
/// has square corners and a frame twice as thick.
pub fn lines<'a, M: Clone + 'static>(text: &'a text_editor::Content) -> text_editor::TextEditor<'a, M> {
    fn look(t: &Theme, s: text_editor::Status) -> text_editor::Style {
        let (c, around) = (t.cosmic(), t.current_container());
        let on = Color::from(around.component.on);
        let edge = if matches!(s, text_editor::Status::Focused { .. }) { c.accent.base } else { around.component.divider };
        text_editor::Style {
            background: Color { a: 0.25, ..around.small_widget.into() }.into(),
            border: cosmic::iced::Border { color: edge.into(), width: 2.0, radius: c.corner_radii.radius_s.into() },
            placeholder: on.scale_alpha(0.7),
            value: on,
            selection: Color::from(c.accent.base).scale_alpha(0.4),
        }
    }
    text_editor(text).padding(10).size(px(14.0)).style(look)
}
/// The same for a password or a key.
pub fn secret<'a, M: Clone + 'static>(hint: impl Into<String>, value: &'a str) -> text_input::TextInput<'a, M> {
    let hint = hint.into();
    #[cfg(test)]
    assert!(hint.chars().count() <= HINT, "too long to fit in a small window: {hint}");
    text_input::secure_input(hint, value, None, true).size(px(14.0)).width(Length::Fill)
}

/// A box with a name, so that the keyboard can be sent to it. It stands in a
/// part of its own: the toolkit finds what it kept of a named part by the name
/// but leaves it in its old place among its neighbours, so when one of those
/// came or went, two parts got each other's state and the app stopped.
pub fn named<'a, M: Clone + 'static>(name: &'static str, field: text_input::TextInput<'a, M>) -> El<'a, M> {
    still(field.id(cosmic::widget::Id::new(name)))
}
/// Any other part with a name, kept away from its neighbours in the same way.
pub fn still<'a, M: 'static>(e: impl Into<El<'a, M>>) -> El<'a, M> {
    widget::Column::new().push(e).into()
}

/// A row of a card: plain, or one that can be pressed as a whole.
pub enum Item<'a, M> {
    Row(El<'a, M>),
    Press(list::ListButton<'a, M>),
}

impl<'a, M> From<El<'a, M>> for Item<'a, M> {
    fn from(e: El<'a, M>) -> Self {
        Item::Row(e)
    }
}
impl<'a, M: 'static> From<widget::Column<'a, M, Theme>> for Item<'a, M> {
    fn from(e: widget::Column<'a, M, Theme>) -> Self {
        Item::Row(e.width(Length::Fill).into())
    }
}

impl<'a, M: 'static> From<widget::Row<'a, M, Theme>> for Item<'a, M> {
    fn from(e: widget::Row<'a, M, Theme>) -> Self {
        Item::Row(e.width(Length::Fill).into())
    }
}

/// A title and the line under it.
pub fn label<'a, M: 'static>(title: impl Into<String>, about: impl Into<String>) -> El<'a, M> {
    let about = about.into();
    let mut c = column::with_capacity(2).spacing(2).push(body(title)).width(Length::Fill);
    if !about.is_empty() {
        c = c.push(small(about));
    }
    c.into()
}

/// A row: a title, a line about it, and something on the right (under them
/// in a narrow window).
pub fn item<'a, M: 'static>(narrow: bool, title: impl Into<String>, about: impl Into<String>, right: Option<El<'a, M>>) -> Item<'a, M> {
    beside(narrow, label(title, about), right).into()
}

/// Words with what belongs to them at their right, or below in a narrow window.
/// Buttons go on to a second line before they leave the words no room.
pub fn beside<'a, M: 'static>(narrow: bool, left: El<'a, M>, right: Option<El<'a, M>>) -> El<'a, M> {
    let s = theme::spacing();
    let Some(right) = right else { return left };
    if narrow {
        column::with_capacity(2).spacing(s.space_xxs).push(left).push(right).width(Length::Fill).into()
    } else {
        row::with_capacity(2).spacing(s.space_s).align_y(Alignment::Center).push(widget::container(left).width(Length::Fill)).push(widget::container(right).max_width(room(360.0))).into()
    }
}

/// A row with a switch, pressed anywhere on it. Without a message the switch
/// shows its state and cannot be moved.
pub fn switch<'a, M: Clone + 'static>(title: impl Into<String>, about: impl Into<String>, on: bool, set: Option<impl Fn(bool) -> M + 'static>) -> Item<'a, M> {
    let press = set.as_ref().map(|f| f(!on));
    let r = row::with_capacity(2)
        .spacing(theme::spacing().space_s)
        .align_y(Alignment::Center)
        .push(label(title, about))
        .push(widget::toggler(on).width(Length::Shrink).on_toggle_maybe(set));
    Item::Press(list::button(r).on_press_maybe(press))
}

/// Rows in one card, with an optional title above it.
pub fn section<'a, M: Clone + 'static>(title: &str, items: Vec<Item<'a, M>>) -> El<'a, M> {
    let mut s = settings::section();
    if !title.is_empty() {
        s = s.header(bold(title));
    }
    for i in items {
        s = match i {
            Item::Row(e) => s.add(e),
            Item::Press(b) => s.add(b),
        };
    }
    s.into()
}

/// A card of its own, roomier than a row: a plan, a file, a mail.
pub fn card<'a, M: 'static>(content: impl Into<El<'a, M>>) -> widget::Container<'a, M, Theme> {
    widget::container(content).padding(theme::spacing().space_s).width(Length::Fill).class(theme::Container::List)
}
/// Something set apart inside a card: a mail's words, the step that comes next.
pub fn inset<'a, M: 'static>(content: impl Into<El<'a, M>>) -> El<'a, M> {
    widget::container(content).padding([8, 12]).width(Length::Fill).class(theme::Container::Secondary).into()
}

/// What a menu or a bar floats on.
pub fn floating<'a, M: 'static>(content: impl Into<El<'a, M>>) -> widget::Container<'a, M, Theme> {
    widget::container(content).padding(8).class(theme::Container::Dropdown)
}

pub fn menu_item<'a, M: Clone + 'static>(content: impl Into<El<'a, M>>, m: Option<M>) -> El<'a, M> {
    button::custom(content).class(theme::Button::MenuItem).padding([6, 12]).width(Length::Fill).on_press_maybe(m).into()
}

/// A row in the list down the side.
pub fn nav_item<'a, M: Clone + 'static>(content: impl Into<El<'a, M>>, on: bool, m: M) -> El<'a, M> {
    let r = theme::active().cosmic().corner_radii.radius_s;
    button::custom(content).class(theme::Button::ListItem(r)).selected(on).padding([6, 12]).width(Length::Fill).on_press(m).into()
}

/// How far something has come (0 to 1).
pub fn meter<'a, M: Clone + 'static>(part: f32) -> El<'a, M> {
    widget::progress_bar::determinate_linear(part.clamp(0.0, 1.0)).width(Length::Fill).into()
}

pub fn fill<'a, M: 'static>() -> El<'a, M> {
    widget::Space::new().width(Length::Fill).into()
}

pub const fn sides(top: f32, right: f32, bottom: f32, left: f32) -> Padding {
    Padding { top, right, bottom, left }
}

/// A box to tick, pressed anywhere on its row.
pub fn tick<'a, M: Clone + 'static>(words: impl Into<String>, on: bool, set: impl Fn(bool) -> M + 'static) -> Item<'a, M> {
    let press = set(!on);
    let r = row::with_capacity(2).spacing(theme::spacing().space_xs).align_y(Alignment::Center).push(widget::checkbox(on).on_toggle(set)).push(body(words).width(Length::Fill));
    Item::Press(list::button(r).on_press(press))
}

/// A name short enough for one line of a small window: its start and its end,
/// so that a file's kind still shows.
fn short_name(words: &str, room: usize) -> Option<String> {
    let all: Vec<char> = words.chars().collect();
    (all.len() > room).then(|| {
        let end = room / 2 - 1;
        let start = room - 1 - end;
        format!("{}\u{2026}{}", all[..start].iter().collect::<String>().trim_end(), all[all.len() - end..].iter().collect::<String>().trim_start())
    })
}

/// Something that goes away when it is pressed: an added file, a timer.
/// A button is one line high, so a long name is cut short in its middle.
pub fn closable<'a, M: Clone + 'static>(name: &'static str, words: impl Into<String>, close: M) -> El<'a, M> {
    let words = words.into();
    // Bigger words, fewer letters.
    let short = short_name(&words, (900.0 / px(30.0)) as usize);
    let b = fit(button::standard(short.clone().unwrap_or_else(|| words.clone())).leading_icon(handle(name)).trailing_icon(handle("window-close-symbolic")), Some(close));
    match short {
        Some(_) => tooltip(b, small(words), tooltip::Position::Top).into(),
        None => b.into(),
    }
}

/// Send, and Stop: the one round button.
pub fn round<'a, M: Clone + 'static>(name: &'static str, what: &'static str, m: Option<M>) -> El<'a, M> {
    let b = button::custom(symbol(name, 16, Tone::Plain)).class(theme::Button::Suggested).padding(8).name(what).on_press_maybe(m);
    tooltip(b, small(what), tooltip::Position::Top).into()
}

pub fn rule<'a, M: 'static>() -> El<'a, M> {
    widget::container(widget::divider::horizontal::default()).padding([4, 0]).into()
}

/// A row that can be pressed and looks like any other, until the keyboard is on it.
pub fn plain() -> theme::Button {
    use button::Style;
    fn look(focused: bool, t: &Theme) -> Style {
        let c = t.cosmic();
        let mut s = Style::new();
        s.border_radius = c.corner_radii.radius_s.into();
        if focused {
            (s.outline_width, s.outline_color) = (2.0, c.accent.base.into());
        }
        s
    }
    theme::Button::Custom { active: Box::new(look), disabled: Box::new(|t| look(false, t)), hovered: Box::new(look), pressed: Box::new(look) }
}

/// A switch by itself. COSMIC's can't be reached with Tab, so a button that
/// can stands around it; the pointer still finds the switch.
pub fn flip<'a, M: Clone + 'static>(on: bool, set: impl Fn(bool) -> M + 'static) -> El<'a, M> {
    let press = set(!on);
    button::custom(widget::toggler(on).on_toggle(set)).class(plain()).padding(4).on_press(press).into()
}

/// A list to pick one from, reached with Tab in the same way: Enter goes on
/// to the next one.
pub fn choose<'a, S: AsRef<str> + Clone + Send + Sync + 'static, M: Clone + 'static>(names: Vec<S>, on: Option<usize>, set: impl Fn(usize) -> M + Send + Sync + 'static) -> El<'a, M> {
    let next = (!names.is_empty()).then(|| set(on.map_or(0, |i| (i + 1) % names.len())));
    button::custom(widget::dropdown(names, on, set).text_size(px(14.0))).class(plain()).padding(0).on_press_maybe(next).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_name_keeps_its_start_and_its_end() {
        assert_eq!(short_name("Photo.jpg", 30), None);
        let s = short_name("Lease agreement for the apartment above the bakery.pdf", 30).unwrap();
        assert!(s.starts_with("Lease agree") && s.ends_with("bakery.pdf") && s.chars().count() <= 30, "{s}");
    }
}
