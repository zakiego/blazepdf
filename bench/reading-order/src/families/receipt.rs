//! A narrow receipt: items with prices at the right edge, totals, centred header and footer.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_receipt(rng).into()
}

fn gen_receipt(rng: &mut Rng) -> GenPage {
    let mut g = GenPage::new();
    let size = pick(rng, &[8.0f32, 9.0]);
    let pitch = size * 1.25;
    let qty_col = rng.below(3) == 0;
    let rules = rng.below(2) == 0;
    let detail = rng.below(3) == 0;
    let right_labels = rng.below(2) == 0;
    g.cluster = format!("qty_col={qty_col} rules={rules} detail_lines={detail}");
    g.desc = format!(
        "size {size} qty_col {qty_col} rules {rules} detail {detail} right_labels {right_labels}"
    );
    let (x0, x1, cx) = (10.0f32, 216.0f32, 113.0f32);
    let mut y = 780.0f32;
    g.c(0, "ST", 12 + rng.below(8), cx, y, 11.0, false);
    y -= 14.0;
    for i in 0..1 + rng.below(3) {
        g.c(0, &format!("SA{i}"), 16 + rng.below(16), cx, y, size, NL);
        y -= pitch;
    }
    y -= pitch * 0.5;
    // every row on a new line
    g.l(0, "DT", 16, x0, y, size, NL);
    g.r(0, "NO", 8, x1, y, size, true);
    y -= pitch;
    // a dashed rule, its key in front of the dashes
    let mut n_rule = 0;
    let mut rule = |g: &mut GenPage, y: &mut f32| {
        if rules {
            let key = format!("RL{n_rule}_");
            n_rule += 1;
            let dashes = ((x1 - x0) / (size * 0.5)) as usize - key.len();
            l(
                &mut g.p,
                &format!("{key}{}", "-".repeat(dashes)),
                x0,
                *y,
                size,
            );
            g.chains[0].push((key, NL));
            *y -= pitch;
        }
    };
    rule(&mut g, &mut y);
    for i in 0..3 + rng.below(13) {
        if qty_col {
            // the quantity: its key in the box of one digit (the draw is kept so the pages stay the same)
            let _ = rng.below(9);
            g.l_box(0, &format!("Q{i}"), 1, x0, y, size, NL);
        }
        g.l(
            0,
            &format!("I{i}"),
            6 + rng.below(if qty_col { 18 } else { 24 }),
            if qty_col { x0 + 20.0 } else { x0 },
            y,
            size,
            if qty_col { Join::SameLine } else { NL },
        );
        g.r(0, &format!("P{i}"), 6 + rng.below(2), x1, y, size, true);
        y -= pitch;
        if detail && rng.below(3) == 0 {
            g.l(
                0,
                &format!("I{i}d"),
                10 + rng.below(8),
                x0 + 10.0,
                y,
                size,
                false,
            );
            y -= pitch;
        }
    }
    rule(&mut g, &mut y);
    for i in 0..2 + rng.below(3) {
        if right_labels {
            g.r(0, &format!("TL{i}"), 6 + rng.below(8), 150.0, y, size, NL);
        } else {
            g.l(0, &format!("TL{i}"), 6 + rng.below(8), x0, y, size, NL);
        }
        g.r(0, &format!("TV{i}"), 6 + rng.below(2), x1, y, size, true);
        y -= pitch;
    }
    g.l(0, "GT", 5, x0, y - 4.0, 11.0, NL);
    g.r(0, "GV", 7, x1, y - 4.0, 11.0, true);
    y -= pitch + 10.0;
    rule(&mut g, &mut y);
    g.l(0, "PM", 12 + rng.below(6), x0, y, size, NL);
    g.r(0, "PV", 7, x1, y, size, true);
    y -= pitch * 2.0;
    for i in 0..1 + rng.below(3) {
        g.c(0, &format!("TH{i}"), 14 + rng.below(20), cx, y, size, NL);
        y -= pitch;
    }
    g
}
