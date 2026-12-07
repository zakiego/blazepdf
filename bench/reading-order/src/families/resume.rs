//! A resume template with a sidebar at the right and contact lines at the top right.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_resume(rng).into()
}

fn gen_resume(rng: &mut Rng) -> Gen5 {
    let mut g = Gen5::new();
    let size = pick(rng, &[9.5f32, 10.0, 11.0]);
    let pitch = (size * pick(rng, &[1.25f32, 1.4]) * 2.0).round() / 2.0;
    let date_mode = rng.below(3); // 0 flush right on the title row, 1 on its own line under the title, 2 flush right with a place under it
    let summary = rng.below(3) == 0;
    let contact_top = rng.below(2) == 0;
    let long_bullets = rng.below(2) == 0;
    let side_x = pick(rng, &[390.0f32, 410.0]);
    let main_right = side_x - 30.0;
    let mchars = ((main_right - 50.0) / (size * 0.5)) as usize;
    g.g.cluster = format!(
        "date={} summary={summary} bullets={}",
        ["row", "under", "row+place"][date_mode],
        if long_bullets { "long" } else { "short" }
    );
    g.g.desc = format!("size {size} pitch {pitch} contact_top {contact_top} side_x {side_x}");
    g.g.l(0, "NM", 12 + rng.below(10), 50.0, 775.0, 24.0, false);
    g.g.l(0, "TG", 18 + rng.below(20), 50.0, 755.0, 11.0, false);
    let mut contact_end = None;
    if contact_top {
        let cc = g.g.chain();
        for i in 0..2 + rng.below(2) {
            g.g.r(
                cc,
                &format!("C{i}"),
                14 + rng.below(12),
                561.0,
                778.0 - 11.5 * i as f32,
                9.0,
                false,
            );
        }
        contact_end = Some(g.g.last(cc));
    }
    // the body is its own chain, so the contact block at the top right may sit between the tagline and the body
    let body = g.g.chain();
    let mut y = 725.0f32;
    if summary {
        let full = ((561.0 - 50.0) / (size * 0.5)) as usize;
        let n = 2 + rng.below(2);
        for i in 0..n {
            if i + 1 < n {
                g.j(body, &format!("SU{i}"), full, 50.0, 561.0, y, size, false);
            } else {
                g.g.l(
                    body,
                    &format!("SU{i}"),
                    20 + rng.below(full - 30),
                    50.0,
                    y,
                    size,
                    false,
                );
            }
            y -= pitch;
        }
        y -= pitch;
    }
    let top = y;
    let mut e = 0;
    let mut last_main = String::new();
    for s in 0..2 + rng.below(2) {
        if y < 140.0 {
            break;
        }
        g.g.l(
            body,
            &format!("M{s}"),
            8 + rng.below(8),
            50.0,
            y,
            12.0,
            false,
        );
        y -= pitch * pick(rng, &[1.0f32, 1.3, 1.6]);
        for _ in 0..1 + rng.below(3) {
            if y < 120.0 {
                break;
            }
            e += 1;
            // entries, rows and bullets each on a new line
            g.g.l(
                body,
                &format!("N{e}"),
                16 + rng.below(12),
                50.0,
                y,
                size,
                NL,
            );
            match date_mode {
                0 | 2 => g.g.r(
                    body,
                    &format!("D{e}"),
                    14 + rng.below(5),
                    main_right,
                    y,
                    size,
                    true,
                ),
                _ => {
                    y -= pitch;
                    g.g.l(
                        body,
                        &format!("D{e}"),
                        14 + rng.below(5),
                        50.0,
                        y,
                        size - 1.0,
                        NL,
                    );
                }
            }
            y -= pitch;
            if date_mode == 2 || rng.below(2) == 0 {
                g.g.l(
                    body,
                    &format!("T{e}"),
                    12 + rng.below(10),
                    50.0,
                    y,
                    size,
                    NL,
                );
                if date_mode == 2 {
                    g.g.r(
                        body,
                        &format!("P{e}"),
                        10 + rng.below(8),
                        main_right,
                        y,
                        size,
                        true,
                    );
                }
                y -= pitch;
            }
            for b in 0..1 + rng.below(4) {
                let key = format!("b{e}x{b}");
                if long_bullets {
                    g.j(body, &key, mchars, 50.0, main_right, y, size, NL);
                    y -= pitch;
                    let key2 = format!("b{e}y{b}");
                    g.g.l(
                        body,
                        &key2,
                        10 + rng.below(mchars - 12),
                        50.0,
                        y,
                        size,
                        false,
                    );
                    last_main = key2;
                } else {
                    g.g.l(
                        body,
                        &key,
                        mchars / 3 + rng.below(mchars / 3),
                        50.0,
                        y,
                        size,
                        NL,
                    );
                    last_main = key;
                }
                y -= pitch;
            }
            y -= pitch * pick(rng, &[0.0f32, 0.5, 1.0]);
        }
        y -= pitch * 0.5;
    }
    let _ = last_main;
    // the sidebar: its own size and line spacing, so it is off the grid of the main column
    let side = g.g.chain();
    let ss = size - 1.0;
    let sp = (ss * 1.35 * 2.0).round() / 2.0;
    let mut sy = top - rng.range(0.0, 6.0);
    let mut k = 0;
    for _ in 0..2 + rng.below(3) {
        if sy < 120.0 {
            break;
        }
        g.g.l(
            side,
            &format!("S{k}"),
            8 + rng.below(8),
            side_x,
            sy,
            12.0,
            NL,
        );
        k += 1;
        sy -= sp * 1.4;
        for _ in 0..2 + rng.below(6) {
            g.g.l(
                side,
                &format!("S{k}"),
                8 + rng.below(((561.0 - side_x) / (ss * 0.5)) as usize - 10),
                side_x,
                sy,
                ss,
                NL,
            );
            k += 1;
            sy -= sp;
        }
        sy -= sp;
    }
    g.order("NM", "S0");
    let body_start = g.g.chains[body][0].0.trim_end_matches('_').to_string();
    g.order("TG", &body_start);
    if let Some(c) = contact_end {
        // the contact lines sit above the sidebar: before it. Without a
        // summary the main column may come first (column first, as in
        // invoice and bank-statement); a full-width summary under the
        // banner comes after them
        g.order(&c, "S0");
        if summary {
            g.order(&c, &body_start);
        }
    }
    g
}
