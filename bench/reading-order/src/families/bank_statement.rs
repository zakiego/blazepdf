//! A bank statement: letterhead, customer address beside an account summary, a table of transactions.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_bank(rng).into()
}

fn gen_bank(rng: &mut Rng) -> Gen5 {
    let mut st = style_rng(rng);
    let style = table_style(&mut st);
    let sum_box = st.below(10) < 4;
    let head_rule = st.below(10) < 3;
    // a decoy (review-3-1 finding 6), drawn after the others: on a table
    // with no other rules, a box round one column (the money paid out) 10%.
    // Every line on both sides of the box shares its baseline: a table, not
    // a column beside a block.
    let boxed_col = st.below(10) == 0;
    let mut g = Gen5::new();
    let size = pick(rng, &[9.0f32, 10.0]);
    let pitch = (size * 1.3 * 2.0).round() / 2.0;
    let n_addr = rng.below(3);
    let n_cust = 3 + rng.below(3);
    let n_sum = 2 + rng.below(5);
    let sum_offset = rng.below(3);
    let sum_head = rng.below(2) == 0;
    let msg = rng.below(3);
    let rows = 6 + rng.below(26);
    let row_pitch = (size * pick(rng, &[1.3f32, 1.6, 2.0]) * 2.0).round() / 2.0;
    let gap = rng.range(1.5, 4.0);
    g.g.cluster = format!(
        "summary={} msg={} rows={}",
        if n_sum >= 3 { "3+" } else { "2" },
        if msg > 0 { "yes" } else { "no" },
        if row_pitch / size < 1.5 {
            "tight"
        } else {
            "wide"
        }
    );
    g.g.desc = format!("size {size} addr {n_addr} cust {n_cust} sum {n_sum} offset {sum_offset} head {sum_head} msg {msg} rows {rows} row_pitch {row_pitch} gap {gap:.1}");
    // bank name and address at the left, statement title at the right
    g.g.l(0, "BK", 12 + rng.below(10), 50.0, 780.0, 16.0, false);
    for i in 0..n_addr {
        g.g.l(
            0,
            &format!("BA{i}"),
            20 + rng.below(20),
            50.0,
            764.0 - 10.0 * i as f32,
            8.0,
            false,
        );
    }
    let st = g.g.chain();
    g.g.r(st, "ST", 16 + rng.below(8), 561.0, 780.0, 14.0, false);
    g.g.r(st, "SP", 11, 561.0, 766.0, 9.0, false);
    // customer address at the left, account summary at the right
    let n_head = g.g.p.runs.len();
    let mut y = 720.0f32;
    let cu = g.g.chain();
    for i in 0..n_cust {
        g.g.l(
            cu,
            &format!("CU{i}"),
            12 + rng.below(18),
            50.0,
            y - pitch * i as f32,
            size,
            false,
        );
    }
    let sm = g.g.chain();
    let mut sy = y - pitch * sum_offset as f32;
    let mut body_top = (y + 0.8 * size).max(sy + if sum_head { pitch * 1.3 + 0.8 * (size + 1.0) } else { 0.8 * size });
    if sum_box {
        let top = sy + if sum_head { pitch * 1.3 + size + 1.0 } else { size * 0.8 } + 3.0;
        let bottom = sy - pitch * (n_sum as f32 - 1.0) - 0.4 * size;
        boxrule(&mut g.g.p, 334.0, bottom, 567.0, top);
        body_top = body_top.max(top);
    }
    // the rule under the bank's header sits in the gap between the header and
    // what is under it; a gap too small for a rule apart from the box has none
    let head_bottom = g.g.p.runs[..n_head].iter().map(|r| r.y0 - 0.25 * r.size).fold(f32::MAX, f32::min);
    let head_rule = head_rule && head_bottom - body_top >= 3.0;
    if head_rule {
        hrule(&mut g.g.p, 50.0, 561.0, (head_bottom + body_top) / 2.0);
    }
    if sum_head {
        g.g.l(sm, "SM", 14, 340.0, sy + pitch * 1.3, size + 1.0, false);
    }
    for i in 0..n_sum {
        g.g.l(
            sm,
            &format!("SL{i}"),
            10 + rng.below(12),
            340.0,
            sy,
            size,
            NL,
        );
        g.g.r(
            sm,
            &format!("SV{i}"),
            7 + rng.below(6),
            561.0,
            sy,
            size,
            true,
        );
        sy -= pitch;
    }
    y = (y - pitch * n_cust as f32).min(sy) - pitch * gap;
    let rest = g.g.chain();
    for i in 0..msg {
        g.j(
            rest,
            &format!("MS{i}"),
            100,
            50.0,
            if i + 1 < msg {
                561.0
            } else {
                50.0 + rng.range(150.0, 500.0)
            },
            y,
            size,
            false,
        );
        y -= pitch;
    }
    if msg > 0 {
        y -= pitch * rng.range(0.5, 2.0);
    }
    // the table: every row on a new line
    let table_top = y;
    g.g.l(rest, "Hd", 4, 50.0, y, size, NL);
    g.g.l(rest, "He", 11, 120.0, y, size, true);
    g.g.r(rest, "Hf", 5, 420.0, y, size, true);
    g.g.r(rest, "Hg", 6, 490.0, y, size, true);
    g.g.r(rest, "Hh", 7, 561.0, y, size, true);
    y -= row_pitch;
    g.g.l(rest, "OB", 15, 120.0, y, size, NL);
    g.g.r(rest, "OZ", 9, 561.0, y, size, true);
    y -= row_pitch;
    for i in 0..rows {
        g.g.l(rest, &format!("d{i}"), 9, 50.0, y, size, NL);
        g.g.l(
            rest,
            &format!("x{i}"),
            12 + rng.below(32),
            120.0,
            y,
            size,
            true,
        );
        let ax = if rng.below(3) == 0 { 490.0 } else { 420.0 };
        g.g.r(rest, &format!("m{i}"), 7 + rng.below(4), ax, y, size, true);
        g.g.r(
            rest,
            &format!("z{i}"),
            8 + rng.below(4),
            561.0,
            y,
            size,
            true,
        );
        if rng.below(5) == 0 {
            y -= size * 1.15;
            g.g.l(
                rest,
                &format!("w{i}"),
                10 + rng.below(30),
                120.0,
                y,
                size,
                false,
            );
        }
        y -= row_pitch;
    }
    {
        // one rule per printed row: a row with a second line has its rule under that line
        let mut ys: Vec<f32> = g.g.p.runs.iter().map(|r| r.y0).filter(|&v| v <= table_top + 0.01 && v >= y - 0.01).collect();
        ys.push(y);
        ys.sort_by(|a, b| b.total_cmp(a));
        // the lowest baseline of each printed row
        let mut low: Vec<f32> = Vec::new();
        for v in ys {
            match low.last_mut() {
                Some(l) if *l - v < row_pitch - 0.01 => *l = v,
                _ => low.push(v),
            }
        }
        let ys = low;
        table_rules(&mut g.g.p, style, 46.0, 565.0, &ys, row_pitch, &[112.0, 358.0, 427.0, 497.0]);
        if style == 0 && boxed_col {
            boxrule(&mut g.g.p, 358.0, ys[ys.len() - 1] - 0.3 * row_pitch, 427.0, ys[0] + 0.7 * row_pitch);
        }
    }
    g.g.l(rest, "CB", 15, 120.0, y, size, NL);
    g.g.r(rest, "CZ", 9, 561.0, y, size, true);
    // footer
    for i in 0..1 + rng.below(2) {
        g.g.c(
            rest,
            &format!("FT{i}"),
            60 + rng.below(40),
            306.0,
            (y - 40.0).min(60.0) - 9.0 * i as f32,
            7.0,
            false,
        );
    }
    for k in [
        "BK",
        "ST",
        &format!("CU{}", n_cust - 1),
        &format!("SV{}", n_sum - 1),
    ] {
        g.order(k, if msg > 0 { "MS0" } else { "Hd" });
    }
    g.order("BK", "CU0");
    g.order("BK", "SL0");
    // the statement title and period sit above the summary: before it
    g.order("SP", if sum_head { "SM" } else { "SL0" });
    let table = if style == 0 && boxed_col { "boxed-column" } else { TABLE_STYLES[style] };
    let rules = format!("{}{}{}", table, if sum_box { "+box" } else { "" }, if head_rule { "+head" } else { "" });
    rules_desc(&mut g.g.desc, &rules);
    g
}
