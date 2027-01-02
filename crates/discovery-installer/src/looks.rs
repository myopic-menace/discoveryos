//! The looks check (5.150, for Local AI's newest parts so far): a screen is laid out and drawn without a
//! window, at the sizes people use, and the drawing is read back for what
//! looks wrong: words cut off or running out of the window, words on top of
//! each other, columns squeezed to a few letters, and words too small or too
//! faint to read. It runs with the other tests, so before every release.
//!
//! Each window's own file lists its screens and fills them the way a used
//! computer does. LOOKS_DIR=folder also saves a picture of each.

use iced::advanced::widget::operation::Scrollable;
use iced::advanced::widget::{Id, Operation};
use iced::advanced::{mouse, renderer};
use iced::{Color, Element, Pixels, Point, Rectangle, Size, Vector};
use iced_tiny_skia::core::text::Paragraph as _;
use iced_tiny_skia::graphics::text::{Paragraph, Text};
use iced_tiny_skia::graphics::Viewport;
use std::sync::Once;

/// Window sizes, as the app sees them (the screen's size over its scale):
/// a wide desktop window, a laptop at 100% and 150%, half a laptop screen,
/// and a slim window, which is also what much larger text leaves.
const SIZES: [(f32, f32); 5] = [(1900.0, 1000.0), (1366.0, 700.0), (910.0, 480.0), (683.0, 700.0), (400.0, 620.0)];

/// A line of words where it is drawn, and how much of the window shows it.
struct Line {
    words: String,
    at: Rectangle,
    shown: Rectangle,
    color: Color,
    size: f32,
    layer: usize,
    typed: bool,
}

/// The parts of the window that scroll sideways.
#[derive(Default)]
struct Sideways(Vec<Rectangle>);

impl Operation for Sideways {
    fn container(&mut self, _: Option<&Id>, _: Rectangle, children: &mut dyn FnMut(&mut dyn Operation)) {
        children(self);
    }
    fn scrollable(&mut self, _: &mut dyn Scrollable, _: Option<&Id>, bounds: Rectangle, content: Rectangle, _: Vector) {
        if content.width > bounds.width + 1.0 {
            self.0.push(Rectangle { x: f32::MIN / 4.0, width: f32::MAX / 2.0, ..bounds });
        }
    }
}

fn fonts() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let mut f = iced_tiny_skia::graphics::text::font_system().write().unwrap();
        for bytes in crate::textimg::FONTS {
            f.load_font(bytes.into());
        }
        // Where the ISO is built no fonts are installed, and drawing slanted
        // words stops the program when there is no slanted font at all: ours
        // stand in for it. Every desktop has one.
        use iced_tiny_skia::graphics::text::cosmic_text::fontdb::Style;
        let db = f.raw().db_mut();
        if !db.faces().any(|x| x.style == Style::Italic) {
            let ours: Vec<_> = db.faces().cloned().collect();
            for mut x in ours {
                x.style = Style::Italic;
                db.push_face_info(x);
            }
        }
    });
}

fn lines_of(p: &Paragraph, at: Point, clip: Rectangle, color: Color, layer: usize, out: &mut Vec<Line>, faults: &mut Vec<String>) {
    use iced::alignment::{Horizontal, Vertical};
    let min = p.min_bounds();
    let x = match p.horizontal_alignment() {
        Horizontal::Left => at.x,
        Horizontal::Center => at.x - min.width / 2.0,
        Horizontal::Right => at.x - min.width,
    };
    let y = match p.vertical_alignment() {
        Vertical::Top => at.y,
        Vertical::Center => at.y - min.height / 2.0,
        Vertical::Bottom => at.y - min.height,
    };
    let b = p.buffer();
    let all: String = b.lines.iter().map(|l| l.text()).collect::<Vec<_>>().join(" ");
    let (w, h) = b.size();
    let short: String = all.chars().take(60).collect();
    if w.is_some_and(|w| min.width > w + 1.0) || h.is_some_and(|h| min.height > h + 1.0) {
        faults.push(format!("cut off: {short:?} needs {:.0} by {:.0}, has {:.0} by {:.0}", min.width, min.height, w.unwrap_or(0.0), h.unwrap_or(0.0)));
    }
    let runs: Vec<_> = b.layout_runs().collect();
    if runs.is_empty() && !all.trim().is_empty() {
        faults.push(format!("no room to show it at all: {short:?}"));
    }
    if runs.len() > 3 && min.width < 60.0 && all.len() > 12 {
        faults.push(format!("squeezed into {} lines {:.0} wide: {short:?}", runs.len(), min.width));
    }
    for r in runs {
        let (Some(first), Some(last)) = (r.glyphs.first(), r.glyphs.last()) else { continue };
        let words: String = r.text.get(first.start.min(last.start)..first.end.max(last.end)).unwrap_or("").to_string();
        if words.trim().is_empty() {
            continue;
        }
        // The letters themselves, without the room above and below them.
        let tall = first.font_size.min(r.line_height);
        let left = r.glyphs.iter().map(|g| g.x).fold(f32::INFINITY, f32::min);
        let rect = Rectangle { x: x + left, y: y + r.line_y - tall * 0.72, width: r.line_w, height: tall * 0.74 };
        // A one-line box to type in moves along with what is typed.
        let typed = w.is_none_or(|w| w > 1.0e6);
        out.push(Line { words, at: rect, shown: clip, color, size: first.font_size, layer, typed });
    }
}

/// How well `a` reads on `b`: 1 (not at all) to 21.
fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let lum = |c: [f32; 3]| {
        let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

pub fn renderer() -> iced::Renderer {
    fonts();
    iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(crate::style::BODY, Pixels(16.0)))
}

/// A picture of a window as it stands.
pub fn picture<M>(ui: &mut iced_runtime::UserInterface<'_, M, iced::Theme, iced::Renderer>, r: &mut iced::Renderer, size: Size, to: &std::path::Path) {
    use iced::advanced::Renderer as _;
    r.clear();
    ui.draw(r, &crate::style::theme(), &renderer::Style { text_color: crate::style::TEXT }, mouse::Cursor::Unavailable);
    let iced::Renderer::Secondary(r) = r else { unreachable!() };
    let (w, h) = (size.width as u32, size.height as u32);
    let (mut px, mut mask) = (tiny_skia::Pixmap::new(w, h).unwrap(), tiny_skia::Mask::new(w, h).unwrap());
    let none: [&str; 0] = [];
    r.draw(&mut px.as_mut(), &mut mask, &Viewport::with_physical_size(Size::new(w, h), 1.0), &[Rectangle::with_size(size)], crate::style::VOID, &none);
    px.data_mut().chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    px.save_png(to).unwrap();
}

/// Everything wrong with this screen at this size, in words.
pub fn faults<M: 'static>(name: &str, size: Size, view: Element<'_, M>) -> Vec<String> {
    fonts();
    // Kept from one screen to the next, with the pictures it has read.
    thread_local!(static R: std::cell::RefCell<iced::Renderer> = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(crate::style::BODY, Pixels(16.0))).into());
    R.with_borrow_mut(|r| faults_with(r, name, size, view))
}

fn faults_with<M: 'static>(r: &mut iced::Renderer, name: &str, size: Size, view: Element<'_, M>) -> Vec<String> {
    use iced::advanced::Renderer as _;
    use iced_runtime::user_interface::{Cache, UserInterface};
    r.clear();
    let mut ui = UserInterface::build(view, size, Cache::default(), r);
    let (mut msgs, mut clip) = (Vec::new(), iced::advanced::clipboard::Null);
    let redraw = iced::Event::Window(iced::window::Event::RedrawRequested(std::time::Instant::now()));
    let _ = ui.update(&[redraw], mouse::Cursor::Unavailable, r, &mut clip, &mut msgs);
    ui.draw(r, &crate::style::theme(), &renderer::Style { text_color: crate::style::TEXT }, mouse::Cursor::Unavailable);
    let mut rows = Sideways::default();
    ui.operate(r, &mut rows);
    let iced::Renderer::Secondary(r) = r else { unreachable!() };

    let window = Rectangle::with_size(size);
    let (mut out, mut lines) = (Vec::new(), Vec::new());
    for (n, layer) in r.layers().iter().enumerate() {
        let Some(shown) = layer.bounds.intersection(&window) else { continue };
        for item in &layer.text {
            let group = item.transformation();
            for t in item.as_slice() {
                let Text::Paragraph { paragraph, position, color, transformation, clip_bounds, .. } = t else { continue };
                let Some(p) = paragraph.upgrade() else { continue };
                let shown = shown.intersection(&(*clip_bounds * *transformation)).unwrap_or(Rectangle { width: 0.0, height: 0.0, ..shown });
                lines_of(&p, *position * (group * *transformation), shown, *color, n, &mut lines, &mut out);
            }
        }
    }
    for l in &lines {
        // Up and down a page scrolls; sideways nothing brings the rest back.
        // Except in a row made to be moved sideways (the pages of a slim window).
        if l.typed || rows.0.iter().any(|b| b.contains(l.at.center())) {
            continue;
        }
        let seen = l.at.y >= l.shown.y && l.at.y + l.at.height <= l.shown.y + l.shown.height;
        if seen && l.at.x < l.shown.x + l.shown.width && (l.at.x < l.shown.x - 1.0 || l.at.x + l.at.width > l.shown.x + l.shown.width + 1.0) {
            out.push(format!("runs out of its place: {:?} ends at {:.0}, room to {:.0}", l.words, l.at.x + l.at.width, l.shown.x + l.shown.width));
        }
        if seen && (l.at.x < 3.0 || l.at.x + l.at.width > size.width - 3.0) {
            out.push(format!("touches the window's edge: {:?}", l.words));
        }
        if l.size < 11.0 {
            out.push(format!("too small ({}): {:?}", l.size, l.words));
        }
    }
    // Panels that hide what they are over.
    let panels: Vec<(usize, Rectangle)> = r
        .layers()
        .iter()
        .enumerate()
        .flat_map(|(n, l)| l.quads.iter().filter(|(_, b)| !matches!(b, iced::Background::Color(c) if c.a < 0.6)).map(move |(q, _)| (n, q.bounds)))
        .collect();
    for (i, a) in lines.iter().enumerate() {
        for b in &lines[i + 1..] {
            let Some(x) = a.at.intersection(&b.at).and_then(|x| x.intersection(&a.shown)).and_then(|x| x.intersection(&b.shown)) else { continue };
            let hidden = panels.iter().any(|(n, q)| *n > a.layer && *n <= b.layer && x.is_within(q));
            if x.width > 2.0 && x.height > 2.0 && !hidden {
                out.push(format!("on top of each other: {:?} and {:?}", a.words, b.words));
            }
        }
    }

    let report = |mut out: Vec<String>| {
        out.sort();
        out.dedup();
        out.into_iter().map(|f| format!("{name} at {:.0} by {:.0}: {f}", size.width, size.height)).collect()
    };
    // Colours are the same at every size, and drawing takes a while.
    let pictures = std::env::var("LOOKS_DIR").ok();
    if pictures.is_none() && size.width != SIZES[1].0 && size.width > 540.0 {
        return report(out);
    }
    // Drawn for real: is what is behind the words far enough from their colour?
    let (w, h) = (size.width as u32, size.height as u32);
    let (mut px, mut mask) = (tiny_skia::Pixmap::new(w, h).unwrap(), tiny_skia::Mask::new(w, h).unwrap());
    let none: [&str; 0] = [];
    r.draw(&mut px.as_mut(), &mut mask, &Viewport::with_physical_size(Size::new(w, h), 1.0), &[window], crate::style::VOID, &none);
    // What an open sheet dims is dim on purpose.
    let sheet = r.layers().iter().rposition(|l| l.quads.iter().any(|(q, _)| q.bounds.width >= size.width && q.bounds.height >= size.height));
    for l in &lines {
        let Some(v) = l.at.intersection(&l.shown).filter(|v| v.height > l.at.height * 0.9 && v.width > 4.0) else { continue };
        // What the words stand on, just above and below them (the software
        // renderer keeps its colours blue first).
        let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
        for y in [v.y - 2.0, v.y + v.height + 1.0] {
            for x in (v.x as u32..(v.x + v.width) as u32).step_by(3) {
                if let Some(p) = (y >= 0.0).then(|| px.pixel(x, y as u32)).flatten() {
                    sum = [sum[0] + p.blue() as f32, sum[1] + p.green() as f32, sum[2] + p.red() as f32];
                    n += 255.0;
                }
            }
        }
        if n == 0.0 {
            continue;
        }
        let back = sum.map(|c| c / n);
        let mix = |c: f32, b: f32| c * l.color.a + b * (1.0 - l.color.a);
        let k = contrast([mix(l.color.r, back[0]), mix(l.color.g, back[1]), mix(l.color.b, back[2])], back);
        if k < 3.0 && sheet.is_none_or(|n| l.layer > n) {
            out.push(format!("hard to read ({k:.1} to 1): {:?}", l.words));
        }
    }
    if let Some(dir) = pictures {
        let _ = std::fs::create_dir_all(&dir);
        px.data_mut().chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let _ = px.save_png(format!("{dir}/{}-{w}x{h}.png", name.replace(['/', ' '], "_")));
    }
    report(out)
}

/// The words on this screen that show without scrolling or pressing.
pub fn words<M: 'static>(size: Size, view: Element<'_, M>) -> Vec<String> {
    use iced::advanced::Renderer as _;
    use iced_runtime::user_interface::{Cache, UserInterface};
    fonts();
    let mut r: iced::Renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(crate::style::BODY, Pixels(16.0)));
    r.clear();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut r);
    ui.draw(&mut r, &crate::style::theme(), &renderer::Style { text_color: crate::style::TEXT }, mouse::Cursor::Unavailable);
    let iced::Renderer::Secondary(r) = &mut r else { unreachable!() };
    let mut out = Vec::new();
    for item in r.layers().iter().flat_map(|l| &l.text) {
        for t in item.as_slice() {
            let Text::Paragraph { paragraph, position, .. } = t else { continue };
            if let Some(p) = paragraph.upgrade().filter(|p| position.y + p.min_bounds().height <= size.height) {
                out.push(p.buffer().lines.iter().map(|l| l.text()).collect::<Vec<_>>().join(" "));
            }
        }
    }
    out
}

/// Fails with the whole list, so one run shows everything there is to fix.
pub fn none(faults: Vec<String>) {
    assert!(faults.is_empty(), "{} things look wrong:\n{}", faults.len(), faults.join("\n"));
}

#[test]
fn what_looks_wrong_is_noticed() {
    use iced::widget::{column, container, row, stack, text, Space};
    let size = Size::new(300.0, 200.0);
    let say = |e: Element<'static, ()>| faults("sample", size, e).join("\n");
    let fine = |t: &'static str| text(t).size(15).color(crate::style::TEXT);
    assert_eq!(say(container(column![fine("One"), fine("Two")]).padding(10).into()), "");
    assert!(say(stack![container(fine("One")).padding(10), container(fine("Two")).padding(12)].into()).contains("on top of each other"));
    assert!(say(row![Space::with_width(280), fine("Nowhere to go").wrapping(iced::widget::text::Wrapping::None)].into()).contains("Nowhere"));
    assert!(say(container(fine("Tiny").size(8)).padding(10).into()).contains("too small"));
    assert!(say(container(fine("Faint").color(crate::style::VOID)).padding(10).into()).contains("hard to read"));
}
