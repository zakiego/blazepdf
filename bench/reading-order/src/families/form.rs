//! A form of label and value pairs: one or two pairs per row, label over value, or right-aligned labels.

use crate::page::*;
use crate::rng::Rng;

/// Rows are ordered top to bottom with `ordered` pairs between row heads (the
/// first label of a row), as `gov-form` does. Two pairs on one row are a group,
/// read left to right.
/// A row of boxes with a label over each value has a second accepted reading:
/// the labels of the row, then its values.
pub fn generate(rng: &mut Rng) -> Page {
    gen_form(rng)
}

fn gen_form(rng: &mut Rng) -> Page {
    let mut g = GenPage::new();
    let size = pick(rng, &[9.0f32, 10.0, 10.0, 11.0]);
    let pitch = (size * pick(rng, &[1.3f32, 1.5, 1.8, 2.2]) * 2.0).round() / 2.0;
    let mode = rng.below(4);
    let instr = rng.below(3);
    let sections = 1 + rng.below(4);
    let names = ["one-pair-per-row", "two-pairs-per-row", "label-over-value", "right-aligned-labels"];
    g.cluster = format!("{} pitch={}", names[mode], if pitch / size < 1.4 { "tight" } else if pitch / size < 2.0 { "medium" } else { "wide" });
    g.desc = format!("size {size} pitch {pitch} mode {} instr {instr} sections {sections}", names[mode]);
    let mut y = 760.0f32;
    g.l(0, "TT", 30 + rng.below(20), 50.0, y, 14.0, false);
    y -= pitch.max(20.0) + 6.0;
    for i in 0..instr {
        g.l(0, &format!("IN{i}"), 100, 50.0, y, size, false);
        y -= size * 1.2;
    }
    if instr > 0 {
        y -= pitch;
    }
    let mut n = 0;
    // the key every next row or heading must follow
    let mut prev = g.last(0);
    // label over value: the chains of the pairs, and per row the (label, value) keys
    let mut pair_chains = Vec::new();
    let mut box_rows: Vec<Vec<(String, String)>> = Vec::new();
    for s in 0..sections {
        let hc = g.chain();
        g.l(hc, &format!("SH{s}"), 14 + rng.below(16), 50.0, y, size + 1.0, false);
        g.order(&prev, &format!("SH{s}"));
        prev = format!("SH{s}");
        y -= pitch + 2.0;
        let rows = 2 + rng.below(6);
        match mode {
            0 | 3 => {
                let tab = pick(rng, &[190.0f32, 230.0, 280.0]);
                for _ in 0..rows {
                    n += 1;
                    let lc = 6 + rng.below(18);
                    if mode == 0 {
                        g.l(hc, &format!("L{n}"), lc, 50.0, y, size, false);
                    } else {
                        g.r(hc, &format!("L{n}"), lc, tab - 12.0, y, size, false);
                    }
                    let vc = 5 + rng.below(40);
                    g.l(hc, &format!("V{n}"), vc, tab, y, size, true);
                    // a value that wraps (an address)
                    if rng.below(6) == 0 {
                        for w in 0..1 + rng.below(2) {
                            y -= size * 1.2;
                            g.l(hc, &format!("V{n}w{w}"), 10 + rng.below(30), tab, y, size, false);
                        }
                    }
                    y -= pitch;
                }
                prev = g.last(hc);
            }
            1 => {
                for _ in 0..rows {
                    let mut row = Vec::new();
                    for (k, (lx, vx)) in [(50.0f32, 150.0f32), (320.0, 420.0)].iter().enumerate() {
                        if k == 1 && rng.below(5) == 0 {
                            continue;
                        }
                        n += 1;
                        let pc = g.chain();
                        g.l(pc, &format!("L{n}"), 6 + rng.below(12), *lx, y, size, false);
                        g.l(pc, &format!("V{n}"), 5 + rng.below(22), *vx, y, size, true);
                        row.push(format!("L{n}_"));
                        row.push(format!("V{n}_"));
                    }
                    let head = row[0].trim_end_matches('_').to_string();
                    g.order(&prev, &head);
                    prev = head;
                    // the pairs of a row left to right
                    g.ordered.push(row.iter().step_by(2).cloned().collect());
                    g.groups.push(row);
                    y -= pitch;
                }
            }
            _ => {
                let ncol = 2 + rng.below(2);
                let xs: Vec<f32> = if ncol == 2 { vec![50.0, 320.0] } else { vec![50.0, 230.0, 410.0] };
                for _ in 0..rows.div_ceil(2) {
                    let mut row = Vec::new();
                    for &x in &xs {
                        n += 1;
                        let pc = g.chain();
                        g.l(pc, &format!("L{n}"), 8 + rng.below(14), x, y, size - 2.0, false);
                        g.l(pc, &format!("V{n}"), 6 + rng.below(if ncol == 2 { 36 } else { 22 }), x, y - size * 1.25, size, false);
                        pair_chains.push(pc);
                        row.push((format!("L{n}_"), format!("V{n}_")));
                    }
                    let head = row[0].0.trim_end_matches('_').to_string();
                    g.order(&prev, &head);
                    prev = head;
                    // the boxes of a row come out together, in either reading, labels
                    // left to right and values left to right
                    g.groups.push(row.iter().flat_map(|(lk, vk)| [lk.clone(), vk.clone()]).collect());
                    g.ordered.push(row.iter().map(|(lk, _)| lk.clone()).collect());
                    g.ordered.push(row.iter().map(|(_, vk)| vk.clone()).collect());
                    box_rows.push(row);
                    y -= size * 1.25 + pitch;
                }
            }
        }
        y -= pitch * 0.6;
    }
    // signature row
    let signed = rng.below(2) == 0;
    if signed {
        y -= pitch;
        let a = g.chain();
        g.l(a, "SG", 12, 50.0, y, size, false);
        g.l(a, "SGv", 20, 130.0, y, size, true);
        let b = g.chain();
        g.l(b, "DT", 6, 360.0, y, size, false);
        g.l(b, "DTv", 14, 410.0, y, size, true);
        g.order(&prev, "SG");
        g.order(&prev, "DT");
        // the row left to right
        g.order("SGv", "DT");
    }
    // footer: form number at the left, page at the right
    if rng.below(2) == 0 {
        let f = g.chain();
        g.l(f, "FL", 24, 50.0, 40.0, 8.0, false);
        g.r(f, "FR", 12, 561.0, 40.0, 8.0, true);
        g.order(&prev, "FL");
        if signed {
            g.order("SG", "FL");
            g.order("DT", "FL");
        }
    }
    let alt = (!box_rows.is_empty()).then(|| {
        let mut chains: Vec<Vec<(String, bool)>> = g.chains.iter().enumerate().filter(|(i, _)| !pair_chains.contains(i)).map(|(_, c)| c.clone()).collect();
        for row in &box_rows {
            let labels = row.iter().enumerate().map(|(i, (lk, _))| (lk.clone(), i > 0));
            let values = row.iter().enumerate().map(|(i, (_, vk))| (vk.clone(), i > 0));
            chains.push(labels.chain(values).collect());
        }
        Truth { chains, groups: g.groups.clone(), ordered: g.ordered.clone() }
    });
    let mut page: Page = g.into();
    page.truths.extend(alt);
    page
}
