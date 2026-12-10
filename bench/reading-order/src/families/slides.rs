//! A slide exported to PDF: bullets, two columns, text beside a figure, three cards.

use crate::page::*;
use crate::rng::Rng;

pub fn generate(rng: &mut Rng) -> Page {
    gen_slide(rng).into()
}

fn gen_slide(rng: &mut Rng) -> GenPage {
    // rules: a rule under the title 40%
    let mut st = style_rng(rng);
    let title_rule = st.below(10) < 4;
    let mut g = GenPage::new();
    let mode = rng.below(5);
    let footer = rng.below(3);
    let names = [
        "bullets",
        "two-columns",
        "text-and-figure",
        "three-cards",
        "two-columns-with-headings",
    ];
    let title_chars = 10 + rng.below(30);
    g.cluster = format!(
        "{} title={} footer={}",
        names[mode],
        if title_chars as f32 * 14.0 > 330.0 {
            "long"
        } else {
            "short"
        },
        ["none", "three-pieces", "number-only"][footer]
    );
    g.desc = format!(
        "mode {} title_chars {title_chars} footer {footer}",
        names[mode]
    );
    g.l(0, "TI", title_chars, 40.0, 350.0, 28.0, false);
    if title_rule {
        hrule(&mut g.p, 40.0, 572.0, 337.0);
    }
    // the axis labels of a figure, free to go anywhere
    let mut ticks = Vec::new();
    let top = 290.0f32;
    // the lowest baseline a line may have: the footer sits at 20
    let floor = 50.0f32;
    match mode {
        0 => {
            let mut y = top;
            for i in 0..3 + rng.below(4) {
                if y < floor {
                    break;
                }
                // every bullet on a new line
                g.l(0, &format!("B{i}"), 20 + rng.below(40), 40.0, y, 20.0, NL);
                y -= 30.0;
                if rng.below(3) == 0 {
                    for s in 0..1 + rng.below(2) {
                        if y < floor {
                            break;
                        }
                        g.l(
                            0,
                            &format!("B{i}s{s}"),
                            16 + rng.below(40),
                            70.0,
                            y,
                            16.0,
                            NL,
                        );
                        y -= 24.0;
                    }
                }
            }
        }
        1 | 4 => {
            let size = pick(rng, &[16.0f32, 18.0, 20.0]);
            let pitch = size * pick(rng, &[1.25f32, 1.5]);
            let wrap = rng.below(2) == 0;
            let maxc = (300.0 / (size * 0.5)) as usize;
            for (c, &x) in [40.0f32, 380.0].iter().enumerate() {
                let tag = ["L", "R"][c];
                let mut y = top;
                let mut k = 0;
                if mode == 4 {
                    g.l(
                        0,
                        &format!("{tag}h"),
                        8 + rng.below(8),
                        x,
                        y,
                        size + 4.0,
                        false,
                    );
                    y -= pitch * 1.3;
                }
                for _ in 0..2 + rng.below(4) {
                    if y < floor {
                        break;
                    }
                    k += 1;
                    // an item on a new line, its wrapped line anywhere
                    g.l(
                        0,
                        &format!("{tag}{k}"),
                        maxc * 2 / 3 + rng.below(maxc / 3),
                        x,
                        y,
                        size,
                        NL,
                    );
                    y -= pitch;
                    if wrap && rng.below(2) == 0 && y >= floor {
                        k += 1;
                        g.l(
                            0,
                            &format!("{tag}{k}"),
                            6 + rng.below(maxc / 2),
                            x + 14.0,
                            y,
                            size,
                            false,
                        );
                        y -= pitch;
                    }
                    y -= pitch * pick(rng, &[0.0f32, 0.3]);
                }
            }
        }
        2 => {
            let mut y = top;
            for i in 0..3 + rng.below(3) {
                g.l(0, &format!("B{i}"), 14 + rng.below(18), 40.0, y, 18.0, NL);
                y -= 27.0;
            }
            // figure at the right: axis labels, in any order, and a caption
            for i in 0..5 {
                let (yt, xt) = (g.chain(), g.chain());
                ticks.extend([yt, xt]);
                g.l_box(
                    yt,
                    &format!("YT{i}"),
                    (i * 25).to_string().len(),
                    400.0,
                    120.0 + 36.0 * i as f32,
                    9.0,
                    false,
                );
                g.l_box(
                    xt,
                    &format!("XT{i}"),
                    2,
                    430.0 + 50.0 * i as f32,
                    104.0,
                    9.0,
                    false,
                );
            }
            let cap = g.chain();
            g.l(cap, "CP", 30 + rng.below(16), 400.0, 84.0, 12.0, false);
            // the caption after the bullets
            let bullets_end = g.last(0);
            g.order(&bullets_end, "CP");
        }
        _ => {
            for (c, &x) in [40.0f32, 260.0, 480.0].iter().enumerate() {
                let cc = if c == 0 { 0 } else { g.chain() };
                let tag = ["A", "B", "C"][c];
                // the cards left to right
                if c > 0 {
                    let prev = g.last(cc - 1);
                    g.order(&prev, &format!("{tag}h"));
                }
                g.l(
                    cc,
                    &format!("{tag}h"),
                    8 + rng.below(6),
                    x,
                    top,
                    18.0,
                    false,
                );
                let n = 2 + rng.below(3);
                for i in 0..n {
                    g.l(
                        cc,
                        &format!("{tag}{i}"),
                        14 + rng.below(12),
                        x,
                        top - 26.0 - 18.0 * i as f32,
                        14.0,
                        NL,
                    );
                }
            }
        }
    }
    // the title before everything
    for c in (1..g.chains.len()).filter(|c| !ticks.contains(c)) {
        let first = g.chains[c][0].0.trim_end_matches('_').to_string();
        g.order("TI", &first);
    }
    match footer {
        1 => {
            // the footer after every other block
            for c in (0..g.chains.len()).filter(|c| !ticks.contains(c)) {
                let end = g.last(c);
                g.order(&end, "FL");
            }
            let f = g.chain();
            g.l(f, "FL", 20, 40.0, 20.0, 10.0, false);
            g.c(f, "FC", 24, 360.0, 20.0, 10.0, true);
            g.r_box(f, "PG12", 2, 680.0, 20.0, 10.0, true);
        }
        2 => {
            let pg = g.chain();
            g.r_box(pg, "PG12", 2, 680.0, 20.0, 10.0, false);
        }
        _ => {}
    }
    rules_desc(&mut g.desc, if title_rule { "title" } else { "none" });
    g
}
