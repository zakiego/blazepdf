//! Scoring an output against a page's truth.

use std::collections::HashMap;

use crate::page::{Join, PageRuns, Truth};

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
