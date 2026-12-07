//! Scoring an output against a page's truth, and adding page scores up.
//!
//! Everything that turns a generated page into a family's numbers (this file,
//! `measure.rs`, which reads and adds up the pages, and `main.rs`, which writes
//! the numbers) is hashed into the results (`fingerprint`): a change there
//! that moves a row is named in --relabel, the same as a change to the pages.
//! What the generators draw is in each page's fingerprint instead.

use std::collections::HashMap;

use crate::page::{Fnv, Join, Page, PageRuns, Truth};

/// The files between a generated page and its family's numbers, hashed whole.
const SOURCES: &[(&str, &str)] = &[
    ("main.rs", include_str!("main.rs")),
    ("measure.rs", include_str!("measure.rs")),
    ("score.rs", include_str!("score.rs")),
];

fn hash_of(sources: &[(&str, &str)]) -> u64 {
    let mut h = Fnv::default();
    for (name, text) in sources {
        h.write(name.as_bytes());
        h.write(&[0]);
        for b in text.bytes().filter(|&b| b != b'\r') {
            h.write(&[b]);
        }
        h.write(&[0]);
    }
    h.0
}

/// A hash of `SOURCES`, carriage returns left out: what the numbers are
/// measured and scored with.
pub fn fingerprint() -> u64 {
    hash_of(SOURCES)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Score {
    /// Chain pairs that don't follow each other, or aren't on the same line,
    /// or on different lines, when they must be.
    pub breaks: usize,
    /// Groups that were split, ordered pairs that came out reversed, and
    /// pairs that must be on different lines but share one.
    pub extra: usize,
    /// Scored keys that are not in the output.
    pub missing: usize,
    /// Scored keys that are in the output more than once.
    pub repeated: usize,
}

impl Score {
    pub fn total(&self) -> usize {
        self.breaks + self.extra + self.missing + self.repeated
    }
}

/// (breaks, missing keys) for the chains alone.
pub fn order_score(out: &str, chains: &[Vec<(String, Join)>]) -> (usize, usize) {
    let mut pos: Vec<(usize, &str)> = Vec::new();
    let mut missing = 0;
    let mut at: HashMap<&str, usize> = HashMap::new();
    for c in chains {
        for (k, _) in c {
            match out.find(k.as_str()) {
                Some(i) => {
                    pos.push((i, k.as_str()));
                    at.insert(k.as_str(), i);
                }
                None => missing += 1,
            }
        }
    }
    pos.sort();
    let mut next: HashMap<&str, &str> = HashMap::new();
    for w in pos.windows(2) {
        next.insert(w[0].1, w[1].1);
    }
    let mut breaks = 0;
    for c in chains {
        for w in c.windows(2) {
            let (a, b) = (w[0].0.as_str(), w[1].0.as_str());
            let line_break = at
                .get(a)
                .zip(at.get(b))
                .filter(|(&i, &j)| i < j)
                .map(|(&i, &j)| out[i..j].contains('\n'));
            let line_ok = match w[1].1 {
                Join::Any => true,
                Join::SameLine => line_break == Some(false),
                Join::NewLine => line_break == Some(true),
            };
            let ok = next.get(a).is_some_and(|n| *n == b) && line_ok;
            if !ok {
                breaks += 1;
            }
        }
    }
    (breaks, missing)
}

/// Chains, then groups, ordered lists and pairs on different lines, against one truth.
pub fn score(out: &str, t: &Truth) -> Score {
    let (breaks, missing) = order_score(out, &t.chains);
    let mut pos: Vec<(usize, &str)> = Vec::new();
    let mut repeated = 0;
    for c in &t.chains {
        for (k, _) in c {
            if let Some(i) = out.find(k.as_str()) {
                pos.push((i, k.as_str()));
                if out[i + k.len()..].contains(k.as_str()) {
                    repeated += 1;
                }
            }
        }
    }
    pos.sort();
    let rank: HashMap<&str, usize> = pos.iter().enumerate().map(|(r, &(_, k))| (k, r)).collect();
    let mut extra = 0;
    for grp in &t.groups {
        let rs: Vec<usize> = grp
            .iter()
            .filter_map(|k| rank.get(k.as_str()).copied())
            .collect();
        if rs.len() < 2 {
            continue;
        }
        let (lo, hi) = rs
            .iter()
            .fold((usize::MAX, 0), |(lo, hi), &r| (lo.min(r), hi.max(r)));
        if hi - lo + 1 != rs.len() {
            extra += 1;
        }
    }
    for o in &t.ordered {
        for w in o.windows(2) {
            if let (Some(a), Some(b)) = (rank.get(w[0].as_str()), rank.get(w[1].as_str())) {
                if a > b {
                    extra += 1;
                }
            }
        }
    }
    for (a, b) in &t.apart {
        if let (Some(i), Some(j)) = (out.find(a.as_str()), out.find(b.as_str())) {
            if !out[i.min(j)..i.max(j)].contains('\n') {
                extra += 1;
            }
        }
    }
    Score {
        breaks,
        extra,
        missing,
        repeated,
    }
}

/// The best score over every accepted truth.
pub fn best(out: &str, truths: &[Truth]) -> Score {
    truths
        .iter()
        .map(|t| score(out, t))
        .min_by_key(|s| s.total())
        .unwrap_or_default()
}

/// Runs whose text, with whitespace removed, is not in the output with whitespace removed.
pub fn lost_runs(p: &PageRuns, out: &str) -> usize {
    let squashed: String = out.chars().filter(|c| !c.is_whitespace()).collect();
    p.runs
        .iter()
        .filter(|r| {
            let t: String = p.text[r.start as usize..r.end as usize]
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            !squashed.contains(&t)
        })
        .count()
}

#[derive(Default, Clone, Copy)]
pub struct Tally {
    pub pages: usize,
    pub bad_pages: usize,
    pub breaks: usize,
    pub missing: usize,
    pub panics: usize,
}

impl Tally {
    pub fn add(&mut self, s: Score, panicked: bool) {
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

/// Every scored key of the page, as if the reader had lost all of them.
pub fn all_missing(p: &Page) -> Score {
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

/// The best score over the page's truths, with every run whose text (without
/// whitespace) is not in the output (without whitespace) counted as missing.
pub fn score_page(p: &Page, out: &str) -> Score {
    let mut s = best(out, &p.truths);
    s.missing += lost_runs(&p.runs, out);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files whose effect on a number is already in every page's fingerprint
    /// (the generators, their random numbers and the line rules), so they
    /// stay out of the scorer hash.
    const IN_THE_PAGES: &[&str] = &["families/", "page.rs", "rng.rs", "trig.rs"];

    /// Every source file is either hashed into the scorer or covered by the
    /// page fingerprint: a new module between the layout and the numbers
    /// (pages read as one document, an option passed to the layout) can't
    /// move a row unnamed.
    #[test]
    fn every_file_between_a_page_and_its_numbers_is_hashed() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        let mut dirs = vec![src.clone()];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let rel = p
                        .strip_prefix(&src)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    files.push(rel);
                }
            }
        }
        let hashed: Vec<&str> = SOURCES.iter().map(|(name, _)| *name).collect();
        let unhashed: Vec<&String> = files
            .iter()
            .filter(|f| !hashed.contains(&f.as_str()))
            .filter(|f| !IN_THE_PAGES.iter().any(|p| f.starts_with(p)))
            .collect();
        assert!(unhashed.is_empty(), "not in the scorer hash: {unhashed:?}");
        for (name, text) in SOURCES {
            let on_disk = std::fs::read_to_string(src.join(name)).unwrap();
            assert_eq!(&on_disk, text, "{name}: the hashed text is not the file");
        }
    }

    /// An edit to any hashed file moves the hash.
    #[test]
    fn each_hashed_file_moves_the_hash() {
        let base = hash_of(SOURCES);
        for i in 0..SOURCES.len() {
            let mut edited: Vec<(&str, String)> =
                SOURCES.iter().map(|(n, t)| (*n, t.to_string())).collect();
            edited[i].1.push(' ');
            let edited: Vec<(&str, &str)> = edited.iter().map(|(n, t)| (*n, t.as_str())).collect();
            assert_ne!(hash_of(&edited), base, "{}", SOURCES[i].0);
        }
    }
}
