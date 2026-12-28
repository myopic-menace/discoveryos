//! The sun coming up over the edge of a planet (`assets/space/sunrise.png`,
//! drawn by `tools/make-sunrise.py`), Ev's pick. The installer's Star Path
//! (star_path.rs) ends on it; Ground Control's Home had it until 5.152.

use iced::advanced::image as pic;
use iced::widget::image::Handle;
use iced::{Point, Size};
use std::sync::LazyLock;

/// The art's size, in its own units.
pub(crate) const W: f32 = 1440.0;
pub(crate) const H: f32 = 1200.0;
/// The top of the planet's edge, and where the sun is along it.
const EDGE: f32 = 500.0;
pub(crate) const SUN: f32 = 1130.0;

// ---------------------------------------------------------------- colour

/// A fixed pattern that hides the steps between dark colours (ordered dither).
fn dither(x: usize, y: usize) -> f32 {
    const BAYER: [[f32; 4]; 4] = [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];
    BAYER[y % 4][x % 4] / 16.0 - 0.47
}

fn byte(v: f32, d: f32) -> u8 {
    (v * 255.0 + d).round().clamp(0.0, 255.0) as u8
}

// ---------------------------------------------------------------- the pictures

/// Width, height and pixels.
pub(crate) struct Pixels(pub usize, pub usize, pub Vec<u8>);

pub(crate) fn read(data: &[u8]) -> Option<Pixels> {
    let mut r = png::Decoder::new(data).read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    Some(Pixels(info.width as usize, info.height as usize, buf))
}

/// The art.
pub(crate) static SUNRISE: LazyLock<Option<Handle>> = LazyLock::new(|| {
    let Pixels(w, h, rgb) = read(include_bytes!("../../../assets/space/sunrise.png"))?;
    let rgba = rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect::<Vec<u8>>();
    Some(Handle::from_rgba(w as u32, h as u32, rgba))
});

// ---------------------------------------------------------------- how it lies in the window

pub(crate) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Where the art's top left corner goes, and its scale, for it to cover the
/// whole window whatever its shape, with the top of the planet's edge at
/// `edge` and the sun well to the right.
pub(crate) fn cover(window: Size, edge: f32) -> (Point, f32) {
    let Size { width: w, height: h } = window;
    let scale = (w / 1400.0).max(edge / EDGE).max((h - edge) / (H - EDGE));
    let x = (w * 0.8 - SUN * scale).clamp((w - W * scale).min(0.0), 0.0);
    (Point::new(x, edge - EDGE * scale), scale)
}

/// A small picture of black to lay over the art, letting through as much
/// light as `light` says at each place in the window.
pub(crate) fn veil(window: Size, light: impl Fn(f32, f32) -> f32) -> Handle {
    let (w, h) = ((window.width / 4.0).ceil().max(1.0), (window.height / 4.0).ceil().max(1.0));
    let mut out = Vec::with_capacity((w * h * 4.0) as usize);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let l = light((x as f32 + 0.5) / w * window.width, (y as f32 + 0.5) / h * window.height);
            out.extend([0, 0, 0, byte(1.0 - l, dither(x, y))]);
        }
    }
    Handle::from_rgba(w as u32, h as u32, out)
}

pub(crate) fn picture(handle: Handle) -> pic::Image<Handle> {
    pic::Image { handle, filter_method: pic::FilterMethod::Linear, rotation: iced::Radians(0.0), opacity: 1.0, snap: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_opens_in_its_shape() {
        let Pixels(w, h, px) = read(include_bytes!("../../../assets/space/sunrise.png")).unwrap();
        assert_eq!(px.len(), w * h * 3);
        assert!((w as f32 / h as f32 - W / H).abs() < 0.005, "{w}x{h}");
        assert!(w <= 2048 && h <= 2048, "larger would be cut in pieces on the graphics card");
    }
}
