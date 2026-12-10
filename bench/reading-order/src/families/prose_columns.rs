//! Two or three columns of prose with one feature in any column (a caption, a centred heading, an equation, a list, a footnote, a short column).

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_prose2(rng).into()
}

fn gen_prose2(rng: &mut Rng) -> GenPage {
    // rules: a rule under the running header and over the footer across the
    // columns 20%, a vertical rule in each gutter 20%, a short rule over a
    // footnote 50%, a frame around the page 10%, an underline under a
    // centred heading 30%. A decoy (review-3-1 finding 6), drawn after the
    // others: with a running header, the header over one column only and a
    // rule under it across the columns that the gutter rules hang from 20%
    // ("hang"). The rule meets each gutter rule at its end: no rows.
    let mut st = style_rng(rng);
    let (across, gutter, foot_rule, frame, underline) =
        (st.below(5) == 0, st.below(5) == 0, st.below(2) == 0, st.below(10) == 0, st.below(10) < 3);
    let (hang, hang_right) = (st.below(5) == 0, st.below(2) == 0);
    let mut parts: Vec<&str> = Vec::new();
    let mut footnote_at: Option<(f32, f32)> = None;
    let mut g = GenPage::new();
    let ncols = if rng.below(4) == 0 { 3 } else { 2 };
    let size = pick(rng, &[9.0f32, 10.0, 10.0, 11.0]);
    let pitch = (size * pick(rng, &[1.15f32, 1.2, 1.3, 1.4]) * 2.0).round() / 2.0;
    let lines = 14 + rng.below(36);
    let header = rng.below(2) == 0;
    let footer = rng.below(2) == 0;
    let page_no = rng.below(3) == 0;
    let same_grid = rng.below(3) != 0;
    let on_grid = rng.below(2) == 0;
    let (x0s, chars): (Vec<f32>, usize) = if ncols == 2 {
        (vec![50.0, 320.0], 46)
    } else {
        (vec![40.0, 220.0, 400.0], 30)
    };
    let colw = chars as f32 * size * 0.5;
    let feature = rng.below(11);
    let fc = rng.below(ncols);
    let names = [
        "none",
        "caption-left",
        "caption-centred",
        "heading-centred",
        "equation",
        "list-indented",
        "two-line-items",
        "short-column",
        "para-blank-lines",
        "footnote",
        "right-aligned-line",
    ];
    g.cluster = format!(
        "{} on_grid={}",
        names[feature],
        if feature == 0 || feature == 7 || feature == 8 || feature == 6 {
            "-".to_string()
        } else {
            on_grid.to_string()
        }
    );
    g.desc = format!("cols {ncols} size {size} pitch {pitch} lines {lines} header {header} footer {footer} page_no {page_no} same_grid {same_grid} on_grid {on_grid} feature {} in col {fc}", names[feature]);
    let top = 700.0f32;
    let hang = hang && header;
    if hang {
        // a running header over one column: "Smith and Jones" at the left, or the title at the right
        let hx = if hang_right { x0s[ncols - 1] } else { x0s[0] };
        g.l(0, "H0", chars - 10, hx, top + 30.0, size, false);
    } else if header {
        g.l(0, "H0", 100, 50.0, top + 30.0, size, false);
    }
    let tags = ["A", "B", "C"];
    let mut lowest = top;
    // the first line under the running header or a heading starts a line
    let mut under_heading = header;
    for c in 0..ncols {
        let shift = if same_grid || c == 0 {
            0.0
        } else {
            rng.range(0.5, pitch - 0.5)
        };
        let grid = |k: f32| top - shift - pitch * k;
        let mut k = 0.0f32; // position in pitches
        let mut n = lines;
        if feature == 7 && c == fc {
            n = 2 + rng.below(5);
        } else if c == ncols - 1 && rng.below(2) == 0 {
            n = lines - rng.below(lines / 3);
        }
        let mut i = 0;
        let here = c == fc;
        let off = |rng: &mut Rng| if on_grid { 0.0 } else { rng.range(0.2, 0.8) };
        while i < n {
            let key = format!("{}{}", tags[c], i + 1);
            let mut ch = chars - rng.below(4);
            if rng.below(7) == 0 {
                ch = 8 + rng.below(chars - 10);
            }
            if here {
                match feature {
                    1 | 2 if i == n / 3 => {
                        k += (4 + rng.below(8)) as f32 + off(rng);
                        let cc = 16 + rng.below(chars - 22);
                        let w = cc as f32 * size * 0.5;
                        let x = if feature == 1 {
                            x0s[c]
                        } else {
                            x0s[c] + (colw - w) / 2.0
                        };
                        g.l(0, &key, cc, x, grid(k), size, false);
                        i += 1;
                        k += (3 + rng.below(3)) as f32;
                        k = k.ceil();
                        continue;
                    }
                    3 if i == n / 2 => {
                        k += 2.0 + off(rng);
                        let cc = 12 + rng.below(10);
                        let w = cc as f32 * size * 0.5;
                        g.l(0, &key, cc, x0s[c] + (colw - w) / 2.0, grid(k), size, NL);
                        if underline {
                            underline_last(&mut g.p);
                            parts.push("underline");
                        }
                        under_heading = true;
                        i += 1;
                        k += 2.0;
                        k = k.ceil();
                        continue;
                    }
                    4 if i == n / 2 => {
                        k += pick(rng, &[1.5f32, 2.0, 2.5]) + if on_grid { 0.0 } else { 0.3 };
                        if on_grid {
                            k = k.ceil();
                        }
                        let cc = 10 + rng.below(8);
                        let w = cc as f32 * size * 0.5;
                        g.l(0, &key, cc, x0s[c] + (colw - w) / 2.0, grid(k), size, false);
                        // equation number, on the line of the equation
                        g.r(0, "EQ", 3, x0s[c] + colw, grid(k), size, true);
                        i += 1;
                        k += pick(rng, &[2.0f32, 2.5, 3.0]);
                        k = k.ceil();
                        continue;
                    }
                    5 if i == n / 3 => {
                        let items = 3 + rng.below(4);
                        let indent = size * pick(rng, &[1.5f32, 2.5, 3.0]);
                        for _ in 0..items {
                            if i >= n {
                                break;
                            }
                            k += 1.0;
                            let key = format!("{}{}", tags[c], i + 1);
                            g.l(
                                0,
                                &key,
                                14 + rng.below(chars - 20),
                                x0s[c] + indent,
                                grid(k),
                                size,
                                false,
                            );
                            i += 1;
                            k += 1.0;
                        }
                        k += 1.0;
                        continue;
                    }
                    6 => {
                        g.l(
                            0,
                            &key,
                            ch,
                            x0s[c],
                            grid(k),
                            size,
                            if std::mem::take(&mut under_heading) {
                                NL
                            } else {
                                Join::Any
                            },
                        );
                        i += 1;
                        k += 1.0;
                        if i < n {
                            let key = format!("{}{}", tags[c], i + 1);
                            g.l(0, &key, ch.min(chars * 2 / 3), x0s[c], grid(k), size, false);
                            i += 1;
                        }
                        k += pick(rng, &[2.0f32, 3.0]);
                        continue;
                    }
                    9 if i == n - 1 => {
                        k += (2 + rng.below(4)) as f32 + off(rng);
                        g.l(0, &key, chars * 4 / 5, x0s[c], grid(k), 8.0, false);
                        footnote_at = Some((x0s[c], grid(k)));
                        i += 1;
                        continue;
                    }
                    10 if i == n / 2 => {
                        k += 2.0 + off(rng);
                        let cc = 12 + rng.below(12);
                        g.r(0, &key, cc, x0s[c] + colw, grid(k), size, false);
                        i += 1;
                        k += 2.0;
                        k = k.ceil();
                        continue;
                    }
                    _ => {}
                }
            }
            g.l(
                0,
                &key,
                ch,
                x0s[c],
                grid(k),
                size,
                if std::mem::take(&mut under_heading) {
                    NL
                } else {
                    Join::Any
                },
            );
            i += 1;
            k += 1.0;
            if feature == 8 && rng.below(5) == 0 {
                k += 1.0;
            }
        }
        lowest = lowest.min(grid(k));
    }
    let bottom = lowest - pitch * 2.5;
    let (left, right) = (x0s[0], x0s[ncols - 1] + colw);
    let head_rule = top + 15.0 + 0.25 * size;
    if hang {
        hrule(&mut g.p, left, right, head_rule);
        for c in 0..ncols - 1 {
            vrule(&mut g.p, (x0s[c] + colw + x0s[c + 1]) / 2.0, lowest + 0.3 * pitch, head_rule);
        }
        parts.push("hang");
    }
    if across && (header || footer) {
        if header {
            hrule(&mut g.p, left, right, head_rule);
        }
        if footer {
            hrule(&mut g.p, left, right, lowest - pitch * 1.25);
        }
        parts.push("across");
    }
    if gutter {
        for c in 0..ncols - 1 {
            vrule(&mut g.p, (x0s[c] + colw + x0s[c + 1]) / 2.0, lowest + 0.3 * pitch, top + size);
        }
        parts.push("gutter");
    }
    if let (true, Some((x, y))) = (foot_rule, footnote_at) {
        hrule(&mut g.p, x, x + colw * 0.3, y + 10.0);
        parts.push("footnote");
    }
    if frame && bottom - 40.0 >= 10.0 {
        boxrule(&mut g.p, left - 15.0, bottom - 40.0, right + 15.0, top + 45.0);
        parts.push("frame");
    }
    if footer {
        g.l(0, "F0", 100, 50.0, bottom, size, NL);
    }
    if page_no {
        let pg = g.chain();
        g.l_box(pg, "PG17", 2, 300.0, bottom - 24.0, size, false);
    }
    rules_desc(&mut g.desc, &style_of(&parts));
    g
}
