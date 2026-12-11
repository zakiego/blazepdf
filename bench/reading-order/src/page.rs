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

pub use prasasti_pdf::text::{Mark, PageRuns, Rule, Run};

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

/// Where a page's description says how its rules are drawn: the rest of
/// the description comes before it, as it was before rules were drawn.
pub const RULES_DESC: &str = " | rules ";

/// Append the rule style to a page's description, last.
pub fn rules_desc(desc: &mut String, style: &str) {
    desc.push_str(RULES_DESC);
    desc.push_str(style);
}

/// The rule style of a page, drawn from a second stream so the page's text
/// is what it was before rules were drawn: the family's generator state,
/// mixed, and the main stream left where it was.
pub fn style_rng(rng: &Rng) -> Rng {
    let mut r = Rng(rng.0 ^ 0xA5A5_5A5A_1234_4321);
    r.next();
    r
}

pub fn hrule(p: &mut PageRuns, x0: f32, x1: f32, y: f32) {
    p.rules.push(Rule {
        x0: x0.min(x1),
        y0: y,
        x1: x0.max(x1),
        y1: y,
    });
}

pub fn vrule(p: &mut PageRuns, x: f32, y0: f32, y1: f32) {
    p.rules.push(Rule {
        x0: x,
        y0: y0.min(y1),
        x1: x,
        y1: y0.max(y1),
    });
}

/// An underline exactly under the last run drawn: its width, 1.5 under its
/// baseline.
pub fn underline_last(p: &mut PageRuns) {
    if let Some(r) = p.runs.last().copied() {
        hrule(p, r.x0, r.x1, r.y0 - 1.5);
    }
}

/// The parts of a page's rule style joined, or "none".
pub fn style_of(parts: &[&str]) -> String {
    if parts.is_empty() {
        "none".to_string()
    } else {
        parts.join("+")
    }
}

pub fn boxrule(p: &mut PageRuns, x0: f32, y0: f32, x1: f32, y1: f32) {
    hrule(p, x0, x1, y0);
    hrule(p, x0, x1, y1);
    vrule(p, x0, y0, y1);
    vrule(p, x1, y0, y1);
}

/// The rules as the library gives them from a PDF of the page: clipped to
/// the page, sorted, those that continue each other on one line joined.
pub fn merge_rules(p: &mut PageRuns) {
    let raw = std::mem::take(&mut p.rules);
    p.rules = prasasti_pdf::text::merge_rules(raw, &[0.0, 0.0, 612.0, 792.0]);
}

/// Table styles: none, a rule under the header row, rules over and under
/// the header row and under the last row, a rule under every row, a full
/// grid, and vertical rules only (the column lines of a grid with no rule
/// across a row).
pub const TABLE_STYLES: [&str; 6] = ["none", "header", "three", "rows", "grid", "columns"];

/// A table style: none 30%, header 25%, three rules 20%, a rule under every
/// row 15%, a grid 10% (half of it vertical rules only).
pub fn table_style(st: &mut Rng) -> usize {
    match st.below(20) {
        0..=5 => 0,
        6..=10 => 1,
        11..=14 => 2,
        15..=17 => 3,
        _ => {
            if st.below(2) == 0 {
                4
            } else {
                5
            }
        }
    }
}

/// The rules of a table of items in `style` (TABLE_STYLES). `rows` are the
/// lowest baselines of the printed rows top to bottom, the header row first
/// (a row with a second line has its rule under that line); `cols` the inner
/// column boundaries.
pub fn table_rules(p: &mut PageRuns, style: usize, x0: f32, x1: f32, rows: &[f32], pitch: f32, cols: &[f32]) {
    if style == 0 || rows.is_empty() {
        return;
    }
    let under = |y: f32| y - 0.3 * pitch;
    let top = rows[0] + 0.7 * pitch;
    let bottom = under(rows[rows.len() - 1]);
    match style {
        1 => hrule(p, x0, x1, under(rows[0])),
        2 => {
            hrule(p, x0, x1, top);
            hrule(p, x0, x1, under(rows[0]));
            hrule(p, x0, x1, bottom);
        }
        5 => {
            for &x in [x0].iter().chain(cols).chain([x1].iter()) {
                vrule(p, x, bottom, top);
            }
        }
        _ => {
            hrule(p, x0, x1, top);
            for &y in rows {
                hrule(p, x0, x1, under(y));
            }
            if style == 4 {
                for &x in [x0].iter().chain(cols).chain([x1].iter()) {
                    vrule(p, x, bottom, top);
                }
            }
        }
    }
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
        let PageRuns {
            text,
            runs,
            rules,
            marks,
        } = runs;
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
        // marked content: only when a page has it, so pages without any
        // keep the fingerprint they had before marks existed
        for m in marks {
            let Mark {
                at,
                x,
                y,
                mcid,
                scope,
            } = m;
            let _ = writeln!(s, "mark {at} {x:?} {y:?} {mcid} {scope}");
        }
        // drawn rules: only when a page has them, for the same reason
        for r in rules {
            let Rule { x0, y0, x1, y1 } = r;
            let _ = writeln!(s, "rule {x0:?} {y0:?} {x1:?} {y1:?}");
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
        self.reference_joined(usize::MAX)
    }

    /// The reference with run `at` joined to the line of the run before it.
    pub fn reference_joined(&self, at: usize) -> String {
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
        for (i, r) in self.runs.runs.iter().enumerate() {
            let text = &self.runs.text[r.start as usize..r.end as usize];
            let joined = i == at
                || flags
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

impl Page {
    /// The line rules every family gets, written once here rather than by
    /// each generator, each an `apart` pair or a new-line state:
    /// - two keys next to each other in a chain that differ in size and sit
    ///   on different baselines (the later one gets the new-line state);
    /// - two runs the generator drew one after the other that differ in size
    ///   and sit on different baselines, or that belong to different chains
    ///   and sit off one line (half the smaller size apart or more), whatever
    ///   their sizes: the last letterhead line and a table's header row, a
    ///   footer and the sidebar's last line;
    /// - the first key of a chain and the run drawn just above it.
    ///
    /// Called on every generated page.
    pub fn derive_line_rules(&mut self) {
        use std::collections::{HashMap, HashSet};
        let Page { runs, truths, .. } = self;
        let PageRuns {
            text,
            runs,
            rules: _,
            marks: _,
        } = &*runs;
        let longest = truths
            .iter()
            .flat_map(|t| t.chains.iter().flatten())
            .map(|(k, _)| k.len())
            .max()
            .unwrap_or(0);
        let known: HashSet<&str> = truths
            .iter()
            .flat_map(|t| t.chains.iter().flatten())
            .map(|(k, _)| k.as_str())
            .collect();
        // the key a run starts with: the longest known key that is a prefix of its text
        let key_of = |r: &Run| -> Option<String> {
            let t = &text[r.start as usize..r.end as usize];
            t.char_indices()
                .map(|(i, c)| i + c.len_utf8())
                .take_while(|&e| e <= longest)
                .filter(|&e| known.contains(&t[..e]))
                .last()
                .map(|e| t[..e].to_string())
        };
        let keyed: Vec<(usize, String)> = runs
            .iter()
            .enumerate()
            .filter_map(|(i, r)| key_of(r).map(|k| (i, k)))
            .collect();
        let at: HashMap<&str, usize> = keyed.iter().map(|(i, k)| (k.as_str(), *i)).collect();
        let differ = |a: usize, b: usize| {
            (runs[a].size - runs[b].size).abs() >= 0.01 && (runs[a].y0 - runs[b].y0).abs() >= 0.5
        };
        let off_line = |a: usize, b: usize| {
            (runs[a].y0 - runs[b].y0).abs() >= 0.5 * runs[a].size.min(runs[b].size).max(1.0)
        };
        // runs drawn one after the other: their keys, and whether they differ
        // in size (a pair whatever their chains) or only sit off one line (a
        // pair when their chains differ)
        let drawn: Vec<(&str, &str, bool)> = keyed
            .windows(2)
            .filter(|w| w[0].0 + 1 == w[1].0)
            .filter_map(|w| {
                let (a, b) = (w[0].0, w[1].0);
                let sized = differ(a, b);
                (sized || off_line(a, b)).then_some((w[0].1.as_str(), w[1].1.as_str(), sized))
            })
            .collect();
        // the keyed run nearest above run `b` that overlaps it across
        let above = |b: usize| -> Option<&str> {
            let rb = &runs[b];
            keyed
                .iter()
                .filter(|(i, _)| {
                    let r = &runs[*i];
                    r.y0 >= rb.y0 + 0.5 && r.x0 < rb.x1 && rb.x0 < r.x1
                })
                .min_by(|(i, _), (j, _)| runs[*i].y0.total_cmp(&runs[*j].y0))
                .map(|(_, k)| k.as_str())
        };
        for t in truths.iter_mut() {
            for c in &mut t.chains {
                for j in 1..c.len() {
                    let (Some(&a), Some(&b)) =
                        (at.get(c[j - 1].0.as_str()), at.get(c[j].0.as_str()))
                    else {
                        continue;
                    };
                    if c[j].1 == Join::Any && differ(a, b) {
                        c[j].1 = Join::NewLine;
                    }
                }
            }
            let chain_of: HashMap<&str, usize> = t
                .chains
                .iter()
                .enumerate()
                .flat_map(|(ci, c)| c.iter().map(move |(k, _)| (k.as_str(), ci)))
                .collect();
            let mut pairs: Vec<(String, String)> = drawn
                .iter()
                .filter(|&&(a, b, sized)| sized || chain_of.get(a) != chain_of.get(b))
                .map(|&(a, b, _)| (a.to_string(), b.to_string()))
                .collect();
            for c in &t.chains {
                let Some((first, _)) = c.first() else {
                    continue;
                };
                if let Some(a) = at.get(first.as_str()).and_then(|&b| above(b)) {
                    pairs.push((a.to_string(), first.clone()));
                }
            }
            let in_truth: HashSet<&str> =
                t.chains.iter().flatten().map(|(k, _)| k.as_str()).collect();
            // chain neighbours already carry their line state
            let linked: HashSet<(&str, &str)> = t
                .chains
                .iter()
                .flat_map(|c| c.windows(2).map(|w| (w[0].0.as_str(), w[1].0.as_str())))
                .flat_map(|(a, b)| [(a, b), (b, a)])
                .collect();
            let mut have: HashSet<(String, String)> = t
                .apart
                .iter()
                .flat_map(|(a, b)| [(a.clone(), b.clone()), (b.clone(), a.clone())])
                .collect();
            let mut add = Vec::new();
            for (a, b) in pairs {
                if !in_truth.contains(a.as_str())
                    || !in_truth.contains(b.as_str())
                    || linked.contains(&(a.as_str(), b.as_str()))
                    || have.contains(&(a.clone(), b.clone()))
                {
                    continue;
                }
                have.insert((b.clone(), a.clone()));
                have.insert((a.clone(), b.clone()));
                add.push((a, b));
            }
            t.apart.extend(add);
        }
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
