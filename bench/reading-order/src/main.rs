//! Reading-order benchmark: generates pages of each layout family, reads them
//! with prasasti's layout and counts the pages that come out in a wrong order.
//!
//! ```text
//! cargo run --release -p reading-order-bench -- [--pages N] [--family id,id] [--json PATH] [--show N] [--cluster PREFIX] [--reader layout|raster]
//! ```

mod families;
mod page;
mod rng;
mod score;
mod trig;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

use families::{Family, FAMILIES};
use page::Page;
use prasasti_pdf::layout::layout;
use prasasti_pdf::text::PageRuns;
use rng::Rng;
use score::Score;

struct Args {
    pages: usize,
    families: Option<Vec<String>>,
    json: Option<String>,
    show: usize,
    cluster: String,
    reader: Reader,
}

#[derive(Clone, Copy, PartialEq)]
enum Reader {
    /// prasasti's layout.
    Layout,
    /// Top to bottom, then left to right: the floor any layout should beat.
    Raster,
}

const USAGE: &str = "usage: reading-order-bench [--pages N] [--family id,id] [--json PATH] [--show N] [--cluster PREFIX] [--reader layout|raster]";

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        pages: 20_000,
        families: None,
        json: None,
        show: 0,
        cluster: String::new(),
        reader: Reader::Layout,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--pages" => a.pages = value()?.parse().map_err(|e| format!("--pages: {e}"))?,
            "--family" => a.families = Some(value()?.split(',').map(str::to_string).collect()),
            "--json" => a.json = Some(value()?),
            "--show" => a.show = value()?.parse().map_err(|e| format!("--show: {e}"))?,
            "--cluster" => a.cluster = value()?,
            "--reader" => {
                a.reader = match value()?.as_str() {
                    "layout" => Reader::Layout,
                    "raster" => Reader::Raster,
                    other => return Err(format!("unknown reader {other}; known: layout,raster")),
                }
            }
            "-h" | "--help" => return Err(USAGE.to_string()),
            _ => return Err(format!("unknown argument {flag}\n{USAGE}")),
        }
    }
    if let Some(ids) = &a.families {
        for id in ids {
            if !FAMILIES.iter().any(|f| f.id == id) {
                let known: Vec<&str> = FAMILIES.iter().map(|f| f.id).collect();
                return Err(format!("unknown family {id}; known: {}", known.join(",")));
            }
        }
    }
    Ok(a)
}

#[derive(Default, Clone, Copy)]
struct Tally {
    pages: usize,
    bad_pages: usize,
    breaks: usize,
    missing: usize,
    panics: usize,
}

impl Tally {
    fn add(&mut self, s: Score, panicked: bool) {
        self.pages += 1;
        if s.total() > 0 {
            self.bad_pages += 1;
        }
        self.breaks += s.breaks + s.extra + s.repeated;
        self.missing += s.missing;
        if panicked {
            self.panics += 1;
        }
    }
}

struct FamilyResult {
    total: Tally,
    /// A hash of every page and its truths: what the numbers were measured on.
    fingerprint: page::Fnv,
    clusters: BTreeMap<String, Tally>,
    shown: String,
}

/// Every scored key of the page, as if the reader had lost all of them.
fn all_missing(p: &Page) -> Score {
    let keys = p
        .truths
        .iter()
        .map(|t| t.chains.iter().map(Vec::len).sum::<usize>())
        .min()
        .unwrap_or(1);
    Score {
        missing: keys.max(1),
        ..Score::default()
    }
}

fn read(p: &Page, reader: Reader) -> Option<String> {
    match reader {
        Reader::Layout => catch_unwind(AssertUnwindSafe(|| layout(&p.runs))).ok(),
        Reader::Raster => Some(raster(&p.runs)),
    }
}

/// Runs sorted top to bottom, then left to right; runs within half a point of
/// one baseline share a line.
fn raster(p: &PageRuns) -> String {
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

/// The best score over the page's truths, with every run whose text (without
/// whitespace) is not in the output (without whitespace) counted as missing.
fn score_page(p: &Page, out: &str) -> Score {
    let mut s = score::best(out, &p.truths);
    s.missing += score::lost_runs(&p.runs, out);
    s
}

fn run_family(f: &Family, a: &Args) -> FamilyResult {
    let mut rng = Rng(f.seed);
    let mut res = FamilyResult {
        total: Tally::default(),
        fingerprint: page::Fnv::default(),
        clusters: BTreeMap::new(),
        shown: String::new(),
    };
    let mut shown_per_cluster: BTreeMap<String, usize> = BTreeMap::new();
    let mut buf = String::new();
    for _ in 0..a.pages {
        let p = (f.generate)(&mut rng);
        p.fingerprint(&mut buf);
        res.fingerprint.write(buf.as_bytes());
        let out = read(&p, a.reader);
        let (s, panicked) = match &out {
            Some(o) => (score_page(&p, o), false),
            None => (all_missing(&p), true),
        };
        res.total.add(s, panicked);
        res.clusters
            .entry(p.cluster.clone())
            .or_default()
            .add(s, panicked);
        if a.show > 0 && s.total() > 0 && p.cluster.starts_with(&a.cluster) {
            let n = shown_per_cluster.entry(p.cluster.clone()).or_default();
            if *n < a.show {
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

fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn to_json(a: &Args, results: &[(&Family, FamilyResult)]) -> String {
    let mut s = String::new();
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let _ = write!(
        s,
        "{{\"schema\": 1, \"pages\": {}, \"platform\": {},\n \"families\": {{",
        a.pages,
        json_str(&platform)
    );
    for (i, (f, r)) in results.iter().enumerate() {
        let t = r.total;
        let _ = write!(
            s,
            "{}\n  {}: {{\"pages\": {}, \"bad_pages\": {}, \"breaks\": {}, \"missing\": {}, \"panics\": {}, \"fingerprint\": \"{:016x}\",\n   \"clusters\": {{",
            if i > 0 { "," } else { "" },
            json_str(f.id),
            t.pages,
            t.bad_pages,
            t.breaks,
            t.missing,
            t.panics,
            r.fingerprint.0
        );
        for (j, (k, c)) in r.clusters.iter().enumerate() {
            let _ = write!(
                s,
                "{}{}: {{\"pages\": {}, \"bad_pages\": {}}}",
                if j > 0 { ", " } else { "" },
                json_str(k),
                c.pages,
                c.bad_pages
            );
        }
        s.push_str("}}");
    }
    s.push_str("}}\n");
    s
}

fn main() -> ExitCode {
    let a = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let chosen: Vec<&Family> = FAMILIES
        .iter()
        .filter(|f| {
            a.families
                .as_ref()
                .is_none_or(|ids| ids.iter().any(|i| i == f.id))
        })
        .collect();
    let results: Vec<(&Family, FamilyResult)> = std::thread::scope(|sc| {
        let handles: Vec<_> = chosen
            .iter()
            .map(|&f| (f, sc.spawn(|| run_family(f, &a))))
            .collect();
        handles
            .into_iter()
            .map(|(f, h)| (f, h.join().expect("family thread")))
            .collect()
    });
    for (_, r) in &results {
        print!("{}", r.shown);
    }
    println!(
        "{:<16}{:>7}{:>11}{:>8}{:>10}{:>9}",
        "family", "pages", "bad pages", "bad %", "breaks", "missing"
    );
    let mut panics = 0;
    for (f, r) in &results {
        let t = r.total;
        let pct = if t.pages == 0 {
            0.0
        } else {
            100.0 * t.bad_pages as f64 / t.pages as f64
        };
        println!(
            "{:<16}{:>7}{:>11}{:>7.1}%{:>10}{:>9}",
            f.id, t.pages, t.bad_pages, pct, t.breaks, t.missing
        );
        panics += t.panics;
    }
    if panics > 0 {
        println!("layout panicked on {panics} pages");
    }
    if let Some(path) = &a.json {
        if let Err(e) = std::fs::write(path, to_json(&a, &results)) {
            eprintln!("cannot write {path}: {e}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
