//! The page families. Ids, seeds and generators are fixed: changing one changes its numbers.

use crate::page::{neighbours, style_rng, Doc, Page, DOC_DESC};
use crate::rng::Rng;

mod bank_statement;
mod cards;
mod contract;
mod cv;
mod cv_sidebar;
mod form;
mod gov_form;
mod invoice;
mod letter;
mod newsletter;
mod paper;
mod poster;
mod prose_columns;
mod receipt;
mod resume;
mod scan_skew;
mod slides;

pub struct Family {
    pub id: &'static str,
    /// The generator's name in the review probe, for comparing with old numbers.
    pub probe_name: &'static str,
    pub seed: u64,
    /// The generator. Pages come from `generate`, which adds the line rules
    /// every family shares.
    draw: fn(&mut Rng) -> Page,
    /// The blocks of the page's header and footer that repeat on the pages
    /// around it. A family with none draws no neighbour pages.
    pub furniture: &'static [&'static str],
    /// The blocks a "table-head" neighbour copies (the letterhead and the
    /// table's header row); a family with none draws "deep" instead.
    pub copies: &'static [&'static str],
    /// The page's width: a mirrored header turns about its centre.
    pub width: f32,
}

impl Family {
    /// The next page of the family, with the shared line rules, and the
    /// pages around it in its document when the family has furniture. The
    /// neighbours are drawn from a second stream after the page, so the page
    /// is what it was before neighbours were drawn.
    pub fn generate(&self, rng: &mut Rng) -> Page {
        let mut p = (self.draw)(rng);
        crate::page::merge_rules(&mut p.runs);
        p.derive_line_rules();
        if !self.furniture.is_empty() {
            let mut st = style_rng(rng);
            st.next();
            let mut doc = Doc::draw(&mut st, !self.copies.is_empty());
            // the first page of a document 10%, the last 10%
            let around = match st.below(10) {
                0 => (0, 2),
                1 => (2, 0),
                _ => (2, 2),
            };
            let (before, after) = neighbours(&p.runs, self.furniture, self.copies, self.width, &mut st, doc, around);
            if before.is_empty() && after.is_empty() {
                doc = Doc::Alone;
            }
            p.before = before;
            p.after = after;
            p.desc.push_str(DOC_DESC);
            p.desc.push_str(doc.name());
        }
        p
    }
}

pub const FAMILIES: &[Family] = &[
    Family {
        id: "prose-columns",
        probe_name: "g_prose",
        seed: 0x1234_5678_9ABC_DEF1,
        draw: prose_columns::generate,
        furniture: &["H", "F", "PG"],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "cards",
        probe_name: "g_cards",
        seed: 0x0BAD_CAFE_1234_5679,
        draw: cards::generate,
        furniture: &[],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "scan-skew",
        probe_name: "g_ocr",
        seed: 0x0DDB_A11D_EADB_EEF1,
        draw: scan_skew::generate,
        furniture: &[],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "cv-sidebar",
        probe_name: "g_side",
        seed: 0x5EED_5EED_5EED_5EE1,
        draw: cv_sidebar::generate,
        furniture: &[],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "letter",
        probe_name: "g_inv",
        seed: 0x7777_1234_ABCD_0001,
        draw: letter::generate,
        furniture: &[],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "form",
        probe_name: "f_form",
        seed: 0xF0F0_1234_5678_0001,
        draw: form::generate,
        furniture: &[],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "newsletter",
        probe_name: "f_news",
        seed: 0xF0F0_1234_5678_0002,
        draw: newsletter::generate,
        furniture: &["FT", "PG"],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "paper",
        probe_name: "f_paper",
        seed: 0xF0F0_1234_5678_0003,
        draw: paper::generate,
        furniture: &["PG"],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "slides",
        probe_name: "f_slide",
        seed: 0xF0F0_1234_5678_0004,
        draw: slides::generate,
        furniture: &["FL", "FC", "PG"],
        copies: &[],
        width: 720.0,
    },
    Family {
        id: "receipt",
        probe_name: "f_receipt",
        seed: 0xF0F0_1234_5678_0005,
        draw: receipt::generate,
        furniture: &[],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "invoice",
        probe_name: "f_inv2",
        seed: 0xF0F0_1234_5678_0006,
        draw: invoice::generate,
        furniture: &["F"],
        copies: &["NM", "L", "R", "Hd", "Hq", "Hp", "Ha"],
        width: 612.0,
    },
    Family {
        id: "contract",
        probe_name: "n_legal",
        seed: 0xABCD_0005_0000_0001,
        draw: contract::generate,
        furniture: &["FL", "FM", "FR", "PG"],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "bank-statement",
        probe_name: "n_bank",
        seed: 0xABCD_0005_0000_0002,
        draw: bank_statement::generate,
        furniture: &["FT"],
        copies: &["BK", "BA", "ST", "SP", "Hd", "He", "Hf", "Hg", "Hh"],
        width: 612.0,
    },
    Family {
        id: "gov-form",
        probe_name: "n_gov",
        seed: 0xABCD_0005_0000_0003,
        draw: gov_form::generate,
        furniture: &[],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "poster",
        probe_name: "n_poster",
        seed: 0xABCD_0005_0000_0004,
        draw: poster::generate,
        furniture: &[],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "resume",
        probe_name: "n_resume",
        seed: 0xABCD_0005_0000_0005,
        draw: resume::generate,
        furniture: &[],
        copies: &[],
        width: 612.0,
    },
    Family {
        id: "cv",
        probe_name: "cv",
        seed: 0xC0FF_EE12_3456_789B,
        draw: cv::generate,
        furniture: &[],
        copies: &[],
        width: 612.0,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::Join;
    use std::collections::HashMap;

    fn fingerprint(p: &Page) -> String {
        let mut s = String::new();
        p.fingerprint(&mut s);
        s
    }

    const LABEL_PAGES: usize = 300;

    /// Runs `check` on 300 pages of every family and fails with the count of
    /// bad pages per family, so one run shows every family that breaks.
    fn every_family(check: impl Fn(&Family, &Page) -> Result<(), String>) {
        let mut failures = Vec::new();
        for f in FAMILIES {
            let mut rng = Rng(f.seed);
            let (mut bad, mut first) = (0, None);
            for i in 0..LABEL_PAGES {
                let p = f.generate(&mut rng);
                if let Err(e) = check(f, &p) {
                    bad += 1;
                    first.get_or_insert(format!("page {i} [{}]: {e}", p.cluster));
                }
            }
            if let Some(first) = first {
                failures.push(format!(
                    "{}: {bad} of {LABEL_PAGES} pages, first {first}",
                    f.id
                ));
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    /// Keys are unique, no key is inside another, and groups and ordered
    /// lists only name keys the page has.
    #[test]
    fn keys_are_unique_and_known() {
        every_family(|_, p| {
            for t in &p.truths {
                let keys: Vec<&str> = t.chains.iter().flatten().map(|(k, _)| k.as_str()).collect();
                for (i, a) in keys.iter().enumerate() {
                    for (j, b) in keys.iter().enumerate() {
                        if i != j && a.contains(b) {
                            return Err(format!("key {b} is inside key {a}"));
                        }
                    }
                }
                for k in t
                    .groups
                    .iter()
                    .chain(t.ordered.iter())
                    .flatten()
                    .chain(t.apart.iter().flat_map(|(a, b)| [a, b]))
                {
                    if !keys.contains(&k.as_str()) {
                        return Err(format!("unknown key {k}"));
                    }
                }
            }
            Ok(())
        });
    }

    /// The runs in the order the generator pushed them read correctly.
    #[test]
    fn reference_order_scores_zero() {
        every_family(|_, p| {
            let s = crate::score_page(p, &p.reference());
            if s.total() == 0 {
                Ok(())
            } else {
                Err(format!("{s:?}"))
            }
        });
    }

    /// The reference read bottom to top is wrong, on every page whose scored
    /// keys sit on two or more lines.
    #[test]
    fn reversed_reference_scores_above_zero() {
        every_family(|_, p| {
            let reference = p.reference();
            let keys = p.keys();
            let lines_with_keys = reference
                .lines()
                .filter(|l| keys.iter().any(|k| l.contains(k)))
                .count();
            if lines_with_keys < 2 {
                return Ok(());
            }
            let reversed: Vec<&str> = reference.lines().rev().collect();
            if crate::score_page(p, &reversed.join("\n")).total() > 0 {
                Ok(())
            } else {
                Err("lines read bottom to top score zero".to_string())
            }
        });
    }

    /// Every run starts with a key, so a lost run (a page number, a figure
    /// label) costs a missing key and printing it twice costs a repeat.
    #[test]
    fn every_run_has_a_key() {
        every_family(|_, p| match key_runs(p).1.first() {
            Some(&i) => Err(format!("run {:?} has no key", run_text(p, i))),
            None => Ok(()),
        });
    }

    /// Families of plain prose: wrapped lines may be joined, and a page can
    /// be nothing but wrapped lines.
    const PROSE: &[&str] = &["prose-columns", "scan-skew"];

    /// Every other family has rows (a table, a form, a list), headings over
    /// text, or cards: the page on one line is wrong.
    #[test]
    fn page_on_one_line_scores_above_zero() {
        every_family(|f, p| {
            if PROSE.contains(&f.id)
                || crate::score_page(p, &p.reference().replace('\n', " ")).total() > 0
            {
                Ok(())
            } else {
                Err("the page on one line scores zero".to_string())
            }
        });
    }

    /// A row of boxes (a group) printed on the line of the row above it is
    /// wrong: for each group, the line that starts with its first key joined
    /// to the line before it.
    #[test]
    fn rows_on_the_line_above_score_above_zero() {
        every_family(|_, p| {
            let reference = p.reference();
            let lines: Vec<&str> = reference.lines().collect();
            for g in &p.truths[0].groups {
                let Some(head) = g.first() else { continue };
                let Some(at) = lines
                    .iter()
                    .position(|l| l.starts_with(head.as_str()))
                    .filter(|&i| i > 0)
                else {
                    continue;
                };
                let out = format!(
                    "{}\n{} {}\n{}",
                    lines[..at - 1].join("\n"),
                    lines[at - 1],
                    lines[at],
                    lines[at + 1..].join("\n")
                );
                if crate::score_page(p, &out).total() == 0 {
                    return Err(format!("the row of {head} on the line above scores zero"));
                }
            }
            Ok(())
        });
    }

    /// Two neighbouring lines of the reference that differ in size and sit on
    /// different baselines (a heading and the text under it, a title and the
    /// first card, a footer and the last body line) printed as one line is
    /// wrong, whatever the family and wherever the generator drew them.
    #[test]
    fn joining_lines_of_different_size_scores_above_zero() {
        every_family(|_, p| {
            let reference = p.reference();
            let runs = &p.runs.runs;
            for at in 1..runs.len() {
                let (a, b) = (&runs[at - 1], &runs[at]);
                if (a.size - b.size).abs() < 0.01 || (a.y0 - b.y0).abs() < 0.5 {
                    continue;
                }
                let out = p.reference_joined(at);
                if out != reference && crate::score_page(p, &out).total() == 0 {
                    return Err(format!(
                        "{:?} on the line of {:?} scores zero",
                        run_text(p, at),
                        run_text(p, at - 1)
                    ));
                }
            }
            Ok(())
        });
    }

    /// Two runs drawn one after the other that belong to different chains in
    /// every truth and sit off one line (half the smaller size apart, or
    /// more), printed as one line, is wrong whatever their sizes: the last
    /// letterhead line and a table's header row, a footer and the sidebar's
    /// last line, a summary row and the header row under it.
    #[test]
    fn joining_runs_of_different_chains_scores_above_zero() {
        every_family(|_, p| {
            let reference = p.reference();
            let runs = &p.runs.runs;
            let chain_of = |t: &crate::page::Truth, i: usize| {
                let text = run_text(p, i);
                t.chains
                    .iter()
                    .position(|c| c.iter().any(|(k, _)| text.starts_with(k.as_str())))
            };
            for at in 1..runs.len() {
                let (a, b) = (&runs[at - 1], &runs[at]);
                if (a.y0 - b.y0).abs() < 0.5 * a.size.min(b.size).max(1.0) {
                    continue;
                }
                let apart = p.truths.iter().all(|t| {
                    let (ca, cb) = (chain_of(t, at - 1), chain_of(t, at));
                    ca.is_some() && cb.is_some() && ca != cb
                });
                if !apart {
                    continue;
                }
                let out = p.reference_joined(at);
                if out != reference && crate::score_page(p, &out).total() == 0 {
                    return Err(format!(
                        "{:?} on the line of {:?} scores zero",
                        run_text(p, at),
                        run_text(p, at - 1)
                    ));
                }
            }
            Ok(())
        });
    }

    /// The first line under a clause heading of a contract printed on the
    /// heading's line is wrong, though both have one size.
    #[test]
    fn joining_a_clause_heading_and_the_line_under_it_scores_above_zero() {
        let mut tried = 0;
        for p in pages_of("contract").take(LABEL_PAGES) {
            let reference = p.reference();
            for at in 1..p.runs.runs.len() {
                let (a, b) = (run_text(&p, at - 1), run_text(&p, at));
                if !(a.starts_with('H') && b.starts_with('T')) {
                    continue;
                }
                tried += 1;
                let out = p.reference_joined(at);
                assert!(
                    out == reference || crate::score_page(&p, &out).total() > 0,
                    "[{}] {b:?} on the line of {a:?} scores zero",
                    p.cluster
                );
            }
        }
        assert!(tried > 0);
    }

    /// A run whose words are cut after its key (key kept, text gone) is
    /// wrong: lost text costs even when every key is there. Ten runs a page,
    /// in the order they were drawn; cv's keys are the whole run, so it has
    /// none to cut.
    #[test]
    fn cutting_words_after_a_key_scores_above_zero() {
        every_family(|_, p| {
            let reference = p.reference();
            let (map, _) = key_runs(p);
            let mut keyed: Vec<(&str, usize)> = map.into_iter().collect();
            keyed.sort_by_key(|&(_, r)| r);
            let cut = keyed
                .into_iter()
                .filter(|&(k, r)| run_text(p, r).trim_end().len() > k.len())
                .take(10);
            for (k, r) in cut {
                let text = run_text(p, r);
                let out = reference.replacen(text, k, 1);
                if crate::score_page(p, &out).total() == 0 {
                    return Err(format!("{text:?} cut to {k:?} scores zero"));
                }
            }
            Ok(())
        });
    }

    /// The whole page printed twice is wrong.
    #[test]
    fn page_printed_twice_scores_above_zero() {
        every_family(|_, p| {
            let reference = p.reference();
            if crate::score_page(p, &format!("{reference}\n{reference}")).total() > 0 {
                Ok(())
            } else {
                Err("the page printed twice scores zero".to_string())
            }
        });
    }

    /// Every truth's own chains, in the order their first keys were drawn,
    /// score zero: no constraint makes an accepted reading unreachable.
    #[test]
    fn every_truth_scores_zero_in_its_own_order() {
        every_family(|_, p| {
            let (map, _) = key_runs(p);
            for (ti, t) in p.truths.iter().enumerate() {
                let mut order: Vec<usize> = (0..t.chains.len())
                    .filter(|&c| !t.chains[c].is_empty())
                    .collect();
                order.sort_by_key(|&c| map[t.chains[c][0].0.as_str()]);
                let s = crate::score_page(p, &render_truth(p, ti, &order));
                if s.total() > 0 {
                    return Err(format!("truth {ti}: {s:?}"));
                }
            }
            Ok(())
        });
    }

    /// Single-column pages, where reading top to bottom is right by
    /// construction: (family, cluster prefixes, cluster parts that rule a
    /// page out). Signature blocks side by side are read across.
    const SINGLE_COLUMN: &[(&str, &[&str], &[&str])] = &[
        ("slides", &["bullets"], &[]),
        ("form", &[""], &[]),
        (
            "contract",
            &["margin-numbers", "inline-numbers", "line-numbers"],
            &["sign=two-blocks"],
        ),
    ];

    /// On single-column pages the plain top-to-bottom reader scores zero, so
    /// every page can be won: nothing runs past the footer.
    #[test]
    fn top_to_bottom_wins_single_column_pages() {
        let mut failures = Vec::new();
        for &(id, clusters, unless) in SINGLE_COLUMN {
            let (mut tried, mut bad, mut first) = (0, 0, None);
            for (i, p) in pages_of(id).enumerate() {
                if !clusters.iter().any(|c| p.cluster.starts_with(c))
                    || unless.iter().any(|u| p.cluster.contains(u))
                {
                    continue;
                }
                tried += 1;
                let s = crate::score_page(&p, &crate::measure::raster(&p.runs));
                if s.total() > 0 {
                    bad += 1;
                    first.get_or_insert(format!("page {i} [{}] {}: {s:?}", p.cluster, p.desc));
                }
            }
            if tried == 0 || bad > 0 {
                failures.push(format!(
                    "{id}: {bad} of {tried} pages, first {}",
                    first.unwrap_or_default()
                ));
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    /// The blocks of each family's footer, page numbers under it included.
    const FOOTERS: &[(&str, &[&str])] = &[
        ("prose-columns", &["F", "PG"]),
        ("form", &["FL", "FR"]),
        ("newsletter", &["FT", "PG"]),
        ("slides", &["FL", "FC", "PG"]),
        ("contract", &["FL", "FM", "FR", "PG"]),
        ("bank-statement", &["FT"]),
        ("gov-form", &["FA", "FB", "FC"]),
        ("poster", &["FT"]),
    ];

    /// Nothing runs into the footer: every other run sits at least half a
    /// line above the footer's top baseline, so "the footer after the last
    /// line" can be read. Every page of each family, not 300: a few in ten
    /// thousand is enough to matter.
    #[test]
    fn nothing_runs_into_the_footer() {
        let mut failures = Vec::new();
        for &(id, blocks) in FOOTERS {
            let f = FAMILIES.iter().find(|f| f.id == id).expect("family");
            let mut rng = Rng(f.seed);
            let (mut with_footer, mut bad, mut first) = (0, 0, None);
            for i in 0..20_000 {
                let p = f.generate(&mut rng);
                let is_footer = |r: usize| blocks.contains(&block_name(run_text(&p, r)).as_str());
                let runs = &p.runs.runs;
                let Some(top) = (0..runs.len())
                    .filter(|&r| is_footer(r))
                    .map(|r| runs[r].y0)
                    .max_by(f32::total_cmp)
                else {
                    continue;
                };
                with_footer += 1;
                let low = (0..runs.len())
                    .filter(|&r| !is_footer(r))
                    .find(|&r| runs[r].y0 - top < 0.5 * runs[r].size);
                if let Some(r) = low {
                    bad += 1;
                    first.get_or_insert(format!(
                        "page {i} ({}): {:?} at y {} over the footer at y {top}",
                        p.desc,
                        run_text(&p, r),
                        runs[r].y0
                    ));
                }
            }
            if with_footer == 0 || bad > 0 {
                failures.push(format!(
                    "{id}: {bad} of {with_footer} pages with a footer, first {}",
                    first.unwrap_or_default()
                ));
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    /// No pair that must sit on two lines (a new-line key of a chain and the
    /// key before it, an `apart` pair) shares a baseline: a reader that keeps
    /// the page's lines could never get it right. Every page of every family.
    #[test]
    fn line_rules_never_split_one_baseline() {
        let mut failures = Vec::new();
        for f in FAMILIES {
            let mut rng = Rng(f.seed);
            let (mut bad, mut first) = (0, None);
            for i in 0..20_000 {
                let p = f.generate(&mut rng);
                let (map, _) = key_runs(&p);
                let y = |k: &str| map.get(k).map(|&r| p.runs.runs[r].y0);
                let one_line =
                    |a: &str, b: &str| y(a).zip(y(b)).is_some_and(|(ya, yb)| (ya - yb).abs() < 0.5);
                let found = p.truths.iter().find_map(|t| {
                    let chained = t.chains.iter().flat_map(|c| {
                        c.windows(2)
                            .filter(|w| w[1].1 == Join::NewLine)
                            .map(|w| (w[0].0.as_str(), w[1].0.as_str()))
                    });
                    let apart = t.apart.iter().map(|(a, b)| (a.as_str(), b.as_str()));
                    chained.chain(apart).find(|&(a, b)| one_line(a, b))
                });
                if let Some((a, b)) = found {
                    bad += 1;
                    first.get_or_insert(format!("page {i} ({}): {a} / {b}", p.desc));
                }
            }
            if bad > 0 {
                failures.push(format!(
                    "{}: {bad} pages, first {}",
                    f.id,
                    first.unwrap_or_default()
                ));
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    /// Keys that stand in for a short text: a page number, an axis label, a
    /// quantity. The layout reads geometry, so such a run must be drawn in the
    /// box of the text it replaces (one to three characters), not as wide as
    /// its key.
    const STAND_INS: &[&str] = &["PG", "XT", "YT", "Q"];

    #[test]
    fn stand_in_runs_are_as_wide_as_their_text() {
        every_family(|_, p| {
            for i in 0..p.runs.runs.len() {
                let r = &p.runs.runs[i];
                let text = run_text(p, i);
                if STAND_INS.contains(&block_name(text).as_str())
                    && r.x1 - r.x0 > 3.0 * r.size * 0.5 + 0.01
                {
                    return Err(format!(
                        "run {text:?} is {:.1} pt wide at size {}",
                        r.x1 - r.x0,
                        r.size
                    ));
                }
            }
            Ok(())
        });
    }

    /// The text of run `i`.
    fn run_text(p: &Page, i: usize) -> &str {
        let r = &p.runs.runs[i];
        &p.runs.text[r.start as usize..r.end as usize]
    }

    /// The run that carries each key of the first truth, and the runs that carry none.
    fn key_runs(p: &Page) -> (HashMap<&str, usize>, Vec<usize>) {
        let keys: Vec<&str> = p.keys();
        let mut map = HashMap::new();
        let mut unkeyed = Vec::new();
        for i in 0..p.runs.runs.len() {
            let text = run_text(p, i);
            match keys
                .iter()
                .filter(|k| text.starts_with(**k))
                .max_by_key(|k| k.len())
            {
                Some(k) => {
                    map.insert(*k, i);
                }
                None => unkeyed.push(i),
            }
        }
        (map, unkeyed)
    }

    /// The chains of the first truth in `order`, each chain read the way its
    /// flags say, then every run without a key.
    fn render(p: &Page, order: &[usize]) -> String {
        render_truth(p, 0, order)
    }

    /// The same for truth `ti`.
    fn render_truth(p: &Page, ti: usize, order: &[usize]) -> String {
        let t = &p.truths[ti];
        let (map, unkeyed) = key_runs(p);
        let mut parts = Vec::new();
        for &c in order {
            let mut s = String::new();
            for (k, join) in &t.chains[c] {
                if !s.is_empty() {
                    s.push(if *join == Join::SameLine { ' ' } else { '\n' });
                }
                s.push_str(run_text(p, map[k.as_str()]));
            }
            parts.push(s);
        }
        parts.extend(unkeyed.into_iter().map(|i| run_text(p, i).to_string()));
        parts.join("\n")
    }

    /// The letters a key starts with: the block it belongs to.
    fn block_name(key: &str) -> String {
        let name: String = key
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        if name.is_empty() {
            key.to_string()
        } else {
            name
        }
    }

    /// Blocks that may go anywhere on the page: a page number (PG) and the
    /// axis labels of a figure (XT, YT). Losing one or printing it twice is
    /// what costs.
    const ANYWHERE: &[&str] = &["PG", "XT", "YT"];

    /// Moves of a whole block that a family accepts: (block, the block it now
    /// follows, the block it now precedes), "^" for the start of the page,
    /// "$" for the end, "*" for any. Every other move of a whole chain is wrong.
    fn allowed_moves(id: &str) -> &'static [(&'static str, &'static str, &'static str)] {
        match id {
            // the sidebar and the main column either way round
            "cv-sidebar" => &[("MH", "S", "$"), ("S", "^", "MH")],
            // the letterhead blocks either way round
            "letter" => &[("L", "R", "*"), ("R", "^", "L")],
            // the name block and the right block either way round, Bill to and
            // Ship to either way round, column first (Bill to before the right block)
            "invoice" => &[
                ("R", "^", "NM"),
                ("NM", "R", "*"),
                ("BT", "NM", "R"),
                ("R", "BT", "SH"),
                ("BT", "SH", "*"),
                ("SH", "R", "BT"),
            ],
            // the same: bank and statement title either way round, customer and
            // summary either way round, column first; the title before the summary
            "bank-statement" => &[
                ("ST", "^", "BK"),
                ("BK", "ST", "CU"),
                ("CU", "BK", "ST"),
                ("ST", "CU", "SL"),
                ("ST", "CU", "SM"),
                ("CU", "SL", "*"),
                ("CU", "SM", "*"),
                ("SL", "ST", "CU"),
                ("SM", "ST", "CU"),
            ],
            // the three header blocks in any order; a box value after the label
            // of the next box (labels, then values)
            "gov-form" => &[
                ("FN", "OM", "P"),
                ("FN", "TI", "OM"),
                ("OM", "FN", "TI"),
                ("OM", "^", "FN"),
                ("TI", "OM", "P"),
                ("TI", "^", "FN"),
                ("q", "*", "v"),
                ("v", "q", "*"),
            ],
            // the contact block first or column first (before the sidebar);
            // the sidebar before or after the main column (SU or M)
            "resume" => &[
                ("C", "^", "NM"),
                ("NM", "C", "*"),
                ("C", "M", "S"),
                ("M", "NM", "C"),
                ("M", "S", "$"),
                ("SU", "S", "$"),
                ("S", "C", "*"),
                ("S", "NM", "M"),
                ("S", "NM", "SU"),
            ],
            _ => &[],
        }
    }

    /// Moving one whole chain to any other place on the page is wrong, unless
    /// the family lists that move in `allowed_moves`. Blocks that may go
    /// anywhere stay at the end and don't move.
    #[test]
    fn moving_a_chain_scores_above_zero() {
        every_family(|f, p| {
            let t = &p.truths[0];
            let (map, _) = key_runs(p);
            let mut base: Vec<usize> = (0..t.chains.len())
                .filter(|&c| !t.chains[c].is_empty())
                .collect();
            base.sort_by_key(|&c| map[t.chains[c][0].0.as_str()]);
            let (anywhere, base): (Vec<usize>, Vec<usize>) = base
                .into_iter()
                .partition(|&c| ANYWHERE.contains(&block_name(&t.chains[c][0].0).as_str()));
            let render = |order: &[usize]| render(p, &[order, &anywhere].concat());
            if crate::score_page(p, &render(&base)).total() > 0 {
                return Err("the chains in reading order don't score zero".to_string());
            }
            let name = |c: usize| block_name(&t.chains[c][0].0);
            let allowed = allowed_moves(f.id);
            let fits = |pat: &str, got: &str| pat == "*" || pat == got;
            for (i, &c) in base.iter().enumerate() {
                let rest: Vec<usize> = base.iter().copied().filter(|&x| x != c).collect();
                for j in (0..=rest.len()).filter(|&j| j != i) {
                    let prev = if j == 0 {
                        "^".to_string()
                    } else {
                        name(rest[j - 1])
                    };
                    let next = if j == rest.len() {
                        "$".to_string()
                    } else {
                        name(rest[j])
                    };
                    let who = name(c);
                    if allowed
                        .iter()
                        .any(|&(b, a, n)| b == who && fits(a, &prev) && fits(n, &next))
                    {
                        continue;
                    }
                    let mut order = rest.clone();
                    order.insert(j, c);
                    if crate::score_page(p, &render(&order)).total() == 0 {
                        return Err(format!(
                            "block {who} moved between {prev} and {next} scores zero"
                        ));
                    }
                }
            }
            Ok(())
        });
    }

    /// The reference with the lines of the blocks `moved` names taken out and
    /// put back just before the line that starts with key `before`. None if
    /// the page has no such line or nothing to move.
    fn reference_moved(p: &Page, moved: &[&str], before: &str) -> Option<String> {
        let reference = p.reference();
        let (take, keep): (Vec<&str>, Vec<&str>) = reference
            .lines()
            .partition(|l| moved.contains(&block_name(l).as_str()));
        let at = keep.iter().position(|l| l.starts_with(before))?;
        if take.is_empty() {
            return None;
        }
        let out: Vec<&str> = keep[..at]
            .iter()
            .chain(take.iter())
            .chain(keep[at..].iter())
            .copied()
            .collect();
        Some(out.join("\n"))
    }

    /// The pages of one family, from its seed.
    fn pages_of(id: &str) -> impl Iterator<Item = Page> {
        let f = FAMILIES.iter().find(|f| f.id == id).expect("family");
        let mut rng = Rng(f.seed);
        (0..LABEL_PAGES).map(move |_| f.generate(&mut rng))
    }

    /// Readings that are as right as the reference: each (family, blocks moved,
    /// key they go before, blocks that rule it out) must score zero wherever
    /// the page has them.
    #[test]
    fn other_right_readings_score_zero() {
        let cases: &[(&str, &[&str], &str, &[&str])] = &[
            // the footnote at the foot of the left column, read where it sits
            ("paper", &["FN"], "R1_", &[]),
            // a block at the top left and one at the top right, a block under
            // each: column first (the left blocks, then the right ones) is as
            // right as row first, the same in all three families
            ("invoice", &["R"], "SH0_", &[]),
            ("bank-statement", &["ST", "SP"], "SM_", &[]),
            ("bank-statement", &["ST", "SP"], "SL0_", &["SM"]),
            // without a full-width summary under the banner: the main column,
            // then the contact lines and the sidebar under them
            ("resume", &["C"], "S0_", &["SU"]),
        ];
        let mut failures = Vec::new();
        for &(id, moved, before, unless) in cases {
            let (mut tried, mut bad) = (0, 0);
            for p in pages_of(id) {
                if p.keys()
                    .iter()
                    .any(|k| unless.contains(&block_name(k).as_str()))
                {
                    continue;
                }
                let Some(out) = reference_moved(&p, moved, before) else {
                    continue;
                };
                tried += 1;
                if crate::score_page(&p, &out).total() > 0 {
                    bad += 1;
                }
            }
            if tried == 0 || bad > 0 {
                failures.push(format!(
                    "{id}: {moved:?} before {before}: {bad} of {tried} pages score above zero"
                ));
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    #[test]
    fn generators_are_deterministic() {
        for f in FAMILIES {
            let (mut a, mut b) = (Rng(f.seed), Rng(f.seed));
            for i in 0..200 {
                let (pa, pb) = (f.generate(&mut a), f.generate(&mut b));
                assert_eq!(
                    fingerprint(&pa),
                    fingerprint(&pb),
                    "{} page {i} differs between two runs",
                    f.id
                );
            }
        }
    }
}

#[cfg(test)]
mod rule_tests {
    use super::*;
    use crate::page::Fnv;

    /// Pages per family the tests below look at.
    const PAGES: usize = 400;

    fn family(id: &str) -> &'static Family {
        FAMILIES.iter().find(|f| f.id == id).unwrap()
    }

    /// The fingerprint of a family's first pages with the drawn rules taken
    /// off (their lines and the rule style in the description).
    fn without_rules(f: &Family) -> u64 {
        let mut rng = Rng(f.seed);
        let mut h = Fnv::default();
        let mut buf = String::new();
        for _ in 0..PAGES {
            let mut p = f.generate(&mut rng);
            p.runs.rules.clear();
            p.before.clear();
            p.after.clear();
            if let Some(i) = p.desc.find(crate::page::RULES_DESC) {
                p.desc.truncate(i);
            }
            p.fingerprint(&mut buf);
            h.write(buf.as_bytes());
        }
        h.0
    }

    /// Every generated page's rules are what the library's merge gives for
    /// them, so a page holds the rules a PDF of it would give.
    #[test]
    fn generated_rules_are_merged_as_the_library_merges() {
        for f in FAMILIES {
            let mut rng = Rng(f.seed);
            let mut ruled = 0;
            for i in 0..PAGES {
                let p = f.generate(&mut rng);
                let again = prasasti_pdf::text::merge_rules(p.runs.rules.clone(), &[0.0, 0.0, 612.0, 792.0]);
                assert_eq!(again, p.runs.rules, "{} page {i}", f.id);
                ruled += !p.runs.rules.is_empty() as usize;
            }
            let drawn = [
                "letter",
                "form",
                "invoice",
                "bank-statement",
                "gov-form",
                "contract",
                "prose-columns",
                "paper",
                "newsletter",
                "cv-sidebar",
                "slides",
            ]
            .contains(&f.id);
            assert_eq!(ruled > 0, drawn, "{}: {ruled} of {PAGES} pages have rules", f.id);
        }
    }

    /// Drawing rules takes nothing from a family's main random stream: with
    /// the rules taken off, every page is the page it was before rules were
    /// drawn (fingerprints recorded before the generators drew any).
    /// prose-columns is the one exception: its "hang" decoy (review-3-1
    /// finding 6) sets the running header over one column, because a header
    /// across the columns lets the layout cut the header off before it looks
    /// at the rule and the decoy tests nothing. The header's place and width
    /// come from the rule stream, so the main stream still gives every other
    /// page as it was.
    #[test]
    fn rules_leave_the_pages_as_they_were() {
        let before: &[(&str, u64)] = &[
            ("letter", 0xf9813afdd6eb9f82),
            ("form", 0x0cff55ea706f0eee),
            ("invoice", 0x117f5b99bbfa0d25),
            ("bank-statement", 0x7c110e25e6bb9bf1),
            ("gov-form", 0x4c7d4b87751824ce),
            ("prose-columns", 0x6d3edee4d6f8a4a6),
            ("paper", 0xe83f0eea1082c0ac),
            ("newsletter", 0x9bc4e88cf9fd8cc1),
            ("cv-sidebar", 0xd5b1c75ba8eb5461),
            ("slides", 0x3e55e3bda9652af9),
            ("contract", 0xe55be096e9d842c8),
        ];
        let got: Vec<(&str, u64)> = before.iter().map(|(id, _)| (*id, without_rules(family(id)))).collect();
        assert_eq!(got, before);
    }
}

#[cfg(test)]
mod rule_place_tests {
    use super::*;

    /// A drawn rule never runs through the letters of a line: a horizontal
    /// rule between a run's baseline and the top of its small letters, or a
    /// vertical rule across a run, is a rule no document would print.
    #[test]
    fn rules_cut_through_no_text() {
        let mut failures = Vec::new();
        for f in FAMILIES {
            let mut rng = Rng(f.seed);
            let mut hit = 0;
            let mut first = None;
            for i in 0..2000 {
                let p = f.generate(&mut rng);
                let cuts = p.runs.rules.iter().any(|q| {
                    p.runs.runs.iter().filter(|r| r.y0 == r.y1).any(|r| {
                        let (x0, x1) = (r.x0.min(r.x1), r.x0.max(r.x1));
                        if q.y0 == q.y1 {
                            q.x0 < x1 - 0.5 && q.x1 > x0 + 0.5 && q.y0 > r.y0 + 0.05 * r.size && q.y0 < r.y0 + 0.7 * r.size
                        } else {
                            let mid = r.y0 + 0.35 * r.size;
                            q.x0 > x0 + 0.5 && q.x0 < x1 - 0.5 && q.y0 < mid && q.y1 > mid
                        }
                    })
                });
                if cuts {
                    hit += 1;
                    first.get_or_insert(i);
                }
            }
            if hit > 0 {
                failures.push(format!("{}: {hit} pages, first page {}", f.id, first.unwrap()));
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }
}

#[cfg(test)]
mod neighbour_tests {
    use super::*;
    use crate::page::{block_of, Fnv, PageRuns, Run};
    use prasasti_pdf::repeats::edge;
    use std::collections::{HashMap, HashSet};

    /// Pages per family the tests below look at.
    const PAGES: usize = 400;

    /// A page as it reads alone: no neighbours, no document style.
    fn alone(mut p: Page) -> Page {
        p.before.clear();
        p.after.clear();
        if let Some(i) = p.desc.find(DOC_DESC) {
            p.desc.truncate(i);
        }
        p
    }

    fn doc_of(p: &Page) -> Option<&str> {
        p.desc.find(DOC_DESC).map(|i| &p.desc[i + DOC_DESC.len()..])
    }

    /// Drawing neighbours takes nothing from a family's main stream: with the
    /// neighbours and the document style taken off, every page is the page it
    /// was before neighbours were drawn (fingerprints of the first 400 pages
    /// recorded on 0dc0192). The families without furniture don't change at all.
    #[test]
    fn neighbours_leave_the_pages_as_they_were() {
        let before: &[(&str, u64)] = &[
            ("prose-columns", 0xb0db7e32ef5ec3e9),
            ("cards", 0x6fbc6b9472426683),
            ("scan-skew", 0x10b10caaf3b2ce83),
            ("cv-sidebar", 0x2b164c53554cca08),
            ("letter", 0xa8d42e1532e3b1ee),
            ("form", 0x7248c06877da4fd7),
            ("newsletter", 0xbdd5191180d66da9),
            ("paper", 0xf0b4d5f36e4a3e01),
            ("slides", 0x07f425a9093c33f1),
            ("receipt", 0xf6f5423f6111715f),
            ("invoice", 0x3daac26e360c14e2),
            ("contract", 0x76c046ed8c052755),
            ("bank-statement", 0xb206624ca9f4d1cf),
            ("gov-form", 0xcb74a25920d14f69),
            ("poster", 0x1178bd620a17d563),
            ("resume", 0x223419e89f135913),
            ("cv", 0x0e87c2425fe85a3a),
        ];
        let got: Vec<(&str, u64)> = FAMILIES
            .iter()
            .map(|f| {
                let mut rng = Rng(f.seed);
                let mut h = Fnv::default();
                let mut buf = String::new();
                for _ in 0..PAGES {
                    let p = f.generate(&mut rng);
                    if f.furniture.is_empty() {
                        assert!(p.before.is_empty() && p.after.is_empty() && doc_of(&p).is_none(), "{}", f.id);
                    }
                    alone(p).fingerprint(&mut buf);
                    h.write(buf.as_bytes());
                }
                (f.id, h.0)
            })
            .collect();
        assert_eq!(got, before);
    }

    /// An "alone" page has no neighbours, every other page has some (at most
    /// two each side), and every style is drawn.
    #[test]
    fn neighbours_of_an_alone_page_are_empty() {
        for f in FAMILIES.iter().filter(|f| !f.furniture.is_empty()) {
            let mut rng = Rng(f.seed);
            let mut seen: HashMap<String, usize> = HashMap::new();
            for i in 0..PAGES {
                let p = f.generate(&mut rng);
                let doc = doc_of(&p).unwrap_or_else(|| panic!("{} page {i}: no document style", f.id)).to_string();
                let none = p.before.is_empty() && p.after.is_empty();
                assert_eq!(doc == "alone", none, "{} page {i}: {doc}", f.id);
                assert!(p.before.len() <= 2 && p.after.len() <= 2, "{} page {i}", f.id);
                *seen.entry(doc).or_default() += 1;
            }
            let mut want = vec!["alone", "same", "mirror", "chapter", "other", "body-repeat"];
            want.push(if f.copies.is_empty() { "deep" } else { "table-head" });
            for d in want {
                assert!(seen.contains_key(d), "{}: no {d} page in {PAGES}: {seen:?}", f.id);
            }
        }
    }

    /// The shapes of every piece of every printed row of a page, each with
    /// the runs it is made of: the edge lines of each row alone.
    fn pieces(p: &PageRuns, width: f32) -> Vec<(u64, Vec<u32>)> {
        let mut ys: Vec<f32> = p.runs.iter().filter(|r| r.y0 == r.y1).map(|r| r.y0).collect();
        ys.sort_by(|a, b| b.total_cmp(a));
        ys.dedup();
        let mut out = Vec::new();
        for y in ys {
            let keep: Vec<usize> = (0..p.runs.len()).filter(|&i| p.runs[i].y0 == y && p.runs[i].y1 == y).collect();
            let row = PageRuns {
                text: p.text.clone(),
                runs: keep.iter().map(|&i| p.runs[i]).collect::<Vec<Run>>(),
                ..PageRuns::default()
            };
            let e = edge(&row, width);
            for r in &e.top {
                for piece in e.pieces(r) {
                    out.push((piece.shape, e.runs(piece).iter().map(|&k| keep[k as usize] as u32).collect()));
                }
            }
        }
        out
    }

    /// No filler line of a neighbour has the shape of a line of the scored
    /// page, and only the styles that copy a body line have one in common
    /// with it that isn't furniture.
    #[test]
    fn neighbour_body_lines_are_not_the_pages() {
        let copying = ["body-repeat", "deep", "table-head"];
        for f in FAMILIES.iter().filter(|f| !f.furniture.is_empty()) {
            let mut rng = Rng(f.seed);
            for i in 0..PAGES {
                let p = f.generate(&mut rng);
                let doc = doc_of(&p).unwrap_or_default().to_string();
                let shapes: HashSet<u64> = pieces(&p.runs, f.width).into_iter().map(|(s, _)| s).collect();
                for (k, n) in p.before.iter().chain(&p.after).enumerate() {
                    for (shape, runs) in pieces(n, f.width) {
                        if !shapes.contains(&shape) {
                            continue;
                        }
                        for &r in &runs {
                            let run = &n.runs[r as usize];
                            let t = &n.text[run.start as usize..run.end as usize];
                            let block = block_of(t);
                            assert!(block.is_some(), "{} page {i} ({doc}) neighbour {k}: filler {t:?} has the shape of a line of the page", f.id);
                            if !copying.contains(&doc.as_str()) {
                                assert!(block.is_some_and(|b| f.furniture.contains(&b)), "{} page {i} ({doc}) neighbour {k}: body line {t:?} copied", f.id);
                            }
                        }
                    }
                }
            }
        }
    }
}
