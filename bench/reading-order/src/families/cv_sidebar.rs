//! A CV with a sidebar at the left or right, entries with a date at the right margin.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_sidebar_cv(rng).into()
}

fn gen_sidebar_cv(rng: &mut Rng) -> GenPage {
    // rules: a vertical rule between the sidebar and the body 30%
    let mut st = style_rng(rng);
    let divider = st.below(10) < 3;
    let mut g = GenPage::new();
    let size = pick(rng, &[9.0f32, 10.0, 11.0]);
    let pitch = (size * pick(rng, &[1.2f32, 1.3, 1.45]) * 2.0).round() / 2.0;
    let side_left = rng.below(4) != 0;
    let place = rng.below(3) == 0;
    let long_bullets = rng.below(3) == 0;
    let bullets_max = rng.below(5);
    let n_entries = 2 + rng.below(5);
    let side_same_grid = rng.below(2) == 0;
    g.cluster = format!(
        "side={} place={place} long_bullets={long_bullets} bullets={}",
        if side_left { "left" } else { "right" },
        if bullets_max == 0 { "none" } else { "some" }
    );
    g.desc = format!("size {size} pitch {pitch} side_left {side_left} place {place} long_bullets {long_bullets} bullets<= {bullets_max} entries {n_entries} side_same_grid {side_same_grid}");
    let (mx, mright, sx) = if side_left {
        (200.0f32, 561.0f32, 40.0f32)
    } else {
        (40.0, 400.0, 440.0)
    };
    let mchars = ((mright - mx) / (size * 0.5)) as usize;
    let main = 0;
    let mut y = 760.0f32;
    g.l(main, "MH", 10, mx, y, size + 2.0, false);
    y -= pitch * 1.4;
    for e in 0..n_entries {
        // entries, rows and bullets each on a new line
        g.l(main, &format!("N{e}"), 18 + rng.below(10), mx, y, size, NL);
        g.r(
            main,
            &format!("D{e}"),
            16 + rng.below(4),
            mright,
            y,
            size,
            true,
        );
        y -= pitch;
        if place {
            g.l(main, &format!("T{e}"), 14 + rng.below(8), mx, y, size, NL);
            g.r(
                main,
                &format!("P{e}"),
                10 + rng.below(8),
                mright,
                y,
                size,
                true,
            );
            y -= pitch;
        }
        let nb = if bullets_max == 0 {
            0
        } else {
            1 + rng.below(bullets_max)
        };
        for b in 0..nb {
            let ch = if long_bullets {
                mchars * 3 / 4 + rng.below(mchars / 4)
            } else {
                mchars / 4 + rng.below(mchars / 3)
            };
            g.l(main, &format!("b{e}x{b}"), ch, mx, y, size, NL);
            y -= pitch;
        }
        y -= pitch * pick(rng, &[0.0f32, 0.4, 1.0]);
    }
    let side = g.chain();
    let mut sy = 760.0
        - if side_same_grid {
            0.0
        } else {
            rng.range(1.0, pitch - 1.0)
        };
    let sections = 2 + rng.below(3);
    let mut k = 0;
    for _ in 0..sections {
        g.l(side, &format!("S{k}"), 8 + rng.below(6), sx, sy, size, NL);
        k += 1;
        sy -= if side_same_grid { pitch } else { pitch * 1.4 };
        for _ in 0..2 + rng.below(6) {
            g.l(
                side,
                &format!("S{k}"),
                12 + rng.below(14),
                sx,
                sy,
                size - 1.0,
                NL,
            );
            k += 1;
            sy -= pitch;
        }
        sy -= pitch;
    }
    if divider {
        let x = if side_left { 190.0 } else { 420.0 };
        vrule(&mut g.p, x, y.min(sy) + 0.3 * pitch, 762.0 + size);
    }
    rules_desc(&mut g.desc, if divider { "divider" } else { "none" });
    g
}
