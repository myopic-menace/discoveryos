//! What "Show it once" (localai_show.rs) needs of the eyes and the bar that
//! using the computer has: pictures, the bar while it watches, and a question
//! about a picture that doesn't end when the person moves their mouse.

use super::*;
use image::DynamicImage;

/// A picture of the whole desktop.
pub fn whole_picture() -> Option<DynamicImage> {
    let run = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let png = picture(&run.join("discovery-computer"), PICTURE_SECONDS, None, &mut || {}).ok()?;
    image::load_from_memory_with_format(&png, image::ImageFormat::Png).ok()
}

/// The part of it that shows one screen, without the bar at its top.
pub fn one_screen(img: &DynamicImage, all: &[Screen], s: Option<&Screen>) -> DynamicImage {
    let Some(s) = s else { return img.clone() };
    let (l, t, w, h) = part_of(all, s, img.width(), img.height());
    let mut one = img.crop_imm(l, t, w, h).to_rgb8();
    let k = w as f64 / s.w.max(1.0);
    let half = (BAR_PLACE.0 as f64 / 2.0 * k) as u32;
    let mid = w / 2;
    for y in 0..((BAR_PLACE.1 as f64 * k) as u32).min(h) {
        for x in mid.saturating_sub(half)..(mid + half).min(w) {
            one.put_pixel(x, y, image::Rgb([90, 90, 90]));
        }
    }
    DynamicImage::ImageRgb8(one)
}

fn jpeg(img: &DynamicImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    match img.to_rgb8().write_to(&mut out, image::ImageOutputFormat::Jpeg(82)) {
        Ok(()) => out.into_inner(),
        Err(_) => Vec::new(),
    }
}

/// As the model gets it, with a tiny one to compare it by.
pub fn small_picture(img: &DynamicImage) -> crate::localai_show::Pic {
    let (w, h) = shown_at(img.width(), img.height());
    crate::localai_show::Pic { jpg: jpeg(&img.resize_exact(w, h, image::imageops::FilterType::Triangle)), tiny: img.thumbnail_exact(GLANCE.0, GLANCE.1).to_rgb8().into_raw() }
}

pub fn same_tiny(a: &[u8], b: &[u8]) -> bool {
    same_screen(a, b)
}

/// The piece of a picture around a place on the desktop, with a red ring there.
pub fn ringed(img: &DynamicImage, all: &[Screen], x: i32, y: i32) -> Vec<u8> {
    let least = |f: fn(&Screen) -> f64| all.iter().map(f).fold(f64::MAX, f64::min);
    let most = |f: fn(&Screen) -> f64| all.iter().map(f).fold(f64::MIN, f64::max);
    if all.is_empty() || img.width() < 2 || img.height() < 2 {
        return Vec::new();
    }
    let (x0, y0) = (least(|s| s.x), least(|s| s.y));
    let k = img.width() as f64 / (most(|s| s.x + s.w) - x0).max(1.0);
    let (px, py) = ((x as f64 - x0) * k, (y as f64 - y0) * k);
    if px < 0.0 || py < 0.0 || px >= img.width() as f64 || py >= img.height() as f64 {
        return Vec::new();
    }
    let (w, h) = (((760.0 * k) as u32).clamp(2, img.width()), ((500.0 * k) as u32).clamp(2, img.height()));
    let from = |p: f64, size: u32, part: u32| ((p - part as f64 / 2.0).max(0.0) as u32).min(size - part);
    let (l, t) = (from(px, img.width(), w), from(py, img.height(), h));
    let mut part = img.crop_imm(l, t, w, h).to_rgb8();
    let (cx, cy) = (px - l as f64, py - t as f64);
    let (inner, outer) = (17.0 * k, 21.0 * k);
    for (i, j, p) in part.enumerate_pixels_mut() {
        let d = ((i as f64 - cx).powi(2) + (j as f64 - cy).powi(2)).sqrt();
        if d >= inner && d <= outer {
            *p = image::Rgb([255, 0, 0]);
        }
    }
    jpeg(&DynamicImage::ImageRgb8(part).resize_exact(960, 960 * h / w, image::imageops::FilterType::CatmullRom))
}

/// Is this place under the bar, on that screen?
pub fn where_bar_is(s: &Screen, x: i32, y: i32) -> bool {
    (y as f64) < s.y + BAR_PLACE.1 as f64 && (x as f64 - s.x - s.w / 2.0).abs() < BAR_PLACE.0 as f64 / 2.0
}

pub fn clear_stop() {
    let _ = fs::remove_file(stop_file());
}

pub fn was_stopped(stop: &AtomicBool) -> bool {
    stopped(stop)
}

/// The open windows, by the names of their apps.
pub fn open_windows(known: &[apps::App]) -> Option<Vec<Win>> {
    named_windows(known)
}

pub fn displays() -> Vec<Screen> {
    screens_now()
}

/// Wait until Local AI's own window is out of the way.
pub fn until_window_gone(stop: &AtomicBool) {
    let began = std::time::Instant::now();
    while WINDOW.load(Ordering::Relaxed) && began.elapsed().as_secs() < 5 && !stopped(stop) {
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BarSays {
    Done,
    Cancel,
    Gone,
}

/// The bar while it watches: what it does, Cancel and Done.
pub struct WatchBar(Bar);

impl WatchBar {
    pub fn open() -> Option<WatchBar> {
        Bar::open(&BarLine { watching: true, ..Default::default() }).map(WatchBar)
    }
    /// How many things were seen so far.
    pub fn seen(&mut self, n: usize) {
        self.0.say(&BarLine { watching: true, step: n, ..Default::default() });
    }
    pub fn pressed(&mut self) -> Option<BarSays> {
        use std::sync::mpsc::TryRecvError;
        match self.0.says.try_recv() {
            Ok(w) if w == "done" => Some(BarSays::Done),
            Ok(w) if w == "cancel" => Some(BarSays::Cancel),
            Err(TryRecvError::Disconnected) => Some(BarSays::Gone),
            _ => None,
        }
    }
    pub fn end(self) {
        self.0.end();
    }
}

/// A model on this computer that is asked about pictures.
pub struct Still<'a> {
    pub model: String,
    pub stop: &'a AtomicBool,
}

impl crate::localai_show::Asked for Still<'_> {
    fn about(&mut self, question: &str, jpgs: &[&[u8]], form: &Value) -> Option<Value> {
        let pics: Vec<String> = jpgs.iter().map(|j| localai::base64_pub(j)).collect();
        let mut messages = vec![json!({ "role": "user", "content": question, "images": pics })];
        if self.model.starts_with("qwen3-vl") && !self.model.contains("instruct") {
            messages.push(json!({ "role": "assistant", "content": "</think>\n\n" }));
        }
        let body = Look { model: &self.model, messages, stream: true, think: json!(false), format: form, options: json!({ "num_ctx": 16384, "num_predict": 500, "temperature": 0.1 }), keep_alive: "10m" };
        let (mut out, whole) = (String::new(), AtomicBool::new(false));
        localai::stream_lines_until(&format!("{}/api/chat", localai::OLLAMA), &[], &body, self.stop, &whole, &mut |l| {
            if let Ok(v) = serde_json::from_str::<Value>(l) {
                out.push_str(v["message"]["content"].as_str().unwrap_or(""));
                if out.trim_end().ends_with('}') && serde_json::from_str::<Value>(&out).is_ok() {
                    whole.store(true, Ordering::Relaxed);
                }
            }
        })
        .ok()?;
        serde_json::from_str(out.trim()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_is_where_the_mouse_was_and_the_bar_is_gone() {
        let screens = [Screen { w: 1000.0, h: 600.0, scale: 2.0, main: true, ..Default::default() }, Screen { x: 1000.0, w: 1000.0, h: 600.0, scale: 2.0, ..Default::default() }];
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(4000, 1200, image::Rgb([255, 255, 255])));
        let jpg = ringed(&img, &screens, 1500, 300);
        let part = image::load_from_memory(&jpg).unwrap().to_rgb8();
        assert_eq!(part.width(), 960);
        let red: Vec<(u32, u32)> = part.enumerate_pixels().filter(|(_, _, p)| p[0] > 200 && p[1] < 90).map(|(x, y, _)| (x, y)).collect();
        let mid = |f: fn(&(u32, u32)) -> u32| red.iter().map(f).sum::<u32>() / red.len() as u32;
        assert!(mid(|p| p.0).abs_diff(480) < 4 && mid(|p| p.1).abs_diff(part.height() / 2) < 4);
        assert!(ringed(&img, &screens, -5, 10).is_empty());
        let one = one_screen(&img, &screens, Some(&screens[1])).to_rgb8();
        assert_eq!((one.dimensions(), one.get_pixel(1000, 20)[0], one.get_pixel(1000, 900)[0]), ((2000, 1200), 90, 255));
        assert!(where_bar_is(&screens[1], 1500, 40) && !where_bar_is(&screens[1], 1500, 300) && !where_bar_is(&screens[1], 1020, 40));
    }
}
