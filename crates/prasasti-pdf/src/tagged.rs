//! Page text in the order of the structure tree, and the check that decides
//! whether a page's tags can be trusted.
//!
//! The runs of a page are cut where the marked-content sequence changes. The
//! body is the pieces of each leaf of the tree in tree order. Everything else
//! (artifacts, text outside any sequence, sequences the tree never reaches)
//! is loose text: the part above the body goes before it and the rest after
//! it, each laid out by position on its own.

use std::collections::HashMap;

use crate::layout;
use crate::structure::Leaf;
use crate::text::{PageRuns, Run, ARTIFACT, NO_TAG};

/// Untagged text allowed on a trusted page, as a share of the tagged letters.
const MAX_UNREACHED: f32 = 0.01;
/// A leaf that starts this many ems above the end of the one before is on a higher line.
const UP: f32 = 0.75;
/// Slack, in ems, for the left edge of a column to the right.
const COLUMN_SLACK: f32 = 0.5;
/// On one line, a leaf that starts this many ems left of where the one before ended goes back.
const LEFT: f32 = 1.0;
/// Backward steps between blocks allowed when they are this share of the steps or less.
const MAX_BETWEEN_SHARE: f32 = 0.25;
/// Backward steps between blocks allowed whatever their share.
const MIN_BETWEEN: u32 = 3;

/// A run, or the part of one, in one marked-content sequence.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub run: Run,
    pub mcid: u32,
    pub scope: u32,
}

/// The runs of a page cut where a mark falls inside them, in drawing order.
/// A cut piece starts at the mark's position and gives it to the piece
/// before it as its end.
pub fn pieces(page: &PageRuns) -> Vec<Piece> {
    let marks = &page.marks;
    let mut out = Vec::with_capacity(page.runs.len() + marks.len() / 4);
    // marks[m]: the last mark at or before the start of the current piece
    let mut m = 0usize;
    for r in &page.runs {
        while m + 1 < marks.len() && marks[m + 1].at <= r.start {
            m += 1;
        }
        let mut cur = *r;
        let (mut mcid, mut scope) = match marks.get(m) {
            Some(k) if k.at <= r.start => (k.mcid, k.scope),
            _ => (NO_TAG, 0),
        };
        while m + 1 < marks.len() && marks[m + 1].at < r.end {
            let k = marks[m + 1];
            m += 1;
            if k.at > cur.start {
                let mut head = cur;
                head.end = k.at;
                head.x1 = k.x;
                head.y1 = k.y;
                out.push(Piece {
                    run: head,
                    mcid,
                    scope,
                });
                cur.start = k.at;
                cur.x0 = k.x;
                cur.y0 = k.y;
            }
            mcid = k.mcid;
            scope = k.scope;
        }
        out.push(Piece {
            run: cur,
            mcid,
            scope,
        });
    }
    out
}

fn text_of<'a>(page: &'a PageRuns, r: &Run) -> &'a str {
    page.text
        .get(r.start as usize..r.end as usize)
        .unwrap_or("")
}

fn letters(page: &PageRuns, r: &Run) -> u32 {
    text_of(page, r)
        .chars()
        .filter(|c| !c.is_whitespace())
        .count() as u32
}

fn upright(r: &Run) -> bool {
    layout::direction(r).0 == 0
}

/// One leaf with text on the page, as the trust check sees it.
#[derive(Clone, Copy, Debug, Default)]
struct Group {
    block: u32,
    /// Drawing order of its first piece.
    seq: u32,
    letters: u32,
    /// Baseline start of its first inked piece, end of its last.
    fx: f32,
    fy: f32,
    lx: f32,
    ly: f32,
    x0: f32,
    x1: f32,
    size: f32,
    upright: bool,
}

#[derive(Default, Debug)]
struct Stats {
    tagged: u32,
    untagged: u32,
    orphan: u32,
    groups: Vec<Group>,
}

struct Ordered {
    /// (piece, block) in tree order.
    body: Vec<(u32, u32)>,
    /// Pieces not in the body, in drawing order.
    loose: Vec<u32>,
    stats: Stats,
}

/// The pieces in tree order, the ones the tree doesn't reach, and what the
/// trust check reads.
fn order(page: &PageRuns, pieces: &[Piece], leaves: &[Leaf]) -> Ordered {
    let mut by: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    let mut stats = Stats::default();
    let mut loose = Vec::new();
    for (i, p) in pieces.iter().enumerate() {
        if p.mcid == ARTIFACT {
            loose.push(i as u32);
        } else if p.mcid == NO_TAG {
            loose.push(i as u32);
            stats.untagged += letters(page, &p.run);
        } else {
            by.entry((p.scope, p.mcid)).or_default().push(i as u32);
        }
    }
    let mut body = Vec::with_capacity(pieces.len());
    for leaf in leaves {
        // a leaf reached a second time, or with no text on the page
        let Some(v) = by.remove(&(leaf.scope, leaf.mcid)) else {
            continue;
        };
        if leaf.artifact {
            loose.extend(v);
            continue;
        }
        let inked = |i: &&u32| letters(page, &pieces[**i as usize].run) > 0;
        let first = &pieces[*v.iter().find(inked).unwrap_or(&v[0]) as usize].run;
        let last = &pieces[*v.iter().rev().find(inked).unwrap_or(&v[v.len() - 1]) as usize].run;
        let mut g = Group {
            block: leaf.block,
            seq: v[0],
            fx: first.x0,
            fy: first.y0,
            lx: last.x1,
            ly: last.y1,
            x0: f32::INFINITY,
            x1: f32::NEG_INFINITY,
            upright: true,
            ..Group::default()
        };
        for &i in &v {
            let r = &pieces[i as usize].run;
            g.letters += letters(page, r);
            g.x0 = g.x0.min(r.x0.min(r.x1));
            g.x1 = g.x1.max(r.x0.max(r.x1));
            g.size = g.size.max(r.size);
            g.upright &= upright(r);
            body.push((i, leaf.block));
        }
        stats.tagged += g.letters;
        stats.groups.push(g);
    }
    // marked content the tree never reaches
    for v in by.into_values() {
        for i in v {
            stats.orphan += letters(page, &pieces[i as usize].run);
            loose.push(i);
        }
    }
    loose.sort_unstable();
    Ordered { body, loose, stats }
}

/// Backward steps over the leaves with text, where both leaves of a step are
/// upright: (inside a block and against the drawing order too, between blocks,
/// steps between blocks).
///
/// Inside a block, a leaf goes back when it starts on a higher line without
/// being the top of a column to the right of the block so far, or on the same
/// line more than an em left of where the leaf before it ended. It counts only
/// when it was also drawn before that leaf: an accent or a script drawn after
/// its letter looks the same and is fine. Between blocks, a block goes back
/// when it starts on a higher line, left of where the block before it ends.
fn backward(s: &Stats) -> (u32, u32, u32) {
    let (mut inside, mut between, mut steps) = (0, 0, 0);
    let mut bx1 = f32::NEG_INFINITY;
    let mut big = 0.0f32;
    let mut prev: Option<&Group> = None;
    for b in s.groups.iter().filter(|g| g.letters > 0) {
        let Some(a) = prev else {
            bx1 = b.x1;
            big = b.size;
            prev = Some(b);
            continue;
        };
        let counts = a.upright && b.upright;
        if a.block != b.block {
            if counts {
                steps += 1;
                if b.fy > a.ly + UP * a.size.max(b.size) && b.x0 < a.x1 - COLUMN_SLACK * a.size {
                    between += 1;
                }
            }
            bx1 = b.x1;
            big = b.size;
            prev = Some(b);
            continue;
        }
        big = big.max(b.size);
        if counts {
            let back = if b.fy > a.ly + UP * big {
                b.x0 < bx1 - COLUMN_SLACK * big
            } else {
                (b.fy - a.ly).abs() <= 0.5 * big && b.fx < a.lx - LEFT * big
            };
            if back && b.seq < a.seq {
                inside += 1;
            }
        }
        bx1 = bx1.max(b.x1);
        prev = Some(b);
    }
    (inside, between, steps)
}

/// Whether the tags of a page can be followed: they cover its text, and they
/// don't contradict where and in what order it is drawn.
fn trusted(s: &Stats) -> bool {
    if s.tagged == 0 {
        return false;
    }
    if (s.untagged + s.orphan) as f32 > MAX_UNREACHED * s.tagged as f32 {
        return false;
    }
    let (inside, between, steps) = backward(s);
    inside == 0 && !(between >= MIN_BETWEEN && between as f32 > MAX_BETWEEN_SHARE * steps as f32)
}

/// Lay out some pieces by position, on their own.
fn lay(page: &mut PageRuns, pieces: &[Piece], ids: &[u32]) -> String {
    if ids.is_empty() {
        return String::new();
    }
    // the page text moves into the sub-page and back: no copy
    let sub = PageRuns {
        text: std::mem::take(&mut page.text),
        runs: ids.iter().map(|&i| pieces[i as usize].run).collect(),
        marks: Vec::new(),
    };
    let s = layout::layout(&sub);
    page.text = sub.text;
    s
}

/// The line being written: its baseline, size and direction.
struct Line {
    y: f32,
    size: f32,
    dir: i32,
}

/// Loose text above the body, the body in tree order, the rest of the loose text.
fn emit(page: &mut PageRuns, pieces: &[Piece], o: &Ordered) -> String {
    let mut out = String::with_capacity(page.text.len() + page.text.len() / 8);
    let body_top = o
        .body
        .iter()
        .map(|&(i, _)| pieces[i as usize].run.y0)
        .fold(f32::NEG_INFINITY, f32::max);
    let (head, tail): (Vec<u32>, Vec<u32>) = o
        .loose
        .iter()
        .partition(|&&i| pieces[i as usize].run.y0 > body_top);
    out.push_str(&lay(page, pieces, &head));
    let mut line: Option<Line> = None;
    let mut prev: Option<(Run, u32)> = None;
    for &(i, block) in &o.body {
        let r = pieces[i as usize].run;
        let text = text_of(page, &r);
        let dir = layout::direction(&r).0;
        let Some((p, pb)) = prev else {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(text);
            line = Some(Line {
                y: r.y0,
                size: r.size,
                dir,
            });
            prev = Some((r, block));
            continue;
        };
        // text drawn twice at one spot (a bold effect)
        if (r.x0 - p.x0).abs() < 0.05 * r.size
            && (r.y0 - p.y0).abs() < 0.05 * r.size
            && text == text_of(page, &p)
        {
            continue;
        }
        let l = line.as_mut().expect("a line once a piece is written");
        let off = (r.y0 - l.y).abs();
        let level = off <= 0.45 * r.size.min(l.size).max(0.5 * r.size.max(l.size))
            && r.x0 >= p.x1 - 0.5 * p.size.max(r.size);
        // a superscript or subscript: smaller, near the baseline, where the line is
        let script =
            r.size < 0.95 * l.size && off <= 0.75 * l.size && (r.x0 - p.x1).abs() <= l.size;
        if dir == l.dir && (level || script) {
            if level && !script {
                l.size = l.size.max(r.size);
            }
            let gap = r.x0 - p.x1;
            let thr = (0.15 * p.size.max(r.size)).min(0.6 * p.space.max(0.05 * p.size));
            if (gap > thr || pb != block) && !out.ends_with(' ') && !text.starts_with(' ') {
                out.push(' ');
            }
        } else {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push('\n');
            *l = Line {
                y: r.y0,
                size: r.size,
                dir,
            };
        }
        out.push_str(text);
        prev = Some((r, block));
    }
    let t = lay(page, pieces, &tail);
    if !t.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&t);
    }
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

/// The text of a page in the order of `leaves`, its leaves in tree order.
/// `None` (read it by position) when no leaf has text on the page, or, with
/// `gate`, when the tags can't be trusted.
pub fn page_text(page: &mut PageRuns, leaves: &[Leaf], gate: bool) -> Option<String> {
    let pieces = pieces(page);
    let o = order(page, &pieces, leaves);
    if o.stats.tagged == 0 || (gate && !trusted(&o.stats)) {
        return None;
    }
    Some(emit(page, &pieces, &o))
}
