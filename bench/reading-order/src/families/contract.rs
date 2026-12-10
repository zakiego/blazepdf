//! A contract: clause numbers in the margin or inline, two columns, or pleading paper with line numbers; signature blocks.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_legal(rng).into()
}

fn gen_legal(rng: &mut Rng) -> Gen5 {
    // the definitions table: none, a rule under each row, a grid, or one
    // vertical rule between the terms and their definitions and no rule
    // across (review-3-1 finding 6), in the shares of a table of items
    // (header, three rules and rows are row rules here: the table has no
    // header row)
    let mut st = style_rng(rng);
    let def_style = match table_style(&mut st) {
        0 => 0,
        1..=3 => 1,
        4 => 2,
        _ => 3,
    };
    let mut def_rules = "none";
    // a line to sign on in each signature block 50%, an underline under the
    // first clause heading 15%
    let (sig_line, underline) = (st.below(2) == 0, st.below(20) < 3);
    let mut underlined = false;
    let mut parts: Vec<&str> = Vec::new();
    let mut g = Gen5::new();
    let size = pick(rng, &[10.0f32, 11.0, 12.0]);
    let pitch = (size * pick(rng, &[1.2f32, 1.35, 1.5]) * 2.0).round() / 2.0;
    let mode = rng.below(4);
    let sign = rng.below(3);
    let defs = mode < 2 && rng.below(3) == 0;
    let footer = rng.below(3);
    let para_gap = pick(rng, &[0.0f32, 0.5, 1.0]);
    let names = [
        "margin-numbers",
        "inline-numbers",
        "two-columns",
        "line-numbers",
    ];
    g.g.cluster = format!(
        "{} sign={} defs={defs}",
        names[mode],
        ["none", "two-blocks", "one-at-right"][sign]
    );
    g.g.desc = format!("size {size} pitch {pitch} mode {} sign {sign} defs {defs} footer {footer} para_gap {para_gap}", names[mode]);
    let cw = size * 0.5;
    let mut y = 760.0f32;
    let title_lines = 1 + rng.below(2);
    for i in 0..title_lines {
        g.g.c(
            0,
            &format!("TI{i}"),
            20 + rng.below(24),
            306.0,
            y,
            size + 4.0,
            false,
        );
        y -= (size + 4.0) * 1.3;
    }
    y -= pitch;
    let full = ((561.0 - 50.0) / cw) as usize;
    let mut last_body = format!("TI{}", title_lines - 1);
    if mode != 3 {
        let n = 2 + rng.below(3);
        for i in 0..n {
            if i + 1 < n {
                g.j(0, &format!("PR{i}"), full, 50.0, 561.0, y, size, false);
            } else {
                g.g.l(
                    0,
                    &format!("PR{i}"),
                    20 + rng.below(full - 30),
                    50.0,
                    y,
                    size,
                    false,
                );
            }
            last_body = format!("PR{i}");
            y -= pitch;
        }
        y -= pitch;
    }
    let bottom = 150.0 + if sign > 0 { pitch * 7.0 } else { 0.0 };
    match mode {
        0 | 1 => {
            let tx = if mode == 0 {
                50.0 + size * pick(rng, &[3.6f32, 4.2, 5.0])
            } else {
                50.0
            };
            let tchars = ((561.0 - tx) / cw) as usize;
            let def_at = if defs { 1 + rng.below(3) } else { usize::MAX };
            let mut c = 0;
            'outer: while y > bottom && c < 12 {
                c += 1;
                // clause heading
                // a clause heading on a new line
                if mode == 0 {
                    g.g.l(0, &format!("n{c}"), 0, 50.0, y, size, NL);
                    g.g.l(0, &format!("H{c}"), 10 + rng.below(20), tx, y, size, true);
                } else {
                    g.g.l(0, &format!("H{c}"), 12 + rng.below(20), tx, y, size, NL);
                }
                if underline && !underlined {
                    underline_last(&mut g.g.p);
                    underlined = true;
                    parts.push("underline");
                }
                last_body = format!("H{c}");
                y -= pitch * (1.0 + para_gap * 0.5);
                if c == def_at {
                    // definitions: a term at the left, its definition at the right
                    let dx = tx + size * pick(rng, &[11.0f32, 13.0, 15.0]);
                    let dchars = ((561.0 - dx) / cw) as usize;
                    let row_gap = pick(rng, &[0.0f32, 0.5]);
                    // (first, last) baseline of each row
                    let mut def_rows: Vec<(f32, f32)> = Vec::new();
                    for k in 0..3 + rng.below(4) {
                        def_rows.push((y, y));
                        g.g.l(0, &format!("D{c}x{k}"), 8 + rng.below(10), tx, y, size, NL);
                        let wraps = rng.below(3);
                        for w in 0..=wraps {
                            let key = format!("E{c}x{k}w{w}");
                            if w < wraps {
                                g.j(0, &key, dchars, dx, 561.0, y, size, w == 0);
                            } else {
                                g.g.l(0, &key, 12 + rng.below(dchars - 14), dx, y, size, w == 0);
                            }
                            last_body = key;
                            if let Some(r) = def_rows.last_mut() {
                                r.1 = y;
                            }
                            y -= pitch;
                        }
                        y -= pitch * row_gap;
                    }
                    if def_style == 3 {
                        def_rules = "columns";
                        let top = def_rows[0].0 + 0.7 * pitch;
                        let bottom = def_rows[def_rows.len() - 1].1 - 0.3 * pitch;
                        vrule(&mut g.g.p, dx - 6.0, bottom, top);
                    } else if def_style > 0 {
                        def_rules = ["none", "rows", "grid"][def_style];
                        let (x0, x1) = (tx - 4.0, 565.0);
                        let top = def_rows[0].0 + 0.7 * pitch;
                        let bottom = def_rows[def_rows.len() - 1].1 - 0.3 * pitch;
                        hrule(&mut g.g.p, x0, x1, top);
                        for &(_, last) in &def_rows {
                            hrule(&mut g.g.p, x0, x1, last - 0.3 * pitch);
                        }
                        if def_style == 2 {
                            for x in [x0, dx - 6.0, x1] {
                                vrule(&mut g.g.p, x, bottom, top);
                            }
                        }
                    }
                    y -= pitch * para_gap;
                    continue;
                }
                for s in 1..=1 + rng.below(3) {
                    let lines = 1 + rng.below(4);
                    for ln in 0..lines {
                        let key = format!("T{c}s{s}w{ln}");
                        if ln == 0 && mode == 0 {
                            g.g.l(0, &format!("n{c}s{s}"), 0, 50.0, y, size, NL);
                        }
                        // on the number's line, or the first line under the heading
                        let join = if ln == 0 && mode == 0 {
                            Join::SameLine
                        } else if ln == 0 && s == 1 && mode == 1 {
                            NL
                        } else {
                            Join::Any
                        };
                        if ln + 1 < lines {
                            g.j(0, &key, tchars, tx, 561.0, y, size, join);
                        } else {
                            g.g.l(0, &key, 14 + rng.below(tchars - 16), tx, y, size, join);
                        }
                        last_body = key;
                        y -= pitch;
                        if y < bottom {
                            break 'outer;
                        }
                    }
                    // list items (a), (b)
                    if rng.below(4) == 0 {
                        for it in 0..2 + rng.below(3) {
                            let key = format!("I{c}s{s}i{it}");
                            g.g.l(
                                0,
                                &key,
                                14 + rng.below(tchars - 24),
                                tx + size * 2.4,
                                y,
                                size,
                                NL,
                            );
                            last_body = key;
                            y -= pitch;
                        }
                    }
                    y -= pitch * para_gap;
                }
            }
        }
        2 => {
            // two columns: the clauses flow down the left column, then the right
            let colw = 241.0f32;
            let cchars = (colw / cw) as usize;
            let rows = ((y - bottom) / pitch) as usize;
            let top = y;
            let mut c = 0;
            for (ci, &x) in [50.0f32, 320.0].iter().enumerate() {
                let mut k = 0usize;
                let n_rows = if ci == 1 && rng.below(3) == 0 {
                    rows - rng.below(rows / 2)
                } else {
                    rows
                };
                while k < n_rows {
                    c += 1;
                    let hkey = format!("H{c}");
                    if rng.below(3) == 0 {
                        g.g.c(
                            0,
                            &hkey,
                            10 + rng.below(14),
                            x + colw / 2.0,
                            top - pitch * k as f32,
                            size,
                            NL,
                        );
                    } else {
                        g.g.l(
                            0,
                            &hkey,
                            10 + rng.below(18),
                            x,
                            top - pitch * k as f32,
                            size,
                            NL,
                        );
                    }
                    last_body = hkey;
                    k += 1;
                    let lines = 2 + rng.below(7);
                    for ln in 0..lines {
                        if k >= n_rows {
                            break;
                        }
                        let key = format!("T{c}w{ln}");
                        let yy = top - pitch * k as f32;
                        // the first line under the heading starts a new line
                        let join = if ln == 0 { NL } else { Join::Any };
                        if ln + 1 < lines {
                            g.j(0, &key, cchars, x, x + colw, yy, size, join);
                        } else {
                            g.g.l(0, &key, 8 + rng.below(cchars - 10), x, yy, size, join);
                        }
                        last_body = key;
                        k += 1;
                    }
                    if para_gap > 0.0 {
                        k += 1;
                    }
                }
            }
            y = top - pitch * rows as f32;
        }
        _ => {
            // pleading paper: a number at the left of every line, double spaced
            let lp = (size * pick(rng, &[2.0f32, 2.2, 2.4])).round();
            let tx = 72.0f32;
            let tchars = ((550.0 - tx) / cw) as usize;
            let n = (((y - bottom) / lp) as usize).min(28);
            let mut para_end = 2 + rng.below(5);
            for i in 1..=n {
                g.g.r(0, &format!("n{i}"), 0, 46.0, y, size - 2.0, NL);
                last_body = format!("n{i}");
                let key = format!("T{i}");
                if i == para_end {
                    // last line of a paragraph, sometimes an empty line after it
                    g.g.l(0, &key, 10 + rng.below(tchars - 12), tx, y, size, true);
                    last_body = key;
                    para_end = i + 2 + rng.below(6);
                } else if i == para_end - 1 && rng.below(3) == 0 {
                    // an empty numbered line or a centred heading
                    if rng.below(2) == 0 {
                        g.g.c(
                            0,
                            &key,
                            12 + rng.below(16),
                            (tx + 550.0) / 2.0,
                            y,
                            size,
                            true,
                        );
                        last_body = key;
                    }
                } else {
                    g.j(0, &key, tchars, tx, 550.0, y, size, true);
                    last_body = key;
                }
                y -= lp;
            }
        }
    }
    // signature blocks
    let mut sig_ends = Vec::new();
    let mut lowest = y;
    if sign > 0 {
        y -= pitch * rng.range(1.0, 3.0);
        if rng.below(2) == 0 {
            g.j(0, "WT", full, 50.0, 561.0, y, size, false);
            last_body = "WT".to_string();
            y -= pitch * rng.range(1.5, 3.0);
        }
        let blocks: &[(&str, f32)] = if sign == 1 {
            &[("SA", 50.0), ("SB", 320.0)]
        } else {
            &[("SB", 320.0)]
        };
        let n = 3 + rng.below(3);
        let space = pitch * rng.range(1.0, 3.0);
        g.g.desc.push_str(&format!(" siglines {n}"));
        for &(tag, x) in blocks {
            let ch = g.g.chain();
            for i in 0..n {
                let yy = y - pitch * i as f32 - if i >= 2 { space } else { 0.0 };
                lowest = lowest.min(yy);
                g.g.l(
                    ch,
                    &format!("{tag}{i}"),
                    if i == 0 {
                        20 + rng.below(12)
                    } else {
                        8 + rng.below(22)
                    },
                    x,
                    yy,
                    size,
                    false,
                );
            }
            if sig_line {
                // in the space over the third line
                let yy = y - pitch * 2.0 - space;
                hrule(&mut g.g.p, x, x + 200.0, yy + size * 1.3);
            }
            g.order(&last_body, &format!("{tag}0"));
            sig_ends.push(format!("{tag}{}", n - 1));
        }
        if sig_line {
            parts.push("signature");
        }
        if sign == 1 {
            g.order(&format!("SA{}", n - 1), "SB0");
        }
    }
    // a signature block that reaches the footer at 40 leaves no room for it
    let footer = if lowest < 40.0 + pitch { 2 } else { footer };
    match footer {
        0 => {
            let pg = g.g.chain();
            g.g.l_box(pg, "PG3", 1, 303.0, 40.0, 9.0, false);
        }
        1 => {
            let f = g.g.chain();
            g.g.l(f, "FL", 22, 50.0, 40.0, 8.0, false);
            g.g.c(f, "FM", 12, 306.0, 40.0, 8.0, true);
            g.g.r(f, "FR", 16, 561.0, 40.0, 8.0, true);
            g.order(&last_body, "FL");
            // and after the signature blocks
            for end in &sig_ends {
                g.order(end, "FL");
            }
        }
        _ => {}
    }
    parts.insert(0, match def_rules {
        "none" => "defs-none",
        "rows" => "defs-rows",
        "columns" => "defs-columns",
        _ => "defs-grid",
    });
    rules_desc(&mut g.g.desc, &parts.join("+"));
    g
}
