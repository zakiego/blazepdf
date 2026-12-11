//! A scientific poster: three or four columns of blocks with headings and figure captions.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_poster(rng).into()
}

fn gen_poster(rng: &mut Rng) -> Gen5 {
    let mut g = Gen5::new();
    let (w, h, margin, gutter) = (3370.0f32, 2384.0f32, 120.0f32, 80.0f32);
    let ncol = 3 + rng.below(2);
    let size = pick(rng, &[24.0f32, 28.0, 32.0]);
    let pitch = (size * pick(rng, &[1.25f32, 1.35])).round();
    let same_grid = rng.below(2) == 0;
    let centred_heads = rng.below(3) == 0;
    let footer = rng.below(2) == 0;
    let colw = (w - 2.0 * margin - gutter * (ncol as f32 - 1.0)) / ncol as f32;
    let chars = (colw / (size * 0.5)) as usize;
    g.g.cluster = format!(
        "cols={ncol} grid={} heads={}",
        if same_grid { "same" } else { "offset" },
        if centred_heads { "centred" } else { "left" }
    );
    g.g.desc = format!("size {size} pitch {pitch} footer {footer}");
    let mut y = h - 200.0;
    for i in 0..1 + rng.below(2) {
        g.g.c(
            0,
            &format!("TI{i}"),
            30 + rng.below(20),
            w / 2.0,
            y,
            96.0,
            false,
        );
        y -= 120.0;
    }
    // the authors and their affiliations each start a line
    g.g.c(0, "AU", 50 + rng.below(40), w / 2.0, y, 48.0, NL);
    y -= 60.0;
    g.g.c(0, "AF", 60 + rng.below(50), w / 2.0, y, 36.0, NL);
    y -= rng.range(90.0, 160.0);
    let top = y;
    let bottom = if footer { 260.0 } else { 160.0 };
    for c in 0..ncol {
        let x = margin + (colw + gutter) * c as f32;
        let mut y = top
            - if same_grid {
                0.0
            } else {
                rng.range(0.0, pitch)
            };
        let mut b = 0;
        while y > bottom + pitch * 6.0 {
            b += 1;
            let hk = format!("c{c}h{b}");
            // a heading and the first line under it each start a line
            if centred_heads {
                g.g.c(
                    0,
                    &hk,
                    10 + rng.below(16),
                    x + colw / 2.0,
                    y,
                    size * 1.5,
                    NL,
                );
            } else {
                g.g.l(0, &hk, 10 + rng.below(16), x, y, size * 1.5, NL);
            }
            y -= if same_grid { pitch * 2.0 } else { pitch * 1.6 };
            let kind = rng.below(4);
            let mut ln = 0;
            let line = |g: &mut Gen5,
                        y: &mut f32,
                        key: String,
                        kind: usize,
                        lastl: bool,
                        first: bool,
                        rng: &mut Rng| {
                let join = if first { NL } else { Join::Any };
                match kind {
                    1 => g.g.l(
                        0,
                        &key,
                        chars * 3 / 10 + rng.below(chars * 6 / 10),
                        x + size * 1.2,
                        *y,
                        size,
                        join,
                    ),
                    _ if lastl => g.g.l(
                        0,
                        &key,
                        chars / 5 + rng.below(chars * 3 / 5),
                        x,
                        *y,
                        size,
                        join,
                    ),
                    _ => g.j(0, &key, chars, x, x + colw, *y, size, join),
                }
                *y -= pitch;
            };
            let lines = match kind {
                1 => 3 + rng.below(6),
                2 => 2 + rng.below(4),
                _ => 4 + rng.below(11),
            };
            for i in 0..lines {
                if y < bottom {
                    break;
                }
                ln += 1;
                line(
                    &mut g,
                    &mut y,
                    format!("c{c}b{b}x{ln}"),
                    kind.min(1),
                    i + 1 == lines,
                    i == 0,
                    rng,
                );
            }
            if kind == 2 && y > bottom + pitch * 12.0 {
                // a figure: empty space, then a centred caption in smaller text
                y -= pitch * (5 + rng.below(8)) as f32;
                let cs = (size * 0.8).round();
                for i in 0..1 + rng.below(2) {
                    g.g.c(
                        0,
                        &format!("c{c}f{b}x{i}"),
                        chars / 2 + rng.below(chars / 2),
                        x + colw / 2.0,
                        y,
                        cs,
                        false,
                    );
                    y -= if same_grid { pitch } else { cs * 1.25 };
                }
            }
            y -= if same_grid {
                pitch * (1 + rng.below(2)) as f32
            } else {
                pitch * rng.range(1.0, 2.5)
            };
        }
    }
    if footer {
        g.g.l(0, "FT", 90 + rng.below(60), margin, 130.0, 20.0, false);
    }
    g
}
