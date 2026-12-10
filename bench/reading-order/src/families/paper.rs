//! The first page of a paper: title, a grid of author blocks, an abstract, one or two columns.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    let mut page: Page = gen_paper(rng).into();
    if let Some(t) = footnote_in_place(&page.truths[0]) {
        page.truths.push(t);
    }
    page
}

/// On a two-column page the footnote sits at the foot of the left column.
/// Read where it sits (left column, footnote, right column) is as right as
/// read after the body, the way `prose-columns` reads a smaller line at the
/// foot of a column. None on a page without both.
fn footnote_in_place(t: &Truth) -> Option<Truth> {
    let fc = t
        .chains
        .iter()
        .position(|c| c.first().is_some_and(|(k, _)| k == "FN0_"))?;
    let at = t.chains[0].iter().position(|(k, _)| k == "R1_")?;
    let mut t = t.clone();
    let footnote = t.chains.remove(fc);
    t.chains[0].splice(at..at, footnote);
    t.ordered.retain(|o| o.last().is_none_or(|k| k != "FN0_"));
    Some(t)
}

fn gen_paper(rng: &mut Rng) -> GenPage {
    // rules: a rule over the body and over the page number across the page
    // 20%, a vertical rule in the gutter 20%, a short rule over the footnote
    // 50%, a frame around the page 10%, an underline under the first
    // section heading 20%. A decoy (review-3-1 finding 6), drawn after the
    // others: on a two-column page the rule over the body with the gutter
    // rule hanging from it 20% ("hang"). The rule meets the gutter rule at
    // its end: no rows.
    let mut st = style_rng(rng);
    let (across, gutter, foot_rule, frame, underline) =
        (st.below(5) == 0, st.below(5) == 0, st.below(2) == 0, st.below(10) == 0, st.below(5) == 0);
    let hang = st.below(5) == 0;
    let mut parts: Vec<&str> = Vec::new();
    let mut underlined = false;
    let mut g = GenPage::new();
    let authors = 1 + rng.below(5);
    let cell_lines = 2 + rng.below(3);
    let two_col = rng.below(3) != 0;
    let abstract_wide = !two_col || rng.below(2) == 0;
    let footnote = rng.below(2) == 0;
    let page_no = rng.below(2) == 0;
    let title_lines = 1 + rng.below(2);
    g.cluster = format!(
        "authors={} body={} abstract={}",
        if authors == 1 {
            "1".to_string()
        } else if authors <= 3 {
            "2-3".to_string()
        } else {
            "4-5".to_string()
        },
        if two_col { "two-col" } else { "one-col" },
        if abstract_wide { "wide" } else { "in-column" }
    );
    g.desc = format!("authors {authors} cell_lines {cell_lines} two_col {two_col} abstract_wide {abstract_wide} footnote {footnote} page_no {page_no} title_lines {title_lines}");
    let mut y = 740.0f32;
    let tc = g.chain();
    for i in 0..title_lines {
        g.c(
            tc,
            &format!("TI{i}"),
            34 + rng.below(18),
            306.0,
            y,
            17.0,
            false,
        );
        y -= 21.0;
    }
    let (gap_title, gap_authors) = (rng.range(4.0, 34.0), rng.range(4.0, 34.0));
    g.desc.push_str(&format!(
        " gap_title {gap_title:.0} gap_authors {gap_authors:.0}"
    ));
    y -= gap_title;
    // author grid: up to three per row, each cell centred
    let mut author_chains = Vec::new();
    let mut a = 0;
    while a < authors {
        let in_row = (authors - a).min(3);
        let centres: Vec<f32> = (0..in_row)
            .map(|i| {
                306.0
                    + (i as f32 - (in_row as f32 - 1.0) / 2.0)
                        * if in_row == 2 { 220.0 } else { 175.0 }
            })
            .collect();
        for &cx in &centres {
            let ac = g.chain();
            author_chains.push(ac);
            for ln in 0..cell_lines {
                let (sz, ch) = match ln {
                    0 => (12.0f32, 10 + rng.below(8)),
                    _ if ln == cell_lines - 1 => (9.0, 16 + rng.below(10)),
                    _ => (10.0, 14 + rng.below(14)),
                };
                g.c(
                    ac,
                    &format!("AU{a}x{ln}"),
                    ch,
                    cx,
                    y - 13.0 * ln as f32,
                    sz,
                    false,
                );
            }
            a += 1;
        }
        y -= 13.0 * cell_lines as f32 + 10.0;
    }
    y -= gap_authors;
    let size = 10.0f32;
    let pitch = 12.0f32;
    if abstract_wide {
        g.c(0, "AH", 8, 306.0, y, 12.0, false);
        y -= 18.0;
        let (ax, ach) = if two_col {
            (50.0f32, 100usize)
        } else {
            (110.0, 78)
        };
        for i in 0..4 + rng.below(8) {
            // the first line under the heading on a new line
            g.l(
                0,
                &format!("AB{i}"),
                ach - rng.below(3),
                ax,
                y,
                size,
                if i == 0 { NL } else { Join::Any },
            );
            y -= pitch;
        }
        y -= 16.0;
    }
    let top = y;
    let bottom = 90.0f32;
    let rows = ((top - bottom) / pitch) as usize;
    // the footnote of the left column is pushed after both columns; the
    // second truth (footnote_in_place) also accepts it between them
    let mut footnote_at = None;
    if two_col {
        let xs = [50.0f32, 320.0];
        for c in 0..2 {
            let mut k = 0usize;
            let mut i = 0;
            let tag = ["L", "R"][c];
            let fn_rows = if footnote && c == 0 { 4 } else { 0 };
            let n_rows = if c == 1 && rng.below(3) == 0 {
                rows - rng.below(rows / 2)
            } else {
                rows - fn_rows
            };
            // a heading and the first line under it each start a line
            let mut under_heading = false;
            if c == 0 && !abstract_wide {
                g.l(0, "AH", 8, xs[0], top, 11.0, false);
                under_heading = true;
                k += 2;
            }
            while k < n_rows {
                i += 1;
                let key = format!("{tag}{i}");
                if rng.below(14) == 0 && k + 3 < n_rows && k > 0 {
                    // section heading
                    k += 1;
                    g.l(
                        0,
                        &key,
                        12 + rng.below(12),
                        xs[c],
                        top - pitch * k as f32 + 2.0,
                        12.0,
                        NL,
                    );
                    if underline && !underlined {
                        underline_last(&mut g.p);
                        underlined = true;
                    }
                    under_heading = true;
                    k += 1;
                    continue;
                }
                let ch = if rng.below(9) == 0 {
                    10 + rng.below(30)
                } else {
                    48 - rng.below(3)
                };
                g.l(
                    0,
                    &key,
                    ch,
                    xs[c],
                    top - pitch * k as f32,
                    size,
                    if std::mem::take(&mut under_heading) {
                        NL
                    } else {
                        Join::Any
                    },
                );
                k += 1;
            }
            if fn_rows > 0 {
                footnote_at = Some(top - pitch * (rows - 2) as f32);
            }
        }
        if let Some(fy) = footnote_at {
            let fc = g.chain();
            g.l(fc, "FN0", 54, xs[0], fy, 8.0, false);
            g.l(fc, "FN1", 28, xs[0], fy - 9.5, 8.0, false);
            if foot_rule {
                hrule(&mut g.p, xs[0], xs[0] + 72.0, fy + 10.0);
                parts.push("footnote");
            }
        }
        if gutter {
            vrule(&mut g.p, 305.0, bottom - 2.0, top + size);
            parts.push("gutter");
        }
    } else {
        let mut k = 0usize;
        let mut i = 0;
        let mut under_heading = false;
        while k < rows.min(30 + rng.below(20)) {
            i += 1;
            let key = format!("L{i}");
            if rng.below(12) == 0 && k > 0 {
                k += 1;
                g.l(
                    0,
                    &key,
                    12 + rng.below(12),
                    110.0,
                    top - pitch * k as f32 + 2.0,
                    12.0,
                    NL,
                );
                if underline && !underlined {
                    underline_last(&mut g.p);
                    underlined = true;
                }
                under_heading = true;
                k += 1;
                continue;
            }
            g.l(
                0,
                &key,
                if rng.below(9) == 0 {
                    10 + rng.below(50)
                } else {
                    78 - rng.below(3)
                },
                110.0,
                top - pitch * k as f32,
                size,
                if std::mem::take(&mut under_heading) {
                    NL
                } else {
                    Join::Any
                },
            );
            k += 1;
        }
        if footnote {
            let fc = g.chain();
            g.l(fc, "FN0", 69, 110.0, bottom - 10.0, 8.0, false);
            if foot_rule {
                hrule(&mut g.p, 110.0, 182.0, bottom + 1.0);
                parts.push("footnote");
            }
        }
    }
    if page_no {
        let pg = g.chain();
        g.l_box(pg, "PG1", 1, 303.0, 50.0, 10.0, false);
    }
    if underlined {
        parts.push("underline");
    }
    if hang && two_col {
        hrule(&mut g.p, 50.0, 560.0, top + 0.9 * pitch);
        vrule(&mut g.p, 305.0, bottom - 2.0, top + 0.9 * pitch);
        parts.push("hang");
    }
    if across {
        let (left, right) = if two_col { (50.0, 560.0) } else { (110.0, 500.0) };
        hrule(&mut g.p, left, right, top + 0.9 * pitch);
        if page_no {
            hrule(&mut g.p, left, right, 64.0);
        }
        parts.push("across");
    }
    if frame {
        boxrule(&mut g.p, 30.0, 30.0, 582.0, 770.0);
        parts.push("frame");
    }
    // the title, then the authors row by row and left to right, then the
    // body; the title, the authors and the body each start a line
    let mut prev = g.last(tc);
    for (n, &ac) in author_chains.iter().enumerate() {
        let first = g.chains[ac][0].0.trim_end_matches('_').to_string();
        g.order(&prev, &first);
        if n == 0 {
            g.apart(&prev, &first);
        }
        prev = g.last(ac);
    }
    let body_start = g.chains[0][0].0.trim_end_matches('_').to_string();
    g.order(&prev, &body_start);
    g.apart(&prev, &body_start);
    // a footnote after the body
    if g.chains.iter().flatten().any(|(k, _)| k == "FN0_") {
        let body_end = g.last(0);
        g.order(&body_end, "FN0");
    }
    rules_desc(&mut g.desc, &style_of(&parts));
    g
}
