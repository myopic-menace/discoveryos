//! Whole files: PDFs put together and taken apart, photos, a zip.
use super::*;
use image::GenericImageView;

fn pages_of(p: &Path) -> Vec<String> {
    let o = std::process::Command::new("pdftotext").arg("-layout").arg(p).arg("-").output().unwrap();
    let t = String::from_utf8_lossy(&o.stdout).to_lowercase();
    t.trim_end_matches('\u{c}').split('\u{c}').map(|x| x.split_whitespace().collect::<Vec<_>>().join(" ")).collect()
}

fn photo(s: &Stage, name: &str, w: u32, h: u32) -> PathBuf {
    let p = s.home.join(name);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x / 9 * 7 % 256) as u8, (y / 7 * 5 % 256) as u8, ((x * y) % 251) as u8])).save(&p).unwrap();
    p
}

fn one(g: &Got, e: &str) -> Result<PathBuf, Wrong> {
    let all: Vec<&PathBuf> = g.files.iter().filter(|f| f.extension().is_some_and(|x| x == e)).collect();
    match all[..] { [f] => Ok(f.clone()), _ => Err(vec![format!("{} {e} files", all.len())]) }
}

fn chapter(s: &Stage, name: &str, words: &[&str]) -> PathBuf {
    s.office(name, &format!("<html><body>{}</body></html>", words.iter().enumerate().map(|(i, w)| format!("<p{}>{w}</p>", if i > 0 { " style='page-break-before:always'" } else { "" })).collect::<String>()))
}

pub(super) const JOBS: &[Job] = &[
    ("handy-join-pdfs", |s| {
        let (a, b) = (chapter(s, "Documents/Lease.pdf", &["The lease", "Its second page"]), chapter(s, "Documents/House rules.pdf", &["The house rules"]));
        let g = s.ask_with("Can you combine these two into one PDF? The lease goes first.", &[b, a]);
        match one(&g, "pdf") {
            Ok(f) => { let p = pages_of(&f); if p == ["the lease", "its second page", "the house rules"] { vec![] } else { vec![format!("wrong: {p:?}")] } }
            Err(w) => w,
        }
    }),
    ("handy-some-pages", |s| {
        let a = chapter(s, "Documents/Contract.pdf", &["First page", "Second page", "Third page", "Fourth page", "Fifth page"]);
        let g = s.ask_with("I only need pages 2 to 4 of this as a separate PDF.", &[a]);
        match one(&g, "pdf") {
            Ok(f) => { let p = pages_of(&f); if p == ["second page", "third page", "fourth page"] { vec![] } else { vec![format!("wrong: {p:?}")] } }
            Err(w) => w,
        }
    }),
    ("handy-page-out", |s| {
        let a = chapter(s, "Documents/Scan.pdf", &["First page", "An empty ad", "Third page"]);
        let g = s.ask_with("Take page 2 out of this PDF please.", &[a]);
        match one(&g, "pdf") {
            Ok(f) => { let p = pages_of(&f); if p == ["first page", "third page"] { vec![] } else { vec![format!("wrong: {p:?}")] } }
            Err(w) => w,
        }
    }),
    ("handy-photo-small", |s| {
        let a = photo(s, "Pictures/Garden.jpg", 2400, 1600);
        let g = s.ask_with("This photo is too big for the web form. Make it smaller than 300 KB.", &[a]);
        match one(&g, "jpg") {
            Ok(f) => {
                let (n, d) = (fs::metadata(&f).unwrap().len(), image::open(&f).map(|p| p.dimensions()).unwrap_or_default());
                if n <= 300_000 && d.0 > 400 && (d.0 as f64 / d.1 as f64 - 1.5).abs() < 0.02 { vec![] } else { vec![format!("wrong: {n} bytes, {d:?}")] }
            }
            Err(w) => w,
        }
    }),
    ("handy-photos-pdf", |s| {
        let all = [photo(s, "Pictures/Receipt 1.jpg", 600, 900), photo(s, "Pictures/Receipt 2.jpg", 900, 600), photo(s, "Pictures/Receipt 3.jpg", 600, 900)];
        let g = s.ask_with("Put these receipts into one PDF so I can send them in.", &all);
        match one(&g, "pdf") {
            Ok(f) => { let t = std::process::Command::new("pdfinfo").arg(&f).output().unwrap().stdout; let t = String::from_utf8_lossy(&t).replace(' ', ""); if t.contains("Pages:3\n") { vec![] } else { vec![format!("wrong: {t}")] } }
            Err(w) => w,
        }
    }),
    ("handy-png-to-jpg", |s| {
        let a = photo(s, "Pictures/Plan.png", 500, 400);
        let g = s.ask_with("They want this as a JPG.", &[a]);
        match one(&g, "jpg") {
            Ok(f) => if fs::read(&f).unwrap().starts_with(&[0xff, 0xd8]) && image::open(&f).map(|p| p.dimensions()).ok() == Some((500, 400)) { vec![] } else { vec!["wrong: not that picture".into()] },
            Err(w) => w,
        }
    }),
    ("handy-zip", |s| {
        let a = [s.put("Documents/a.txt", "one"), s.put("Documents/b.csv", "x,y\n1,2\n"), photo(s, "Pictures/c.png", 40, 40)];
        let g = s.ask_with("Zip these up for me so I can mail them.", &a);
        match one(&g, "zip") {
            Ok(f) => { let t = std::process::Command::new("unzip").arg("-l").arg(&f).output().unwrap().stdout; must(&String::from_utf8_lossy(&t).to_lowercase(), &["a.txt", "b.csv", "c.png"]) }
            Err(w) => w,
        }
    }),
    ("handy-in-folders", |s| {
        chapter(s, "Documents/Taxes/W2.pdf", &["The W2"]);
        chapter(s, "Documents/Taxes/Interest.pdf", &["The interest"]);
        let g = s.ask("In my Documents/Taxes folder are W2.pdf and Interest.pdf. Merge them into one PDF.");
        match one(&g, "pdf") {
            Ok(f) => { let p = pages_of(&f); if p == ["the w2", "the interest"] { vec![] } else { vec![format!("wrong: {p:?}")] } }
            Err(w) => w,
        }
    }),
];
