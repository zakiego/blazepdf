//! The text layer of a skewed scan: words placed one by one, lines leaning up to three degrees, one or two columns.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_ocr(rng).into()
}

fn gen_ocr(rng: &mut Rng) -> GenPage {
    let mut g = GenPage::new();
    let two = rng.below(3) == 0;
    let deg = rng.range(0.15, 3.0) * if rng.below(2) == 0 { 1.0 } else { -1.0 };
    let size = pick(rng, &[10.0f32, 11.0, 12.0]);
    let pitch = size * pick(rng, &[1.2f32, 1.4]);
    let lines = 10 + rng.below(30);
    let full = if two { 5 } else { 10 };
    let flat_rule = rng.below(4) != 0; // most OCR engines; else every line leans
    g.cluster = format!(
        "cols={} skew={} flat_short_lines={flat_rule}",
        if two { 2 } else { 1 },
        if deg.abs() < 0.6 {
            "<0.6"
        } else if deg.abs() < 1.5 {
            "0.6-1.5"
        } else {
            "1.5-3"
        }
    );
    g.desc = format!("two {two} deg {deg:.2} size {size} pitch {pitch} lines {lines}");
    let (s, c) = crate::trig::sin_cos(deg.to_radians());
    let cols: Vec<f32> = if two { vec![60.0, 330.0] } else { vec![60.0] };
    for (ci, &cx) in cols.iter().enumerate() {
        let n = if ci == 1 {
            lines - rng.below(lines / 3)
        } else {
            lines
        };
        for line in 0..n {
            let y = 700.0 - pitch * line as f32;
            let nw = if rng.below(5) == 0 {
                1 + rng.below(3)
            } else {
                full
            };
            // words set one after another with a normal word space
            let mut words: Vec<(String, f32, f32)> = Vec::new();
            let mut lx = cx;
            for w in 0..nw {
                let key = format!("{}{}w{}", ["o", "q"][ci], line + 1, w + 1);
                let t = format!("{key}_{}", &"abcdefgh"[..rng.below(4)]);
                let wd = t.len() as f32 * size * 0.5;
                words.push((t, lx, wd));
                lx += wd + 0.3 * size;
            }
            let width = lx - cx;
            let flat = flat_rule && width * crate::trig::tan(deg.to_radians()).abs() < 2.0;
            let mid = cx + width / 2.0;
            for (w, (t, lx, wd)) in words.into_iter().enumerate() {
                let (px, py) = (lx * c - y * s, lx * s + y * c);
                if flat {
                    let fy = mid * s + y * c;
                    push(&mut g.p, &t, px, fy, px + wd, fy, size);
                } else {
                    turned(&mut g.p, &t, px, py, size, deg);
                }
                let key = t.split('_').next().unwrap().to_string() + "_";
                g.chains[0].push((key, (w > 0).into()));
            }
        }
    }
    g
}
