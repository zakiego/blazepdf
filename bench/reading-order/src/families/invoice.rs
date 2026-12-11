//! An invoice with a name line, letterhead blocks that are not top-aligned, billing and shipping blocks, a table.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_invoice2(rng).into()
}

fn gen_invoice2(rng: &mut Rng) -> GenPage {
    let mut st = style_rng(rng);
    let style = table_style(&mut st);
    let head_rule = st.below(10) < 3;
    let mut g = GenPage::new();
    let size = 10.0f32;
    let pitch = pick(rng, &[12.0f32, 13.0, 14.0]);
    let name_size = pick(rng, &[10.0f32, 12.0, 16.0]);
    let n1 = 2 + rng.below(3);
    let n2 = 2 + rng.below(3);
    let offset = rng.below(3);
    let right_aligned = rng.below(2) == 0;
    let short_right = rng.below(2) == 0;
    let parties = rng.below(2) == 0;
    let body = rng.below(3);
    let rows = if rng.below(4) == 0 {
        0
    } else {
        3 + rng.below(10)
    };
    let row_pitch = pick(rng, &[14.0f32, 16.0, 18.0]);
    g.cluster = format!(
        "meta={} offset={offset} right={} parties={parties}",
        if n2 >= 3 { "3+" } else { "2" },
        if right_aligned {
            "flush-right"
        } else {
            "left-aligned"
        }
    );
    let rules = format!("{}{}", if rows > 0 { TABLE_STYLES[style] } else { "notable" }, if head_rule { "+head" } else { "" });
    g.desc = format!("pitch {pitch} name_size {name_size} addr {n1} meta {n2} offset {offset} right_aligned {right_aligned} short_right {short_right} parties {parties} body {body} rows {rows} row_pitch {row_pitch}");
    let mut y = 760.0f32;
    g.l(0, "NM", 14 + rng.below(12), 50.0, y, name_size, false);
    let first = y - pitch.max(name_size * 1.1);
    for i in 0..n1 {
        // one line of the letterhead per output line
        g.l(
            0,
            &format!("L{i}"),
            16 + rng.below(16),
            50.0,
            first - pitch * i as f32,
            size,
            NL,
        );
    }
    let right = g.chain();
    let ry = match offset {
        0 => y,
        1 => first,
        _ => first - pitch,
    };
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
                ry - pitch * i as f32,
                size,
                NL,
            );
        } else {
            g.l(
                right,
                &format!("R{i}"),
                ch,
                380.0,
                ry - pitch * i as f32,
                size,
                NL,
            );
        }
    }
    let low = (first - pitch * n1 as f32).min(ry - pitch * n2 as f32) + pitch;
    y = (first - pitch * n1 as f32).min(ry - pitch * n2 as f32) - pitch * rng.range(1.0, 4.0);
    if head_rule {
        // a rule under the letterhead, half way to the text under it
        hrule(&mut g.p, 50.0, 561.0, (low - 0.3 * size + y + 0.8 * size) / 2.0);
    }
    if parties {
        // the parties after the name and the address; Ship to, which sits
        // under the letterhead block at the right, after that block too.
        // Bill to may come before the right block (column first), as in
        // bank-statement and resume
        let (left_end, right_end) = (g.last(0), g.last(right));
        let (a, b) = (g.chain(), g.chain());
        let (na, nb) = (2 + rng.below(4), 2 + rng.below(4));
        for i in 0..na {
            g.l(
                a,
                &format!("BT{i}"),
                if i == 0 { 8 } else { 14 + rng.below(18) },
                50.0,
                y - pitch * i as f32,
                size,
                NL,
            );
        }
        for i in 0..nb {
            g.l(
                b,
                &format!("SH{i}"),
                if i == 0 { 8 } else { 14 + rng.below(18) },
                320.0,
                y - pitch * i as f32,
                size,
                NL,
            );
        }
        g.order(&left_end, "BT0");
        g.order(&left_end, "SH0");
        g.order(&right_end, "SH0");
        y -= pitch * (na.max(nb) as f32 + rng.range(1.0, 3.0));
    }
    let rest = g.chain();
    for i in 0..body {
        // a justified paragraph: every line but the last runs to the right margin
        let t = GenPage::text(&format!("B{i}"), 100);
        let x1 = if i + 1 < body {
            561.0
        } else {
            50.0 + rng.range(150.0, 511.0)
        };
        push(&mut g.p, &t, 50.0, y, x1, y, size);
        g.chains[rest].push((format!("B{i}_"), Join::Any));
        y -= pitch;
    }
    if body > 0 {
        y -= pitch * rng.range(0.5, 2.5);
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
