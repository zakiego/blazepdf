//! Reading-order benchmark: generates pages of each layout family, reads them
//! with prasasti's layout and counts the pages that come out in a wrong order.
//!
//! ```text
//! cargo run --release -p reading-order-bench -- [--pages N] [--family id,id] [--json PATH] [--show N] [--cluster PREFIX] [--reader layout|raster]
//! ```
//!
//! This file, `measure.rs` and `score.rs` are hashed into the results'
//! "scorer": an edit to any of them that moves a row needs --relabel.

mod families;
mod measure;
mod page;
mod rng;
mod score;
mod trig;

use std::fmt::Write as _;
use std::process::ExitCode;

use families::{Family, FAMILIES};
use measure::{run_family, FamilyResult, Plan, Reader};
#[cfg(test)]
use score::score_page;

struct Args {
    pages: usize,
    families: Option<Vec<String>>,
    json: Option<String>,
    show: usize,
    cluster: String,
    reader: Reader,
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
        "{{\"schema\": 1, \"pages\": {}, \"platform\": {}, \"scorer\": \"{:016x}\",\n \"families\": {{",
        a.pages,
        json_str(&platform),
        score::fingerprint()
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
    let plan = Plan {
        pages: a.pages,
        reader: a.reader,
        show: a.show,
        cluster: &a.cluster,
    };
    let results: Vec<(&Family, FamilyResult)> = std::thread::scope(|sc| {
        let handles: Vec<_> = chosen
            .iter()
            .map(|&f| (f, sc.spawn(|| run_family(f, &plan))))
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
