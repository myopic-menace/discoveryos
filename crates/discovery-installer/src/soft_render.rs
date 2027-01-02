//! Checks of the software renderer (vendor/iced_tiny_skia). It draws these
//! windows in virtual machines and on computers without a working graphics
//! driver, and iced 0.13.0's had three faults there: drawings (icons, the
//! health ring) were left out, they landed in the wrong place on a scaled
//! screen, and shadows grew darker with every change inside their box.

use iced_tiny_skia::core::renderer::Quad;
use iced_tiny_skia::core::{Border, Color, Font, Pixels, Point, Rectangle, Renderer as _, Shadow, Size, Vector};
use iced_tiny_skia::graphics::geometry::frame::Backend as _;
use iced_tiny_skia::graphics::geometry::Renderer as _;
use iced_tiny_skia::graphics::Viewport;

const NIGHT: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
const DARK: [u8; 3] = [0, 0, 0];
const WHITE: [u8; 3] = [255, 255, 255];

/// A window of `w` by `h` points on a screen scaled by `scale`.
struct Screen {
    renderer: iced_tiny_skia::Renderer,
    pixels: tiny_skia::Pixmap,
    mask: tiny_skia::Mask,
    viewport: Viewport,
    whole: Rectangle,
}

impl Screen {
    fn new(w: u32, h: u32, scale: f64) -> Screen {
        let (pw, ph) = ((w as f64 * scale) as u32, (h as f64 * scale) as u32);
        Screen {
            renderer: iced_tiny_skia::Renderer::new(Font::default(), Pixels(16.0)),
            pixels: tiny_skia::Pixmap::new(pw, ph).unwrap(),
            mask: tiny_skia::Mask::new(pw, ph).unwrap(),
            viewport: Viewport::with_physical_size(Size::new(pw, ph), scale),
            whole: Rectangle::with_size(Size::new(w as f32, h as f32)),
        }
    }

    /// Draw what was handed to the renderer again, in this part of the window only.
    fn redraw(&mut self, part: Rectangle) {
        let none: [&str; 0] = [];
        self.renderer.draw(&mut self.pixels.as_mut(), &mut self.mask, &self.viewport, &[part], NIGHT, &none);
    }

    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let p = self.pixels.pixel(x, y).unwrap();
        [p.red(), p.green(), p.blue()]
    }
}

/// A white square of 20, as an icon's drawing would be handed over.
fn square() -> iced_tiny_skia::Geometry {
    let mut f = iced_tiny_skia::geometry::Frame::new(Size::new(20.0, 20.0));
    f.fill_rectangle(Point::ORIGIN, Size::new(20.0, 20.0), Color::WHITE);
    f.into_geometry()
}

fn part(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
    Rectangle::new(Point::new(x, y), Size::new(w, h))
}

#[test]
fn a_drawing_away_from_the_corner_is_drawn() {
    let mut s = Screen::new(200, 120, 1.0);
    s.renderer.with_translation(Vector::new(100.0, 60.0), |r| r.draw_geometry(square()));
    // Only its own part of the window is redrawn, as when it has just changed.
    s.redraw(part(90.0, 50.0, 60.0, 60.0));
    assert_eq!(s.at(110, 70), WHITE, "the drawing is there");
    assert_eq!(s.at(95, 55), DARK, "and only where it belongs");
    assert_eq!(s.at(125, 85), DARK);
}

#[test]
fn a_drawing_lands_in_its_place_on_a_scaled_screen() {
    let mut s = Screen::new(200, 120, 2.0);
    s.renderer.with_translation(Vector::new(100.0, 60.0), |r| r.draw_geometry(square()));
    s.redraw(s.whole);
    // 100, 60 on a screen at 200% is 200, 120 in pixels, and the square is 40 wide there.
    assert_eq!(s.at(220, 140), WHITE);
    assert_eq!(s.at(235, 155), WHITE);
    assert_eq!(s.at(110, 70), DARK, "not where only its size was scaled");
    assert_eq!(s.at(245, 140), DARK);
}

#[test]
fn a_shadow_is_drawn_once_and_only_outside_its_box() {
    let mut s = Screen::new(200, 120, 1.0);
    // A see-through box at 60, 40 (80 by 40) with a soft white glow round it.
    let glow = Shadow { color: Color { a: 0.5, ..Color::WHITE }, offset: Vector::new(0.0, 0.0), blur_radius: 10.0 };
    s.renderer.fill_quad(Quad { bounds: part(60.0, 40.0, 80.0, 40.0), border: Border::default(), shadow: glow }, Color::TRANSPARENT);
    s.redraw(s.whole);
    let (inside, below) = (s.at(100, 60), s.at(100, 83));
    assert_eq!(inside, DARK, "nothing of the shadow under the box itself");
    assert!(below[0] > 20 && below[0] < 140, "the glow shows beside the box: {below:?}");
    // Something small changes inside the box, twice: the glow stays as it was.
    for _ in 0..2 {
        s.redraw(part(90.0, 50.0, 10.0, 10.0));
    }
    assert_eq!(s.at(100, 83), below, "the glow did not grow stronger");
    assert_eq!(s.at(100, 60), inside);
    // A part beside the box is redrawn: its piece of the glow comes back.
    s.redraw(part(90.0, 81.0, 20.0, 6.0));
    assert_eq!(s.at(100, 83), below, "the glow is drawn again where only it is seen");
    assert_eq!(s.at(100, 95), DARK, "and it ends where it should");
}

/// Words as the list of apps has them: aligned to the right, ending where the button begins.
fn words(content: &str) -> iced_tiny_skia::graphics::text::Paragraph {
    use iced_tiny_skia::core::alignment::{Horizontal, Vertical};
    use iced_tiny_skia::core::text::{LineHeight, Paragraph as _, Shaping, Text, Wrapping};
    iced_tiny_skia::graphics::text::font_system().write().unwrap().load_font(crate::textimg::JOST.into());
    iced_tiny_skia::graphics::text::Paragraph::with_text(Text {
        content,
        bounds: Size::new(300.0, 40.0),
        size: Pixels(16.0),
        line_height: LineHeight::default(),
        font: crate::style::BODY,
        horizontal_alignment: Horizontal::Right,
        vertical_alignment: Vertical::Top,
        shaping: Shaping::Basic,
        wrapping: Wrapping::None,
    })
}

#[test]
fn words_aligned_to_the_right_are_redrawn_from_their_first_letter() {
    use iced_tiny_skia::core::text::{Paragraph as _, Renderer as _};
    let p = words("Like Microsoft Office");
    let wide = p.min_bounds().width;
    assert!(wide > 80.0, "the words have a width: {wide}");
    // They end at 350 in a window 400 wide: less room after them than they are wide.
    let text = iced_tiny_skia::graphics::text::Text::Paragraph {
        paragraph: p.downgrade(),
        position: Point::new(350.0, 20.0),
        color: Color::WHITE,
        clip_bounds: part(0.0, 0.0, 400.0, 80.0),
        transformation: iced_tiny_skia::core::Transformation::IDENTITY,
    };
    let place = text.visible_bounds().unwrap();
    assert!((place.x - (350.0 - wide)).abs() < 0.1 && (place.width - wide).abs() < 0.1, "all of it changes: {place:?}");
    // Only their own place is redrawn, and they are in it.
    let mut s = Screen::new(400, 80, 1.0);
    s.renderer.fill_paragraph(&p, Point::new(350.0, 20.0), Color::WHITE, part(0.0, 0.0, 400.0, 80.0));
    s.redraw(part(350.0 - wide, 20.0, wide - 5.0, 24.0));
    assert!(s.pixels.pixels().iter().any(|p| p.red() > 120), "the words are drawn");
}
