//! Rich text you can select with the mouse and copy, across paragraphs (5.88; for libcosmic's
//! iced since Local AI became a COSMIC app).
//!
//! Local AI's chats are Markdown: bold, code, links, lists, each paragraph its
//! own piece of text. iced can't select any of it, so this draws spans the way
//! iced's `rich_text` does and adds a selection that runs over every piece of
//! text in the same scrolling area: press on one, drag to another, and
//! everything between is selected; Ctrl+C (or Ctrl+Insert) copies it, in
//! order, one piece per line. A plain click on a link still opens it.
//!
//! The pieces share one selection through `GROUP`: where the press was and
//! where the pointer is now, in the scrolling area's own coordinates, so each
//! piece works out its own part without knowing the others.
use std::cell::RefCell;
use std::collections::BTreeMap;

use cosmic::iced::advanced::layout::{self, Layout};
use cosmic::iced::advanced::text::{Alignment, Ellipsize, Paragraph as _, Renderer as _, Shaping, Span, Wrapping};
use cosmic::iced::advanced::widget::text as base;
use cosmic::iced::advanced::widget::tree::{self, Tree};
use cosmic::iced::advanced::{clipboard, mouse, renderer, Clipboard, Shell, Widget};
use cosmic::iced::alignment;
use cosmic::iced::Event;
use cosmic::iced::keyboard;
use cosmic::iced::widget::text::LineHeight;
use cosmic::iced::{Color, Font, Length, Pixels, Point, Rectangle, Size, Vector};
use cosmic::{Element, Theme};
use cosmic::iced::advanced::graphics::text::cosmic_text::{Affinity, Buffer, Cursor};
use cosmic::iced::advanced::graphics::text::Paragraph;

type Renderer = cosmic::Renderer;

/// How far the mouse must move before a press becomes a selection.
const DRAG: f32 = 3.0;

#[derive(Default)]
struct Group {
    press: Option<Point>,
    dragging: bool,
    /// Each piece's selected text, by where it sits (top, then left).
    parts: BTreeMap<(i64, i64), String>,
}

thread_local! {
    static GROUP: RefCell<Group> = RefCell::new(Group::default());
}

/// What is selected right now, as it would be copied (for tests).
pub fn selection() -> String {
    GROUP.with(|g| g.borrow().parts.values().cloned().collect::<Vec<_>>().join("\n"))
}

pub struct SelRich<'a, L: Clone + 'static, M> {
    spans: Vec<Span<'a, L, Font>>,
    size: Option<Pixels>,
    line_height: LineHeight,
    font: Option<Font>,
    color: Option<Color>,
    wrapping: Wrapping,
    on_link: Option<Box<dyn Fn(L) -> M + 'a>>,
}

pub fn rich<'a, L: Clone + PartialEq + 'static, M>(spans: Vec<Span<'a, L, Font>>) -> SelRich<'a, L, M> {
    SelRich { spans, size: None, line_height: LineHeight::default(), font: None, color: None, wrapping: Wrapping::Word, on_link: None }
}

impl<'a, L: Clone + PartialEq + 'static, M> SelRich<'a, L, M> {
    pub fn size(mut self, s: impl Into<Pixels>) -> Self {
        self.size = Some(s.into());
        self
    }
    pub fn line_height(mut self, l: impl Into<LineHeight>) -> Self {
        self.line_height = l.into();
        self
    }
    pub fn font(mut self, f: impl Into<Font>) -> Self {
        self.font = Some(f.into());
        self
    }
    pub fn color(mut self, c: impl Into<Color>) -> Self {
        self.color = Some(c.into());
        self
    }
    pub fn wrapping(mut self, w: Wrapping) -> Self {
        self.wrapping = w;
        self
    }
    pub fn on_link(mut self, f: impl Fn(L) -> M + 'a) -> Self {
        self.on_link = Some(Box::new(f));
        self
    }
}

struct State<L> {
    spans: Vec<Span<'static, L, Font>>,
    paragraph: Paragraph,
    sel: Option<(Cursor, Cursor)>,
    link_pressed: Option<usize>,
}

fn key(b: Rectangle) -> (i64, i64) {
    ((b.y * 4.0) as i64, (b.x * 4.0) as i64)
}

/// The text between two cursors.
fn selected(buffer: &Buffer, s: Cursor, e: Cursor) -> String {
    let mut out = String::new();
    for l in s.line..=e.line {
        let Some(line) = buffer.lines.get(l) else { break };
        let t = line.text();
        let from = if l == s.line { s.index.min(t.len()) } else { 0 };
        let to = if l == e.line { e.index.min(t.len()) } else { t.len() };
        if from <= to {
            out.push_str(t.get(from..to).unwrap_or(""));
        }
        if l != e.line {
            out.push('\n');
        }
    }
    out
}

fn end_of(buffer: &Buffer) -> Cursor {
    let last = buffer.lines.len().saturating_sub(1);
    Cursor::new_with_affinity(last, buffer.lines.get(last).map(|l| l.text().len()).unwrap_or(0), Affinity::Before)
}

/// The cursor under a point, clamped to the text.
fn hit(buffer: &Buffer, p: Point) -> Cursor {
    buffer.hit(p.x.max(0.0), p.y.max(0.0)).unwrap_or_else(|| end_of(buffer))
}

/// This piece's part of a selection dragged from `s` to `p`.
fn part(buffer: &Buffer, b: Rectangle, s: Point, p: Point) -> Option<(Cursor, Cursor)> {
    let (a, z) = if (s.y, s.x) <= (p.y, p.x) { (s, p) } else { (p, s) };
    if z.y < b.y || a.y > b.y + b.height {
        return None;
    }
    let rel = |q: Point| Point::new(q.x - b.x, q.y - b.y);
    let start = if a.y < b.y { Cursor::new(0, 0) } else { hit(buffer, rel(a)) };
    let end = if z.y > b.y + b.height { end_of(buffer) } else { hit(buffer, rel(z)) };
    ((start.line, start.index) < (end.line, end.index)).then_some((start, end))
}

impl<'a, L: Clone + PartialEq + 'static, M> Widget<M, Theme, Renderer> for SelRich<'a, L, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<L>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::<L> { spans: Vec::new(), paragraph: Paragraph::default(), sel: None, link_pressed: None })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let st = tree.state.downcast_mut::<State<L>>();
        layout::sized(limits, Length::Shrink, Length::Shrink, |limits| {
            let bounds = limits.max();
            let size = self.size.unwrap_or_else(|| renderer.default_size());
            let font = self.font.unwrap_or_else(|| renderer.default_font());
            macro_rules! text {
                ($content:expr) => {
                    cosmic::iced::advanced::Text {
                        content: $content,
                        bounds,
                        size,
                        line_height: self.line_height,
                        font,
                        align_x: Alignment::Default,
                        align_y: alignment::Vertical::Top,
                        shaping: Shaping::Advanced,
                        wrapping: self.wrapping,
                        ellipsize: Ellipsize::None,
                    }
                };
            }
            if st.spans != self.spans {
                st.paragraph = Paragraph::with_spans(text!(self.spans.as_slice()));
                st.spans = self.spans.iter().cloned().map(Span::to_static).collect();
                st.sel = None;
            } else {
                match st.paragraph.compare(text!(())) {
                    cosmic::iced::advanced::text::Difference::None => {}
                    cosmic::iced::advanced::text::Difference::Bounds => st.paragraph.resize(bounds),
                    cosmic::iced::advanced::text::Difference::Shape => st.paragraph = Paragraph::with_spans(text!(self.spans.as_slice())),
                }
            }
            st.paragraph.min_bounds()
        })
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        clip: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        let st = tree.state.downcast_mut::<State<L>>();
        let b = layout.bounds();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = cursor.position();
                GROUP.with(|g| {
                    let mut g = g.borrow_mut();
                    // The first piece to see a new press starts over; the rest see it's done.
                    if g.press != p || p.is_none() {
                        *g = Group::default();
                    }
                    if cursor.is_over(b) {
                        g.press = p;
                    }
                });
                if st.sel.take().is_some() {
                    shell.request_redraw();
                }
                st.link_pressed = cursor.position_in(b).and_then(|q| st.paragraph.hit_span(q)).filter(|i| self.spans.get(*i).map(|s| s.link.is_some()).unwrap_or(false));
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let Some(p) = cursor.position() else { return };
                let moved = GROUP.with(|g| {
                    let mut g = g.borrow_mut();
                    let s = g.press?;
                    if !g.dragging && s.distance(p) < DRAG {
                        return None;
                    }
                    g.dragging = true;
                    st.sel = part(st.paragraph.buffer(), b, s, p);
                    match st.sel {
                        Some((a, z)) => g.parts.insert(key(b), selected(st.paragraph.buffer(), a, z)),
                        None => g.parts.remove(&key(b)),
                    };
                    Some(())
                });
                if moved.is_some() {
                    st.link_pressed = None;
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let dragged = GROUP.with(|g| {
                    let mut g = g.borrow_mut();
                    g.press = None;
                    g.dragging
                });
                if let (Some(i), false) = (st.link_pressed.take(), dragged) {
                    if cursor.position_in(b).and_then(|q| st.paragraph.hit_span(q)) == Some(i) {
                        if let (Some(link), Some(f)) = (self.spans.get(i).and_then(|s| s.link.clone()), &self.on_link) {
                            shell.publish(f(link));
                            shell.capture_event();
                    shell.request_redraw();
                    return;
                        }
                    }
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key: k, modifiers, .. }) => {
                let copy = match k.as_ref() {
                    keyboard::Key::Character(c) if c.eq_ignore_ascii_case("c") => modifiers.command(),
                    keyboard::Key::Named(keyboard::key::Named::Insert) => modifiers.command(),
                    _ => false,
                };
                if copy && st.sel.is_some() {
                    let all = selection();
                    if !all.is_empty() {
                        clip.write(clipboard::Kind::Standard, all);
                        shell.capture_event();
                    shell.request_redraw();
                    return;
                    }
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, _v: &Rectangle, _r: &Renderer) -> mouse::Interaction {
        let st = tree.state.downcast_ref::<State<L>>();
        match cursor.position_in(layout.bounds()) {
            Some(q) if st.paragraph.hit_span(q).and_then(|i| self.spans.get(i)).map(|s| s.link.is_some()).unwrap_or(false) => mouse::Interaction::Pointer,
            Some(_) => mouse::Interaction::Text,
            None => mouse::Interaction::default(),
        }
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, defaults: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        use cosmic::iced::advanced::Renderer as _;
        let st = tree.state.downcast_ref::<State<L>>();
        let b = layout.bounds();
        let at = layout.position() - Point::ORIGIN;
        let hovered = cursor.position_in(b).and_then(|q| st.paragraph.hit_span(q));
        let size = self.size.unwrap_or_else(|| renderer.default_size());
        for (i, span) in self.spans.iter().enumerate() {
            let link_hover = span.link.is_some() && hovered == Some(i);
            if span.highlight.is_none() && !span.underline && !link_hover {
                continue;
            }
            let regions = st.paragraph.span_bounds(i);
            if let Some(h) = span.highlight {
                for r in &regions {
                    let r = Rectangle::new(r.position() - Vector::new(span.padding.left, span.padding.top), r.size() + Size::new(span.padding.x(), span.padding.y()));
                    renderer.fill_quad(renderer::Quad { bounds: r + at, border: h.border, ..Default::default() }, h.background);
                }
            }
            if span.underline || link_hover {
                let s = span.size.unwrap_or(size);
                let lh = span.line_height.unwrap_or(self.line_height).to_absolute(s);
                let color = span.color.or(self.color).unwrap_or(defaults.text_color);
                let base = at + Vector::new(0.0, s.0 + (lh.0 - s.0) / 2.0);
                for r in &regions {
                    renderer.fill_quad(renderer::Quad { bounds: Rectangle::new(r.position() + base - Vector::new(0.0, s.0 * 0.08), Size::new(r.width, 1.0)), ..Default::default() }, color);
                }
            }
        }
        if let Some((s, e)) = st.sel {
            for run in st.paragraph.buffer().layout_runs() {
                for (x, w) in run.highlight(s, e) {
                    let r = Rectangle { x: b.x + x, y: b.y + run.line_top, width: w.max(4.0), height: run.line_height };
                    renderer.fill_quad(renderer::Quad { bounds: r, ..Default::default() }, Color { a: 0.35, ..Color::from(theme.cosmic().accent.base) });
                }
            }
        }
        base::draw(renderer, defaults, b, &st.paragraph, base::Style { color: self.color, ..Default::default() }, viewport);
    }
}

impl<'a, L: Clone + PartialEq + 'static, M: 'static> From<SelRich<'a, L, M>> for Element<'a, M> {
    fn from(t: SelRich<'a, L, M>) -> Self {
        Element::new(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(t: &str, width: f32) -> Paragraph {
        let spans: Vec<Span<'_, (), Font>> = vec![Span::new(t)];
        Paragraph::with_spans(cosmic::iced::advanced::Text {
            content: spans.as_slice(),
            bounds: Size::new(width, f32::INFINITY),
            size: Pixels(16.0),
            line_height: LineHeight::default(),
            font: Font::default(),
            align_x: Alignment::Default,
            align_y: alignment::Vertical::Top,
            shaping: Shaping::Advanced,
            wrapping: Wrapping::Word,
            ellipsize: Ellipsize::None,
        })
    }

    #[test]
    fn a_drag_takes_the_part_of_each_piece_between_its_ends() {
        let p = para("Hello there\nSecond line", 400.0);
        let h = p.min_bounds().height;
        let b = Rectangle::new(Point::new(10.0, 100.0), Size::new(400.0, h));
        // From above the piece to below it: all of it.
        let (a, z) = part(p.buffer(), b, Point::new(0.0, 50.0), Point::new(0.0, 300.0)).unwrap();
        assert_eq!(selected(p.buffer(), a, z), "Hello there\nSecond line");
        // Starting inside, ending below: from the press to the end.
        let (a, z) = part(p.buffer(), b, Point::new(300.0, 300.0), Point::new(10.0 + 1.0, 101.0)).unwrap();
        assert!(selected(p.buffer(), a, z).ends_with("Second line"));
        // Entirely above or below: nothing.
        assert!(part(p.buffer(), b, Point::new(0.0, 0.0), Point::new(0.0, 50.0)).is_none());
        assert!(part(p.buffer(), b, Point::new(0.0, 400.0), Point::new(0.0, 500.0)).is_none());
        // Inside one line: just those letters.
        let (a, z) = part(p.buffer(), b, Point::new(10.0, 105.0), Point::new(10.0 + 400.0, 105.0)).unwrap();
        assert_eq!(selected(p.buffer(), a, z), "Hello there");
    }
}
