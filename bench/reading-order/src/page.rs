//! Building blocks for generated pages, and the labels a page carries.
//!
//! Every scored run starts with a unique key ("A12_"). A page lists chains of
//! keys in the order a reader expects, plus groups (keys that must come out
//! together, in any order) and ordered lists (keys that must come out in that
//! order, not necessarily next to each other), and pairs of keys that must
//! come out on different lines (two rows, a heading and the text under it).
//! A key in a chain also says how
//! it sits against the key before it: anywhere, on the same output line, or on
//! a new line (the next row of a table, a form or a list).

#![allow(clippy::too_many_arguments)]

pub use prasasti_pdf::text::{PageRuns, Run};

use crate::rng::Rng;

/// How a key of a chain sits against the key before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// Same line or not: wrapped prose, blocks.
    Any,
    /// On the same output line: the cells of one row.
    SameLine,
    /// On a later output line: the next row of a table, a form or a list.
    NewLine,
}

/// The new-line state, for the generators.
pub const NL: Join = Join::NewLine;

impl From<bool> for Join {
    /// `true` is the same line, `false` anywhere.
    fn from(same_line: bool) -> Self {
        if same_line {
            Join::SameLine
        } else {
            Join::Any
        }
    }
}

/// What a correct reader must produce for a page, written down by the generator.
#[derive(Clone, Default, PartialEq)]
pub struct Truth {
    /// Keys that must follow each other directly, each with how it sits
    /// against the key before it.
    pub chains: Vec<Vec<(String, Join)>>,
    /// Keys that must come out next to each other, in any order.
    pub groups: Vec<Vec<String>>,
    /// Keys that must come out in this order, not necessarily adjacent.
    pub ordered: Vec<Vec<String>>,
    /// Pairs of keys that must come out on different lines: a row and the
    /// next row of boxes, a title and what follows it, two cards.
    pub apart: Vec<(String, String)>,
}

/// The derived format, with `apart` left out when empty: a truth without it
/// prints as it did before the field existed, so the fingerprint of a family
/// that doesn't use it stays the same.
impl std::fmt::Debug for Truth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // no `..`: a new field doesn't compile until it is printed (and so
        // fingerprinted) here
        let Truth {
            chains,
            groups,
            ordered,
            apart,
        } = self;
        let mut d = f.debug_struct("Truth");
        d.field("chains", chains)
            .field("groups", groups)
            .field("ordered", ordered);
        if !apart.is_empty() {
            d.field("apart", apart);
        }
        d.finish()
    }
}

/// One generated page: the runs a PDF would give, and the accepted orders.
pub struct Page {
    pub runs: PageRuns,
    /// Accepted readings. A page scores as the truth it matches best.
    pub truths: Vec<Truth>,
    /// The variant the page was drawn from, for per-cluster counts.
    pub cluster: String,
    /// Every parameter the generator drew, for `--show`.
    pub desc: String,
}

/// Append one run of text with a baseline from (x0, y0) to (x1, y1).
pub fn push(p: &mut PageRuns, t: &str, x0: f32, y0: f32, x1: f32, y1: f32, size: f32) {
    let start = p.text.len() as u32;
    p.text.push_str(t);
    p.runs.push(Run {
        start,
        end: p.text.len() as u32,
        x0,
        y0,
        x1,
        y1,
        size,
        space: size * 0.25,
    });
}

/// left-aligned run, width = half the size per char
pub fn l(p: &mut PageRuns, t: &str, x: f32, y: f32, size: f32) {
    let w = t.chars().count() as f32 * size * 0.5;
    push(p, t, x, y, x + w, y, size);
}

/// right-aligned run ending at xr
pub fn r(p: &mut PageRuns, t: &str, xr: f32, y: f32, size: f32) {
    let w = t.chars().count() as f32 * size * 0.5;
    push(p, t, xr - w, y, xr, y, size);
}

/// a run whose baseline is turned by `deg` degrees
pub fn turned(p: &mut PageRuns, t: &str, x: f32, y: f32, size: f32, deg: f32) {
    let w = t.chars().count() as f32 * size * 0.5;
    let (s, c) = crate::trig::sin_cos(deg.to_radians());
    push(p, t, x, y, x + w * c, y + w * s, size);
}

pub const W: &str =
    "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn oooo pppp";

pub fn words(tag: &str, i: usize, chars: usize) -> String {
    let mut s = format!("{tag}{} ", i + 1);
    s.push_str(&W[..chars.saturating_sub(s.len()).min(W.len())]);
    s
}

pub fn pick<T: Copy>(rng: &mut Rng, v: &[T]) -> T {
    v[rng.below(v.len())]
}

/// A page under construction, with chains of keys.
pub struct GenPage {
    pub p: PageRuns,
    pub chains: Vec<Vec<(String, Join)>>,
    pub groups: Vec<Vec<String>>,
    pub ordered: Vec<Vec<String>>,
    pub apart: Vec<(String, String)>,
    pub cluster: String,
    pub desc: String,
}

impl GenPage {
    pub fn new() -> Self {
        GenPage {
            p: PageRuns::default(),
            chains: vec![Vec::new()],
            groups: Vec::new(),
            ordered: Vec::new(),
            apart: Vec::new(),
            cluster: String::new(),
            desc: String::new(),
        }
    }
    /// Keys `a` and `b` must come out on different lines. Bare keys, without the underscore.
    pub fn apart(&mut self, a: &str, b: &str) {
        self.apart.push((format!("{a}_"), format!("{b}_")));
    }
    /// Key `a` must come out before key `b`. Both are bare keys, without the underscore.
    pub fn order(&mut self, a: &str, b: &str) {
        self.ordered.push(vec![format!("{a}_"), format!("{b}_")]);
    }
    /// The last key of a chain, without the underscore.
    pub fn last(&self, chain: usize) -> String {
        self.chains[chain]
            .last()
            .map(|(k, _)| k.trim_end_matches('_').to_string())
            .unwrap_or_default()
    }
    pub fn chain(&mut self) -> usize {
        self.chains.push(Vec::new());
        self.chains.len() - 1
    }
    pub fn text(key: &str, chars: usize) -> String {
        let mut s = format!("{key}_ ");
        let room = chars.saturating_sub(s.len()).min(W.len());
        s.push_str(&W[..room]);
        s.trim_end().to_string()
    }
    /// left-aligned scored run
    pub fn l(
        &mut self,
        chain: usize,
        key: &str,
        chars: usize,
        x: f32,
        y: f32,
        size: f32,
        join: impl Into<Join>,
    ) {
        let t = Self::text(key, chars);
        l(&mut self.p, &t, x, y, size);
        self.chains[chain].push((format!("{key}_"), join.into()));
    }
    /// right-aligned scored run
    pub fn r(
        &mut self,
        chain: usize,
        key: &str,
        chars: usize,
        xr: f32,
        y: f32,
        size: f32,
        join: impl Into<Join>,
    ) {
        let t = Self::text(key, chars);
        r(&mut self.p, &t, xr, y, size);
        self.chains[chain].push((format!("{key}_"), join.into()));
    }
    /// A key standing in for a short text of `chars` characters (a page
    /// number, an axis label, a quantity), drawn left-aligned in the box of
    /// that text: the layout reads geometry, so the run must not be as wide
    /// as its key.
    pub fn l_box(
        &mut self,
        chain: usize,
        key: &str,
        chars: usize,
        x: f32,
        y: f32,
        size: f32,
        join: impl Into<Join>,
    ) {
        let k = format!("{key}_");
        push(
            &mut self.p,
            &k,
            x,
            y,
            x + chars as f32 * size * 0.5,
            y,
            size,
        );
        self.chains[chain].push((k, join.into()));
    }
    /// The same, right-aligned at `xr`.
    pub fn r_box(
        &mut self,
        chain: usize,
        key: &str,
        chars: usize,
        xr: f32,
        y: f32,
        size: f32,
        join: impl Into<Join>,
    ) {
        let k = format!("{key}_");
        push(
            &mut self.p,
            &k,
            xr - chars as f32 * size * 0.5,
            y,
            xr,
            y,
            size,
        );
        self.chains[chain].push((k, join.into()));
    }
    /// centred scored run
    pub fn c(
        &mut self,
        chain: usize,
        key: &str,
        chars: usize,
        cx: f32,
        y: f32,
        size: f32,
        join: impl Into<Join>,
    ) {
        let t = Self::text(key, chars);
        let w = t.chars().count() as f32 * size * 0.5;
        l(&mut self.p, &t, cx - w / 2.0, y, size);
        self.chains[chain].push((format!("{key}_"), join.into()));
    }
}

/// A page under construction with groups and ordered lists too.
pub struct Gen5 {
    pub g: GenPage,
    pub groups: Vec<Vec<String>>,
    pub ordered: Vec<Vec<String>>,
}

impl Gen5 {
    pub fn new() -> Self {
        Gen5 {
            g: GenPage::new(),
            groups: Vec::new(),
            ordered: Vec::new(),
        }
    }
    /// justified scored run from x0 to x1
    pub fn j(
        &mut self,
        chain: usize,
        key: &str,
        chars: usize,
        x0: f32,
        x1: f32,
        y: f32,
        size: f32,
        join: impl Into<Join>,
    ) {
        let t = GenPage::text(key, chars);
        push(&mut self.g.p, &t, x0, y, x1, y, size);
        self.g.chains[chain].push((format!("{key}_"), join.into()));
    }
    pub fn order(&mut self, a: &str, b: &str) {
        self.ordered.push(vec![format!("{a}_"), format!("{b}_")]);
    }
}

impl Page {
    /// Everything the page holds, as text: the runs, the truths, the cluster
    /// and the description. Two pages with the same fingerprint are scored the
    /// same by any reader.
    ///
    /// Every struct is taken apart field by field with no `..`: a new field
    /// (drawn rules on a page, a new kind of label) doesn't compile until it
    /// is written here too.
    pub fn fingerprint(&self, s: &mut String) {
        use std::fmt::Write as _;
        let Page {
            runs,
            truths,
            cluster,
            desc,
        } = self;
        let PageRuns { text, runs } = runs;
        s.clear();
        let _ = write!(s, "{cluster}\n{desc}\n{text}\n");
        for r in runs {
            let Run {
                start,
                end,
                x0,
                y0,
                x1,
                y1,
                size,
                space,
            } = r;
            let _ = writeln!(
                s,
                "{start} {end} {x0:?} {y0:?} {x1:?} {y1:?} {size:?} {space:?}"
            );
        }
        let _ = write!(s, "{truths:?}");
    }
}

/// FNV-1a, 64 bits: a hash with no dependency, the same on every platform.
#[derive(Clone, Copy)]
pub struct Fnv(pub u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    pub fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

#[cfg(test)]
impl Page {
    /// Every scored key of the page, from the first truth.
    pub fn keys(&self) -> Vec<&str> {
        self.truths
            .first()
            .map(|t| t.chains.iter().flatten().map(|(k, _)| k.as_str()).collect())
            .unwrap_or_default()
    }

    /// The runs in the order the generator pushed them, one per line, a run
    /// whose key is on the same line (in the first truth) joined to the run
    /// before it. Generators push runs in a valid reading order, so this
    /// must score zero.
    pub fn reference(&self) -> String {
        let flags: Vec<(&str, bool)> = self
            .truths
            .first()
            .map(|t| {
                t.chains
                    .iter()
                    .flatten()
                    .map(|(k, j)| (k.as_str(), *j == Join::SameLine))
                    .collect()
            })
            .unwrap_or_default();
        let mut out = String::new();
        for r in &self.runs.runs {
            let text = &self.runs.text[r.start as usize..r.end as usize];
            let joined = flags
                .iter()
                .filter(|(k, _)| text.starts_with(k))
                .max_by_key(|(k, _)| k.len())
                .is_some_and(|(_, s)| *s);
            if !out.is_empty() {
                out.push(if joined { ' ' } else { '\n' });
            }
            out.push_str(text);
        }
        out
    }
}

impl From<GenPage> for Page {
    fn from(g: GenPage) -> Self {
        Page {
            runs: g.p,
            truths: vec![Truth {
                chains: g.chains,
                groups: g.groups,
                ordered: g.ordered,
                apart: g.apart,
            }],
            cluster: g.cluster,
            desc: g.desc,
        }
    }
}

impl From<Gen5> for Page {
    fn from(mut g: Gen5) -> Self {
        g.g.groups.append(&mut g.groups);
        g.g.ordered.append(&mut g.ordered);
        let Gen5 { g, .. } = g;
        g.into()
    }
}
