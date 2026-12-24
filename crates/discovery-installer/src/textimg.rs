//! Draw a line of text into a small transparent PNG. Used for the keyboard
//! name on the unlock screen, which has no text rendering of its own that we
//! can rely on that early in startup.

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use discovery_core::util::{Context, Result};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

/// Duskfall's type (5.120): Jost for everything, 300 for numbers, 400 for
/// titles and body, 500 to 600 for labels and actions.
pub const JOST_LIGHT: &[u8] = include_bytes!("../../../assets/fonts/Jost-Light.ttf");
pub const JOST: &[u8] = include_bytes!("../../../assets/fonts/Jost-Regular.ttf");
/// For *emphasis* in answers: without it the words came out in whatever
/// slanted font the computer had (5.149).
pub const JOST_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/Jost-Italic.ttf");
pub const JOST_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Jost-Medium.ttf");
pub const JOST_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Jost-SemiBold.ttf");
/// Jost with 0.16em after every letter ("Jost Tracked"): Duskfall's uppercase
/// headings, labels and buttons are tracked, and iced's text has no letter
/// spacing of its own. Made from Jost by widening every glyph's advance.
pub const JOST_TRACKED: &[u8] = include_bytes!("../../../assets/fonts/JostTracked-Regular.ttf");
pub const JOST_TRACKED_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/JostTracked-Medium.ttf");
pub const JOST_TRACKED_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/JostTracked-SemiBold.ttf");
/// Every font the windows load.
pub const FONTS: [&[u8]; 10] = [JOST_LIGHT, JOST, JOST_MEDIUM, JOST_SEMIBOLD, JOST_TRACKED, JOST_TRACKED_MEDIUM, JOST_TRACKED_SEMIBOLD, SYMBOLS, SYMBOLS_BOLD, JOST_ITALIC];
/// The few signs Jost does not have (● ○ ✓ ✗ and so on): Inter's, cut
/// down to just those.
pub const SYMBOLS: &[u8] = include_bytes!("../../../assets/fonts/InterSymbols-Regular.ttf");
pub const SYMBOLS_BOLD: &[u8] = include_bytes!("../../../assets/fonts/InterSymbols-SemiBold.ttf");

/// Returns (width, height, RGBA pixels).
pub fn rasterize(text: &str, px: f32, rgb: [u8; 3]) -> Result<(u32, u32, Vec<u8>)> {
    rasterize_with(JOST, text, px, 0.0, rgb)
}

fn rasterize_with(font_bytes: &[u8], text: &str, px: f32, gap: f32, rgb: [u8; 3]) -> Result<(u32, u32, Vec<u8>)> {
    let font = FontRef::try_from_slice(font_bytes).map_err(|e| format!("font: {e}"))?;
    let scale = PxScale::from(px);
    let sf = font.as_scaled(scale);
    let pad = 2.0f32;
    let mut x = pad;
    let mut prev = None;
    let mut glyphs = Vec::new();
    for ch in text.chars() {
        let id = sf.glyph_id(ch);
        if let Some(p) = prev {
            x += sf.kern(p, id);
        }
        glyphs.push(id.with_scale_and_position(scale, point(x, pad + sf.ascent())));
        x += sf.h_advance(id) + if ch == ' ' { 0.0 } else { gap };
        prev = Some(id);
    }
    let x = if gap > 0.0 { x - gap } else { x };
    let w = (x + pad).ceil().max(1.0) as u32;
    let h = (sf.ascent() - sf.descent() + 2.0 * pad).ceil().max(1.0) as u32;
    let mut buf = vec![0u8; (w * h * 4) as usize];
    for g in glyphs {
        let Some(outline) = font.outline_glyph(g) else { continue };
        let b = outline.px_bounds();
        outline.draw(|gx, gy, cov| {
            let px = gx as i32 + b.min.x as i32;
            let py = gy as i32 + b.min.y as i32;
            if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
                return;
            }
            let i = ((py as u32 * w + px as u32) * 4) as usize;
            let a = (cov.clamp(0.0, 1.0) * 255.0) as u8;
            buf[i] = rgb[0];
            buf[i + 1] = rgb[1];
            buf[i + 2] = rgb[2];
            buf[i + 3] = buf[i + 3].max(a);
        });
    }
    Ok((w, h, buf))
}

pub fn render_label(text: &str, px: f32, rgb: [u8; 3], out: &Path) -> Result<()> {
    let (w, h, buf) = rasterize(text, px, rgb)?;
    let file = File::create(out).ctx(format!("cannot write {}", out.display()))?;
    let mut enc = png::Encoder::new(BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&buf).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_text() {
        let (w, h, buf) = rasterize("Keyboard: English (Colemak)", 17.0, [169, 181, 202]).unwrap();
        assert!(w > 120 && w < 320, "{w}");
        assert!(h >= 20 && h <= 30, "{h}");
        let inked = buf.chunks(4).filter(|p| p[3] > 128).count();
        assert!(inked > 300, "{inked}");
        let (w2, _, _) = rasterize("Keyboard: French (AZERTY)", 17.0, [0, 0, 0]).unwrap();
        assert!(w2 != w);
    }

    #[test]
    fn writes_png() {
        let p = std::env::temp_dir().join(format!("discovery-label-{}.png", std::process::id()));
        render_label("Keyboard: English (US)", 17.0, [169, 181, 202], &p).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
        let _ = std::fs::remove_file(p);
    }
}
