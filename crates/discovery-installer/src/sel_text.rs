//! Text that can be selected with the mouse and copied with Ctrl+C (5.41).
//!
//! iced's own text can't be selected, so every line of Ground Control was
//! stuck on screen. This draws text the same way and adds a selection: drag
//! across it, then Ctrl+C (or Ctrl+Insert). Only one piece of text holds a
//! selection at a time; pressing anywhere else clears it. A plain click does
//! nothing, so text inside buttons still just clicks.
use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{LineHeight, Shaping, Wrapping};
use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::widget::text as base;
use iced::advanced::{clipboard, mouse, renderer, Clipboard, Shell, Widget};
use iced::alignment;
use iced::event::{self, Event};
use iced::keyboard;
use iced::{Border, Color, Element, Font, Length, Pixels, Point, Rectangle, Shadow, Size, Theme};
use iced_graphics::text::cosmic_text::{Affinity, Buffer, Cursor};
use iced_graphics::text::Paragraph;

type Renderer = iced::Renderer;

/// How far the mouse must move before a press becomes a selection.
const DRAG: f32 = 3.0;

pub struct SelText {
    content: String,
    size: Option<Pixels>,
    color: Option<Color>,
    font: Option<Font>,
    width: Length,
    height: Length,
    align_x: alignment::Horizontal,
    align_y: alignment::Vertical,
}

/// Selectable text, used like iced's `text`.
pub fn text(content: impl ToString) -> SelText {
    SelText {
        content: content.to_string(),
        size: None,
        color: None,
        font: None,
        width: Length::Shrink,
        height: Length::Shrink,
        align_x: alignment::Horizontal::Left,
        align_y: alignment::Vertical::Top,
    }
}

impl SelText {
    pub fn size(mut self, s: impl Into<Pixels>) -> Self {
        self.size = Some(s.into());
        self
    }
    pub fn color(mut self, c: impl Into<Color>) -> Self {
        self.color = Some(c.into());
        self
    }
    pub fn font(mut self, f: impl Into<Font>) -> Self {
        self.font = Some(f.into());
        self
    }
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = w.into();
        self
    }
    pub fn height(mut self, h: impl Into<Length>) -> Self {
        self.height = h.into();
        self
    }
    pub fn align_x(mut self, a: impl Into<alignment::Horizontal>) -> Self {
        self.align_x = a.into();
        self
    }
    pub fn align_y(mut self, a: impl Into<alignment::Vertical>) -> Self {
        self.align_y = a.into();
        self
    }
    pub fn center(self) -> Self {
        self.align_x(alignment::Horizontal::Center).align_y(alignment::Vertical::Center)
    }
}

#[derive(Default)]
struct State {
    text: base::State<Paragraph>,
    /// Where the press was, and where the selection starts and ends.
    press: Option<Point>,
    anchor: Option<Cursor>,
    head: Option<Cursor>,
}

impl State {
    fn range(&self) -> Option<(Cursor, Cursor)> {
        let (a, h) = (self.anchor?, self.head?);
        let key = |c: Cursor| (c.line, c.index);
        let (s, e) = if key(a) <= key(h) { (a, h) } else { (h, a) };
        (key(s) != key(e)).then_some((s, e))
    }
    fn clear(&mut self) {
        self.press = None;
        self.anchor = None;
        self.head = None;
    }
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

/// The cursor under a point, clamped to the text.
fn hit(buffer: &Buffer, p: Point) -> Option<Cursor> {
    buffer.hit(p.x.max(0.0), p.y.max(0.0)).or_else(|| {
        // Past the last line: the very end.
        let last = buffer.lines.len().checked_sub(1)?;
        Some(Cursor::new_with_affinity(last, buffer.lines[last].text().len(), Affinity::Before))
    })
}

impl<Message> Widget<Message, Theme, Renderer> for SelText {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let st = tree.state.downcast_mut::<State>();
        base::layout(
            &mut st.text,
            renderer,
            limits,
            self.width,
            self.height,
            &self.content,
            LineHeight::default(),
            self.size,
            self.font,
            self.align_x,
            self.align_y,
            Shaping::Advanced,
            Wrapping::Word,
        )
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        clip: &mut dyn Clipboard,
        _shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        let st = tree.state.downcast_mut::<State>();
        let b = layout.bounds();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                st.clear();
                if let Some(p) = cursor.position_over(b) {
                    st.press = Some(p);
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(start) = st.press {
                    if st.anchor.is_none() && start.distance(position) < DRAG {
                        return event::Status::Ignored;
                    }
                    let buf = st.text.0.raw().buffer();
                    let rel = |p: Point| Point::new(p.x - b.x, p.y - b.y);
                    if st.anchor.is_none() {
                        st.anchor = hit(buf, rel(start));
                    }
                    st.head = hit(buf, rel(position));
                    return event::Status::Captured;
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => st.press = None,
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                let copy = match key.as_ref() {
                    // Caps Lock or Shift held gives "C".
                    keyboard::Key::Character(c) if c.eq_ignore_ascii_case("c") => modifiers.command(),
                    keyboard::Key::Named(keyboard::key::Named::Insert) => modifiers.command(),
                    _ => false,
                };
                if copy {
                    if let Some((s, e)) = st.range() {
                        clip.write(clipboard::Kind::Standard, selected(st.text.0.raw().buffer(), s, e));
                        return event::Status::Captured;
                    }
                }
            }
            _ => {}
        }
        event::Status::Ignored
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, _v: &Rectangle, _r: &Renderer) -> mouse::Interaction {
        let st = tree.state.downcast_ref::<State>();
        if st.anchor.is_some() && st.press.is_some() || cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, _theme: &Theme, defaults: &renderer::Style, layout: Layout<'_>, _cursor: mouse::Cursor, viewport: &Rectangle) {
        use iced::advanced::text::Paragraph as _;
        use iced::advanced::Renderer as _;
        let st = tree.state.downcast_ref::<State>();
        let b = layout.bounds();
        if let Some((s, e)) = st.range() {
            let p = st.text.0.raw();
            let dy = match self.align_y {
                alignment::Vertical::Top => 0.0,
                alignment::Vertical::Center => (b.height - p.min_bounds().height) / 2.0,
                alignment::Vertical::Bottom => b.height - p.min_bounds().height,
            };
            for run in p.buffer().layout_runs() {
                if let Some((x, w)) = run.highlight(s, e) {
                    let off = match self.align_x {
                        alignment::Horizontal::Left => 0.0,
                        alignment::Horizontal::Center => (b.width - run.line_w) / 2.0,
                        alignment::Horizontal::Right => b.width - run.line_w,
                    };
                    let r = Rectangle { x: b.x + off + x, y: b.y + dy + run.line_top, width: w.max(4.0), height: run.line_height };
                    renderer.fill_quad(
                        renderer::Quad { bounds: r, border: Border::default(), shadow: Shadow::default() },
                        Color { r: 0.66, g: 0.89, b: 0.95, a: 0.35 },
                    );
                }
            }
        }
        base::draw(renderer, defaults, layout, st.text.0.raw(), base::Style { color: self.color }, viewport);
    }
}

impl<'a, Message: 'a> From<SelText> for Element<'a, Message, Theme, Renderer> {
    fn from(t: SelText) -> Self {
        Element::new(t)
    }
}
