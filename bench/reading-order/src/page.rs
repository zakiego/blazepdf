//! Building blocks for generated pages, and the labels a page carries.
//!
//! Every scored run starts with a unique key ("A12_"). A page lists chains of
//! keys in the order a reader expects, plus groups (keys that must come out
//! together, in any order) and ordered lists (keys that must come out in that
//! order, not necessarily next to each other).

#![allow(clippy::too_many_arguments)]

pub use prasasti_pdf::text::{PageRuns, Run};

use crate::rng::Rng;
use crate::score::Score;

/// What a correct reader must produce for a page, written down by the generator.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Truth {
    /// Keys that must follow each other directly. The flag says the key must
    /// also be on the same output line as the key before it.
    pub chains: Vec<Vec<(String, bool)>>,
    /// Keys that must come out next to each other, in any order.
    pub groups: Vec<Vec<String>>,
    /// Keys that must come out in this order, not necessarily adjacent.
    pub ordered: Vec<Vec<String>>,
}

/// A labelled scorer for a family whose labels are not keys yet.
pub type LegacyScore = Box<dyn Fn(&str) -> Score>;

/// One generated page: the runs a PDF would give, and the accepted orders.
pub struct Page {
    pub runs: PageRuns,
    /// Accepted readings. A page scores as the truth it matches best.
    pub truths: Vec<Truth>,
    /// The variant the page was drawn from, for per-cluster counts.
    pub cluster: String,
    /// Every parameter the generator drew, for `--show`.
    pub desc: String,
    pub legacy: Option<LegacyScore>,
}

/// Append one run of text with a baseline from (x0, y0) to (x1, y1).
pub fn push(p: &mut PageRuns, t: &str, x0: f32, y0: f32, x1: f32, y1: f32, size: f32) {
    let start = p.text.len() as u32;
    p.text.push_str(t);
    p.runs.push(Run { start, end: p.text.len() as u32, x0, y0, x1, y1, size, space: size * 0.25 });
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
    let (s, c) = deg.to_radians().sin_cos();
    push(p, t, x, y, x + w * c, y + w * s, size);
}

pub const W: &str = "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn oooo pppp";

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
    pub chains: Vec<Vec<(String, bool)>>,
    pub cluster: String,
    pub desc: String,
}

impl GenPage {
    pub fn new() -> Self {
        GenPage { p: PageRuns::default(), chains: vec![Vec::new()], cluster: String::new(), desc: String::new() }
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
    pub fn l(&mut self, chain: usize, key: &str, chars: usize, x: f32, y: f32, size: f32, same_line: bool) {
        let t = Self::text(key, chars);
        l(&mut self.p, &t, x, y, size);
        self.chains[chain].push((format!("{key}_"), same_line));
    }
    /// right-aligned scored run
    pub fn r(&mut self, chain: usize, key: &str, chars: usize, xr: f32, y: f32, size: f32, same_line: bool) {
        let t = Self::text(key, chars);
        r(&mut self.p, &t, xr, y, size);
        self.chains[chain].push((format!("{key}_"), same_line));
    }
    /// centred scored run
    pub fn c(&mut self, chain: usize, key: &str, chars: usize, cx: f32, y: f32, size: f32, same_line: bool) {
        let t = Self::text(key, chars);
        let w = t.chars().count() as f32 * size * 0.5;
        l(&mut self.p, &t, cx - w / 2.0, y, size);
        self.chains[chain].push((format!("{key}_"), same_line));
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
        Gen5 { g: GenPage::new(), groups: Vec::new(), ordered: Vec::new() }
    }
    /// justified scored run from x0 to x1
    pub fn j(&mut self, chain: usize, key: &str, chars: usize, x0: f32, x1: f32, y: f32, size: f32, same_line: bool) {
        let t = GenPage::text(key, chars);
        push(&mut self.g.p, &t, x0, y, x1, y, size);
        self.g.chains[chain].push((format!("{key}_"), same_line));
    }
    pub fn order(&mut self, a: &str, b: &str) {
        self.ordered.push(vec![format!("{a}_"), format!("{b}_")]);
    }
}

impl From<GenPage> for Page {
    fn from(g: GenPage) -> Self {
        Page { runs: g.p, truths: vec![Truth { chains: g.chains, groups: vec![], ordered: vec![] }], cluster: g.cluster, desc: g.desc, legacy: None }
    }
}

impl From<Gen5> for Page {
    fn from(g: Gen5) -> Self {
        Page { runs: g.g.p, truths: vec![Truth { chains: g.g.chains, groups: g.groups, ordered: g.ordered }], cluster: g.g.cluster, desc: g.g.desc, legacy: None }
    }
}
