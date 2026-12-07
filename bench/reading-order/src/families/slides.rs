//! A slide exported to PDF: bullets, two columns, text beside a figure, three cards.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_slide(rng).into()
}

fn gen_slide(rng: &mut Rng) -> GenPage {
    let mut g = GenPage::new();
    let mode = rng.below(5);
    let footer = rng.below(3);
    let names = ["bullets", "two-columns", "text-and-figure", "three-cards", "two-columns-with-headings"];
    let title_chars = 10 + rng.below(30);
    g.cluster = format!("{} title={} footer={}", names[mode], if title_chars as f32 * 14.0 > 330.0 { "long" } else { "short" }, ["none", "three-pieces", "number-only"][footer]);
    g.desc = format!("mode {} title_chars {title_chars} footer {footer}", names[mode]);
    g.l(0, "TI", title_chars, 40.0, 350.0, 28.0, false);
    let top = 290.0f32;
    match mode {
        0 => {
            let mut y = top;
            for i in 0..3 + rng.below(4) {
                g.l(0, &format!("B{i}"), 20 + rng.below(40), 40.0, y, 20.0, false);
                y -= 30.0;
                if rng.below(3) == 0 {
                    for s in 0..1 + rng.below(2) {
                        g.l(0, &format!("B{i}s{s}"), 16 + rng.below(40), 70.0, y, 16.0, false);
                        y -= 24.0;
                    }
                }
            }
        }
        1 | 4 => {
            let size = pick(rng, &[16.0f32, 18.0, 20.0]);
            let pitch = size * pick(rng, &[1.25f32, 1.5]);
            let wrap = rng.below(2) == 0;
            let maxc = (300.0 / (size * 0.5)) as usize;
            for (c, &x) in [40.0f32, 380.0].iter().enumerate() {
                let tag = ["L", "R"][c];
                let mut y = top;
                let mut k = 0;
                if mode == 4 {
                    g.l(0, &format!("{tag}h"), 8 + rng.below(8), x, y, size + 4.0, false);
                    y -= pitch * 1.3;
                }
                for _ in 0..2 + rng.below(4) {
                    k += 1;
                    g.l(0, &format!("{tag}{k}"), maxc * 2 / 3 + rng.below(maxc / 3), x, y, size, false);
                    y -= pitch;
                    if wrap && rng.below(2) == 0 {
                        k += 1;
                        g.l(0, &format!("{tag}{k}"), 6 + rng.below(maxc / 2), x + 14.0, y, size, false);
                        y -= pitch;
                    }
                    y -= pitch * pick(rng, &[0.0f32, 0.3]);
                }
            }
        }
        2 => {
            let mut y = top;
            for i in 0..3 + rng.below(3) {
                g.l(0, &format!("B{i}"), 14 + rng.below(18), 40.0, y, 18.0, false);
                y -= 27.0;
            }
            // figure at the right: axis ticks (not scored) and a caption
            for i in 0..5 {
                l(&mut g.p, &format!("{}", i * 25), 400.0, 120.0 + 36.0 * i as f32, 9.0);
                l(&mut g.p, &format!("Q{}", i + 1), 430.0 + 50.0 * i as f32, 104.0, 9.0);
            }
            let cap = g.chain();
            g.l(cap, "CP", 30 + rng.below(16), 400.0, 84.0, 12.0, false);
        }
        _ => {
            for (c, &x) in [40.0f32, 260.0, 480.0].iter().enumerate() {
                let cc = if c == 0 { 0 } else { g.chain() };
                let tag = ["A", "B", "C"][c];
                g.l(cc, &format!("{tag}h"), 8 + rng.below(6), x, top, 18.0, false);
                let n = 2 + rng.below(3);
                for i in 0..n {
                    g.l(cc, &format!("{tag}{i}"), 14 + rng.below(12), x, top - 26.0 - 18.0 * i as f32, 14.0, false);
                }
            }
        }
    }
    match footer {
        1 => {
            let f = g.chain();
            g.l(f, "FL", 20, 40.0, 20.0, 10.0, false);
            g.c(f, "FC", 24, 360.0, 20.0, 10.0, true);
            r(&mut g.p, "12", 680.0, 20.0, 10.0);
        }
        2 => r(&mut g.p, "12", 680.0, 20.0, 10.0),
        _ => {}
    }
    g
}
