//! QR codes, for scanning something off the screen with a phone (Local AI's
//! invitation to a phone). Text of up to about 2,300 bytes, medium error
//! correction, as the standard (ISO/IEC 18004) describes it.

/// Error correction bytes in each block, and how many blocks, for medium
/// error correction, by version (1 to 40).
const EACH: [usize; 40] = [10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28];
const BLOCKS: [usize; 40] = [1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49];

/// The squares of a code: `dark[y][x]`, without the quiet border around it.
#[derive(Debug, Clone, PartialEq)]
pub struct Qr {
    pub dark: Vec<Vec<bool>>,
}

/// Bits a version has for data and error correction together.
fn raw_bits(ver: usize) -> usize {
    let mut n = (16 * ver + 128) * ver + 64;
    if ver >= 2 {
        let a = ver / 7 + 2;
        n -= (25 * a - 10) * a - 55;
        if ver >= 7 {
            n -= 36;
        }
    }
    n
}

fn data_bytes(ver: usize) -> usize {
    raw_bits(ver) / 8 - EACH[ver - 1] * BLOCKS[ver - 1]
}

/// Multiply in the field error correction counts in.
fn times(a: u8, b: u8) -> u8 {
    let mut z = 0u8;
    for i in (0..8).rev() {
        z = (z << 1) ^ if z >> 7 == 1 { 0x1D } else { 0 };
        z ^= ((b >> i) & 1) * a;
    }
    z
}

/// The error correction bytes for one block.
fn correction(data: &[u8], n: usize) -> Vec<u8> {
    let mut div = vec![0u8; n];
    div[n - 1] = 1;
    let mut root = 1u8;
    for _ in 0..n {
        for j in 0..n {
            div[j] = times(div[j], root);
            if j + 1 < n {
                div[j] ^= div[j + 1];
            }
        }
        root = times(root, 2);
    }
    let mut rest = vec![0u8; n];
    for b in data {
        let f = b ^ rest.remove(0);
        rest.push(0);
        for (r, d) in rest.iter_mut().zip(&div) {
            *r ^= times(*d, f);
        }
    }
    rest
}

/// A code for this text, or nothing when it is too long for one.
pub fn encode(text: &str) -> Option<Qr> {
    let bytes = text.as_bytes();
    let ver = (1..=40).find(|v| 4 + if *v < 10 { 8 } else { 16 } + bytes.len() * 8 <= data_bytes(*v) * 8)?;
    // The text, its length before it, then filling.
    let mut bits: Vec<bool> = Vec::new();
    let mut put = |v: usize, n: usize| bits.extend((0..n).rev().map(|i| v >> i & 1 == 1));
    put(4, 4);
    put(bytes.len(), if ver < 10 { 8 } else { 16 });
    for b in bytes {
        put(*b as usize, 8);
    }
    let room = data_bytes(ver) * 8;
    bits.resize((bits.len() + 4).min(room), false);
    bits.resize(bits.len().div_ceil(8) * 8, false);
    let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |a, b| a << 1 | *b as u8)).collect();
    let mut fill = [0xEC, 0x11].iter().cycle();
    while data.len() < room / 8 {
        data.push(*fill.next()?);
    }
    // Shared out over blocks, each with its own error correction, and woven together.
    let (each, blocks) = (EACH[ver - 1], BLOCKS[ver - 1]);
    let all = raw_bits(ver) / 8;
    let (short, shorts) = (all / blocks - each, blocks - all % blocks);
    let (mut parts, mut at) = (Vec::new(), 0);
    for i in 0..blocks {
        let n = short + usize::from(i >= shorts);
        let d = &data[at..at + n];
        parts.push((d, correction(d, each)));
        at += n;
    }
    let mut woven = Vec::with_capacity(all);
    for i in 0..=short {
        woven.extend(parts.iter().filter_map(|(d, _)| d.get(i)));
    }
    for i in 0..each {
        woven.extend(parts.iter().map(|(_, c)| c[i]));
    }
    // The fixed patterns, the data around them, then the mask that reads best.
    let size = ver * 4 + 17;
    let mut c = Drawing { size, dark: vec![vec![false; size]; size], fixed: vec![vec![false; size]; size] };
    c.patterns(ver);
    c.data(&woven);
    let best = (0..8).min_by_key(|m| {
        let mut t = c.clone();
        t.mask(*m);
        t.format(*m);
        t.penalty()
    })?;
    c.mask(best);
    c.format(best);
    Some(Qr { dark: c.dark })
}

#[derive(Clone)]
struct Drawing {
    size: usize,
    dark: Vec<Vec<bool>>,
    fixed: Vec<Vec<bool>>,
}

impl Drawing {
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y][x] = dark;
        self.fixed[y][x] = true;
    }

    fn patterns(&mut self, ver: usize) {
        let s = self.size;
        for i in 0..s {
            self.set(6, i, i % 2 == 0);
            self.set(i, 6, i % 2 == 0);
        }
        for (cx, cy) in [(3, 3), (s - 4, 3), (3, s - 4)] {
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                    if (0..s as i32).contains(&x) && (0..s as i32).contains(&y) {
                        let far = dx.abs().max(dy.abs());
                        self.set(x as usize, y as usize, far != 2 && far != 4);
                    }
                }
            }
        }
        let at = middles(ver);
        let last = at.len().wrapping_sub(1);
        for (i, y) in at.iter().enumerate() {
            for (j, x) in at.iter().enumerate() {
                if (i, j) == (0, 0) || (i, j) == (0, last) || (i, j) == (last, 0) {
                    continue;
                }
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        self.set((*x as i32 + dx) as usize, (*y as i32 + dy) as usize, dx.abs().max(dy.abs()) != 1);
                    }
                }
            }
        }
        // Kept free for now; written once the mask is known.
        self.format(0);
        if ver >= 7 {
            let mut rem = ver;
            for _ in 0..12 {
                rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
            }
            let v = ver << 12 | rem;
            for i in 0..18 {
                let (a, b, dark) = (s - 11 + i % 3, i / 3, v >> i & 1 == 1);
                self.set(a, b, dark);
                self.set(b, a, dark);
            }
        }
    }

    /// Which mask was used, twice, around the corner squares.
    fn format(&mut self, mask: usize) {
        let data = mask; // Medium error correction is 00.
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        let v = (data << 10 | rem) ^ 0x5412;
        let bit = |i: usize| v >> i & 1 == 1;
        let s = self.size;
        for i in 0..6 {
            self.set(8, i, bit(i));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 {
            self.set(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set(s - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set(8, s - 15 + i, bit(i));
        }
        self.set(8, s - 8, true);
    }

    /// The bits go up and down in columns two wide, from the right.
    fn data(&mut self, bytes: &[u8]) {
        let s = self.size;
        let mut bits = bytes.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1));
        let mut right = s - 1;
        let mut up = true;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for v in 0..s {
                let y = if up { s - 1 - v } else { v };
                for x in [right, right - 1] {
                    if !self.fixed[y][x] {
                        self.dark[y][x] = bits.next().unwrap_or(false);
                    }
                }
            }
            up = !up;
            right = right.saturating_sub(2);
        }
    }

    fn mask(&mut self, m: usize) {
        for y in 0..self.size {
            for x in 0..self.size {
                let flip = match m {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                if flip && !self.fixed[y][x] {
                    self.dark[y][x] = !self.dark[y][x];
                }
            }
        }
    }

    /// How hard a code is to read: long runs, big blocks, shapes like the
    /// corner squares, and too much of one shade.
    fn penalty(&self) -> usize {
        let s = self.size;
        let mut p = 0;
        for swap in [false, true] {
            let at = |a: usize, b: usize| if swap { self.dark[b][a] } else { self.dark[a][b] };
            for a in 0..s {
                let mut run = 1;
                for b in 1..=s {
                    if b < s && at(a, b) == at(a, b - 1) {
                        run += 1;
                    } else {
                        if run >= 5 {
                            p += run - 2;
                        }
                        run = 1;
                    }
                }
                let mut last = 0u32;
                for b in 0..s {
                    last = (last << 1 | at(a, b) as u32) & 0x7FF;
                    if b >= 10 && (last == 0x5D0 || last == 0x05D) {
                        p += 40;
                    }
                }
            }
        }
        for y in 1..s {
            for x in 1..s {
                let d = self.dark[y][x];
                if d == self.dark[y - 1][x] && d == self.dark[y][x - 1] && d == self.dark[y - 1][x - 1] {
                    p += 3;
                }
            }
        }
        let dark = self.dark.iter().flatten().filter(|d| **d).count();
        p + (dark * 20).abs_diff(s * s * 10) / (s * s) * 10
    }
}

/// Where the middles of the small squares go.
fn middles(ver: usize) -> Vec<usize> {
    if ver == 1 {
        return Vec::new();
    }
    let n = ver / 7 + 2;
    let step = if ver == 32 { 26 } else { (ver * 4 + n * 2 + 1) / (n * 2 - 2) * 2 };
    let mut at: Vec<usize> = (0..n - 1).map(|i| ver * 4 + 10 - i * step).collect();
    at.push(6);
    at.reverse();
    at
}

impl Qr {
    /// As a picture, dark on white with the white border a camera needs.
    pub fn svg(&self) -> String {
        let n = self.dark.len() + 8;
        let mut path = String::new();
        for (y, row) in self.dark.iter().enumerate() {
            let mut x = 0;
            while x < row.len() {
                let run = row[x..].iter().take_while(|d| **d).count();
                if run > 0 {
                    path.push_str(&format!("M{} {}h{run}v1h-{run}z", x + 4, y + 4));
                }
                x += run.max(1);
            }
        }
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {n} {n}\" shape-rendering=\"crispEdges\"><rect width=\"{n}\" height=\"{n}\" fill=\"white\"/><path d=\"{path}\" fill=\"black\"/></svg>")
    }

    /// For a terminal, two rows of squares to a line, whatever its colours are.
    pub fn terminal(&self) -> String {
        let n = self.dark.len() as i32;
        let light = |x: i32, y: i32| !(0..n).contains(&x) || !(0..n).contains(&y) || !self.dark[y as usize][x as usize];
        let mut out = String::new();
        for y in (-2..n + 2).step_by(2) {
            out.push_str("\x1b[40;97m");
            for x in -2..n + 2 {
                out.push(match (light(x, y), light(x, y + 1)) {
                    (true, true) => '\u{2588}',
                    (true, false) => '\u{2580}',
                    (false, true) => '\u{2584}',
                    _ => ' ',
                });
            }
            out.push_str("\x1b[0m\n");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_grows_with_its_text_and_says_when_it_is_too_long() {
        assert_eq!(encode("hello").unwrap().dark.len(), 21);
        assert_eq!(encode(&"x".repeat(2331)).unwrap().dark.len(), 177);
        assert!(encode(&"x".repeat(2332)).is_none());
        let q = encode("https://smp1.example/i#abc").unwrap();
        assert!(q.svg().contains("fill=\"white\"") && q.terminal().lines().count() > 10);
    }

    /// Known answers from the standard's own example ("Example 1", version 1-M).
    #[test]
    fn error_correction_matches_the_standard() {
        let data = [0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11];
        assert_eq!(correction(&data, 10), [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]);
    }
}
