//! The parts every page is made of, all of them COSMIC's own: rows in a
//! section, a section that folds, buttons, and words in the theme's colours.

use crate::app::Msg;
use cosmic::iced::{Alignment, Color, Length};
use cosmic::theme;
use cosmic::widget::{self, button, column, icon, list, row, selectable_text, settings, SelectableText};
use cosmic::Theme;

pub type El<'a> = cosmic::Element<'a, Msg>;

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
    fn color(self, t: &Theme) -> Option<Color> {
        let c = t.cosmic();
        match self {
            Tone::Plain => None,
            Tone::Good => Some(c.success_text_color().into()),
            Tone::Warn => Some(c.warning_text_color().into()),
            Tone::Bad => Some(c.destructive_text_color().into()),
            Tone::Accent => Some(c.accent_text_color().into()),
        }
    }

    pub fn class(self) -> theme::Text {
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

/// A row of a section: plain, or one that can be pressed as a whole.
pub enum Item<'a> {
    Row(El<'a>),
    Press(list::ListButton<'a, Msg>),
}

type Words<'a> = widget::Text<'a, Theme, cosmic::Renderer>;

impl<'a> From<El<'a>> for Item<'a> {
    fn from(e: El<'a>) -> Self {
        Item::Row(e)
    }
}

pub fn words<'a>(s: impl Into<String>) -> Words<'a> {
    widget::text::body(s.into())
}
/// The smaller words under a title.
pub fn small<'a>(s: impl Into<String>) -> Words<'a> {
    widget::text::caption(s.into())
}
pub fn bold<'a>(s: impl Into<String>) -> Words<'a> {
    widget::text::heading(s.into())
}

/// Words worth copying (answers, faults, what was made), which can be
/// selected (5.41). Tab stops at each, so ordinary words are not these.
pub fn copyable<'a>(s: impl Into<String>) -> SelectableText<'a> {
    selectable_text::body(s.into())
}
pub fn toned<'a>(s: impl Into<String>, tone: Tone) -> SelectableText<'a> {
    copyable(s).class(tone.class())
}

pub fn primary<'a>(label: impl Into<String>, msg: Option<Msg>) -> El<'a> {
    button::suggested(label.into()).on_press_maybe(msg).into()
}
pub fn plain<'a>(label: impl Into<String>, msg: Option<Msg>) -> El<'a> {
    button::standard(label.into()).on_press_maybe(msg).into()
}
pub fn danger<'a>(label: impl Into<String>, msg: Option<Msg>) -> El<'a> {
    button::destructive(label.into()).on_press_maybe(msg).into()
}
/// A quiet button, for what is rarely wanted.
pub fn quiet<'a>(label: impl Into<String>, msg: Option<Msg>) -> El<'a> {
    button::text(label.into()).on_press_maybe(msg).into()
}

/// Buttons beside each other, going on to the next line when they don't fit.
pub fn buttons<'a>(list: Vec<El<'a>>) -> El<'a> {
    row::with_children(list).spacing(theme::spacing().space_xxs).align_y(Alignment::Center).wrap().into()
}

pub fn symbol<'a>(name: &'static str, size: u16, tone: Tone) -> El<'a> {
    let i = icon::from_name(name).size(size).symbolic(true).icon();
    match tone {
        Tone::Plain => i.into(),
        _ => i.class(theme::Svg::custom(move |t: &Theme| widget::svg::Style { color: tone.color(t) })).into(),
    }
}

/// The mark in front of something that went well or needs a look.
pub fn mark<'a>(tone: Tone, size: u16) -> El<'a> {
    let name = match tone {
        Tone::Good => "emblem-ok-symbolic",
        Tone::Warn => "dialog-warning-symbolic",
        Tone::Bad => "dialog-error-symbolic",
        _ => "dialog-information-symbolic",
    };
    symbol(name, size, tone)
}

/// What the keyboard can stop at without a look of its own, until it does.
fn still() -> theme::Button {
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

/// A switch by itself, with its name beside it if it is to be seen. COSMIC's
/// can't be reached with Tab, so a button that can stands around it; the
/// pointer still finds the switch.
pub fn flip<'a>(name: impl Into<String>, seen: bool, on: bool, set: impl Fn(bool) -> Msg + 'static) -> El<'a> {
    let (name, press) = (name.into(), set(!on));
    let mut t = widget::toggler(on).width(Length::Shrink).on_toggle(set);
    if seen {
        t = t.label(name.clone()).spacing(theme::spacing().space_xxs);
    }
    button::custom(t).class(still()).padding(4).name(name).on_press(press).into()
}

/// A list to pick one from, reached with Tab in the same way: Enter goes on
/// to the next one.
pub fn choose<'a, S: AsRef<str> + Clone + Send + Sync + 'static>(name: impl Into<String>, names: Vec<S>, on: Option<usize>, set: impl Fn(usize) -> Msg + Send + Sync + 'static) -> El<'a> {
    let next = (!names.is_empty()).then(|| set(on.map_or(0, |i| (i + 1) % names.len())));
    let now = on.and_then(|i| names.get(i)).map_or("", |n| n.as_ref());
    let name = format!("{}: {now}", name.into());
    button::custom(widget::dropdown(names, on, set)).class(still()).padding(0).name(name).on_press_maybe(next).into()
}

/// A title and the line under it.
pub fn label<'a>(title: impl Into<String>, about: impl Into<String>) -> El<'a> {
    let about = about.into();
    let mut c = column::with_capacity(2).spacing(2).push(words(title)).width(Length::Fill);
    if !about.is_empty() {
        c = c.push(small(about));
    }
    c.into()
}

/// A row: a title, a line about it, and something on the right (under them
/// in a narrow window).
pub fn item<'a>(narrow: bool, title: impl Into<String>, about: impl Into<String>, right: Option<El<'a>>) -> Item<'a> {
    beside(narrow, label(title, about), right).into()
}

pub fn beside<'a>(narrow: bool, left: El<'a>, right: Option<El<'a>>) -> El<'a> {
    let s = theme::spacing();
    let Some(right) = right else { return left };
    if narrow {
        column::with_capacity(2).spacing(s.space_xxs).push(left).push(right).width(Length::Fill).into()
    } else {
        row::with_capacity(2).spacing(s.space_s).align_y(Alignment::Center).push(widget::container(left).width(Length::Fill)).push(right).into()
    }
}

/// A row with a switch, pressed anywhere on it. Without a message the switch
/// shows its state and cannot be moved.
pub fn switch<'a>(title: impl Into<String>, about: impl Into<String>, on: bool, set: Option<impl Fn(bool) -> Msg + 'static>) -> Item<'a> {
    let about: String = about.into();
    let b = settings::item::builder(title.into());
    let b = if about.is_empty() { b } else { b.description(about) };
    Item::Press(b.toggler_maybe(on, set))
}

/// A row that opens another page.
pub fn link<'a>(title: impl Into<String>, icon_name: &'static str, about: String, tone: Tone, msg: Msg) -> Item<'a> {
    let s = theme::spacing();
    let content = row::with_capacity(4)
        .spacing(s.space_s)
        .align_y(Alignment::Center)
        .push(symbol(icon_name, 20, Tone::Plain))
        .push(widget::text::body(title.into()).width(Length::FillPortion(2)))
        // Shared out: in a narrow window either wraps, neither is squeezed.
        .push(widget::text::caption(about).class(tone.class()).width(Length::FillPortion(3)).align_x(Alignment::End))
        .push(symbol("go-next-symbolic", 16, Tone::Plain));
    Item::Press(list::button(content).on_press(msg))
}

/// Rows in one card, with an optional title above it.
pub fn section<'a>(title: &'a str, items: Vec<Item<'a>>) -> El<'a> {
    let mut s = settings::section();
    if !title.is_empty() {
        s = s.title(title);
    }
    for i in items {
        s = match i {
            Item::Row(e) => s.add(e),
            Item::Press(b) => s.add(b),
        };
    }
    s.into()
}

/// The one card that sums up a page: roomier than a row.
pub fn card<'a>(content: impl Into<El<'a>>) -> El<'a> {
    let s = theme::spacing();
    widget::container(content).padding(s.space_m).width(Length::Fill).class(theme::Container::List).into()
}

/// The arrow on what opens in place.
pub fn arrow<'a>(open: bool) -> El<'a> {
    symbol(if open { "pan-up-symbolic" } else { "pan-down-symbolic" }, 16, Tone::Plain)
}

/// One line: a name, a few words on how it is, and what can be pressed. In a
/// narrow window the few words go under the name.
pub fn line<'a>(narrow: bool, name: impl Into<String>, say: impl Into<String>, tone: Tone, right: Vec<El<'a>>) -> El<'a> {
    let s = theme::spacing();
    let say: String = say.into();
    let few = (!say.is_empty()).then(|| small(say).class(tone.class()));
    let mut r = row::with_capacity(right.len() + 2).spacing(s.space_xs).align_y(Alignment::Center);
    r = if narrow {
        r.push(column::with_capacity(2).spacing(2).push(words(name)).push_maybe(few).width(Length::Fill))
    } else {
        // Shared out, so neither is squeezed by the other.
        r.push(words(name).width(Length::FillPortion(2))).push_maybe(few.map(|f| f.width(Length::FillPortion(3)).align_x(Alignment::End)))
    };
    right.into_iter().fold(r, |r, e| r.push(e)).into()
}

/// A line that opens and closes what belongs to it: under it in the same row
/// (`inside`), or the rows after it.
pub fn opens<'a>(narrow: bool, name: impl Into<String>, say: impl Into<String>, tone: Tone, open: bool, msg: Msg, inside: Option<El<'a>>) -> Item<'a> {
    let head = line(narrow, name, say, tone, vec![arrow(open)]);
    let all = column::with_capacity(2).spacing(theme::spacing().space_xxs).push(head).push_maybe(inside).width(Length::Fill);
    Item::Press(list::button(all).on_press(msg))
}

/// Lines that open. The closed ones share a card; an open one has its own,
/// so it is plain where it ends.
pub fn folds<'a>(parts: Vec<(Item<'a>, Option<Vec<Item<'a>>>)>) -> Vec<El<'a>> {
    let mut cards = Vec::new();
    let mut closed = Vec::new();
    for (head, rows) in parts {
        let Some(rows) = rows else {
            closed.push(head);
            continue;
        };
        if !closed.is_empty() {
            cards.push(section("", std::mem::take(&mut closed)));
        }
        cards.push(section("", std::iter::once(head).chain(rows).collect()));
    }
    if !closed.is_empty() {
        cards.push(section("", closed));
    }
    cards
}

/// A page: its name, a line about it, and what is on it.
pub fn page<'a>(title: impl Into<String>, about: impl Into<String>) -> widget::Column<'a, Msg, Theme> {
    let about: String = about.into();
    let mut head = column::with_capacity(2).spacing(4).push(widget::text::title3(title.into()));
    if !about.is_empty() {
        head = head.push(words(about));
    }
    column::with_capacity(8).spacing(theme::spacing().space_m).width(Length::Fill).push(head)
}

/// An answer or a report, with the command lines picked out.
pub fn answer<'a>(t: &str) -> El<'a> {
    let mut col = column::with_capacity(4).spacing(theme::spacing().space_xxs);
    for (cmd, b) in crate::app::answer_blocks(t) {
        col = col.push(if cmd { command(b) } else { copyable(b).into() });
    }
    col.into()
}

pub fn command<'a>(b: String) -> El<'a> {
    widget::container(selectable_text::monotext(b)).padding([4, 10]).class(theme::Container::Secondary).into()
}
