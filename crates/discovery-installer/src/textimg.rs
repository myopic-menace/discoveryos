//! Draw a line of text into a small transparent PNG. Used for the keyboard
//! name on the unlock screen, which has no text rendering of its own that we
//! can rely on that early in startup.

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use discovery_core::util::{Context, Result};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

pub const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
pub const INTER_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
pub const SPACE_GROTESK_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/SpaceGrotesk-Medium.ttf");
pub const SPACE_GROTESK_LIGHT: &[u8] = include_bytes!("../../../assets/fonts/SpaceGrotesk-Light.ttf");
/// Northlight's type (5.101): Sora for text, Michroma for the small wide caps.
pub const SORA: &[u8] = include_bytes!("../../../assets/fonts/Sora-Regular.ttf");
pub const SORA_LIGHT: &[u8] = include_bytes!("../../../assets/fonts/Sora-Light.ttf");
pub const SORA_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Sora-SemiBold.ttf");
pub const MICHROMA: &[u8] = include_bytes!("../../../assets/fonts/Michroma-Regular.ttf");

/// How wide a piece of text is in the given font, in pixels.
pub fn text_width(font_bytes: &[u8], text: &str, px: f32) -> f32 {
    let Ok(font) = FontRef::try_from_slice(font_bytes) else { return px * 0.55 * text.chars().count() as f32 };
    // ab_glyph scales by line height; text sizes elsewhere are in ems.
    let em = font.units_per_em().unwrap_or(1000.0);
    let sf = font.as_scaled(PxScale::from(px * font.height_unscaled() / em));
    let mut x = 0.0;
    let mut prev = None;
    for ch in text.chars() {
        let id = sf.glyph_id(ch);
        if let Some(p) = prev {
            x += sf.kern(p, id);
        }
        x += sf.h_advance(id);
        prev = Some(id);
    }
    x
}

/// Returns (width, height, RGBA pixels).
pub fn rasterize(text: &str, px: f32, rgb: [u8; 3]) -> Result<(u32, u32, Vec<u8>)> {
    let font = FontRef::try_from_slice(INTER).map_err(|e| format!("font: {e}"))?;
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
        x += sf.h_advance(id);
        prev = Some(id);
    }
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
        assert!(w > 150 && w < 320, "{w}");
        assert!(h >= 20 && h <= 30, "{h}");
        let inked = buf.chunks(4).filter(|p| p[3] > 128).count();
        assert!(inked > 300, "{inked}");
        let (w2, _, _) = rasterize("Keyboard: French (AZERTY)", 17.0, [0, 0, 0]).unwrap();
        assert!(w2 != w);
    }

    #[test]
    fn measures_text() {
        let w = text_width(SPACE_GROTESK_MEDIUM, "Discovery ", 18.0);
        assert!(w > 85.0 && w < 110.0, "{w}");
        assert!(text_width(SPACE_GROTESK_MEDIUM, "Discovery", 18.0) < w);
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
