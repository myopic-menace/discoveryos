//! A small reader for SVG path data ("M10 20h30a5 5 0 0 1 5 5z"), so the
//! drawings designed as SVG (the tour) can be drawn on
//! an iced canvas as they were designed. Arcs become cubic curves.

use cosmic::iced::widget::canvas::path::Builder;
use cosmic::iced::widget::canvas::Path;
use cosmic::iced::Point;

fn numbers(s: &str) -> Vec<(char, Vec<f32>)> {
    let mut out: Vec<(char, Vec<f32>)> = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    let mut cmd = ' ';
    let mut args: Vec<f32> = Vec::new();
    // Arc flags may be written without separators ("a5 5 0 011 1").
    let mut arc_index = 0usize;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            if cmd != ' ' {
                out.push((cmd, std::mem::take(&mut args)));
            }
            cmd = c;
            arc_index = 0;
            i += 1;
            continue;
        }
        if c == ',' || c.is_whitespace() {
            i += 1;
            continue;
        }
        let is_flag = matches!(cmd, 'a' | 'A') && matches!(arc_index % 7, 3 | 4);
        if is_flag && (c == '0' || c == '1') {
            args.push(if c == '1' { 1.0 } else { 0.0 });
            arc_index += 1;
            i += 1;
            continue;
        }
        let start = i;
        if c == '-' || c == '+' {
            i += 1;
        }
        let mut seen_dot = false;
        let mut seen_e = false;
        while i < b.len() {
            let d = b[i] as char;
            if d.is_ascii_digit() {
                i += 1;
            } else if d == '.' && !seen_dot && !seen_e {
                seen_dot = true;
                i += 1;
            } else if (d == 'e' || d == 'E') && !seen_e {
                seen_e = true;
                i += 1;
                if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
                    i += 1;
                }
            } else {
                break;
            }
        }
        if i == start {
            i += 1; // something unexpected; skip it
            continue;
        }
        if let Ok(v) = s[start..i].parse::<f32>() {
            args.push(v);
            arc_index += 1;
        }
    }
    if cmd != ' ' {
        out.push((cmd, args));
    }
    out
}

/// One elliptical arc as cubic curves (SVG arc implementation notes, F.6).
#[allow(clippy::too_many_arguments)]
fn arc(b: &mut Builder, from: Point, rx: f32, ry: f32, rot_deg: f32, large: bool, sweep: bool, to: Point) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || (from.x == to.x && from.y == to.y) {
        b.line_to(to);
        return;
    }
    let phi = rot_deg.to_radians();
    let (sp, cp) = phi.sin_cos();
    let dx = (from.x - to.x) / 2.0;
    let dy = (from.y - to.y) / 2.0;
    let x1 = cp * dx + sp * dy;
    let y1 = -sp * dx + cp * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut coef = (num / den).max(0.0).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let cx1 = coef * rx * y1 / ry;
    let cy1 = -coef * ry * x1 / rx;
    let cx = cp * cx1 - sp * cy1 + (from.x + to.x) / 2.0;
    let cy = sp * cx1 + cp * cy1 + (from.y + to.y) / 2.0;
    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let mut a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            a = -a;
        }
        a
    };
    let t1 = angle(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = angle((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry);
    if !sweep && dt > 0.0 {
        dt -= std::f32::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f32::consts::TAU;
    }
    let n = (dt.abs() / (std::f32::consts::FRAC_PI_2)).ceil().max(1.0) as usize;
    let step = dt / n as f32;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let pt = |t: f32| {
        let (s, c) = t.sin_cos();
        Point::new(cx + rx * c * cp - ry * s * sp, cy + rx * c * sp + ry * s * cp)
    };
    let der = |t: f32| {
        let (s, c) = t.sin_cos();
        (-rx * s * cp - ry * c * sp, -rx * s * sp + ry * c * cp)
    };
    let mut t = t1;
    for i in 0..n {
        let t2 = t + step;
        let p0 = pt(t);
        let p3 = if i + 1 == n { to } else { pt(t2) };
        let (d0x, d0y) = der(t);
        let (d3x, d3y) = der(t2);
        b.bezier_curve_to(Point::new(p0.x + k * d0x, p0.y + k * d0y), Point::new(p3.x - k * d3x, p3.y - k * d3y), p3);
        t = t2;
    }
}

/// Add SVG path data to a path being built.
pub fn add(b: &mut Builder, d: &str) {
    let mut cur = Point::ORIGIN;
    let mut start = Point::ORIGIN;
    let mut last_ctrl: Option<Point> = None;
    let mut last_q: Option<Point> = None;
    for (cmd, a) in numbers(d) {
        let rel = cmd.is_ascii_lowercase();
        let off = |p: Point, x: f32, y: f32| if rel { Point::new(p.x + x, p.y + y) } else { Point::new(x, y) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                for (i, c) in a.chunks_exact(2).enumerate() {
                    cur = off(cur, c[0], c[1]);
                    if i == 0 {
                        b.move_to(cur);
                        start = cur;
                    } else {
                        b.line_to(cur);
                    }
                }
                last_ctrl = None;
                last_q = None;
            }
            'L' => {
                for c in a.chunks_exact(2) {
                    cur = off(cur, c[0], c[1]);
                    b.line_to(cur);
                }
                last_ctrl = None;
                last_q = None;
            }
            'H' => {
                for &x in &a {
                    cur = Point::new(if rel { cur.x + x } else { x }, cur.y);
                    b.line_to(cur);
                }
                last_ctrl = None;
                last_q = None;
            }
            'V' => {
                for &y in &a {
                    cur = Point::new(cur.x, if rel { cur.y + y } else { y });
                    b.line_to(cur);
                }
                last_ctrl = None;
                last_q = None;
            }
            'C' => {
                for c in a.chunks_exact(6) {
                    let c1 = off(cur, c[0], c[1]);
                    let c2 = off(cur, c[2], c[3]);
                    let to = off(cur, c[4], c[5]);
                    b.bezier_curve_to(c1, c2, to);
                    last_ctrl = Some(c2);
                    cur = to;
                }
                last_q = None;
            }
            'S' => {
                for c in a.chunks_exact(4) {
                    let c1 = last_ctrl.map(|p| Point::new(2.0 * cur.x - p.x, 2.0 * cur.y - p.y)).unwrap_or(cur);
                    let c2 = off(cur, c[0], c[1]);
                    let to = off(cur, c[2], c[3]);
                    b.bezier_curve_to(c1, c2, to);
                    last_ctrl = Some(c2);
                    cur = to;
                }
                last_q = None;
            }
            'Q' => {
                for c in a.chunks_exact(4) {
                    let c1 = off(cur, c[0], c[1]);
                    let to = off(cur, c[2], c[3]);
                    b.quadratic_curve_to(c1, to);
                    last_q = Some(c1);
                    cur = to;
                }
                last_ctrl = None;
            }
            'T' => {
                for c in a.chunks_exact(2) {
                    let c1 = last_q.map(|p| Point::new(2.0 * cur.x - p.x, 2.0 * cur.y - p.y)).unwrap_or(cur);
                    let to = off(cur, c[0], c[1]);
                    b.quadratic_curve_to(c1, to);
                    last_q = Some(c1);
                    cur = to;
                }
                last_ctrl = None;
            }
            'A' => {
                for c in a.chunks_exact(7) {
                    let to = off(cur, c[5], c[6]);
                    arc(b, cur, c[0], c[1], c[2], c[3] != 0.0, c[4] != 0.0, to);
                    cur = to;
                }
                last_ctrl = None;
                last_q = None;
            }
            'Z' => {
                b.close();
                cur = start;
                last_ctrl = None;
                last_q = None;
            }
            _ => {}
        }
    }
}

/// A path from SVG path data.
pub fn path(d: &str) -> Path {
    Path::new(|b| add(b, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_and_flags() {
        let n = numbers("M10-5.5h3l4-3.5v12a8 8 0 011 1z");
        assert_eq!(n[0], ('M', vec![10.0, -5.5]));
        assert_eq!(n[1], ('h', vec![3.0]));
        assert_eq!(n[2], ('l', vec![4.0, -3.5]));
        assert_eq!(n[4], ('a', vec![8.0, 8.0, 0.0, 0.0, 1.0, 1.0, 1.0]));
        assert_eq!(n[5].0, 'z');
    }
}
