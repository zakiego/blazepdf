//! Reading-order benchmark: generates pages of each layout family, reads them
//! with prasasti's layout and counts the pages that come out in a wrong order.
//!
//! ```text
//! cargo run --release -p reading-order-bench -- [--pages N] [--family id,id] [--json PATH] [--show N] [--cluster PREFIX]
//! ```

mod families;
mod page;
mod rng;
mod score;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

use families::{Family, FAMILIES};
use page::Page;
use prasasti_pdf::layout::layout;
use rng::Rng;
use score::Score;

struct Args {
    pages: usize,
    families: Option<Vec<String>>,
    json: Option<String>,
    show: usize,
    cluster: String,
}

const USAGE: &str = "usage: reading-order-bench [--pages N] [--family id,id] [--json PATH] [--show N] [--cluster PREFIX]";

fn parse_args() -> Result<Args, String> {
    let mut a = Args { pages: 20_000, families: None, json: None, show: 0, cluster: String::new() };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--pages" => a.pages = value()?.parse().map_err(|e| format!("--pages: {e}"))?,
            "--family" => a.families = Some(value()?.split(',').map(str::to_string).collect()),
            "--json" => a.json = Some(value()?),
            "--show" => a.show = value()?.parse().map_err(|e| format!("--show: {e}"))?,
            "--cluster" => a.cluster = value()?,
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
        self.breaks += s.breaks + s.extra;
        self.missing += s.missing;
        if panicked {
            self.panics += 1;
        }
    }
}

struct FamilyResult {
    total: Tally,
    clusters: BTreeMap<String, Tally>,
    shown: String,
}

/// Every scored key of the page, as if the reader had lost all of them.
fn all_missing(p: &Page) -> Score {
    let keys = p.truths.iter().map(|t| t.chains.iter().map(Vec::len).sum::<usize>()).min().unwrap_or(1);
    Score { breaks: 0, extra: 0, missing: keys.max(1) }
}

fn read(p: &Page) -> Option<String> {
    catch_unwind(AssertUnwindSafe(|| layout(&p.runs))).ok()
}

fn score_page(p: &Page, out: &str) -> Score {
    match &p.legacy {
        Some(f) => f(out),
        None => score::best(out, &p.truths),
    }
}

fn run_family(f: &Family, a: &Args) -> FamilyResult {
    let mut rng = Rng(f.seed);
    let mut res = FamilyResult { total: Tally::default(), clusters: BTreeMap::new(), shown: String::new() };
    let mut shown_per_cluster: BTreeMap<String, usize> = BTreeMap::new();
    for _ in 0..a.pages {
        let p = (f.generate)(&mut rng);
        let out = read(&p);
        let (s, panicked) = match &out {
            Some(o) => (score_page(&p, o), false),
            None => (all_missing(&p), true),
        };
        res.total.add(s, panicked);
        res.clusters.entry(p.cluster.clone()).or_default().add(s, panicked);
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
    let _ = writeln!(buf, "---- {} (probe {}) [{}] breaks {} extra {} missing {}", f.id, f.probe_name, p.cluster, s.breaks, s.extra, s.missing);
    let _ = writeln!(buf, "{}", p.desc);
    let _ = writeln!(buf, "-- output\n{}", out.unwrap_or("(layout panicked)"));
    let _ = writeln!(buf, "-- expected");
    for (i, t) in p.truths.iter().enumerate() {
        if p.truths.len() > 1 {
            let _ = writeln!(buf, "truth {}", i + 1);
        }
        for c in &t.chains {
            let keys: Vec<String> = c.iter().map(|(k, same)| if *same { format!("+{k}") } else { k.clone() }).collect();
            let _ = writeln!(buf, "  chain: {}", keys.join(" "));
        }
        for g in &t.groups {
            let _ = writeln!(buf, "  group: {}", g.join(" "));
        }
        for o in &t.ordered {
            let _ = writeln!(buf, "  ordered: {}", o.join(" < "));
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
    let _ = write!(s, "{{\"schema\": 1, \"pages\": {}, \"platform\": {},\n \"families\": {{", a.pages, json_str(&platform));
    for (i, (f, r)) in results.iter().enumerate() {
        let t = r.total;
        let _ = write!(
            s,
            "{}\n  {}: {{\"pages\": {}, \"bad_pages\": {}, \"breaks\": {}, \"missing\": {}, \"panics\": {},\n   \"clusters\": {{",
            if i > 0 { "," } else { "" },
            json_str(f.id),
            t.pages,
            t.bad_pages,
            t.breaks,
            t.missing,
            t.panics
        );
        for (j, (k, c)) in r.clusters.iter().enumerate() {
            let _ = write!(s, "{}{}: {{\"pages\": {}, \"bad_pages\": {}}}", if j > 0 { ", " } else { "" }, json_str(k), c.pages, c.bad_pages);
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
    let chosen: Vec<&Family> = FAMILIES.iter().filter(|f| a.families.as_ref().is_none_or(|ids| ids.iter().any(|i| i == f.id))).collect();
    let results: Vec<(&Family, FamilyResult)> = std::thread::scope(|sc| {
        let handles: Vec<_> = chosen.iter().map(|&f| (f, sc.spawn(|| run_family(f, &a)))).collect();
        handles.into_iter().map(|(f, h)| (f, h.join().expect("family thread"))).collect()
    });
    for (_, r) in &results {
        print!("{}", r.shown);
    }
    println!("{:<16}{:>7}{:>11}{:>8}{:>10}{:>9}", "family", "pages", "bad pages", "bad %", "breaks", "missing");
    let mut panics = 0;
    for (f, r) in &results {
        let t = r.total;
        let pct = if t.pages == 0 { 0.0 } else { 100.0 * t.bad_pages as f64 / t.pages as f64 };
        println!("{:<16}{:>7}{:>11}{:>7.1}%{:>10}{:>9}", f.id, t.pages, t.bad_pages, pct, t.breaks, t.missing);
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
