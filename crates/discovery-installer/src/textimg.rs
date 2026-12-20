//! Draw a line of text into a small transparent PNG. Used for the keyboard
//! name on the unlock screen, which has no text rendering of its own that we
//! can rely on that early in startup.

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use discovery_core::util::{Context, Result};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

pub const SPACE_GROTESK_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/SpaceGrotesk-Medium.ttf");
pub const SPACE_GROTESK_LIGHT: &[u8] = include_bytes!("../../../assets/fonts/SpaceGrotesk-Light.ttf");
/// Moonglass's type (5.115): Bai Jamjuree for everything.
pub const BAI: &[u8] = include_bytes!("../../../assets/fonts/BaiJamjuree-Regular.ttf");
pub const BAI_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/BaiJamjuree-Medium.ttf");
pub const BAI_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/BaiJamjuree-SemiBold.ttf");
/// The few signs Bai Jamjuree does not have (● ○ ✓ − and so on): Inter's,
/// cut down to just those.
pub const SYMBOLS: &[u8] = include_bytes!("../../../assets/fonts/InterSymbols-Regular.ttf");
pub const SYMBOLS_BOLD: &[u8] = include_bytes!("../../../assets/fonts/InterSymbols-SemiBold.ttf");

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
    rasterize_with(BAI, text, px, 0.0, rgb)
}

/// A line of text in one colour, `px` in ems as iced's text sizes are, with
/// `tracking` (in ems) between letters, which iced's own text cannot do: the
/// kickers' 0.16em. Returns (width, height, RGBA pixels).
pub fn rasterize_tracked(font_bytes: &[u8], text: &str, px: f32, tracking: f32, rgb: [u8; 3]) -> Result<(u32, u32, Vec<u8>)> {
    let em = FontRef::try_from_slice(font_bytes).map_err(|e| format!("font: {e}"))?;
    let k = em.height_unscaled() / em.units_per_em().unwrap_or(1000.0);
    rasterize_with(font_bytes, text, px * k, tracking * px, rgb)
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

/// A line of text filled with the palette gradient (`stops`, first colour to
/// third, left to right), for the screen headline. `px` is the size in ems, as iced's text sizes
/// are. Returns (width, height, RGBA pixels, baseline from the top).
pub fn rasterize_aurora(font_bytes: &[u8], text: &str, px: f32, stops: [[u8; 3]; 3]) -> Result<(u32, u32, Vec<u8>)> {
    let font = FontRef::try_from_slice(font_bytes).map_err(|e| format!("font: {e}"))?;
    let em = font.units_per_em().unwrap_or(1000.0);
    let scale = PxScale::from(px * font.height_unscaled() / em);
    let sf = font.as_scaled(scale);
    let pad = (px * 0.08).ceil();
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
    let f = |c: [u8; 3]| c.map(|v| v as f32);
    let stops_: [(f32, [f32; 3]); 3] = [(0.0, f(stops[0])), (0.5, f(stops[1])), (1.0, f(stops[2]))];
    let at = |t: f32| -> [u8; 3] {
        let (a, b) = if t <= 0.5 { (stops_[0], stops_[1]) } else { (stops_[1], stops_[2]) };
        let k = ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
        [0, 1, 2].map(|i| (a.1[i] + (b.1[i] - a.1[i]) * k).round() as u8)
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    for g in glyphs {
        let Some(outline) = font.outline_glyph(g) else { continue };
        let b = outline.px_bounds();
        outline.draw(|gx, gy, cov| {
            let px_ = gx as i32 + b.min.x as i32;
            let py = gy as i32 + b.min.y as i32;
            if px_ < 0 || py < 0 || px_ >= w as i32 || py >= h as i32 {
                return;
            }
            let i = ((py as u32 * w + px_ as u32) * 4) as usize;
            let c = at(px_ as f32 / w.max(2) as f32);
            let a = (cov.clamp(0.0, 1.0) * 255.0) as u8;
            if a >= buf[i + 3] {
                buf[i..i + 3].copy_from_slice(&c);
                buf[i + 3] = a;
            }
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
    fn draws_aurora_text() {
        let (w, h, buf) = rasterize_aurora(BAI_SEMIBOLD, "Good Evening", 30.0, [[0xBD, 0xF5, 0xEE], [0xB4, 0xC0, 0xFF], [0xE3, 0xC2, 0xF2]]).unwrap();
        assert!(w > 150 && w < 260, "{w}");
        assert!(h >= 34 && h <= 50, "{h}");
        // Selenite: mint on the left, lilac on the right.
        let inked: Vec<(u32, &[u8])> = buf.chunks(4).enumerate().filter(|(_, p)| p[3] == 255).map(|(i, p)| (i as u32 % w, p)).collect();
        let left = inked.iter().min_by_key(|(x, _)| *x).unwrap().1;
        let right = inked.iter().max_by_key(|(x, _)| *x).unwrap().1;
        assert!(left[1] > left[2], "{left:?}");
        assert!(right[2] > right[1], "{right:?}");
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
