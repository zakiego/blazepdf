//! Columns of short cards of one to four lines, the last column often shorter.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_cards(rng).into()
}

fn gen_cards(rng: &mut Rng) -> GenPage {
    let mut g = GenPage::new();
    let ncols = if rng.below(3) == 0 { 3 } else { 2 };
    let k = 1 + rng.below(4);
    let size = 10.0f32;
    let pitch = pick(rng, &[12.0f32, 13.0, 14.0]);
    let gap = pitch * pick(rng, &[0.5f32, 1.0, 1.5, 2.0]);
    let n0 = 3 + rng.below(7);
    let even = rng.below(2) == 0;
    let title = rng.below(2) == 0;
    let (x0s, cmax): (Vec<f32>, usize) = if ncols == 2 {
        (vec![60.0, 320.0], 40)
    } else {
        (vec![40.0, 220.0, 400.0], 28)
    };
    let mut counts = vec![n0; ncols];
    if !even {
        counts[ncols - 1] = 1 + rng.below(n0);
    }
    let ratio = (10 * n0) / counts[ncols - 1];
    g.cluster = format!(
        "card_lines={k} last_col={}",
        if counts[ncols - 1] == n0 {
            "equal"
        } else if ratio >= 15 {
            "<=2/3"
        } else {
            ">2/3"
        }
    );
    g.desc = format!(
        "cols {ncols} lines/card {k} pitch {pitch} gap {gap} counts {counts:?} title {title}"
    );
    if title {
        g.l(0, "T0", 80, x0s[0], 740.0, 12.0, false);
    }
    let tags = ["A", "B", "C"];
    for c in 0..ncols {
        let mut i = 0;
        for card in 0..counts[c] {
            let y = 700.0 - card as f32 * (k as f32 * pitch + gap);
            for ln in 0..k {
                i += 1;
                // every card starts a line
                g.l(
                    0,
                    &format!("{}{}", tags[c], i),
                    cmax * 2 / 3 + rng.below(cmax / 3),
                    x0s[c],
                    y - ln as f32 * pitch,
                    size,
                    if ln == 0 { NL } else { Join::Any },
                );
            }
        }
    }
    g
}
