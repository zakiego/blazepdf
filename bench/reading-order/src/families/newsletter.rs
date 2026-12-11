//! A newsletter: two or three columns, a headline across them, pull quotes, a sidebar, a footer.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_news(rng).into()
}

fn gen_news(rng: &mut Rng) -> GenPage {
    // rules: vertical rules between the columns 30% (broken at a headline
    // across them), a rule under the masthead 40%, a box around the sidebar
    // 50%, an underline under the headline 20% (none beside a sidebar).
    // Decoys (review-3-1 finding 6), drawn after the others so those stay:
    // column rules that hang from the masthead rule 20% ("hang"), and with a
    // headline a rule across the columns under it that the column rules of
    // the story under it hang from 20% ("story-rule"). A rule that meets a
    // column rule at its end says nothing about rows.
    let mut st = style_rng(rng);
    let (columns, mast_rule, side_box, underline) =
        (st.below(10) < 3, st.below(10) < 4, st.below(2) == 0, st.below(5) == 0);
    let (hang, story_rule) = (st.below(5) == 0, st.below(5) == 0);
    let mut story_y: Option<f32> = None;
    let mut parts: Vec<&str> = Vec::new();
    let mut g = GenPage::new();
    let ncols = if rng.below(2) == 0 { 3 } else { 2 };
    let size = pick(rng, &[9.0f32, 10.0]);
    let pitch = (size * pick(rng, &[1.2f32, 1.3]) * 2.0).round() / 2.0;
    let headline = rng.below(2) == 0;
    let quote = rng.below(3) == 0;
    let sidebar = rng.below(3) == 0;
    let subheads = rng.below(2) == 0;
    let footer = rng.below(2) == 0;
    let dateline = rng.below(2) == 0;
    g.cluster = format!("cols={ncols} headline={headline} quote={quote} sidebar={sidebar}");
    g.desc = format!("cols {ncols} size {size} pitch {pitch} headline {headline} quote {quote} sidebar {sidebar} subheads {subheads} footer {footer} dateline {dateline}");
    let (x0s, chars): (Vec<f32>, usize) = if ncols == 2 {
        (vec![50.0, 320.0], (242.0 / (size * 0.5)) as usize)
    } else {
        (vec![40.0, 220.0, 400.0], (165.0 / (size * 0.5)) as usize)
    };
    let colw = chars as f32 * size * 0.5;
    g.c(0, "MT", 22 + rng.below(10), 306.0, 760.0, 24.0, false);
    if dateline {
        // volume and date: two pieces on one line under the masthead
        g.l(0, "DA", 18, x0s[0], 738.0, 9.0, NL);
        g.r(0, "DB", 10, x0s[ncols - 1] + colw, 738.0, 9.0, true);
    }
    let main_cols = if sidebar { ncols - 1 } else { ncols };
    let tags = ["A", "B", "C"];
    let mut counter = [0usize; 3];
    let qc = rng.below(main_cols);
    // the first line under the masthead, a headline or a subhead starts a line
    let mut story = |g: &mut GenPage,
                     rng: &mut Rng,
                     top: f32,
                     lines: usize,
                     with_quote: bool,
                     part: &str|
     -> f32 {
        let mut low = top;
        let mut under_heading = true;
        for c in 0..main_cols {
            let n = if c == main_cols - 1 && rng.below(2) == 0 {
                lines - rng.below(lines / 3 + 1)
            } else {
                lines
            };
            let mut k = 0.0f32;
            let mut i = 0;
            while i < n {
                counter[c] += 1;
                let key = format!("{}{}{}", tags[c], part, counter[c]);
                if with_quote && c == qc && i == n / 2 {
                    // pull quote: larger text, centred, blank space around
                    k += 1.0;
                    let ql = 2 + rng.below(2);
                    for q in 0..ql {
                        let qs = size + 3.0;
                        let qchars = ((colw - 20.0) / (qs * 0.5)) as usize;
                        g.c(
                            0,
                            &format!("{key}q{q}"),
                            qchars - rng.below(4),
                            x0s[c] + colw / 2.0,
                            top - pitch * k,
                            qs,
                            false,
                        );
                        k += (qs * 1.25 / pitch).max(1.0);
                    }
                    k = k.ceil() + 1.0;
                    i += ql;
                    continue;
                }
                if subheads && i > 0 && rng.below(12) == 0 {
                    k += 1.0;
                    g.l(
                        0,
                        &key,
                        10 + rng.below(12),
                        x0s[c],
                        top - pitch * k,
                        size,
                        NL,
                    );
                    under_heading = true;
                } else {
                    let ch = if rng.below(8) == 0 {
                        8 + rng.below(chars - 10)
                    } else {
                        chars - rng.below(4)
                    };
                    g.l(
                        0,
                        &key,
                        ch,
                        x0s[c],
                        top - pitch * k,
                        size,
                        if std::mem::take(&mut under_heading) {
                            NL
                        } else {
                            Join::Any
                        },
                    );
                }
                k += 1.0;
                i += 1;
            }
            low = low.min(top - pitch * k);
        }
        low
    };
    let top = 700.0f32;
    let total = 16 + rng.below(26);
    let mut low;
    // (bottom, top) of each stretch of the columns
    let mut stretches: Vec<(f32, f32)> = Vec::new();
    if headline {
        let upper = 5 + rng.below(total / 2);
        low = story(&mut g, rng, top, upper, false, "u");
        stretches.push((low, top));
        let hy = low - pitch * 1.5;
        g.l(0, "HL", 34 + rng.below(22), x0s[0], hy, 16.0, NL);
        // not beside a sidebar: the headline runs into its column
        if underline && !sidebar {
            underline_last(&mut g.p);
            parts.push("underline");
        }
        stretches.push((0.0, hy - pitch * 2.0));
        if story_rule {
            story_y = Some(hy - pitch);
        }
        low = story(
            &mut g,
            rng,
            hy - pitch * 2.0,
            (total - upper).max(4),
            quote,
            "v",
        );
    } else {
        low = story(&mut g, rng, top, total, quote, "u");
        stretches.push((0.0, top));
    }
    if sidebar {
        let sc = g.chain();
        let x = x0s[ncols - 1] + 6.0;
        let ss = size - 1.0;
        let sp = ss * 1.3;
        let schars = ((colw - 12.0) / (ss * 0.5)) as usize;
        let mut sy = top - rng.range(0.0, 6.0);
        g.l(sc, "SB0", 10 + rng.below(8), x, sy, size + 1.0, false);
        g.order("MT", "SB0");
        let sb_top = sy + size + 5.0;
        sy -= sp * 1.5;
        for i in 0..6 + rng.below(20) {
            g.l(
                sc,
                &format!("SB{}", i + 1),
                schars - rng.below(6),
                x,
                sy,
                ss,
                if i == 0 { NL } else { Join::Any },
            );
            sy -= sp;
            if rng.below(7) == 0 {
                sy -= sp;
            }
        }
        low = low.min(sy);
        // no box where a headline across the columns runs into the sidebar's column
        let (bx0, by0, bx1) = (x0s[ncols - 1] + 2.0, sy + 0.4 * sp, x0s[ncols - 1] + colw + 2.0);
        let crossed = g.p.runs.iter().any(|r| r.x0 < bx0 && r.x1 > bx0 && r.y0 + 0.8 * r.size > by0 && r.y0 - 0.25 * r.size < sb_top);
        if side_box && !crossed {
            boxrule(&mut g.p, bx0, by0, bx1, sb_top);
            parts.push("sidebar-box");
        }
    }
    if let Some(last) = stretches.last_mut() {
        last.0 = low;
    }
    if columns || hang || story_y.is_some() {
        for (s, &(bottom, top)) in stretches.iter().enumerate() {
            let upper = match (s, story_y) {
                (0, _) if hang => 749.5,
                (1, Some(y)) => y,
                _ => top + size,
            };
            for c in 0..ncols - 1 {
                vrule(&mut g.p, (x0s[c] + colw + x0s[c + 1]) / 2.0, bottom + 0.3 * pitch, upper);
            }
        }
        if let Some(y) = story_y {
            // across the story's columns, to the gutter rule beside a sidebar
            let right = if sidebar { (x0s[main_cols - 1] + colw + x0s[main_cols]) / 2.0 } else { x0s[ncols - 1] + colw };
            hrule(&mut g.p, x0s[0], right, y);
            parts.push("story-rule");
        }
        parts.push(if hang { "hang" } else { "columns" });
    }
    if mast_rule || hang {
        hrule(&mut g.p, x0s[0], x0s[ncols - 1] + colw, 749.5);
        parts.push("masthead");
    }
    if footer {
        // its own chain: it follows the last line of the story and the sidebar, not one of them directly
        let story_end = g.last(0);
        let fc = g.chain();
        g.l(fc, "FT", 100, x0s[0], low - pitch * 2.5, 8.0, false);
        g.order(&story_end, "FT");
        if sidebar {
            let side_end = g.last(1);
            g.order(&side_end, "FT");
        }
        let pg = g.chain();
        g.l_box(pg, "PG4", 1, 303.0, low - pitch * 2.5 - 20.0, size, false);
    }
    rules_desc(&mut g.desc, &style_of(&parts));
    g
}
