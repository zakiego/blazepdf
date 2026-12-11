//! A government form with boxed fields (a small label over a value), check boxes, numbered lines, instructions.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_gov(rng).into()
}

fn gen_gov(rng: &mut Rng) -> Gen5 {
    let mut st = style_rng(rng);
    let ruled = st.below(5) != 0;
    let mut g = Gen5::new();
    let sections = 2 + rng.below(3);
    let bottom_mode = rng.below(3);
    let footer = rng.below(3) != 0;
    let item_pitch = pick(rng, &[12.0f32, 14.5, 18.0]);
    let box_h = pick(rng, &[24.0f32, 28.0, 32.0]);
    g.g.cluster = String::new();
    g.g.desc = format!("sections {sections} bottom {bottom_mode} footer {footer} item_pitch {item_pitch} box_h {box_h}");
    // header: form number at the left, title in the middle, year at the right
    let (a, b, c) = (g.g.chain(), g.g.chain(), g.g.chain());
    g.g.l(a, "FN", 4, 40.0, 752.0, 18.0, false);
    g.g.l(a, "FO", 22, 40.0, 740.0, 7.0, false);
    g.g.c(b, "TI", 24 + rng.below(16), 306.0, 756.0, 13.0, false);
    g.g.c(b, "TJ", 40 + rng.below(30), 306.0, 742.0, 8.0, false);
    g.g.r(c, "OM", 16, 572.0, 760.0, 7.0, false);
    g.g.r(c, "YR", 0, 572.0, 740.0, 20.0, false);
    if ruled {
        hrule(&mut g.g.p, 40.0, 572.0, 728.0);
    }
    let mut y = 712.0f32;
    let mut first: Option<String> = None;
    let mut prev_row: Option<String> = None;
    // the keys of the row above: the next row starts on a new line
    let mut prev_line: Vec<String> = Vec::new();
    let mut kinds = [false; 3];
    let mut n = 0;
    let link = |g: &mut Gen5,
                key: &str,
                prev_row: &mut Option<String>,
                first: &mut Option<String>,
                prev_line: &[String]| {
        if let Some(p) = prev_row.as_ref() {
            g.order(p, key);
        }
        for x in prev_line {
            g.g.apart(x, key);
        }
        if first.is_none() {
            *first = Some(key.to_string());
        }
        *prev_row = Some(key.to_string());
    };
    for s in 0..sections {
        let pc = g.g.chain();
        g.g.l(
            pc,
            &format!("P{s}"),
            26 + rng.below(30),
            40.0,
            y,
            10.0,
            false,
        );
        link(
            &mut g,
            &format!("P{s}"),
            &mut prev_row,
            &mut first,
            &prev_line,
        );
        prev_line = vec![format!("P{s}")];
        y -= 18.0;
        let kind = rng.below(3);
        kinds[kind] = true;
        // the first row of a section follows its heading, on a new line
        let mut section = Some(pc);
        if kind == 2 {
            // a row of check boxes
            let ck = pc;
            n += 1;
            g.g.l(ck, &format!("K{n}"), 14, 40.0, y, 9.0, NL);
            let mut x = 150.0f32;
            let mut line = vec![format!("K{n}")];
            for o in 0..3 + rng.below(2) {
                let chars = 8 + rng.below(10);
                if x + chars as f32 * 4.5 > 572.0 {
                    break;
                }
                g.g.l(ck, &format!("k{n}o{o}"), chars, x, y, 9.0, true);
                line.push(format!("k{n}o{o}"));
                x += chars as f32 * 4.5 + rng.range(18.0, 34.0);
            }
            link(
                &mut g,
                &format!("K{n}"),
                &mut prev_row,
                &mut first,
                &prev_line,
            );
            prev_line = line;
            y -= 20.0;
        }
        if kind != 1 {
            // rows of boxes: a small label over a value
            for _ in 0..2 + rng.below(4) {
                let pat: &[f32] = pick(
                    rng,
                    &[
                        &[1.0f32][..],
                        &[0.6, 0.4],
                        &[0.5, 0.5],
                        &[0.4, 0.3, 0.3],
                        &[0.5, 0.25, 0.25],
                        &[0.25, 0.25, 0.25, 0.25],
                        &[0.4, 0.2, 0.2, 0.2],
                        &[0.7, 0.3],
                    ],
                );
                if ruled {
                    // the boxes of the row: a rule over and under it, and one between two boxes
                    let (top, bottom) = (y + 8.0, y + 8.0 - box_h);
                    hrule(&mut g.g.p, 40.0, 572.0, top);
                    hrule(&mut g.g.p, 40.0, 572.0, bottom);
                    let mut bx = 40.0f32;
                    vrule(&mut g.g.p, bx, bottom, top);
                    for &f in pat {
                        bx += 532.0 * f;
                        vrule(&mut g.g.p, bx, bottom, top);
                    }
                }
                let mut x = 40.0f32;
                let mut group = Vec::new();
                let (mut labels, mut values) = (Vec::new(), Vec::new());
                let mut head = String::new();
                for &f in pat {
                    let w = 532.0 * f;
                    n += 1;
                    let (lk, vk) = (format!("q{n}"), format!("v{n}"));
                    let lc = (8 + rng.below(26)).min(((w - 10.0) / 3.5) as usize);
                    let (bc, join) = match section.take() {
                        Some(c) => (c, NL),
                        None => (g.g.chain(), Join::Any),
                    };
                    g.g.l(bc, &lk, lc, x + 3.0, y, 7.0, join);
                    group.push(format!("{lk}_"));
                    labels.push(format!("{lk}_"));
                    if head.is_empty() {
                        head = lk.clone();
                    }
                    if rng.below(5) != 0 {
                        let vc = (4 + rng.below(24)).min(((w - 10.0) / 5.0) as usize);
                        let vc2 = g.g.chain();
                        g.g.l(vc2, &vk, vc, x + 3.0, y - 12.0, 10.0, false);
                        group.push(format!("{vk}_"));
                        values.push(format!("{vk}_"));
                        g.order(&lk, &vk);
                    }
                    x += w;
                }
                g.groups.push(group);
                link(&mut g, &head, &mut prev_row, &mut first, &prev_line);
                prev_line = labels
                    .iter()
                    .chain(values.iter())
                    .map(|k| k.trim_end_matches('_').to_string())
                    .collect();
                // labels left to right and values left to right, in either reading
                g.ordered.push(labels);
                g.ordered.push(values);
                y -= box_h;
            }
        } else {
            // numbered lines with an amount at the right, each on a new line
            let lc = pc;
            for row in 0..4 + rng.below(7) {
                n += 1;
                let mut line = vec![format!("u{n}"), format!("t{n}"), format!("r{n}")];
                g.g.l(lc, &format!("u{n}"), 0, 40.0, y, 9.0, NL);
                g.g.l(lc, &format!("t{n}"), 20 + rng.below(58), 64.0, y, 9.0, true);
                g.g.l(lc, &format!("r{n}"), 0, 474.0, y, 7.0, true);
                if ruled {
                    // the entry line of the amount
                    hrule(&mut g.g.p, 486.0, 572.0, y - 2.5);
                }
                if rng.below(3) != 0 {
                    g.g.r(lc, &format!("a{n}"), 6 + rng.below(4), 568.0, y, 9.0, true);
                    line.push(format!("a{n}"));
                }
                if row == 0 {
                    link(
                        &mut g,
                        &format!("u{n}"),
                        &mut prev_row,
                        &mut first,
                        &prev_line,
                    );
                }
                prev_line = line;
                y -= item_pitch;
            }
            y -= 6.0;
        }
        y -= 6.0;
    }
    g.g.cluster = format!(
        "boxes={} lines={} checks={} bottom={}",
        kinds[0] || kinds[2],
        kinds[1],
        kinds[2],
        ["none", "two-col-instructions", "wide-instructions"][bottom_mode]
    );
    for k in ["FN", "TI", "YR"] {
        let f = first.clone().unwrap();
        g.order(k, &f);
    }
    // instructions
    let mut instructions_end = None;
    if bottom_mode > 0 && y > 150.0 {
        let ic = g.g.chain();
        y -= 8.0;
        g.g.l(ic, "IH", 20, 40.0, y, 10.0, false);
        g.order(prev_row.as_ref().unwrap(), "IH");
        for x in &prev_line {
            g.g.apart(x, "IH");
        }
        y -= 14.0;
        let rows = (((y - 70.0) / 9.5) as usize).min(6 + rng.below(20));
        if bottom_mode == 1 {
            for (tag, x) in [("IL", 40.0f32), ("IR", 312.0)] {
                for i in 0..rows {
                    let last = i + 1 == rows;
                    if last {
                        g.g.l(
                            ic,
                            &format!("{tag}{i}"),
                            20 + rng.below(40),
                            x,
                            y - 9.5 * i as f32,
                            8.0,
                            false,
                        );
                    } else {
                        g.j(
                            ic,
                            &format!("{tag}{i}"),
                            64,
                            x,
                            x + 260.0,
                            y - 9.5 * i as f32,
                            8.0,
                            false,
                        );
                    }
                }
            }
        } else {
            for i in 0..rows.min(8) {
                g.j(
                    ic,
                    &format!("IL{i}"),
                    100,
                    40.0,
                    572.0,
                    y - 9.5 * i as f32,
                    8.0,
                    false,
                );
            }
        }
        instructions_end = Some(g.g.last(ic));
    }
    // the footer sits at 36: a page whose rows reach down to 48 has no room
    // for it, so it goes without (rows of boxes and numbered lines have no floor)
    let lowest = g.g.p.runs.iter().map(|r| r.y0).fold(f32::MAX, f32::min);
    if footer && lowest < 48.0 {
        g.g.desc.push_str(" (no room for the footer)");
    }
    if footer && lowest >= 48.0 {
        if ruled && lowest >= 56.0 {
            hrule(&mut g.g.p, 40.0, 572.0, 46.0);
        }
        if ruled {
            // the boxes of a low row end over the footer, not through it
            for q in g.g.p.rules.iter_mut() {
                q.y0 = q.y0.max(44.0);
                q.y1 = q.y1.max(44.0);
            }
        }
        let f = g.g.chain();
        g.g.l(f, "FA", 52, 40.0, 36.0, 7.0, false);
        g.g.c(f, "FB", 15, 330.0, 36.0, 7.0, true);
        g.g.r(f, "FC", 22, 572.0, 36.0, 8.0, true);
        g.order(prev_row.as_ref().unwrap(), "FA");
        for x in &prev_line {
            g.g.apart(x, "FA");
        }
        if let Some(end) = &instructions_end {
            g.order(end, "FA");
            g.g.apart(end, "FA");
        }
    }
    rules_desc(&mut g.g.desc, if ruled { "ruled" } else { "none" });
    g
}
