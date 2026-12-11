//! A letter or simple invoice: two letterhead blocks side by side, a body, an optional table of items.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_invoice(rng).into()
}

fn gen_invoice(rng: &mut Rng) -> GenPage {
    let mut st = style_rng(rng);
    let style = table_style(&mut st);
    let head_rule = st.below(10) < 3;
    let mut g = GenPage::new();
    let size = 10.0f32;
    let pitch = pick(rng, &[12.0f32, 13.0, 14.0]);
    let n1 = 2 + rng.below(4);
    let n2 = 2 + rng.below(4);
    let right_aligned = rng.below(2) == 0;
    let body = rng.below(4);
    let rows = if rng.below(4) == 0 {
        0
    } else {
        3 + rng.below(10)
    };
    let row_pitch = pick(rng, &[14.0f32, 16.0, 18.0]);
    let short_right = rng.below(2) == 0;
    g.cluster = format!(
        "head={}x{} right={} {} table={}",
        if n1 >= 3 { "3+" } else { "2" },
        if n2 >= 3 { "3+" } else { "2" },
        if right_aligned {
            "flush-right"
        } else {
            "left-aligned"
        },
        if short_right { "short" } else { "long" },
        rows > 0
    );
    let rules = format!("{}{}", if rows > 0 { TABLE_STYLES[style] } else { "notable" }, if head_rule { "+head" } else { "" });
    g.desc = format!("pitch {pitch} head {n1}x{n2} right_aligned {right_aligned} short_right {short_right} body {body} rows {rows} row_pitch {row_pitch}");
    let mut y = 760.0f32;
    let left = 0;
    for i in 0..n1 {
        // one line of the letterhead per output line
        g.l(
            left,
            &format!("L{i}"),
            16 + rng.below(16),
            50.0,
            y - pitch * i as f32,
            size,
            NL,
        );
    }
    let right = g.chain();
    for i in 0..n2 {
        let ch = if short_right {
            10 + rng.below(10)
        } else {
            24 + rng.below(10)
        };
        if right_aligned {
            g.r(
                right,
                &format!("R{i}"),
                ch,
                561.0,
                y - pitch * i as f32,
                size,
                NL,
            );
        } else {
            g.l(
                right,
                &format!("R{i}"),
                ch,
                380.0,
                y - pitch * i as f32,
                size,
                NL,
            );
        }
    }
    if head_rule {
        hrule(&mut g.p, 50.0, 561.0, y - pitch * (n1.max(n2) as f32 - 1.0) - 1.15 * pitch);
    }
    y -= pitch * (n1.max(n2) as f32 + 2.0);
    let rest = g.chain();
    for i in 0..body {
        g.l(
            rest,
            &format!("B{i}"),
            90 + rng.below(12),
            50.0,
            y,
            size,
            false,
        );
        y -= pitch;
    }
    if body > 0 {
        y -= pitch;
    }
    if rows > 0 {
        let ys: Vec<f32> = (0..=rows).map(|i| y - row_pitch * i as f32).collect();
        table_rules(&mut g.p, style, 46.0, 565.0, &ys, row_pitch, &[340.0, 390.0, 480.0]);
        g.l(rest, "Hd", 12, 50.0, y, size, NL);
        // the column heads Qty, Price, Amount
        for (k, chars, xr) in [("Hq", 3, 380.0f32), ("Hp", 5, 470.0), ("Ha", 6, 561.0)] {
            g.r(rest, k, chars, xr, y, size, true);
        }
        y -= row_pitch;
        for i in 0..rows {
            g.l(
                rest,
                &format!("I{i}"),
                15 + rng.below(40),
                50.0,
                y,
                size,
                NL,
            );
            g.r(rest, &format!("q{i}"), 4, 380.0, y, size, true);
            g.r(
                rest,
                &format!("p{i}"),
                7 + rng.below(3),
                470.0,
                y,
                size,
                true,
            );
            g.r(
                rest,
                &format!("a{i}"),
                7 + rng.below(4),
                561.0,
                y,
                size,
                true,
            );
            y -= row_pitch;
        }
        for i in 0..2 + rng.below(2) {
            g.r(
                rest,
                &format!("tl{i}"),
                8 + rng.below(6),
                470.0,
                y,
                size,
                NL,
            );
            g.r(
                rest,
                &format!("tv{i}"),
                7 + rng.below(4),
                561.0,
                y,
                size,
                true,
            );
            y -= row_pitch;
        }
    }
    y -= pitch * 2.0;
    g.l(rest, "F0", 60, 150.0, y.min(60.0), 8.0, false);
    // every block above the body comes before it
    let body_start = g.chains[rest][0].0.trim_end_matches('_').to_string();
    for c in 0..rest {
        let end = g.last(c);
        g.order(&end, &body_start);
    }
    rules_desc(&mut g.desc, &rules);
    g
}
