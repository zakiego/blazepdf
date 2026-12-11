//! From a family's pages to its numbers: how each page is read (the layout or
//! the top-to-bottom floor), scored and added up.
//!
//! This file is hashed into the scorer (`score::fingerprint`) together with
//! `score.rs` and `main.rs`: an edit here that moves a row is named in
//! --relabel, the same as a change to the pages or the labels.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::panic::{catch_unwind, AssertUnwindSafe};

use prasasti_pdf::layout::layout_among;
use prasasti_pdf::repeats::{edge, Edge};
use prasasti_pdf::text::PageRuns;

use crate::families::Family;
use crate::page::{self, Page};
use crate::rng::Rng;
use crate::score::{all_missing, score_page, Score, Tally};

#[derive(Clone, Copy, PartialEq)]
pub enum Reader {
    /// prasasti's layout.
    Layout,
    /// Top to bottom, then left to right: the floor any layout should beat.
    Raster,
}

/// What to measure for one family.
pub struct Plan<'a> {
    pub pages: usize,
    pub reader: Reader,
    /// Failing pages to print per cluster.
    pub show: usize,
    /// Only print failing pages of clusters starting with this.
    pub cluster: &'a str,
}

pub struct FamilyResult {
    pub total: Tally,
    /// A hash of every page and its truths: what the numbers were measured on.
    pub fingerprint: page::Fnv,
    pub clusters: BTreeMap<String, Tally>,
    pub shown: String,
}

fn read(f: &Family, p: &Page, reader: Reader) -> Option<String> {
    match reader {
        Reader::Layout => catch_unwind(AssertUnwindSafe(|| {
            // the edge lines of the pages around it, in page order
            let edges: Vec<Edge> = p
                .before
                .iter()
                .rev()
                .chain(std::iter::once(&p.runs))
                .chain(&p.after)
                .map(|r| edge(r, f.width))
                .collect();
            let window: Vec<&Edge> = edges.iter().collect();
            layout_among(&p.runs, &window, p.before.len())
        }))
        .ok(),
        // top to bottom reads the page alone
        Reader::Raster => Some(raster(&p.runs)),
    }
}

/// Runs sorted top to bottom, then left to right; runs within half a point of
/// one baseline share a line.
pub fn raster(p: &PageRuns) -> String {
    let mut idx: Vec<usize> = (0..p.runs.len()).collect();
    idx.sort_by(|&a, &b| {
        p.runs[b]
            .y0
            .total_cmp(&p.runs[a].y0)
            .then(p.runs[a].x0.total_cmp(&p.runs[b].x0))
    });
    let mut out = String::new();
    let mut last_y = f32::NAN;
    for i in idx {
        let r = &p.runs[i];
        if !out.is_empty() {
            out.push(if (r.y0 - last_y).abs() < 0.5 {
                ' '
            } else {
                '\n'
            });
        }
        out.push_str(&p.text[r.start as usize..r.end as usize]);
        last_y = r.y0;
    }
    out
}

pub fn run_family(f: &Family, plan: &Plan) -> FamilyResult {
    let mut rng = Rng(f.seed);
    let mut res = FamilyResult {
        total: Tally::default(),
        fingerprint: page::Fnv::default(),
        clusters: BTreeMap::new(),
        shown: String::new(),
    };
    let mut shown_per_cluster: BTreeMap<String, usize> = BTreeMap::new();
    let mut buf = String::new();
    for _ in 0..plan.pages {
        let p = f.generate(&mut rng);
        p.fingerprint(&mut buf);
        res.fingerprint.write(buf.as_bytes());
        let out = read(f, &p, plan.reader);
        let (s, panicked) = match &out {
            Some(o) => (score_page(&p, o), false),
            None => (all_missing(&p), true),
        };
        res.total.add(s, panicked);
        res.clusters
            .entry(p.cluster.clone())
            .or_default()
            .add(s, panicked);
        if plan.show > 0 && s.total() > 0 && p.cluster.starts_with(plan.cluster) {
            let n = shown_per_cluster.entry(p.cluster.clone()).or_default();
            if *n < plan.show {
                *n += 1;
                show(&mut res.shown, f, &p, out.as_deref(), s);
            }
        }
    }
    res
}

fn show(buf: &mut String, f: &Family, p: &Page, out: Option<&str>, s: Score) {
    let _ = writeln!(
        buf,
        "---- {} (probe {}) [{}] breaks {} extra {} missing {} repeated {}",
        f.id, f.probe_name, p.cluster, s.breaks, s.extra, s.missing, s.repeated
    );
    let _ = writeln!(buf, "{}", p.desc);
    let _ = writeln!(buf, "-- output\n{}", out.unwrap_or("(layout panicked)"));
    let _ = writeln!(buf, "-- expected");
    for (i, t) in p.truths.iter().enumerate() {
        if p.truths.len() > 1 {
            let _ = writeln!(buf, "truth {}", i + 1);
        }
        for c in &t.chains {
            // "+" on the same line as the key before, "/" on a new line
            let keys: Vec<String> = c
                .iter()
                .map(|(k, join)| match join {
                    page::Join::Any => k.clone(),
                    page::Join::SameLine => format!("+{k}"),
                    page::Join::NewLine => format!("/{k}"),
                })
                .collect();
            let _ = writeln!(buf, "  chain: {}", keys.join(" "));
        }
        for g in &t.groups {
            let _ = writeln!(buf, "  group: {}", g.join(" "));
        }
        for o in &t.ordered {
            let _ = writeln!(buf, "  ordered: {}", o.join(" < "));
        }
        for (a, b) in &t.apart {
            let _ = writeln!(buf, "  apart: {a} / {b}");
        }
    }
    let _ = writeln!(buf);
}
