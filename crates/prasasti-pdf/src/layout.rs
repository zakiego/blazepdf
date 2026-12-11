//! Reading order: turns positioned runs into plain text.
//!
//! 1. Runs are grouped by writing direction and turned so text is horizontal.
//!    Runs within a few degrees of a direction join it, and the group is
//!    turned by its typical skew, so a slightly skewed scan reads straight.
//!    Runs drawn exactly straight on such a page turn with it, each straight
//!    line kept on one baseline.
//! 2. Runs on the same baseline form a line. Superscripts and subscripts are
//!    moved onto the baseline of the text they touch. A line is split into
//!    segments at gaps wider than about one em (column gutters, table cells).
//! 3. Segments are ordered by a restricted XY-cut: a vertical cut is taken only
//!    where the text on both sides looks like real columns (wide segments on
//!    several lines). When the two sides share their baselines like the cells
//!    of rows (a date beside a heading, a table with wide cells), the gap is
//!    banned for the whole region, so those rows stay together. Horizontal
//!    cuts are taken only when they unlock a column cut, and every run of
//!    bands is tried, so columns between a full-width header and footer are
//!    found too.
//! 4. Drawn rules, on text that isn't turned, say what the text can't. A
//!    rule across a gutter with text over and under it on both sides means
//!    the two sides are not columns there (a letterhead over the rule, a
//!    table under it; labels and values with a line under each row): the
//!    region is read in parts between such rules instead. A rule in a gutter
//!    that no rule crosses is a column boundary (a boxed block beside an
//!    address), and one crossed between the lines is a cell boundary, so the
//!    sides stay rows. A rule that meets a column rule at its end with text
//!    over it on one side only (a rule under a one-sided running header, a
//!    masthead rule, a frame) says nothing about rows. The rules of a grid
//!    split a region inside it into its rows. Underlines are not rules.

use crate::repeats::{furniture, Edge, Furniture};
use crate::text::{PageRuns, Rule, Run};

/// The segments of a group and the rules drawn over them.
struct Cx<'a> {
    segs: &'a [Seg],
    rules: Rules,
    /// The most segments on one line of the page.
    per_line: usize,
}

/// Drawn rules of an upright group, underlines dropped: horizontal rules by
/// y, vertical rules by x, so a test looks at the few near its gutter.
#[derive(Default)]
struct Rules {
    h: Vec<Rule>,
    v: Vec<Rule>,
}

impl Rules {
    fn new(rules: &[Rule], segs: &[Seg]) -> Rules {
        if rules.is_empty() {
            return Rules::default();
        }
        let mut h: Vec<Rule> = rules.iter().copied().filter(|q| q.y0 == q.y1 && q.x1 > q.x0).collect();
        let mut v: Vec<Rule> = rules.iter().copied().filter(|q| q.x0 == q.x1 && q.y1 > q.y0).collect();
        h.sort_by(|a, b| a.y0.total_cmp(&b.y0).then(a.x0.total_cmp(&b.x0)));
        v.sort_by(|a, b| a.x0.total_cmp(&b.x0).then(a.y0.total_cmp(&b.y0)));
        // an underline: within the width of one segment (half an em of
        // slack), from 0.35 em under its baseline to half an em over it
        if !h.is_empty() {
            let mut under = vec![false; h.len()];
            for s in segs {
                let (lo, hi) = (s.y - 0.35 * s.size, s.y + 0.5 * s.size);
                let a = h.partition_point(|q| q.y0 < lo);
                let b = h.partition_point(|q| q.y0 <= hi);
                for k in a..b {
                    if h[k].x0 >= s.x0 - 0.5 * s.size && h[k].x1 <= s.x1 + 0.5 * s.size {
                        under[k] = true;
                    }
                }
            }
            let mut k = 0;
            h.retain(|_| {
                k += 1;
                !under[k - 1]
            });
        }
        Rules { h, v }
    }

    /// Horizontal rules with `lo <= y <= hi`.
    fn h_at(&self, lo: f32, hi: f32) -> &[Rule] {
        let a = self.h.partition_point(|q| q.y0 < lo);
        let b = self.h.partition_point(|q| q.y0 <= hi);
        &self.h[a..b.max(a)]
    }

    /// Vertical rules with `lo <= x <= hi`.
    fn v_at(&self, lo: f32, hi: f32) -> &[Rule] {
        let a = self.v.partition_point(|q| q.x0 < lo);
        let b = self.v.partition_point(|q| q.x0 <= hi);
        &self.v[a..b.max(a)]
    }
}

/// The lines of `v` (sorted by baseline) strictly between `lo` and `hi`
/// and within `y0..=y1`.
fn band(v: &[(usize, f32, f32)], lo: f32, hi: f32, y0: f32, y1: f32) -> &[(usize, f32, f32)] {
    let from = v.partition_point(|l| l.1 <= lo || l.1 < y0);
    let to = v.partition_point(|l| l.1 < hi && l.1 <= y1);
    &v[from..to.max(from)]
}

/// x and y extent of a region: (x0, x1, lowest baseline, highest baseline).
fn extent(segs: &[Seg], idx: &[usize]) -> (f32, f32, f32, f32) {
    idx.iter().fold((f32::MAX, f32::MIN, f32::MAX, f32::MIN), |(x0, x1, lo, hi), &i| {
        let s = &segs[i];
        (x0.min(s.x0), x1.max(s.x1), lo.min(s.y), hi.max(s.y))
    })
}

/// The most segments on one line (segments come line by line).
fn per_line(segs: &[Seg]) -> usize {
    segs.chunk_by(|a, b| a.line == b.line).map(<[Seg]>::len).max().unwrap_or(1)
}

/// The lines of a region for [`Cx::entry_lines`], counted and made at the
/// first gap that needs them.
#[derive(Default)]
struct RegionLines {
    count: Option<usize>,
    edges: Option<Vec<LineEdges>>,
}

/// The number of lines of a region whose segments come in line order, or 0
/// when they don't.
fn line_count(segs: &[Seg], idx: &[usize]) -> usize {
    let mut n = usize::from(!idx.is_empty());
    for w in idx.windows(2) {
        let (p, q) = (segs[w[0]].line, segs[w[1]].line);
        if q < p {
            return 0;
        }
        n += usize::from(q != p);
    }
    n
}

/// Whether `h` could be a line to write on beside the gap from `cur` to
/// `a`: 3 em or longer and on one side of the gap.
fn entry_rule(h: &Rule, cur: f32, a: f32, med: f32) -> bool {
    (h.x1 <= cur + 0.5 * med || h.x0 >= a - 0.5 * med) && h.x1 - h.x0 >= 3.0 * med
}

/// A line of a region: (line, left edge, baseline of its leftmost
/// segment, right edge, baseline of its rightmost segment).
type LineEdges = (usize, f32, f32, f32, f32);

/// The lines of a region, top to bottom. A region's segments come in line
/// order (segments are made line by line and regions keep their order), so
/// one pass merges each line's; out of order, they are sorted first.
fn line_edges(segs: &[Seg], idx: &[usize]) -> Vec<LineEdges> {
    let mut sorted = Vec::new();
    let idx = if idx.windows(2).any(|w| segs[w[0]].line > segs[w[1]].line) {
        sorted.extend_from_slice(idx);
        sorted.sort_by_key(|&i| segs[i].line);
        &sorted
    } else {
        idx
    };
    let mut v: Vec<LineEdges> = Vec::with_capacity(idx.len());
    for &i in idx {
        let s = &segs[i];
        match v.last_mut() {
            Some(l) if l.0 == s.line => {
                if s.x0 < l.1 {
                    (l.1, l.2) = (s.x0, s.y);
                }
                if s.x1 > l.3 {
                    (l.3, l.4) = (s.x1, s.y);
                }
            }
            _ => v.push((s.line, s.x0, s.y, s.x1, s.y)),
        }
    }
    v
}

impl Cx<'_> {
    /// Whether the gap from `cur` to `a` has a form's lines to write on
    /// beside it: horizontal rules 3 em or longer that stay on one side of
    /// the gap, each under a baseline the two sides share and above the next
    /// one, at most 3.9 em down (a wrapped value's line is under its last
    /// line). Two or more shared baselines must have one, and they must be
    /// half the lines of the longer side or more: a worksheet beside a
    /// column of prose, or the strokes of a drawing beside one, have a few.
    /// A shared baseline doesn't count when the text at each edge of the gap
    /// has a rule of its own under it (two fields, the two halves of a ruled
    /// table, two ruled columns), and a rule as far from the gap as the end
    /// of a rule across it at its height doesn't count (the row's rule of
    /// the other half). Nor do any when the side without rules is a column
    /// of prose. `span` is the region's (top, bottom) baseline; `lines`
    /// keeps the region's lines from gap to gap.
    #[inline]
    fn entry_lines(&self, lines: &mut RegionLines, idx: &[usize], (cur, a): (f32, f32), med: f32, span: (f32, f32)) -> bool {
        // most gaps have no such rule at their height (most pages have no
        // rule at all): say so before looking at lines. Each shared baseline
        // looks above the next one, so each needs a rule of its own
        if self.rules.h.is_empty() {
            return false;
        }
        let n = self.rules.h_at(span.1 - med, span.0).iter().filter(|h| entry_rule(h, cur, a, med)).count();
        // and every line is on one side or both, so the longer side has half
        // the region's lines or more: one rule each for half of those. The
        // region has `idx.len() / per_line` lines or more
        if n < 2 || 4 * n * self.per_line < idx.len() || 4 * n < *lines.count.get_or_insert_with(|| line_count(self.segs, idx)) {
            return false;
        }
        self.entry_lines_of(lines, idx, (cur, a), med, span, n)
    }

    /// [`Cx::entry_lines`] past its test of the rules: `n` rules could be
    /// lines to write on.
    #[inline(never)]
    fn entry_lines_of(&self, lines: &mut RegionLines, idx: &[usize], (cur, a): (f32, f32), med: f32, span: (f32, f32), n: usize) -> bool {
        // every segment is left of the gap (it ends by `cur`) or right of it
        // (it starts at `a` or later)
        let edges = lines.edges.get_or_insert_with(|| line_edges(self.segs, idx));
        let (mut nl, mut nr) = (0, 0);
        // each shared baseline: its height, its line and where its text starts
        let mut shared: Vec<(f32, usize, f32)> = Vec::new();
        for l in edges.iter() {
            let (left, right) = (l.1 < a, l.3 > cur);
            nl += left as usize;
            nr += right as usize;
            if left && right && (l.4 - l.2).abs() <= 0.15 * med {
                shared.push((l.2, l.0, l.1));
            }
        }
        // a shared baseline with a rule for half the lines of the longer side
        if shared.len() < 2 || 2 * shared.len().min(n) < nl.max(nr) {
            return false;
        }
        let mid = (cur + a) / 2.0;
        let long = |h: &Rule| h.x1 - h.x0 >= 3.0 * med;
        // a rule at the gap: ending in it or at most 3 em before it, or
        // starting in it or at most an em after it
        let at_left = |h: &Rule| h.x1 < a && h.x1 >= cur - 3.0 * med;
        let at_right = |h: &Rule| h.x0 > cur && h.x0 <= a + med;
        // The baselines with a line to write on, and the sides those lines
        // are on. `strict` adds two tests that can only drop a baseline: a
        // leader is not a line to write on, and a long rule that starts where
        // the line's text starts is the left side's own rule.
        let count = |strict: bool| {
            let (mut with, mut on_left, mut on_right) = (0, false, false);
            for (k, &(y, line, start)) in shared.iter().enumerate() {
                // down to the next shared baseline, at most 3.9 em
                let floor = shared.get(k + 1).map_or(y - 3.9 * med, |&(next, ..)| (next + 0.8 * med).max(y - 3.9 * med));
                let band = self.rules.h_at(floor.min(y - 0.05 * med), y);
                // a rule of its own under the text at each edge of the gap
                // (on the left, also a short rule under a heading where the
                // line starts)
                let left = band.iter().any(|h| long(h) && h.x1 < a && ((h.x0 < cur - med && at_left(h)) || (strict && (h.x0 - start).abs() <= med)));
                let right = band.iter().any(|h| long(h) && h.x1 > a + med && at_right(h));
                if left && right {
                    continue;
                }
                // a rule away from the gap at the height of a rule across it
                let level = |h: &Rule| band.iter().any(|c| c.x0 < cur - med && c.x1 > a + med && (c.y0 - h.y0).abs() <= 0.5 * med);
                // a leader: no text over it, with text before it and text
                // after it on its line, at any distance (a leader may start
                // at one tab stop), both on its side of the gap. A line to
                // write on has nothing after it. The text is looked up on
                // the page, not in the region: once a column is cut off, the
                // rest of the region still sees that column's leaders.
                // Segments are in line order, so only the lines from this one
                // down are read.
                let leader = |h: &Rule| {
                    let lhs = h.x1 <= mid;
                    let (mut before, mut after) = (false, false);
                    let from = self.segs.partition_point(|s| s.line < line);
                    for s in self.segs[from..].iter().take_while(|s| s.line <= line + 4) {
                        let off_side = if lhs { s.x1 > cur + 0.5 * med } else { s.x0 < a - 0.5 * med };
                        if s.y < h.y0 - 0.3 * med || s.y > h.y0 + 0.6 * med || off_side {
                            continue;
                        }
                        if s.x0 < h.x1 - 0.5 * med && s.x1 > h.x0 + 0.5 * med {
                            return false;
                        }
                        before |= s.x1 <= h.x0 + 0.5 * med;
                        after |= s.x0 >= h.x1 - 0.5 * med;
                    }
                    before && after
                };
                let mut hit = false;
                for h in band.iter().filter(|h| entry_rule(h, cur, a, med) && h.y0 >= span.1 - med && h.y0 <= span.0 && (at_left(h) || at_right(h) || !level(h)) && !(strict && leader(h))) {
                    on_left |= h.x1 <= mid;
                    on_right |= h.x0 >= mid;
                    hit = true;
                }
                with += usize::from(hit);
            }
            (with, on_left, on_right)
        };
        let enough = |with: usize| with >= 2 && 2 * with >= nl.max(nr);
        // the strict count only when the plain one says rows: most regions
        // stop at the plain one
        if !enough(count(false).0) {
            return false;
        }
        let (with, on_left, on_right) = count(true);
        if !enough(with) {
            return false;
        }
        // rules on one side only: a column of prose on the other (median
        // segment 15 em or wider, half its segments or more running its full
        // width) is not a form's labels
        if on_left != on_right {
            let side: Vec<usize> = idx.iter().copied().filter(|&i| if on_right { self.segs[i].x1 <= mid } else { self.segs[i].x0 >= mid }).collect();
            if side.len() >= 4 {
                let (x0, x1) = side.iter().fold((f32::MAX, f32::MIN), |(p, q), &i| (p.min(self.segs[i].x0), q.max(self.segs[i].x1)));
                let slack = 0.2 * (x1 - x0);
                let full = side.iter().filter(|&&i| self.segs[i].x0 <= x0 + slack && self.segs[i].x1 >= x1 - slack).count();
                let w = median(side.iter().map(|&i| self.segs[i].x1 - self.segs[i].x0).collect());
                if w >= 15.0 * med && 2 * full >= side.len() {
                    return false;
                }
            }
        }
        true
    }

    /// The rules that wall the gutter from `cur` to `a`: horizontal rules
    /// that cross it (more than an em past both edges) with text over and
    /// under them on both sides, so the text on the two sides is not two
    /// columns. Only when one of them has two lines or more over and under it
    /// on both sides: a bar under a running header or over a footer line
    /// alone has one line on its far side, and walls nothing. Heights high to
    /// low. `span` is the region's (top, bottom) baseline.
    fn walls(&self, idx: &[usize], cur: f32, a: f32, med: f32, need: usize, span: (f32, f32)) -> Vec<f32> {
        // most gutters have no rule across them: say so before sorting lines
        let across = |h: &&Rule| h.x0 < cur - med && h.x1 > a + med;
        if !self.rules.h_at(span.1 + 0.8 * med, span.0 - 0.25 * med).iter().any(|h| across(&h)) {
            return Vec::new();
        }
        let segs = self.segs;
        // the baselines of each side's lines, low to high
        let side = |left: bool| {
            let mut v: Vec<(usize, f32)> = idx.iter().filter(|&&i| if left { segs[i].x1 <= cur } else { segs[i].x0 >= a }).map(|&i| (segs[i].line, segs[i].y)).collect();
            v.sort_unstable_by_key(|l| l.0);
            v.dedup_by_key(|l| l.0);
            let mut ys: Vec<f32> = v.into_iter().map(|l| l.1).collect();
            ys.sort_by(f32::total_cmp);
            ys
        };
        let (l, r) = (side(true), side(false));
        if l.len() < 2 || r.len() < 2 {
            return Vec::new();
        }
        // a margin column of short labels (a form's section names) stays a
        // column whatever rules cross the page beside it
        let lw = median(idx.iter().filter(|&&i| segs[i].x1 <= cur).map(|&i| segs[i].x1 - segs[i].x0).collect());
        if lw < 7.0 * med {
            return Vec::new();
        }
        // lines of a side under and over a rule at y
        let parts = |ys: &[f32], y: f32| (ys.partition_point(|&v| v < y - 0.8 * med), ys.len() - ys.partition_point(|&v| v <= y + 0.25 * med));
        let (lo, hi) = (l[0].max(r[0]), l[l.len() - 1].min(r[r.len() - 1]));
        let mut strong = false;
        let mut out = Vec::new();
        for h in self.rules.h_at(lo + 0.8 * med, hi - 0.25 * med).iter().filter(across) {
            let (lu, lo_) = parts(&l, h.y0);
            let (ru, ro) = parts(&r, h.y0);
            if lu.min(lo_).min(ru).min(ro) >= 1 {
                strong |= lu.min(lo_).min(ru).min(ro) >= need;
                out.push(h.y0);
            }
        }
        if !strong {
            out.clear();
        }
        out.reverse();
        out
    }

    /// What the rules say about the gutter from `cur` to `a`, and the cut they
    /// give. Its longest vertical rule that runs the height of one side's
    /// text: crossed by a horizontal rule with text over and under it on both
    /// sides, or between its own ends, the sides are cells of rows; crossed
    /// between the region's lines by a rule with text on one side only (the
    /// rule it hangs from under a one-sided header, a frame's edge), rows
    /// only when the cells along it read whole line by line; crossed by
    /// none, it is a column boundary, unless the sides along it share their
    /// baselines like the columns of a table (a term beside its wrapped
    /// description, a box round one column); crossed at its ends only (a
    /// frame, one row of a grid), geometry decides.
    /// `sides` are the heights (bottom, top) of the text left and right of
    /// the gap.
    fn gutter(&self, idx: &[usize], cur: f32, a: f32, med: f32, sides: ((f32, f32), (f32, f32))) -> Option<(Verdict, f32)> {
        let segs = self.segs;
        let q = self.rules.v_at(cur - 0.5, a + 0.5).iter().max_by(|p, q| (p.y1 - p.y0).total_cmp(&(q.y1 - q.y0)))?;
        let x = q.x0;
        let (l, r) = sides;
        if l.0 > l.1 || r.0 > r.1 {
            return None;
        }
        let covers = |e: (f32, f32)| q.y0 <= e.0 + med && q.y1 >= e.1 - med;
        if !covers(l) && !covers(r) {
            return None;
        }
        let crossing = || self.rules.h_at(q.y0 - 1.0, q.y1 + 1.0).iter().filter(|h| h.x0 < x - med && h.x1 > x + med).map(|h| h.y0);
        let (lo, hi) = (l.0.min(r.0), l.1.max(r.1));
        let lines = |left: bool| {
            let mut v: Vec<usize> = idx.iter().filter(|&&i| (segs[i].x1 <= x + 0.5) == left).map(|&i| segs[i].line).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        if crossing().next().is_none() {
            // the column line of a table with no rule across a row: along the
            // rule, the two sides mostly share their baselines
            let along = |left: bool| {
                let mut v: Vec<usize> = idx.iter().filter(|&&i| (segs[i].x1 <= x + 0.5) == left && segs[i].y >= q.y0 && segs[i].y <= q.y1).map(|&i| segs[i].line).collect();
                v.sort_unstable();
                v.dedup();
                v
            };
            let boxed = self.rules.h_at(q.y0 - 1.5, q.y1 + 1.5).iter().any(|h| (h.x0 - x).abs() <= 1.5 || (h.x1 - x).abs() <= 1.5);
            let (ll, rl) = (along(true), along(false));
            let shared = ll.iter().filter(|k| rl.binary_search(k).is_ok()).count();
            // (a box's side is the edge of its block, unless every line
            // along it has a partner on the other side in a small box of a
            // few lines: the labels of a figure)
            let small = ll.len().min(rl.len()) < 4 && q.y1 - q.y0 < 10.0 * med;
            // a box round one column of a table (the money paid out, the
            // reader's filing status): every line along it has a partner on
            // the other side, and the table goes on past the box's far edge
            if boxed && shared > 0 && 2 * shared >= ll.len().max(rl.len()) {
                let far = self.rules.h_at(q.y0 - 1.5, q.y1 + 1.5).iter().find_map(|h| {
                    if (h.x0 - x).abs() <= 1.5 && h.x1 > x + med {
                        Some((true, h.x1))
                    } else if (h.x1 - x).abs() <= 1.5 && h.x0 < x - med {
                        Some((false, h.x0))
                    } else {
                        None
                    }
                });
                // every line in the box is one cell with its partner outside
                // the box (a wrapped description beside it may add lines)
                let whole = far.is_some_and(|(right, e)| {
                    let (b0, b1) = if right { (x, e) } else { (e, x) };
                    let other = if right { &ll } else { &rl };
                    let mut inside: Vec<usize> = idx.iter().filter(|&&i| segs[i].x0 >= b0 - 0.5 && segs[i].x1 <= b1 + 0.5 && segs[i].y >= q.y0 && segs[i].y <= q.y1).map(|&i| segs[i].line).collect();
                    let n = inside.len();
                    inside.dedup();
                    // one cell per line: a column, not a whole table in its frame
                    n > 0 && inside.len() == n && inside.iter().all(|k| other.binary_search(k).is_ok())
                });
                let beyond = whole && far.is_some_and(|(right, e)| idx.iter().any(|&i| segs[i].y >= q.y0 && segs[i].y <= q.y1 && if right { segs[i].x0 >= e - 0.5 } else { segs[i].x1 <= e + 0.5 }));
                if beyond {
                    return None;
                }
            }
            let block = boxed && (shared < ll.len().max(rl.len()) || !small);
            // most lines shared, or every line of the shorter side with the
            // other side's lines wrapped between them: a term beside a
            // description of three lines shares one in three. Dates beside
            // a few lines of a sidebar that runs on past them are not rows
            let wrapped = || {
                let (short, long) = if ll.len() <= rl.len() { (&ll, &rl) } else { (&rl, &ll) };
                if shared < 2 || shared != short.len() {
                    return false;
                }
                let at: Vec<usize> = long.iter().enumerate().filter(|(_, k)| short.binary_search(k).is_ok()).map(|(n, _)| n).collect();
                let between = at.windows(2).map(|w| w[1] - w[0] - 1).max().unwrap_or(0).max(1);
                at[0] <= between && long.len() - 1 - at[at.len() - 1] <= between
            };
            if !block && shared > 0 && (2 * shared >= ll.len().max(rl.len()) || wrapped()) {
                return None;
            }
            // a lone label or a column of letters beside a rule (a figure),
            // or the small print of a chart beside its frame, is no column
            let widest = |left: bool| idx.iter().filter(|&&i| (segs[i].x1 <= x + 0.5) == left).fold(0.0f32, |m, &i| m.max(segs[i].x1 - segs[i].x0));
            let (nl, nr) = (lines(true).len(), lines(false).len());
            let (wl, wr) = (widest(true), widest(false));
            if nl < 2 || nr < 2 || wl < 3.0 * med || wr < 3.0 * med || med < 6.0 {
                return None;
            }
            return Some((Verdict::Columns, x));
        }
        // each side's lines: (line, baseline, widest segment), low to high
        let side = |left: bool| {
            let mut v: Vec<(usize, f32, f32)> = idx.iter().filter(|&&i| (segs[i].x1 <= x + 0.5) == left).map(|&i| (segs[i].line, segs[i].y, segs[i].x1 - segs[i].x0)).collect();
            v.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.2.total_cmp(&a.2)));
            v.dedup_by_key(|l| l.0);
            v.sort_by(|a, b| a.1.total_cmp(&b.1));
            v
        };
        let (ls, rs) = (side(true), side(false));
        // cells that read whole line by line: in each band between the
        // rules across, one side has one line, the lines are rows of short
        // cells on shared baselines (a row of boxes with a label over each
        // value), or every line of the side with fewer lines starts beside a
        // line of the other, spread down it (a term beside a wrapped
        // description). Two sides of wrapped text are not: columns in a
        // frame, or under a heading over each
        let cells = |wrap: bool| {
            let mut ys: Vec<f32> = crossing().collect();
            ys.push(f32::MIN);
            ys.push(f32::MAX);
            ys.sort_by(f32::total_cmp);
            let (y0, y1) = (q.y0 - med, q.y1 + med);
            ys.windows(2).all(|w| {
                let (bl, br) = (band(&ls, w[0], w[1], y0, y1), band(&rs, w[0], w[1], y0, y1));
                if bl.len() < 2 || br.len() < 2 {
                    return true;
                }
                let shared = bl.iter().filter(|a| br.iter().any(|b| b.0 == a.0)).count();
                let wide = |v: &[(usize, f32, f32)]| median(v.iter().map(|l| l.2).collect()) >= 6.0 * med;
                if 2 * shared >= bl.len().max(br.len()) && (bl.len().max(br.len()) <= 2 || !(wide(bl) && wide(br))) {
                    return true;
                }
                if !wrap {
                    return false;
                }
                let (short, long) = if bl.len() <= br.len() { (bl, br) } else { (br, bl) };
                let at: Vec<usize> = long.iter().enumerate().filter(|(_, k)| short.iter().any(|s| s.0 == k.0)).map(|(n, _)| n).collect();
                at.len() == short.len() && at[at.len() - 1] - at[0] + 1 > at.len()
            })
        };
        if !crossing().any(|y| y > lo && y < hi) {
            // one row of a grid: geometry decides (cutting its cells apart
            // was tried, and read figures and form boxes as columns of
            // fragments)
            if covers(l) && covers(r) && crossing().any(|y| y >= hi) && crossing().any(|y| y <= lo) {
                return None;
            }
            if crossing().any(|y| y > q.y0 + med && y < q.y1 - med) && cells(false) {
                return Some((Verdict::Rows, x));
            }
            return None;
        }
        // a rule across says rows only with text over and under it on both
        // sides: the rule a column rule hangs from (under a running header
        // on one side, a masthead) or a frame's edge does not, unless the
        // cells along the rule read whole line by line
        let between = |y: f32| {
            let n = |v: &[(usize, f32, f32)]| (v.partition_point(|l| l.1 < y - 0.8 * med), v.len() - v.partition_point(|l| l.1 <= y + 0.25 * med));
            let ((lu, lo_), (ru, ro)) = (n(&ls), n(&rs));
            lu.min(lo_).min(ru).min(ro) >= 1
        };
        if crossing().any(|y| y > lo && y < hi && between(y)) && cells(true) {
            return Some((Verdict::Rows, x));
        }
        cells(false).then_some((Verdict::Rows, x))
    }

    /// Whether rules across the whole region run over it and under it
    /// it (within 2 ems under its last line, 8 over its first, room for a
    /// header): the region is inside a frame, a table.
    fn framed(&self, idx: &[usize], med: f32) -> bool {
        let (x0, x1, lo, hi) = extent(self.segs, idx);
        let spans = |h: &&Rule| h.x0 <= x0 + 0.5 * med && h.x1 >= x1 - 0.5 * med;
        self.rules.h_at(lo - 2.0 * med, lo).iter().any(|h| spans(&h)) && self.rules.h_at(hi + med, hi + 8.0 * med).iter().any(|h| spans(&h))
    }

    /// Whether a vertical rule runs inside the region, so a region too small
    /// or too narrow for columns may still hold cells.
    fn cell_rule(&self, idx: &[usize]) -> bool {
        if self.rules.v.is_empty() || idx.len() < 2 {
            return false;
        }
        let (x0, x1, lo, hi) = extent(self.segs, idx);
        self.rules.v_at(x0, x1).iter().any(|q| q.x0 > x0 && q.x0 < x1 && q.y0 < hi && q.y1 > lo)
    }

    /// The region split into the rows of a grid: at every horizontal rule
    /// that spans it and meets a vertical rule inside it, top to bottom.
    /// `None` without two such rules, or when text sits over the first or
    /// under the last.
    fn grid_rows(&self, idx: &[usize]) -> Option<Vec<Vec<usize>>> {
        let segs = self.segs;
        let r = &self.rules;
        if r.h.len() < 2 || r.v.is_empty() || idx.len() < 2 {
            return None;
        }
        let (x0, x1, lo, hi) = extent(segs, idx);
        // two rules across the region at most two of its largest ems short of
        // its edges, before the median em is worked out
        let big = idx.iter().fold(1.0f32, |m, &i| m.max(segs[i].size));
        let near = r.h_at(lo - 2.0 * big, hi + 2.0 * big).iter().filter(|q| q.x0 <= x0 + 2.0 * big && q.x1 >= x1 - 2.0 * big).take(2).count();
        if near < 2 {
            return None;
        }
        let med = median(idx.iter().map(|&i| segs[i].size).collect()).max(1.0);
        let t = 2.0 * med;
        let meets = |h: &Rule| r.v_at(x0.max(h.x0) + med, x1.min(h.x1) - med).iter().any(|v| v.x0 > x0 + med && v.x0 < x1 - med && v.x0 > h.x0 + med && v.x0 < h.x1 - med && v.y0 - 1.5 <= h.y0 && h.y0 <= v.y1 + 1.5);
        let mut ys: Vec<f32> = r.h_at(lo - 2.0 * med, hi + 2.0 * med).iter().filter(|q| q.x0 <= x0 + t && q.x1 >= x1 - t && meets(q)).map(|q| q.y0).collect();
        if ys.len() < 2 {
            return None;
        }
        ys.sort_by(|a, b| b.total_cmp(a));
        let mut bands: Vec<Vec<usize>> = vec![Vec::new(); ys.len() + 1];
        for &i in idx {
            let c = segs[i].y + 0.3 * segs[i].size;
            bands[ys.partition_point(|&y| y > c)].push(i);
        }
        // only a region inside the grid: text over or under it is left to
        // the cuts, which read a letterhead over a table as before
        if !bands[0].is_empty() || !bands[ys.len()].is_empty() {
            return None;
        }
        bands.retain(|b| !b.is_empty());
        if bands.len() < 2 {
            return None;
        }
        Some(bands)
    }
}

#[derive(Clone, Copy)]
struct Item {
    run: usize,
    x0: f32,
    x1: f32,
    y: f32,
    size: f32,
    /// `y` before scripts are moved onto the baseline of their text
    drawn_y: f32,
}

#[derive(Clone)]
struct Seg {
    line: usize,
    x0: f32,
    x1: f32,
    y: f32,
    size: f32,
    /// range into `order`
    a: usize,
    b: usize,
}

/// Lay out a page's runs as text.
pub fn layout(page: &PageRuns) -> String {
    layout_with(page, None)
}

/// [`layout`] of a page among the pages around it: `window` holds the edge
/// lines of up to two pages either side and of the page itself, in page
/// order, and `at` is the page's place in it. Rows at the top or bottom that
/// repeat on the pages around it (see [`furniture`]) are a header and a
/// footer, and only their place changes: the page is cut as [`layout`] cuts
/// it, the header's text comes first in the order the cut reads it, then the
/// rest, then the footer, each of its printed rows one line with its pieces
/// left to right (a footer in three pieces under three columns is one line).
/// White space on a header or footer row is left out. Turned text follows as
/// in [`layout`].
pub fn layout_among(page: &PageRuns, window: &[&Edge], at: usize) -> String {
    let f = furniture(window, at);
    if f.is_empty() {
        return layout_with(page, None);
    }
    layout_full(page, None, Some(&f))
}

/// Where a run's text landed in the output of [`layout`]: the run's index and
/// the byte range of its text. Runs dropped as a duplicate have none.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    pub run: u32,
    pub start: u32,
    pub end: u32,
}

/// [`layout`], and where each run's text landed, in output order.
pub(crate) fn layout_spans(page: &PageRuns) -> (String, Vec<Span>) {
    let mut spans = Vec::with_capacity(page.runs.len());
    let out = layout_with(page, Some(&mut spans));
    (out, spans)
}

fn layout_with(page: &PageRuns, spans: Option<&mut Vec<Span>>) -> String {
    layout_full(page, spans, None)
}

fn layout_full(page: &PageRuns, mut spans: Option<&mut Vec<Span>>, furniture: Option<&Furniture>) -> String {
    let runs = &page.runs;
    if runs.is_empty() {
        return String::new();
    }
    // group by direction, upright first
    let mut groups: Vec<(i32, Vec<(usize, f32)>)> = Vec::new();
    for (i, r) in runs.iter().enumerate() {
        let (key, skew) = direction(r);
        match groups.iter_mut().find(|(a, _)| *a == key) {
            Some((_, v)) => v.push((i, skew)),
            None => groups.push((key, vec![(i, skew)])),
        }
    }
    // a scanned page is rarely straight: turn the group by its typical skew.
    // Runs drawn exactly straight on such a page (short lines of an OCR text
    // layer, a footer added later) turn with it, and each straight line is
    // kept on one baseline.
    let mut parts: Vec<(i32, f32, Vec<usize>, Vec<bool>)> = Vec::new(); // (group, turn, runs, drawn straight)
    for (key, members) in groups {
        let skew = if members.iter().any(|m| m.1 != 0.0) { median(members.iter().map(|m| m.1).collect()) } else { 0.0 };
        let straight = members.iter().map(|m| skew != 0.0 && m.1 == 0.0).collect();
        parts.push((key, key as f32 + skew, members.into_iter().map(|m| m.0).collect(), straight));
    }
    parts.sort_by_key(|p| p.0);
    let groups: Vec<(bool, Vec<Item>)> = parts
        .into_iter()
        .map(|(_, turn, members, straight)| {
            let turn = turn as f64;
            let mut items: Vec<Item> = members
                .iter()
                .map(|&i| {
                    let r = &runs[i];
                    if turn == 0.0 {
                        return Item { run: i, x0: r.x0, x1: r.x1.max(r.x0), y: r.y0, size: r.size, drawn_y: r.y0 };
                    }
                    let (s, c) = (-turn.to_radians()).sin_cos();
                    let rot = |x: f32, y: f32| -> (f32, f32) {
                        let (x, y) = (x as f64, y as f64);
                        ((x * c - y * s) as f32, (x * s + y * c) as f32)
                    };
                    let (ax, ay) = rot(r.x0, r.y0);
                    let (bx, _) = rot(r.x1, r.y1);
                    Item { run: i, x0: ax.min(bx), x1: ax.max(bx), y: ay, size: r.size, drawn_y: ay }
                })
                .collect();
            level_straight_lines(runs, &members, &straight, &mut items);
            (turn == 0.0, items)
        })
        .collect();
    let mut out = String::with_capacity(page.text.len() + page.text.len() / 8);
    for (upright, items) in groups {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        // rules are drawn upright: they say nothing about a turned group
        let rules: &[Rule] = if upright { &page.rules } else { &[] };
        match furniture.filter(|_| upright) {
            Some(f) => {
                // white space around a furniture piece moves with it and is
                // left out: it would only pad the row's line. A space between
                // two words of a piece is the piece's own and stays
                let bottom: Vec<Item> = items.iter().copied().filter(|it| f.bottom.contains(&(it.run as u32)) && !f.blank.contains(&(it.run as u32))).collect();
                layout_part(page, rules, items, &mut out, spans.as_deref_mut(), Some(f));
                if !bottom.is_empty() {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    emit_rows(page, bottom, &mut out, spans.as_deref_mut());
                }
            }
            None => layout_group(page, rules, items, &mut out, spans.as_deref_mut()),
        }
    }
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

/// Turning a line drawn exactly straight with a leaning page would tilt it,
/// and a long one would fall apart into several lines. Give the runs of each
/// straight line (raw baselines within 0.1 em) the turned baseline of its
/// leftmost run, so it stays one line where it sits on the page.
fn level_straight_lines(runs: &[Run], members: &[usize], straight: &[bool], items: &mut [Item]) {
    let raw = |k: usize| &runs[members[k]];
    let mut flat: Vec<usize> = (0..items.len()).filter(|&k| straight[k]).collect();
    flat.sort_by(|&a, &b| raw(b).y0.total_cmp(&raw(a).y0).then(raw(a).x0.total_cmp(&raw(b).x0)));
    let mut k = 0;
    while k < flat.len() {
        let first = raw(flat[k]);
        let mut e = k + 1;
        while e < flat.len() && (first.y0 - raw(flat[e]).y0).abs() <= 0.1 * first.size.min(raw(flat[e]).size) {
            e += 1;
        }
        let line = &flat[k..e];
        let anchor = line.iter().copied().min_by(|&a, &b| raw(a).x0.total_cmp(&raw(b).x0)).unwrap_or(flat[k]);
        let y = items[anchor].y;
        for &m in line {
            items[m].y = y;
        }
        k = e;
    }
}

/// Largest skew that still counts as one of the four writing directions.
const MAX_SKEW: f64 = 10.0;

/// Writing direction of a run: the group it belongs to (0, 90, 180 or 270 for
/// text near one of the four directions, else its angle in whole degrees) and
/// how far it is turned away from that direction.
pub(crate) fn direction(r: &Run) -> (i32, f32) {
    let dx = (r.x1 - r.x0) as f64;
    let dy = (r.y1 - r.y0) as f64;
    if dy == 0.0 && dx >= 0.0 {
        return (0, 0.0);
    }
    if !dx.is_finite() || !dy.is_finite() {
        return (0, 0.0);
    }
    let angle = dy.atan2(dx).to_degrees();
    let quadrant = (angle / 90.0).round() * 90.0;
    if (angle - quadrant).abs() <= MAX_SKEW {
        ((quadrant as i32).rem_euclid(360), (angle - quadrant) as f32)
    } else {
        ((angle.round() as i32).rem_euclid(360), 0.0)
    }
}

pub(crate) fn median(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mid = v.len() / 2;
    v.select_nth_unstable_by(mid, |a, b| a.total_cmp(b));
    v[mid]
}

/// A footer: each printed row one line, its runs left to right. When no row
/// has two pieces an em apart and the rows fall into blocks side by side
/// that don't overlap across and share some height (an address of two lines
/// at the left, a page number beside it), each block is read top to bottom,
/// the left one first.
fn emit_rows(page: &PageRuns, mut items: Vec<Item>, out: &mut String, mut spans: Option<&mut Vec<Span>>) {
    for it in &mut items {
        it.drawn_y = it.y;
    }
    let lines = form_lines(&mut items);
    let mut order: Vec<usize> = Vec::new();
    for (n, &(a, b)) in footer_blocks(&items, &lines).into_iter().map(|k| lines[k]).collect::<Vec<_>>().iter().enumerate() {
        order.clear();
        order.extend(a..b);
        order.sort_by(|&p, &q| items[p].x0.total_cmp(&items[q].x0).then(p.cmp(&q)));
        // drop exact duplicates (text drawn twice for a bold effect)
        let mut last: Option<usize> = None;
        order.retain(|&k| {
            let it = &items[k];
            let twice = last.is_some_and(|l| {
                let l = &items[l];
                (it.x0 - l.x0).abs() < 0.05 * it.size && (it.drawn_y - l.drawn_y).abs() < 0.05 * it.size && run_text(page, &page.runs[it.run]) == run_text(page, &page.runs[l.run])
            });
            if !twice {
                last = Some(k);
            }
            !twice
        });
        if n > 0 {
            out.push('\n');
        }
        emit_segment(page, &items, &order, out, spans.as_deref_mut());
    }
}

/// The order of a footer's rows (see [`emit_rows`]): top to bottom, or block
/// by block.
fn footer_blocks(items: &[Item], lines: &[(usize, usize)]) -> Vec<usize> {
    let top_down: Vec<usize> = (0..lines.len()).collect();
    if lines.len() < 3 {
        return top_down;
    }
    // each row's extent, when it is one piece
    let mut extents: Vec<(f32, f32)> = Vec::with_capacity(lines.len());
    for &(a, b) in lines {
        let mut row: Vec<&Item> = items[a..b].iter().collect();
        row.sort_by(|p, q| p.x0.total_cmp(&q.x0));
        if row.windows(2).any(|w| w[1].x0 - w[0].x1 >= w[0].size.max(w[1].size)) {
            return top_down;
        }
        extents.push((row.iter().map(|it| it.x0).fold(f32::INFINITY, f32::min), row.iter().map(|it| it.x1).fold(f32::NEG_INFINITY, f32::max)));
    }
    // blocks: rows joined while their extents overlap, left to right
    let mut by_x: Vec<usize> = top_down.clone();
    by_x.sort_by(|&p, &q| extents[p].0.total_cmp(&extents[q].0).then(p.cmp(&q)));
    let mut blocks: Vec<(f32, Vec<usize>)> = Vec::new();
    for k in by_x {
        match blocks.last_mut() {
            Some((x1, rows)) if extents[k].0 < *x1 => {
                *x1 = x1.max(extents[k].1);
                rows.push(k);
            }
            _ => blocks.push((extents[k].1, vec![k])),
        }
    }
    // side by side: every two blocks share some height
    let ys: Vec<(f32, f32)> = blocks.iter().map(|(_, rows)| rows.iter().map(|&k| items[lines[k].0].y).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), y| (lo.min(y), hi.max(y)))).collect();
    let beside = ys.iter().enumerate().all(|(p, a)| ys[p + 1..].iter().all(|b| a.0 <= b.1 && b.0 <= a.1));
    if blocks.len() < 2 || !beside {
        return top_down;
    }
    blocks
        .into_iter()
        .flat_map(|(_, mut rows)| {
            rows.sort_unstable();
            rows
        })
        .collect()
}

fn layout_group(page: &PageRuns, rules: &[Rule], items: Vec<Item>, out: &mut String, spans: Option<&mut Vec<Span>>) {
    layout_part(page, rules, items, out, spans, None);
}

/// [`layout_group`]; with `furniture`, the group is still cut whole, but its
/// header runs come out first, in the order the cut reads them, then the
/// rest, and its footer runs are left out.
fn layout_part(page: &PageRuns, rules: &[Rule], mut items: Vec<Item>, out: &mut String, mut spans: Option<&mut Vec<Span>>, furniture: Option<&Furniture>) {
    let runs = &page.runs;
    // 1. lines
    for it in &mut items {
        it.drawn_y = it.y;
    }
    let mut lines = form_lines(&mut items);
    if snap_scripts(&mut items, &lines) {
        lines = form_lines(&mut items);
    }

    // 2. segments
    let mut order: Vec<usize> = Vec::with_capacity(items.len()); // indices into items
    let mut segs: Vec<Seg> = Vec::new();
    for (li, &(a, b)) in lines.iter().enumerate() {
        let mut seg_start = order.len();
        let mut cur: Option<Seg> = None;
        let mut last: Option<Item> = None;
        for k in a..b {
            let it = items[k];
            // drop exact duplicates (text drawn twice for a bold effect), by
            // where they were drawn: a script moved onto the same text is not one
            if let Some(l) = last {
                if (it.x0 - l.x0).abs() < 0.05 * it.size
                    && (it.drawn_y - l.drawn_y).abs() < 0.05 * it.size
                    && run_text(page, &runs[it.run]) == run_text(page, &runs[l.run])
                {
                    continue;
                }
            }
            let split = match &cur {
                Some(s) => it.x0 - s.x1 > 1.0 * s.size.max(it.size),
                None => false,
            };
            if split {
                let mut s = cur.take().unwrap();
                s.b = order.len();
                segs.push(s);
                seg_start = order.len();
            }
            match cur.as_mut() {
                Some(s) => {
                    s.x1 = s.x1.max(it.x1);
                    s.size = s.size.max(it.size);
                }
                None => {
                    cur = Some(Seg { line: li, x0: it.x0, x1: it.x1, y: it.y, size: it.size, a: seg_start, b: seg_start });
                }
            }
            order.push(k);
            last = Some(it);
        }
        if let Some(mut s) = cur.take() {
            s.b = order.len();
            segs.push(s);
        }
    }

    // 3. reading order of segments
    let all: Vec<usize> = (0..segs.len()).collect();
    // every segment top to bottom, so a small block can be compared with the
    // entries elsewhere on the page, not only those left after earlier cuts
    let mut page_order = all.clone();
    page_order.sort_by(|&a, &b| segs[b].y.total_cmp(&segs[a].y));
    let mut leaves: Vec<Vec<usize>> = Vec::new();
    let mut bans: Vec<Ban> = Vec::new();
    let cx = Cx { segs: &segs, rules: Rules::new(rules, &segs), per_line: per_line(&segs) };
    xy_cut(&cx, &page_order, all, &mut leaves, &mut bans, 0);

    // 4. emit
    for leaf in &mut leaves {
        leaf.sort_by(|&p, &q| segs[p].line.cmp(&segs[q].line).then(segs[p].x0.total_cmp(&segs[q].x0)));
    }
    let Some(f) = furniture else {
        emit_leaves(page, &items, &order, &segs, leaves, out, spans, None);
        return;
    };
    // 0 header, 1 the rest, 2 footer, 3 white space of either, left out
    let mut part = vec![1u8; page.runs.len()];
    for &r in &f.top {
        if let Some(p) = part.get_mut(r as usize) {
            *p = 0;
        }
    }
    for &r in &f.bottom {
        if let Some(p) = part.get_mut(r as usize).filter(|p| **p == 1) {
            *p = 2;
        }
    }
    for &r in &f.blank {
        if let Some(p) = part.get_mut(r as usize) {
            *p = 3;
        }
    }
    let of = |k: usize| part[items[k].run];
    emit_leaves(page, &items, &order, &segs, leaves.clone(), out, spans.as_deref_mut(), Some(&|k| of(k) == 0));
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    emit_leaves(page, &items, &order, &segs, leaves, out, spans, Some(&|k| of(k) == 1));
}

/// Write the leaves' segments (each sorted by line, then left to right) line
/// by line; with `keep`, only the items it takes, and a leaf with nothing kept
/// writes nothing.
#[allow(clippy::too_many_arguments)]
fn emit_leaves(page: &PageRuns, items: &[Item], order: &[usize], segs: &[Seg], leaves: Vec<Vec<usize>>, out: &mut String, mut spans: Option<&mut Vec<Span>>, keep: Option<&dyn Fn(usize) -> bool>) {
    let mut first_leaf = true;
    let mut kept: Vec<usize> = Vec::new();
    for mut leaf in leaves {
        if let Some(keep) = keep {
            leaf.retain(|&si| order[segs[si].a..segs[si].b].iter().any(|&k| keep(k)));
            if leaf.is_empty() {
                continue;
            }
        }
        if !first_leaf {
            out.push('\n');
        }
        first_leaf = false;
        let mut prev_line = usize::MAX;
        for si in leaf {
            let s = &segs[si];
            if prev_line != usize::MAX {
                if s.line != prev_line {
                    out.push('\n');
                } else if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            prev_line = s.line;
            match keep {
                Some(keep) => {
                    kept.clear();
                    kept.extend(order[s.a..s.b].iter().copied().filter(|&k| keep(k)));
                    emit_segment(page, items, &kept, out, spans.as_deref_mut());
                }
                None => emit_segment(page, items, &order[s.a..s.b], out, spans.as_deref_mut()),
            }
        }
    }
}

/// Sort items top to bottom and group them into lines (ranges into `items`),
/// each line left to right.
fn form_lines(items: &mut [Item]) -> Vec<(usize, usize)> {
    items.sort_by(|a, b| b.y.total_cmp(&a.y).then(a.x0.total_cmp(&b.x0)));
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    let mut line_y = items[0].y;
    let mut line_size = items[0].size;
    for i in 1..items.len() {
        let it = &items[i];
        let tol = 0.45 * it.size.min(line_size).max(0.5 * it.size.max(line_size));
        if (line_y - it.y).abs() <= tol {
            line_size = line_size.max(it.size);
            continue;
        }
        lines.push((start, i));
        start = i;
        line_y = it.y;
        line_size = it.size;
    }
    lines.push((start, items.len()));
    for &(a, b) in &lines {
        items[a..b].sort_by(|p, q| p.x0.total_cmp(&q.x0));
    }
    lines
}

/// Superscripts and subscripts are drawn off the baseline, far enough to look
/// like a line of their own. Move each one onto the baseline of the larger
/// text it touches. Returns true when something moved.
fn snap_scripts(items: &mut [Item], lines: &[(usize, usize)]) -> bool {
    let mut moved = false;
    let mut landed = Landed::new();
    for w in 0..lines.len().saturating_sub(1) {
        let (upper, lower) = (lines[w], lines[w + 1]);
        let big = items[upper.0..lower.1].iter().fold(0.0f32, |m, it| m.max(it.size));
        if items[upper.0].y - items[lower.0].y > 0.75 * big {
            continue;
        }
        moved |= snap_line(items, upper, lower, &mut landed);
        moved |= snap_line(items, lower, upper, &mut landed);
    }
    moved
}

/// Move the scripts of line `from` onto their base in line `to`. A script is
/// not moved where it would cover, by more than about a character, other text
/// of that line that sits a full line away from it (two small lines stacked
/// beside large text). A superscript over a subscript is closer than that,
/// and covers a character or two, so where the cover runs over 2 em, 0.9 em
/// apart is already a line away (small lines at tight leading).
fn snap_line(items: &mut [Item], from: (usize, usize), to: (usize, usize), landed: &mut Landed) -> bool {
    let mut moved = false;
    // `to` is sorted by left edge: only runs that start before the script
    // ends and end after it starts can be its base or be covered by it.
    // `back[k]` ends the walk back from run k at the nearest earlier run that
    // ends further right, so runs ending too early are skipped in one step
    // however wide one run on the line is.
    let back = runs_ending_further_right(&items[to.0..to.1]);
    let mut near: Vec<usize> = Vec::new();
    let mut i = from.0;
    while i < from.1 {
        // a script can be several runs in a row
        let mut j = i + 1;
        while j < from.1 && items[j].x0 - items[j - 1].x1 <= 0.3 * items[i].size && (items[j].size - items[i].size).abs() < 0.05 * items[i].size {
            j += 1;
        }
        let (x0, x1, y, size) = (items[i].x0, items[j - 1].x1, items[i].y, items[i].size);
        let (lo, hi) = (x0 - 0.5 * size, x1 + 0.5 * size);
        let last = to.0 + items[to.0..to.1].partition_point(|it| it.x0.total_cmp(&hi).is_le());
        near.clear();
        let mut k = last;
        while k > to.0 {
            if items[k - 1].x1 < lo {
                k = to.0 + back[k - 1 - to.0];
            } else {
                near.push(k - 1);
                k -= 1;
            }
        }
        near.reverse();
        let base = near.iter().copied().find(|&k| {
            let b = &items[k];
            let rise = y - b.y;
            size <= 0.85 * b.size
                && rise <= (0.8 * size).min(0.6 * b.size)
                && rise >= -(0.6 * size).min(0.4 * b.size)
                && ((x0 - b.x1).abs() <= 0.5 * size || (b.x0 - x1).abs() <= 0.5 * size)
        });
        let cover = |o: &Item| {
            let (over, apart, em) = (x1.min(o.x1) - x0.max(o.x0), (o.y - y).abs(), size.max(o.size));
            over > 0.6 * size && (apart >= 1.15 * em || (over > 2.0 * em && apart >= 0.9 * em))
        };
        let blocked = || near.iter().any(|&m| Some(m) != base && cover(&items[m])) || landed.near(to.0, x0, x1).any(cover);
        if let Some(k) = base.filter(|_| !blocked()) {
            landed.add(to.0, Item { run: 0, x0, x1, y, size, drawn_y: y });
            let y = items[k].y;
            for it in &mut items[i..j] {
                it.y = y;
            }
            moved = true;
        }
        i = j;
    }
    moved
}

/// For each run of a line sorted by left edge: one past the nearest earlier
/// run that ends further right, or 0. Every run in between ends no further
/// right than the run itself.
fn runs_ending_further_right(line: &[Item]) -> Vec<usize> {
    let mut back = Vec::with_capacity(line.len());
    let mut stack: Vec<usize> = Vec::new();
    for (k, it) in line.iter().enumerate() {
        while stack.last().is_some_and(|&j| line[j].x1.total_cmp(&it.x1).is_le()) {
            stack.pop();
        }
        back.push(stack.last().map_or(0, |&j| j + 1));
        stack.push(k);
    }
    back
}

/// Scripts already moved, per target line (by its first item), sorted by left
/// edge, with the widest one so a lookup only scans a window.
struct Landed(std::collections::HashMap<usize, (Vec<Item>, f32)>);

impl Landed {
    fn new() -> Self {
        Landed(std::collections::HashMap::new())
    }

    fn add(&mut self, line: usize, it: Item) {
        let (v, widest) = self.0.entry(line).or_insert_with(|| (Vec::new(), 0.0));
        let at = v.partition_point(|o| o.x0.total_cmp(&it.x0).is_le());
        v.insert(at, it);
        *widest = widest.max(it.x1 - it.x0);
    }

    /// Scripts on `line` that may overlap `x0..x1`.
    fn near(&self, line: usize, x0: f32, x1: f32) -> impl Iterator<Item = &Item> {
        let (v, widest): (&[Item], f32) = self.0.get(&line).map_or((&[], 0.0), |(v, w)| (v.as_slice(), *w));
        let lo = x0 - widest;
        let first = v.partition_point(|o| o.x0.total_cmp(&lo).is_lt());
        let last = v.partition_point(|o| o.x0.total_cmp(&x1).is_le());
        v[first..last.max(first)].iter()
    }
}

fn run_text<'a>(page: &'a PageRuns, r: &Run) -> &'a str {
    page.text.get(r.start as usize..r.end as usize).unwrap_or("")
}

fn emit_segment(page: &PageRuns, items: &[Item], order: &[usize], out: &mut String, mut spans: Option<&mut Vec<Span>>) {
    let mut prev: Option<&Item> = None;
    for &k in order {
        let it = &items[k];
        let r = &page.runs[it.run];
        let text = run_text(page, r);
        if let Some(p) = prev {
            let gap = it.x0 - p.x1;
            let pr = &page.runs[p.run];
            let thr = (0.15 * p.size.max(it.size)).min(0.6 * pr.space.max(0.05 * p.size));
            if gap > thr && !out.ends_with(' ') && !text.starts_with(' ') {
                out.push(' ');
            }
        }
        if let Some(v) = spans.as_deref_mut() {
            v.push(Span { run: it.run as u32, start: out.len() as u32, end: (out.len() + text.len()) as u32 });
        }
        out.push_str(text);
        prev = Some(it);
    }
}

/// A gap found to separate the cells of rows, not columns. It stays that way
/// for every part of the region it was found in.
#[derive(Clone, Copy)]
struct Ban {
    x0: f32,
    x1: f32,
    top: f32,
    bottom: f32,
}

enum Verdict {
    Columns,
    Rows,
    Neither,
}

/// Find a column gutter: returns the cut x if one is valid. Each side needs
/// text on at least `min_lines` lines.
fn vertical_cut(cx: &Cx, idx: &[usize], bans: &mut Vec<Ban>, min_lines: usize) -> Option<f32> {
    vertical_cut_walled(cx, idx, bans, min_lines, &mut None, 1)
}

/// [`vertical_cut`], and in `wall` the rules that stopped a cut the text
/// alone would take: the region is parts between them, top to bottom.
fn vertical_cut_walled(cx: &Cx, idx: &[usize], bans: &mut Vec<Ban>, min_lines: usize, wall: &mut Option<Vec<f32>>, need: usize) -> Option<f32> {
    let segs = cx.segs;
    // too small or narrow for columns: only the rules of cells may cut it
    let rules_only = idx.len() < 4 || !may_have_columns(segs, idx);
    if rules_only && !cx.cell_rule(idx) {
        return None;
    }
    let med = median(idx.iter().map(|&i| segs[i].size).collect()).max(1.0);
    let mut iv: Vec<(f32, f32, usize)> = idx.iter().map(|&i| (segs[i].x0, segs[i].x1, i)).collect();
    iv.sort_by(|a, b| a.0.total_cmp(&b.0));
    // the height of the text left of each gap and right of it, for the
    // rules' test of a gutter (the text before a gap in this order is the
    // text left of it), worked out at the first gap with a rule in it
    let mut heights: Option<(Vec<Height>, Vec<Height>)> = None;
    let heights_of = || {
        let ext = |e: (f32, f32), i: usize| (e.0.min(segs[i].y - 0.25 * segs[i].size), e.1.max(segs[i].y + 0.8 * segs[i].size));
        let none = (f32::MAX, f32::MIN);
        let pre: Vec<(f32, f32)> = iv.iter().scan(none, |e, v| {
            *e = ext(*e, v.2);
            Some(*e)
        }).collect();
        let mut suf: Vec<(f32, f32)> = iv.iter().rev().scan(none, |e, v| {
            *e = ext(*e, v.2);
            Some(*e)
        }).collect();
        suf.reverse();
        (pre, suf)
    };
    let mut cur = iv[0].1;
    let mut best: Option<(f32, f32)> = None; // (width, cut)
    let mut extent: Option<(f32, f32)> = None; // (top, bottom) of this region
    let mut lines = RegionLines::default(); // for entry_lines
    for (k, &(a, b, _)) in iv.iter().enumerate().skip(1) {
        if a - cur >= 1.0 * med {
            let cut = (a + cur) / 2.0;
            let width = a - cur;
            if best.is_none_or(|(w, _)| width > w) {
                let (top, bottom) = *extent.get_or_insert_with(|| idx.iter().fold((f32::MIN, f32::MAX), |(t, b), &i| (t.max(segs[i].y), b.min(segs[i].y))));
                let banned = bans.iter().any(|n| n.x0 < a && cur < n.x1 && top <= n.top && bottom >= n.bottom);
                if !banned {
                    let ruled = !cx.rules.v_at(cur - 0.5, a + 0.5).is_empty();
                    let gutter = if ruled {
                        let (pre, suf) = heights.get_or_insert_with(heights_of);
                        cx.gutter(idx, cur, a, med, (pre[k - 1], suf[k]))
                    } else {
                        None
                    };
                    // a form's lines to write on under the values: rows
                    let entry = cx.entry_lines(&mut lines, idx, (cur, a), med, (top, bottom));
                    let verdict = match gutter {
                        _ if entry => Some((Verdict::Rows, cut)),
                        Some((v, x)) => Some((v, x)),
                        None if rules_only => None,
                        // the rules in the gap all end over the region's text
                        // (short rules in a table's header, over its rows), in
                        // a frame: when every line of each side has its
                        // partner on the other, the sides are cells of rows,
                        // not columns
                        None if ruled && cx.rules.v_at(cur - 0.5, a + 0.5).iter().all(|q| q.y0 > top + med) && cx.framed(idx, med) && paired(segs, idx, cut) => None,
                        None => Some((valid_columns(segs, idx, cut, med, min_lines), cut)),
                    };
                    // walls change only a verdict of columns or rows
                    let walled = match verdict {
                        Some((Verdict::Columns | Verdict::Rows, _)) => {
                            let walls = cx.walls(idx, cur, a, med, need, (top, bottom));
                            (!walls.is_empty()).then_some(walls)
                        }
                        _ => None,
                    };
                    match (verdict, walled) {
                        (Some((Verdict::Columns, _)), Some(ys)) => {
                            wall.get_or_insert(ys);
                        }
                        // rules that wall rows of two lines or more on each
                        // side (the cut of xy_cut): the parts between them
                        // are cut again. In a band of horizontal_cut (one
                        // line will do) splitting read a letterhead over a
                        // table apart, so a band leaves it to other bands
                        (Some((Verdict::Rows, _)), Some(ys)) if need >= 2 => {
                            wall.get_or_insert(ys);
                        }
                        (_, Some(_)) | (None, _) | (Some((Verdict::Neither, _)), _) => {}
                        (Some((Verdict::Columns, cut)), None) => best = Some((width, cut)),
                        (Some((Verdict::Rows, _)), None) => bans.push(Ban { x0: cur, x1: a, top, bottom }),
                    }
                }
            }
        }
        cur = cur.max(b);
    }
    best.map(|(_, c)| c)
}

/// A height (bottom, top) of some text.
type Height = (f32, f32);

/// The region split at walls `ys` (high to low), top to bottom, or `None`
/// when it stays one part.
fn walled_parts(segs: &[Seg], idx: &[usize], ys: &[f32]) -> Option<Vec<Vec<usize>>> {
    let mut parts: Vec<Vec<usize>> = vec![Vec::new(); ys.len() + 1];
    for &i in idx {
        parts[ys.partition_point(|&y| y > segs[i].y)].push(i);
    }
    parts.retain(|p| !p.is_empty());
    (parts.len() >= 2).then_some(parts)
}

/// Whether the two sides of `cut` have text on the same lines, two or more.
fn paired(segs: &[Seg], idx: &[usize], cut: f32) -> bool {
    let lines = |left: bool| {
        let mut v: Vec<usize> = idx.iter().filter(|&&i| if left { segs[i].x1 <= cut } else { segs[i].x0 >= cut }).map(|&i| segs[i].line).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let l = lines(true);
    l.len() >= 2 && l == lines(false)
}

/// Cheap test that rules most regions out: columns need two wide segments
/// side by side with a gap between them.
fn may_have_columns(segs: &[Seg], idx: &[usize]) -> bool {
    let small = idx.iter().fold(f32::MAX, |m, &i| m.min(segs[i].size)).max(1.0);
    let (mut first_end, mut last_start) = (f32::MAX, f32::MIN);
    for &i in idx {
        let s = &segs[i];
        if s.x1 - s.x0 >= 6.0 * small {
            first_end = first_end.min(s.x1);
            last_start = last_start.max(s.x0);
        }
    }
    last_start - first_end >= small
}

fn valid_columns(segs: &[Seg], idx: &[usize], cut: f32, med: f32, min_lines: usize) -> Verdict {
    let (left, right): (Vec<usize>, Vec<usize>) = idx.iter().partition(|&&i| segs[i].x1 <= cut);
    if left.len() < 2 || right.len() < 2 {
        return Verdict::Neither;
    }
    let ll = side_lines(segs, &left);
    let rl = side_lines(segs, &right);
    if ll.len() < min_lines || rl.len() < min_lines {
        return Verdict::Neither;
    }
    let wl = median(left.iter().map(|&i| segs[i].x1 - segs[i].x0).collect());
    let wr = median(right.iter().map(|&i| segs[i].x1 - segs[i].x0).collect());
    if wl < 6.0 * med || wr < 6.0 * med {
        // blocks of a header that mix sizes (a large form number over small
        // print, beside a title over a smaller line) are narrow in the
        // region's ems but not in their own, so a narrow side is measured
        // in its own ems. Only for small blocks: three lines or fewer a
        // side, each side one stack, and not every line of the shorter side
        // on a baseline of the other (rows with a footer under them). Such
        // sides can be columns but never rows: a gap with no verdict before
        // must not start banning
        if !(ll.len() <= 3 && rl.len() <= 3 && narrow_side_ok(segs, &left, wl, med) && narrow_side_ok(segs, &right, wr, med)) {
            return Verdict::Neither;
        }
        let tight = ll.iter().filter(|a| rl.binary_search_by_key(&a.0, |b| b.0).is_ok_and(|k| (a.1 - rl[k].1).abs() <= 0.15 * a.5.max(rl[k].5))).count();
        if tight >= ll.len().min(rl.len()) || blocks(segs, &left).len() != 1 || blocks(segs, &right).len() != 1 || gutter_stray(segs, &left, &right, &ll, &rl) {
            return Verdict::Neither;
        }
        return match row_anchored(segs, &left, &right, &ll, &rl, med) {
            Verdict::Columns => Verdict::Columns,
            _ => Verdict::Neither,
        };
    }
    if gutter_stray(segs, &left, &right, &ll, &rl) {
        return Verdict::Neither;
    }
    row_anchored(segs, &left, &right, &ll, &rl, med)
}

/// Whether a side of median segment width `w` is wide enough for a column:
/// 6 em of the region, or, when the side mixes sizes (its largest 1.5 times
/// its smallest or more), 6 of its own ems (median width over size).
fn narrow_side_ok(segs: &[Seg], side: &[usize], w: f32, med: f32) -> bool {
    if w >= 6.0 * med {
        return true;
    }
    let (small, large) = side.iter().fold((f32::MAX, 0.0f32), |(a, b), &i| (a.min(segs[i].size), b.max(segs[i].size)));
    large >= 1.5 * small.max(1.0) && median(side.iter().map(|&i| (segs[i].x1 - segs[i].x0) / segs[i].size.max(1.0)).collect()) >= 6.0
}

/// The lines a side has text on: (line, top to bottom position, left edge,
/// right edge, number of segments, largest size).
fn side_lines(segs: &[Seg], side: &[usize]) -> Vec<SideLine> {
    let mut v: Vec<SideLine> = side.iter().map(|&i| (segs[i].line, segs[i].y, segs[i].x0, segs[i].x1, 1, segs[i].size)).collect();
    v.sort_by_key(|l| l.0);
    v.dedup_by(|b, a| {
        if a.0 != b.0 {
            return false;
        }
        a.2 = a.2.min(b.2);
        a.3 = a.3.max(b.3);
        a.4 += b.4;
        a.5 = a.5.max(b.5);
        true
    });
    v
}

type SideLine = (usize, f32, f32, f32, usize, f32);

/// A line that sits alone in the gutter above or below everything else (a
/// centred page number, a running header) belongs to neither column, so the
/// page is not two columns at that height. A whole column, or a mark between
/// two lines of the columns, is not such a line.
fn gutter_stray(segs: &[Seg], left: &[usize], right: &[usize], ll: &[SideLine], rl: &[SideLine]) -> bool {
    let has = |lines: &[SideLine], line: usize| lines.binary_search_by_key(&line, |l| l.0).is_ok();
    let alone = |lines: &[SideLine], i: usize| lines.binary_search_by_key(&segs[i].line, |l| l.0).is_ok_and(|k| lines[k].4 == 1);
    // true when the candidates are at most two lines, and one of them is past
    // the other segments of its side and above or below all the rest
    let stray = |cand: &[usize], past: &dyn Fn(usize) -> bool| {
        if cand.is_empty() || cand.len() > 2 {
            return false;
        }
        let rest = left.iter().chain(right.iter()).filter(|i| !cand.contains(i));
        let (lo, hi) = rest.fold((f32::MAX, f32::MIN), |(lo, hi), &i| (lo.min(segs[i].y), hi.max(segs[i].y)));
        cand.iter().any(|&i| past(i) && (segs[i].y > hi || segs[i].y < lo))
    };
    let edge = median(left.iter().map(|&i| segs[i].x1).collect());
    let cand: Vec<usize> = left.iter().copied().filter(|&i| segs[i].x0 > edge && !has(rl, segs[i].line) && alone(ll, i)).collect();
    if cand.len() <= 2 {
        let reach = left.iter().filter(|i| !cand.contains(i)).fold(f32::MIN, |m, &i| m.max(segs[i].x1));
        if stray(&cand, &|i| segs[i].x0 >= reach) {
            return true;
        }
    }
    let edge = median(right.iter().map(|&i| segs[i].x0).collect());
    let cand: Vec<usize> = right.iter().copied().filter(|&i| segs[i].x1 < edge && !has(ll, segs[i].line) && alone(rl, i)).collect();
    if cand.len() > 2 {
        return false;
    }
    let reach = right.iter().filter(|i| !cand.contains(i)).fold(f32::MAX, |m, &i| m.min(segs[i].x0));
    stray(&cand, &|i| segs[i].x1 <= reach)
}

/// `Rows` when the two sides are the cells of rows, not columns of text: their
/// lines sit on the same baselines, and one side is sparse (a date next to a
/// heading), set flush right (a column of values), or the rows are spaced like
/// a table. `Neither` when one side has both lone values and a block of lines.
fn row_anchored(segs: &[Seg], left: &[usize], right: &[usize], ll: &[SideLine], rl: &[SideLine], med: f32) -> Verdict {
    let (mut a, mut b) = (0, 0);
    let mut shared: Vec<f32> = Vec::new(); // y of the lines both sides have text on
    let mut tight = 0; // shared lines whose baselines really match
    while a < ll.len() && b < rl.len() {
        match ll[a].0.cmp(&rl[b].0) {
            std::cmp::Ordering::Less => a += 1,
            std::cmp::Ordering::Greater => b += 1,
            std::cmp::Ordering::Equal => {
                shared.push(ll[a].1);
                // measured in the larger text of the row: a date centred on
                // a larger name sits a little above the name's baseline
                if (ll[a].1 - rl[b].1).abs() <= 0.15 * ll[a].5.max(rl[b].5) {
                    tight += 1;
                }
                a += 1;
                b += 1;
            }
        }
    }
    let (nl, nr) = (ll.len(), rl.len());
    if (shared.len() as f32) < 0.8 * nl.min(nr) as f32 {
        return Verdict::Columns;
    }
    // table rows: every line shared, spaced wider than text, cells of uneven length
    if shared.len() as f32 >= 0.8 * nl.max(nr) as f32 && shared.len() >= 2 {
        let pitch = median(shared.windows(2).map(|w| w[0] - w[1]).collect());
        if pitch > 1.5 * med && !(filled(ll) && filled(rl)) {
            return Verdict::Rows;
        }
    }
    let (small, other) = if nr <= nl { (right, ll) } else { (left, rl) };
    // the same side holds a block of lines and lone values on the other side's
    // rows (dated entries above a two-column block): no single verdict fits,
    // so leave it to smaller bands. A value is a few characters wide, so a
    // bullet or a mark does not count. A lone value is a block of one or two
    // lines (a date, a date over a place) on a baseline of the other side,
    // set out to the right of where the side's blocks of lines start. A
    // caption or a footnote starts where its column starts, so it is not one.
    // A date also sticks out past the blocks, while a centred caption or a
    // right-aligned line sits inside its column: the values count only when
    // every one reaches more than 1 em past the blocks, or when two or more
    // on different lines line up at one edge.
    let blocks = blocks(segs, small);
    let value = |i: usize| segs[i].x1 - segs[i].x0 >= 3.0 * segs[i].size;
    if blocks.iter().any(|b| b.1 >= 3) {
        let on_baseline = |i: usize| other.binary_search_by_key(&segs[i].line, |l| l.0).is_ok_and(|k| (other[k].1 - segs[i].y).abs() <= 0.15 * med);
        let (block_left, block_right) = blocks.iter().filter(|b| b.1 >= 3).flat_map(|b| b.0.iter()).fold((f32::MAX, f32::MIN), |(lo, hi), &i| (lo.min(segs[i].x0), hi.max(segs[i].x1)));
        let lone: Vec<usize> = blocks.iter().filter(|b| b.1 <= 2).flat_map(|b| b.0.iter().copied()).filter(|&i| value(i) && on_baseline(i)).collect();
        let sticks_out = lone.iter().all(|&i| segs[i].x1 - block_right > med || block_left - segs[i].x0 > med);
        let set_out = lone.iter().all(|&i| segs[i].x0 - block_left > 2.0 * med);
        let lined_up = |edge: &dyn Fn(usize) -> f32| {
            let (lo, hi) = lone.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &i| (lo.min(edge(i)), hi.max(edge(i))));
            hi - lo <= 0.3 * med
        };
        // lone values are sorted by position, so two lines differ only if two neighbours do
        let several = lone.windows(2).any(|w| segs[w[0]].line != segs[w[1]].line) && set_out && (lined_up(&|i| segs[i].x0) || lined_up(&|i| segs[i].x1));
        if !lone.is_empty() && (sticks_out || several) {
            return Verdict::Neither;
        }
    }
    // a side whose lines do not stack, or that is a few separate blocks of one
    // or two lines (a date over a place), each on a baseline of the other
    // side, is not a column (lines a little off the baselines are notes).
    // Blocks count as few only when the other side has clearly more lines
    // (bullets under a date over a place): two columns of two-line cards
    // have about as many lines on each side.
    // A date has lines beside it that it has no partner for (bullets, a role
    // line); two columns of items don't. So when the smaller side is mostly
    // lines 12 em or wider (items, not dates), it is read as rows only when
    // the other side has clearly more lines within the smaller side's height.
    let few = blocks.len() >= 2 && blocks.iter().all(|b| b.1 <= 2) && 2 * nl.max(nr) >= 3 * nl.min(nr);
    let sl = if nr <= nl { rl } else { ll };
    let (top, bottom) = sl.iter().fold((f32::MIN, f32::MAX), |(t, b), l| (t.max(l.1), b.min(l.1)));
    let beside = other.iter().filter(|l| l.1 <= top + 0.45 * med && l.1 >= bottom - 0.45 * med).count();
    let wide = sl.iter().filter(|l| l.3 - l.2 >= 12.0 * med).count();
    let items = 5 * wide >= 4 * sl.len() && 2 * beside < 3 * sl.len();
    if !items && (few || stacked(segs, small) < 0.5) && tight as f32 >= 0.8 * nl.min(nr) as f32 {
        return Verdict::Rows;
    }
    // short values set flush right against left-aligned text (a right-aligned
    // block of long lines is a column, such as right-to-left text)
    let short = rl.iter().all(|l| l.3 - l.2 < 12.0 * med);
    if short && flush_right(rl, med) && !flush_right(ll, med) {
        return Verdict::Rows;
    }
    Verdict::Columns
}

/// Share of a side's segments that have another line of the side right above
/// or below them (within 2.5 em, overlapping in x).
fn stacked(segs: &[Seg], side: &[usize]) -> f32 {
    // segments by line, each line left to right; segments of a line never overlap
    let mut v: Vec<usize> = side.to_vec();
    v.sort_by(|&a, &b| segs[a].line.cmp(&segs[b].line).then(segs[a].x0.total_cmp(&segs[b].x0)));
    let big = v.iter().fold(0.0f32, |m, &i| m.max(segs[i].size));
    let mut lines: Vec<(usize, usize, f32, f32)> = Vec::new(); // range into v, highest and lowest y
    for (k, &i) in v.iter().enumerate() {
        match lines.last_mut() {
            Some(l) if segs[v[l.0]].line == segs[i].line => {
                l.1 = k + 1;
                l.2 = l.2.max(segs[i].y);
                l.3 = l.3.min(segs[i].y);
            }
            _ => lines.push((k, k + 1, segs[i].y, segs[i].y)),
        }
    }
    let mut hit = vec![false; v.len()];
    for a in 0..lines.len() {
        // lines go top to bottom: stop once they are too far below
        for b in a + 1..lines.len() {
            if lines[a].3 - lines[b].2 > 2.5 * big {
                break;
            }
            // walk both lines left to right, visiting every overlapping pair
            let (mut p, mut q) = (lines[a].0, lines[b].0);
            while p < lines[a].1 && q < lines[b].1 {
                let (s, t) = (&segs[v[p]], &segs[v[q]]);
                if s.x0 < t.x1 && t.x0 < s.x1 && (s.y - t.y).abs() <= 2.5 * s.size.max(t.size) {
                    hit[p] = true;
                    hit[q] = true;
                }
                if s.x1 < t.x1 {
                    p += 1;
                } else {
                    q += 1;
                }
            }
        }
    }
    hit.iter().filter(|&&h| h).count() as f32 / v.len() as f32
}

/// A side split into blocks at vertical gaps wider than 2.5 em: the segments
/// of each block and its number of lines.
fn blocks(segs: &[Seg], side: &[usize]) -> Vec<(Vec<usize>, usize)> {
    let mut v: Vec<usize> = side.to_vec();
    v.sort_by(|&a, &b| segs[b].y.total_cmp(&segs[a].y).then(segs[a].line.cmp(&segs[b].line)));
    let mut out = Vec::with_capacity(v.len());
    let mut start = 0;
    for k in 1..=v.len() {
        if k < v.len() {
            let (p, q) = (&segs[v[k - 1]], &segs[v[k]]);
            if p.y - q.y <= 2.5 * p.size.max(q.size) {
                continue;
            }
        }
        let block = &v[start..k];
        let mut lines = 1;
        for w in block.windows(2) {
            if segs[w[0]].line != segs[w[1]].line {
                lines += 1;
            }
        }
        out.push((block.to_vec(), lines));
        start = k;
    }
    out
}

/// Lines end at one right edge while their left edges differ.
fn flush_right(lines: &[SideLine], med: f32) -> bool {
    if lines.len() < 3 {
        return false;
    }
    let (lo, hi) = lines.iter().fold((f32::MAX, f32::MIN), |(lo, hi), l| (lo.min(l.3), hi.max(l.3)));
    if hi - lo > 0.3 * med {
        return false;
    }
    let mut lefts: Vec<f32> = lines.iter().map(|l| l.2).collect();
    lefts.sort_by(f32::total_cmp);
    let near = |x: f32| {
        let (lo, hi) = (x - 0.1 * med, x + 0.1 * med);
        lefts.partition_point(|&v| v < lo)..lefts.partition_point(|&v| v <= hi)
    };
    let most = lefts.iter().map(|&x| near(x).len()).max().unwrap_or(0);
    2 * most < lines.len()
}

/// At least half the lines run close to the right edge, as lines of a
/// paragraph do.
fn filled(lines: &[SideLine]) -> bool {
    let (lo, hi) = lines.iter().fold((f32::MAX, f32::MIN), |(lo, hi), l| (lo.min(l.2), hi.max(l.3)));
    let full = lines.iter().filter(|l| l.3 >= hi - 0.2 * (hi - lo)).count();
    2 * full >= lines.len()
}

fn xy_cut(cx: &Cx, page: &[usize], idx: Vec<usize>, leaves: &mut Vec<Vec<usize>>, bans: &mut Vec<Ban>, depth: u32) {
    let segs = cx.segs;
    if depth <= 24 {
        if let Some(rows) = cx.grid_rows(&idx) {
            for r in rows {
                xy_cut(cx, page, r, leaves, bans, depth + 1);
            }
            return;
        }
    }
    if depth > 24 || (idx.len() < 4 && !cx.cell_rule(&idx)) {
        if !idx.is_empty() {
            leaves.push(idx);
        }
        return;
    }
    let mut wall = None;
    if let Some(cut) = vertical_cut_walled(cx, &idx, bans, 2, &mut wall, 2) {
        if let Some((top, bottom)) = spanning_piece(cx, page, &idx, cut, bans) {
            xy_cut(cx, page, top, leaves, bans, depth + 1);
            xy_cut(cx, page, bottom, leaves, bans, depth + 1);
            return;
        }
        let (left, right): (Vec<usize>, Vec<usize>) = idx.iter().partition(|&&i| segs[i].x1 <= cut);
        xy_cut(cx, page, left, leaves, bans, depth + 1);
        xy_cut(cx, page, right, leaves, bans, depth + 1);
        return;
    }
    if let Some(parts) = wall.and_then(|ys| walled_parts(segs, &idx, &ys)) {
        for p in parts {
            xy_cut(cx, page, p, leaves, bans, depth + 1);
        }
        return;
    }
    if let Some((top, bottom)) = horizontal_cut(cx, page, &idx, bans) {
        xy_cut(cx, page, top, leaves, bans, depth + 1);
        xy_cut(cx, page, bottom, leaves, bans, depth + 1);
        return;
    }
    leaves.push(idx);
}

/// The region split under its first band or over its last when that band
/// is a line over or under all the columns (a byline, an affiliation, a
/// footer) and not the first or last line of one of them. A cut takes the
/// widest gutter, so a line that crosses a different gutter would land on
/// one side of it and be read between two columns.
///
/// The band, as [`horizontal_cut`] forms bands, is one or two lines, each
/// a single segment, 2 em or more from the rest, and centred on the region
/// (a band at the bottom may instead start at its left edge: a name line
/// flush left over dated entries crosses the gap beside the dates and is
/// not one). The rest holds 4 segments or more. It spans when one of its
/// segments crosses a gutter of the rest: the rest's widest valid gutter or
/// the widest of either side of that one, valid as a band's gutter is in
/// [`horizontal_cut`]. Over the rest, up to four leading bands of single
/// centred segments are left out first (a title over the authors hides the
/// gutter the authors cross). Gutters are probed on a copy of `bans`, since
/// a probe that bans a gap would change later cuts where no line is found.
///
/// The first or last band is also taken out when it is a row in pieces
/// over or under the columns (a dateline, a form number and a page number),
/// which crosses no gutter: one line of two segments or more, the leftmost
/// starting within 1 em of the region's left edge and left of `cut`, the
/// rightmost ending within 1 em of its right edge and right of `cut`, and
/// not starting where the text over or under it starts (a column's first or
/// last line starts at the column's edge, a piece set flush right does
/// not), 2.5 em or more under the rest or 3.5 em or more over it, and the
/// rest still has a valid gutter. Over the columns it takes more: at 2.5 em
/// a running header (fw9 p. 5, 2.5 to 3.3 em up) is taken out, and the
/// tables under it are cut differently.
fn spanning_piece(cx: &Cx, page: &[usize], idx: &[usize], cut: f32, bans: &[Ban]) -> Option<(Vec<usize>, Vec<usize>)> {
    let segs = cx.segs;
    let mut sorted: Vec<usize> = idx.to_vec();
    sorted.sort_by(|&a, &b| segs[b].y.total_cmp(&segs[a].y));
    let top_of = |i: usize| segs[i].y + 0.8 * segs[i].size;
    let bottom_of = |i: usize| segs[i].y - 0.25 * segs[i].size;
    let mut edges: Vec<usize> = Vec::new();
    let mut band_bottom = bottom_of(sorted[0]);
    for (k, &i) in sorted.iter().enumerate().skip(1) {
        if top_of(i) < band_bottom {
            edges.push(k);
        }
        band_bottom = band_bottom.min(bottom_of(i));
    }
    let (&first, &last) = (edges.first()?, edges.last()?);
    let med = median(idx.iter().map(|&i| segs[i].size).collect()).max(1.0);
    let (rx0, rx1, _, _) = extent(segs, idx);
    let lines_of = |v: &[usize]| {
        let mut l: Vec<usize> = v.iter().map(|&i| segs[i].line).collect();
        l.sort_unstable();
        l.dedup();
        l.len()
    };
    let centred = |i: usize| ((segs[i].x0 + segs[i].x1) / 2.0 - (rx0 + rx1) / 2.0).abs() <= 2.0 * segs[i].size.max(med);
    let mut probe: Option<Vec<Ban>> = None;
    for at_top in [true, false] {
        let (piece, rest) = if at_top { (&sorted[..first], &sorted[first..]) } else { (&sorted[last..], &sorted[..last]) };
        // the cheap tests first: lines, segments, distance, placement
        let n = lines_of(piece);
        if n > 2 || rest.len() < 4 {
            continue;
        }
        let apart = if at_top {
            piece.iter().fold(f32::MAX, |m, &i| m.min(segs[i].y)) - rest.iter().fold(f32::MIN, |m, &i| m.max(segs[i].y))
        } else {
            rest.iter().fold(f32::MAX, |m, &i| m.min(segs[i].y)) - piece.iter().fold(f32::MIN, |m, &i| m.max(segs[i].y))
        };
        // the rightmost piece of a row in pieces
        let row = if piece.len() == n {
            if apart < 2.0 * med || !piece.iter().all(|&i| centred(i) || (!at_top && (segs[i].x0 - rx0).abs() <= med)) {
                continue;
            }
            None
        } else {
            if n != 1 || apart < if at_top { 3.5 } else { 2.5 } * med {
                continue;
            }
            let a = piece.iter().copied().min_by(|&p, &q| segs[p].x0.total_cmp(&segs[q].x0))?;
            let b = piece.iter().copied().max_by(|&p, &q| segs[p].x0.total_cmp(&segs[q].x0))?;
            let (a, b) = (&segs[a], &segs[b]);
            if a.x1 > cut || b.x0 < cut || (a.x0 - rx0).abs() > med || (rx1 - b.x1).abs() > med {
                continue;
            }
            Some(b)
        };
        let mut body = rest;
        if at_top {
            for &e in edges.iter().skip(1).take(4) {
                let lead = &sorted[first..e];
                if !lead.iter().all(|&i| centred(i)) || lines_of(lead) != lead.len() || sorted.len() - e < 4 {
                    break;
                }
                body = &sorted[e..];
            }
        }
        if let Some(b) = row {
            let edge = body.iter().filter(|&&i| segs[i].x1 > b.x0 && segs[i].x0 < b.x1).fold(f32::MAX, |m, &i| m.min(segs[i].x0));
            if (b.x0 - edge).abs() <= med {
                continue;
            }
        }
        // then the gutters, the widest first, each side only when needed
        let bans = probe.get_or_insert_with(|| bans.to_vec());
        let mut gutter = |band: &[usize]| {
            if band.len() < 4 {
                return None;
            }
            match vertical_cut(cx, band, bans, 3) {
                Some(c) => (!part_of_entries(segs, &sorted, page, band, c, 3)).then_some(c),
                None => vertical_cut(cx, band, bans, 2).filter(|&c| !part_of_entries(segs, &sorted, page, band, c, 2)),
            }
        };
        let crosses = |c: f32| piece.iter().any(|&i| segs[i].x0 < c && segs[i].x1 > c);
        let Some(c1) = gutter(body) else {
            continue;
        };
        let across = row.is_some() || crosses(c1) || {
            let (l, r): (Vec<usize>, Vec<usize>) = body.iter().partition(|&&i| segs[i].x1 <= c1);
            gutter(&l).is_some_and(crosses) || gutter(&r).is_some_and(crosses)
        };
        if across {
            let k = if at_top { first } else { last };
            return Some((sorted[..k].to_vec(), sorted[k..].to_vec()));
        }
    }
    None
}

/// Split into bands at a vertical gap, but only when that unlocks a column cut.
/// The band with the columns may sit between two full-width lines (a title
/// above, a footer below), so every run of bands is tried, largest first.
fn horizontal_cut(cx: &Cx, page: &[usize], idx: &[usize], bans: &mut Vec<Ban>) -> Option<(Vec<usize>, Vec<usize>)> {
    let segs = cx.segs;
    if !may_have_columns(segs, idx) {
        return None;
    }
    let mut sorted: Vec<usize> = idx.to_vec();
    sorted.sort_by(|&a, &b| segs[b].y.total_cmp(&segs[a].y));
    let top_of = |i: usize| segs[i].y + 0.8 * segs[i].size;
    let bottom_of = |i: usize| segs[i].y - 0.25 * segs[i].size;
    let mut gaps: Vec<(f32, usize)> = Vec::new();
    let mut band_bottom = bottom_of(sorted[0]);
    for k in 1..sorted.len() {
        let i = sorted[k];
        let t = top_of(i);
        if t < band_bottom {
            gaps.push((band_bottom - t, k));
        }
        band_bottom = band_bottom.min(bottom_of(i));
    }
    if gaps.is_empty() {
        return None;
    }
    gaps.sort_by(|a, b| b.0.total_cmp(&a.0));
    gaps.truncate(6);
    let mut edges: Vec<usize> = gaps.iter().map(|g| g.1).collect();
    edges.push(0);
    edges.push(sorted.len());
    edges.sort_unstable();
    // (from, to) over `sorted`, every run of bands but the whole region
    let mut bands: Vec<(usize, usize)> = Vec::new();
    for a in 0..edges.len() {
        for b in a + 1..edges.len() {
            if edges[b] - edges[a] < sorted.len() {
                bands.push((edges[a], edges[b]));
            }
        }
    }
    bands.sort_by(|p, q| (q.1 - q.0).cmp(&(p.1 - p.0)).then(p.0.cmp(&q.0)));
    // A small block beside other text is a block of columns (a letterhead,
    // the end of a column), unless it is one of the entries of a list: the
    // same small block repeats down the region at the same gutter (a date
    // over a place under each heading), or the text beside it starts higher.
    for (from, to) in bands {
        let band = &sorted[from..to];
        let mut wall = None;
        let cut = match vertical_cut_walled(cx, band, bans, 3, &mut wall, 1) {
            Some(cut) => (!part_of_entries(segs, &sorted, page, band, cut, 3)).then_some(cut),
            None => vertical_cut_walled(cx, band, bans, 2, &mut wall, 1).filter(|&cut| !part_of_entries(segs, &sorted, page, band, cut, 2)),
        };
        // one entry of a list of small blocks in mixed sizes: the list is
        // read one way, as a whole
        if cut.is_some_and(|c| repeated_band(segs, &sorted, from, to, c)) {
            continue;
        }
        let found = cut.is_some();
        // a rule stopped the band's columns: the region is two parts at it
        if let (false, Some(ys)) = (found, wall) {
            // the first wall from the top; the parts under it are cut again
            if let Some(&y) = ys.first() {
                let k = sorted.partition_point(|&i| segs[i].y > y);
                if k > 0 && k < sorted.len() {
                    return Some((sorted[..k].to_vec(), sorted[k..].to_vec()));
                }
            }
        }
        if found {
            let to = heading_under_band(cx, &sorted, &edges, from, to, bans);
            if let Some(e) = blocks_over_band(cx, &sorted, &edges, from, to, bans) {
                return Some((sorted[..e].to_vec(), sorted[e..].to_vec()));
            }
            if let Some(e) = line_over_band(cx, &sorted, &edges, from, to, bans) {
                return Some((sorted[..e].to_vec(), sorted[e..].to_vec()));
            }
            let k = if from > 0 { from } else { to };
            return Some((sorted[..k].to_vec(), sorted[k..].to_vec()));
        }
    }
    None
}

/// Whether the band `sorted[from..to]` (top to bottom), cut at `cut`, is one
/// entry of a list of small blocks in mixed sizes: a side narrower than 6 of
/// the band's ems that mixes sizes (the blocks [`valid_columns`] measures in
/// their own ems), with the text right over or under the band the same
/// shape: as many segments, each on the same side of the cut, at the same
/// size, at the same height under the top and at the same left or right
/// edge. A header's blocks are columns; the same blocks down the page are
/// entries.
fn repeated_band(segs: &[Seg], sorted: &[usize], from: usize, to: usize, cut: f32) -> bool {
    let band = &sorted[from..to];
    let n = band.len();
    // -1 left of the cut, 1 right of it, 0 across
    let side = |s: &Seg| if s.x1 <= cut { -1 } else if s.x0 >= cut { 1 } else { 0 };
    let same = |other: &[usize]| {
        let (t0, t1) = (segs[band[0]].y, segs[other[0]].y);
        band.iter().zip(other).all(|(&p, &q)| {
            let (p, q) = (&segs[p], &segs[q]);
            let em = p.size.max(1.0);
            side(p) != 0
                && side(p) == side(q)
                && (p.size - q.size).abs() <= 0.1 * em
                && ((t0 - p.y) - (t1 - q.y)).abs() <= 0.15 * em
                && ((p.x0 - q.x0).abs() <= em || (p.x1 - q.x1).abs() <= em)
        })
    };
    // the shape first: most bands have nothing like them next to them. Also
    // the band two entries away, for a list whose entries alternate
    let near = |k: usize| (from >= k * n && same(&sorted[from - k * n..from - (k - 1) * n])) || (to + k * n <= sorted.len() && same(&sorted[to + (k - 1) * n..to + k * n]));
    if !(near(1) || near(2)) {
        return false;
    }
    let med = median(band.iter().map(|&i| segs[i].size).collect()).max(1.0);
    let narrow_mixed = |left: bool| {
        let side: Vec<usize> = band.iter().copied().filter(|&i| if left { segs[i].x1 <= cut } else { segs[i].x0 >= cut }).collect();
        let (small, large) = side.iter().fold((f32::MAX, 0.0f32), |(a, b), &i| (a.min(segs[i].size), b.max(segs[i].size)));
        !side.is_empty() && median(side.iter().map(|&i| segs[i].x1 - segs[i].x0).collect()) < 6.0 * med && large >= 1.5 * small.max(1.0)
    };
    narrow_mixed(true) || narrow_mixed(false)
}

/// Where a band of columns really ends. Its last piece (the lines after its
/// last gap) is the heading of the text under the band, not the end of a
/// column, when it is one or two lines on one side of the cut, no smaller
/// than the text of that column, nearer to the text under it than to the
/// lines over it, the text under it is a section of two or more lines and
/// not a lone footer, and the band still holds columns without it. A
/// footnote is smaller than its column, so it stays the column's last line.
fn heading_under_band(cx: &Cx, sorted: &[usize], edges: &[usize], from: usize, to: usize, bans: &mut Vec<Ban>) -> usize {
    let segs = cx.segs;
    let Some(&e) = edges.iter().rev().find(|&&e| e > from && e < to) else {
        return to;
    };
    if to >= sorted.len() {
        return to;
    }
    let Some(cut) = vertical_cut(cx, &sorted[from..to], bans, 2) else {
        return to;
    };
    let piece = &sorted[e..to];
    let on_left = piece.iter().all(|&i| segs[i].x1 <= cut);
    if !on_left && !piece.iter().all(|&i| segs[i].x0 >= cut) {
        return to;
    }
    let mut lines: Vec<usize> = piece.iter().map(|&i| segs[i].line).collect();
    lines.sort_unstable();
    lines.dedup();
    if lines.len() > 2 {
        return to;
    }
    let column: Vec<f32> = sorted[from..e].iter().filter(|&&i| if on_left { segs[i].x1 <= cut } else { segs[i].x0 >= cut }).map(|&i| segs[i].size).collect();
    let size = piece.iter().fold(0.0f32, |m, &i| m.max(segs[i].size));
    if column.is_empty() || size < 0.95 * median(column) {
        return to;
    }
    let above = segs[sorted[e - 1]].y - segs[sorted[e]].y;
    let below = segs[sorted[to - 1]].y - segs[sorted[to]].y;
    let first = &segs[sorted[to]];
    let section = sorted[to..].iter().find(|&&i| segs[i].line != first.line).is_some_and(|&i| first.y - segs[i].y <= 2.5 * segs[i].size.max(first.size));
    if below < above && section && vertical_cut(cx, &sorted[from..e], bans, 2).is_some() {
        e
    } else {
        to
    }
}

/// Where a band of columns really starts, when its first piece (the lines
/// above its first gap) is a line over the columns (a byline, an
/// affiliation) and not the first line of one of them: one or two lines,
/// each a single segment, centred on the band, set in from the column it
/// sits over, 2 em or more above the columns, and below which the band
/// still holds columns of three lines or more. With three columns or more
/// such a line can be narrower than the middle column and cross no gutter.
fn line_over_band(cx: &Cx, sorted: &[usize], edges: &[usize], from: usize, to: usize, bans: &mut Vec<Ban>) -> Option<usize> {
    let segs = cx.segs;
    let cut = vertical_cut(cx, &sorted[from..to], bans, 2)?;
    let &e = edges.iter().find(|&&e| e > from && e < to)?;
    let (piece, rest) = (&sorted[from..e], &sorted[e..to]);
    let med = median(sorted[from..to].iter().map(|&i| segs[i].size).collect()).max(1.0);
    let mut lines: Vec<usize> = piece.iter().map(|&i| segs[i].line).collect();
    lines.sort_unstable();
    lines.dedup();
    if lines.len() > 2 || lines.len() != piece.len() {
        return None;
    }
    let (bx0, bx1) = sorted[from..to].iter().fold((f32::MAX, f32::MIN), |(a, b), &i| (a.min(segs[i].x0), b.max(segs[i].x1)));
    let low = piece.iter().fold(f32::MAX, |m, &i| m.min(segs[i].y));
    let high = rest.iter().fold(f32::MIN, |m, &i| m.max(segs[i].y));
    let ok = piece.iter().all(|&i| {
        let s = &segs[i];
        let left = s.x1 <= cut;
        if !left && s.x0 < cut {
            return false;
        }
        let edge = rest.iter().filter(|&&j| if left { segs[j].x1 <= cut } else { segs[j].x0 >= cut }).fold(f32::MAX, |m, &j| m.min(segs[j].x0));
        ((s.x0 + s.x1) / 2.0 - (bx0 + bx1) / 2.0).abs() <= 2.0 * s.size.max(med) && s.x0 - edge > med
    });
    if ok && low - high >= 2.0 * med && vertical_cut(cx, rest, bans, 3).is_some() {
        Some(e)
    } else {
        None
    }
}

/// Where a band of columns really starts, when its first lines are blocks
/// set over both columns (author blocks side by side over the gutter): the
/// lowest gap above which every line sits on one side of the cut, none
/// starts at the left edge of the column under it (the blocks are centred,
/// the columns flush left), each side has two lines or more (a heading
/// over each column is one line), each side sits a blank line or more
/// above its column, and below which the band still holds columns of three
/// lines or more.
fn blocks_over_band(cx: &Cx, sorted: &[usize], edges: &[usize], from: usize, to: usize, bans: &mut Vec<Ban>) -> Option<usize> {
    let segs = cx.segs;
    let cut = vertical_cut(cx, &sorted[from..to], bans, 2)?;
    let med = median(sorted[from..to].iter().map(|&i| segs[i].size).collect()).max(1.0);
    let mut found = None;
    for &e in edges.iter().filter(|&&e| e > from && e < to) {
        let (piece, rest) = (&sorted[from..e], &sorted[e..to]);
        let mut lines: Vec<usize> = piece.iter().map(|&i| segs[i].line).collect();
        lines.sort_unstable();
        lines.dedup();
        if lines.len() > 8 || !piece.iter().all(|&i| segs[i].x1 <= cut || segs[i].x0 >= cut) {
            break;
        }
        // on each side the piece is set in from the column under it; it ends
        // here when each side also sits a blank line or more above its column
        let side = |left: bool, i: usize| if left { segs[i].x1 <= cut } else { segs[i].x0 >= cut };
        let set_in = [true, false].iter().all(|&left| {
            let edge = rest.iter().filter(|&&i| side(left, i)).fold(f32::MAX, |m, &i| m.min(segs[i].x0));
            piece.iter().any(|&i| side(left, i)) && piece.iter().all(|&i| !side(left, i) || (segs[i].x0 - edge).abs() > med)
        });
        if !set_in {
            break;
        }
        // an author block is a name over an institute, while a heading over
        // each column is one line: each side needs two lines or more
        let two = [true, false].iter().all(|&left| {
            let mut ls: Vec<usize> = piece.iter().filter(|&&i| side(left, i)).map(|&i| segs[i].line).collect();
            ls.sort_unstable();
            ls.dedup();
            ls.len() >= 2
        });
        if !two {
            continue;
        }
        let apart = [true, false].iter().all(|&left| {
            let low = piece.iter().filter(|&&i| side(left, i)).fold(f32::MAX, |m, &i| m.min(segs[i].y));
            let high = rest.iter().filter(|&&i| side(left, i)).fold(f32::MIN, |m, &i| m.max(segs[i].y));
            low - high >= 2.0 * med
        });
        if apart && vertical_cut(cx, rest, bans, 3).is_some() {
            found = Some(e);
        }
    }
    found
}

/// Whether the side of `band` with fewer lines at `cut` (the right one on a
/// tie) is part of a list of entries rather than a block of columns. It is
/// when the region has two or more blocks like it on that side: at most
/// `most` lines, apart from the rest of the side by more than 2.5 em, and
/// lined up with the band's block (dates at one tab stop or set flush right,
/// one under each entry). On the left side only the edge toward the gutter
/// counts, since all text there starts at the margin. With `most` 3 only
/// short values count, since two columns of three lines of text under each
/// heading are columns. With `most` 2 it also is when the text beside it
/// starts higher (a heading over the entry), while a letterhead or the end
/// of a column starts level with the text beside it. Earlier cuts may have
/// moved the other entries out of the region, so blocks elsewhere on the
/// page (`page`, top to bottom) count too when a line across the gutter
/// sits right under them, as an entry's bullets do. Linear in the page
/// after a sort.
fn part_of_entries(segs: &[Seg], region: &[usize], page: &[usize], band: &[usize], cut: f32, most: usize) -> bool {
    let med = median(band.iter().map(|&i| segs[i].size).collect()).max(1.0);
    let left = |i: usize| segs[i].x1 <= cut;
    let right = |i: usize| segs[i].x0 >= cut;
    let count = |on: &dyn Fn(usize) -> bool| {
        let mut v: Vec<usize> = band.iter().filter(|&&i| on(i)).map(|&i| segs[i].line).collect();
        v.sort_unstable();
        v.dedup();
        v.len()
    };
    let (nl, nr) = (count(&left), count(&right));
    let on: &dyn Fn(usize) -> bool = if nr <= nl { &right } else { &left };
    let span = |it: &mut dyn Iterator<Item = usize>| it.fold((f32::MAX, f32::MIN), |(a, b), i| (a.min(segs[i].x0), b.max(segs[i].x1)));
    let (bx0, bx1) = span(&mut band.iter().copied().filter(|&i| on(i)));
    let short = |i: usize| segs[i].x1 - segs[i].x0 < 12.0 * med;
    if most >= 3 && (nl.min(nr) > most || !band.iter().all(|&i| !on(i) || short(i))) {
        return false;
    }
    let top = band.iter().filter(|&&i| on(i)).fold(f32::MIN, |m, &i| m.max(segs[i].y));
    let off: &dyn Fn(usize) -> bool = if nr <= nl { &left } else { &right };
    if most < 3 {
        let above = |i: usize| off(i) && segs[i].y > top + 0.5 * med && segs[i].y - top <= 2.5 * segs[i].size.max(med);
        // the lowest text beside the block that starts higher
        if let Some(h) = region.iter().copied().filter(|&i| above(i)).min_by(|&a, &b| segs[a].y.total_cmp(&segs[b].y)) {
            if !letterhead(segs, region, page, band, h, &on, &off, top, med, cut) {
                return true;
            }
        }
    }
    let like = |block: &[usize], lines: &mut Vec<usize>| {
        lines.clear();
        lines.extend(block.iter().map(|&i| segs[i].line));
        lines.sort_unstable();
        lines.dedup();
        let (x0, x1) = span(&mut block.iter().copied());
        lines.len() <= most && (most < 3 || block.iter().all(|&i| short(i))) && (if nr <= nl { (x0 - bx0).abs() <= med || (x1 - bx1).abs() <= 0.3 * med } else { (x1 - bx1).abs() <= med })
    };
    if count_like(segs, region, &on, None, &like) >= 2 {
        return true;
    }
    // Over the whole page a block counts only when a line across the gutter
    // sits right under it (the bullets of an entry). Cards in two columns
    // repeat too, but have nothing across the gutter.
    let across: Vec<usize> = page.iter().copied().filter(|&i| segs[i].x0 < cut && segs[i].x1 > cut).collect();
    count_like(segs, page, &on, Some(&across), &like) >= 2
}

/// Whether a small block of two lines (`on`) beside text that starts higher
/// (`h`, on the side `off`) is a block of a letterhead (a company name over
/// its address, with a block of two lines beside the address) rather than
/// an entry under a heading. It is not when a line across the gutter sits
/// right under the block with nothing of the other side below it in the
/// band (the bullets of an entry), when its own side has text right above
/// it anywhere on the page (a column of values), when the text above is set apart from the lines
/// under it by more than their spacing (a heading), or when it does not
/// start at the left edge of the line under it (a value, not a name over
/// its address).
#[allow(clippy::too_many_arguments)]
fn letterhead(segs: &[Seg], region: &[usize], page: &[usize], band: &[usize], h: usize, on: &dyn Fn(usize) -> bool, off: &dyn Fn(usize) -> bool, top: f32, med: f32, cut: f32) -> bool {
    let near = |i: usize, y: f32| y - segs[i].y <= 2.5 * segs[i].size.max(med);
    let bottom = band.iter().filter(|&&i| on(i)).fold(f32::MAX, |m, &i| m.min(segs[i].y));
    let off_below = band.iter().any(|&i| off(i) && segs[i].y < bottom - 0.5 * med);
    let across = region.iter().any(|&i| segs[i].x0 < cut && segs[i].x1 > cut && segs[i].y < bottom - 0.5 * med && near(i, bottom));
    if across && !off_below {
        return false;
    }
    // text right above the block that stays clear of the other side's text
    // (a wider line of the same column may reach across the cut)
    let band_top = band.iter().fold(f32::MIN, |m, &i| m.max(segs[i].y));
    let (ox0, ox1) = band.iter().filter(|&&i| off(i)).fold((f32::MAX, f32::MIN), |(a, b), &i| (a.min(segs[i].x0), b.max(segs[i].x1)));
    let right = band.iter().any(|&i| on(i) && segs[i].x0 >= cut);
    let own = |i: usize| if right { segs[i].x0 > ox1 } else { segs[i].x1 < ox0 };
    if page.iter().any(|&i| own(i) && segs[i].y > band_top && segs[i].y - top <= 2.5 * segs[i].size.max(med)) {
        return false;
    }
    let hy = segs[h].y;
    let mut ys: Vec<f32> = band.iter().filter(|&&i| off(i) && segs[i].y < hy - 0.5 * med).map(|&i| segs[i].y).collect();
    ys.sort_by(|a, b| b.total_cmp(a));
    ys.dedup_by(|b, a| (*a - *b).abs() <= 0.15 * med);
    let pitch = if ys.len() >= 2 { median(ys.windows(2).map(|w| w[0] - w[1]).collect()) } else { 1.2 * med };
    let Some(next) = region.iter().copied().filter(|&i| off(i) && segs[i].y < hy - 0.5 * med).max_by(|&a, &b| segs[a].y.total_cmp(&segs[b].y)) else {
        return false;
    };
    hy - segs[next].y < 1.25 * pitch && (segs[h].x0 - segs[next].x0).abs() <= med
}

/// Blocks of the side `on` of `region` (top to bottom) for which `like`
/// holds; with `across`, only those that have one of those segments within
/// 2.5 em under them.
fn count_like(segs: &[Seg], region: &[usize], on: &dyn Fn(usize) -> bool, across: Option<&[usize]>, like: &dyn Fn(&[usize], &mut Vec<usize>) -> bool) -> usize {
    let side: Vec<usize> = region.iter().copied().filter(|&i| on(i)).collect();
    let mut found = 0;
    let mut start = 0;
    let mut lines: Vec<usize> = Vec::new();
    let mut a = 0; // first segment of `across` not above the current block's bottom
    for k in 1..=side.len() {
        if k < side.len() {
            let (p, q) = (&segs[side[k - 1]], &segs[side[k]]);
            if p.y - q.y <= 2.5 * p.size.max(q.size) {
                continue;
            }
        }
        let block = &side[start..k];
        start = k;
        if let Some(across) = across {
            let low = &segs[block[block.len() - 1]];
            while a < across.len() && segs[across[a]].y >= low.y {
                a += 1;
            }
            if a >= across.len() || low.y - segs[across[a]].y > 2.5 * low.size.max(segs[across[a]].size) {
                continue;
            }
        }
        if like(block, &mut lines) {
            found += 1;
            if found >= 2 {
                return found;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(items: &[(&str, f32, f32)], size: f32) -> PageRuns {
        let mut p = PageRuns::default();
        for (t, x, y) in items {
            let start = p.text.len() as u32;
            p.text.push_str(t);
            let w = t.chars().count() as f32 * size * 0.5;
            p.runs.push(Run {
                start,
                end: p.text.len() as u32,
                x0: *x,
                y0: *y,
                x1: *x + w,
                y1: *y,
                size,
                space: size * 0.25,
            });
        }
        p
    }

    /// Runs with their own size: (text, x, y, size). Width is half the size per character.
    fn sized(items: &[(&str, f32, f32, f32)]) -> PageRuns {
        let mut p = PageRuns::default();
        for (t, x, y, size) in items {
            let w = t.chars().count() as f32 * size * 0.5;
            push(&mut p, t, *x, *y, *x + w, *y, *size);
        }
        p
    }

    fn push(p: &mut PageRuns, t: &str, x0: f32, y0: f32, x1: f32, y1: f32, size: f32) {
        let start = p.text.len() as u32;
        p.text.push_str(t);
        p.runs.push(Run { start, end: p.text.len() as u32, x0, y0, x1, y1, size, space: size * 0.25 });
    }

    /// A run drawn at an angle (degrees, counter-clockwise).
    fn turned(p: &mut PageRuns, t: &str, x: f32, y: f32, size: f32, deg: f32) {
        let w = t.chars().count() as f32 * size * 0.5;
        let (s, c) = deg.to_radians().sin_cos();
        push(p, t, x, y, x + w * c, y + w * s, size);
    }

    /// Pages laid out among each other: each page's text with its window.
    fn among(pages: &[PageRuns]) -> Vec<String> {
        let edges: Vec<Edge> = pages.iter().map(|p| crate::repeats::edge(p, 612.0)).collect();
        (0..pages.len())
            .map(|i| {
                let lo = i.saturating_sub(2);
                let hi = (i + 2).min(pages.len() - 1);
                let window: Vec<&Edge> = edges[lo..=hi].iter().collect();
                layout_among(&pages[i], &window, i - lo)
            })
            .collect()
    }

    /// Three columns of short lines that differ from page to page, under a
    /// footer in three pieces on one baseline: page 30 of IRS Publication 17.
    fn three_columns(i: usize) -> PageRuns {
        let tag = (b'a' + i as u8) as char;
        let mut parts = Vec::new();
        for (c, x) in [72.0, 250.0, 430.0].into_iter().enumerate() {
            parts.push((0..30).map(|k| (format!("{tag}{c}x{k} aaaa bbbb cccc"), x, 700.0 - 12.0 * k as f32, 9.0)).collect::<Vec<_>>());
        }
        parts.push(one(&(26 + i).to_string(), 72.0, 40.0, 9.0));
        parts.push(one("Chapter 3 Dependents", 250.0, 40.0, 9.0));
        parts.push(one("Publication 17 (2025)", 430.0, 40.0, 9.0));
        page_of(&parts)
    }

    #[test]
    fn a_footer_in_three_pieces_under_three_columns() {
        let pages: Vec<PageRuns> = (0..5).map(three_columns).collect();
        // alone, the pieces of the footer go with the columns above them
        let alone = layout(&pages[2]);
        let lines: Vec<&str> = alone.lines().collect();
        let at = lines.iter().position(|l| *l == "28").expect("the page number is a line of its own");
        assert!(at < lines.len() - 2, "{alone}");
        // among its neighbours the footer is the last line, and the columns
        // are read as before
        for (i, text) in among(&pages).iter().enumerate() {
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines.last().copied(), Some(format!("{} Chapter 3 Dependents Publication 17 (2025)", 26 + i).as_str()));
            let tag = (b'a' + i as u8) as char;
            let body: Vec<&str> = lines[..lines.len() - 1].to_vec();
            let want: Vec<String> = (0..3).flat_map(|c| (0..30).map(move |k| format!("{tag}{c}x{k} aaaa bbbb cccc"))).collect();
            assert_eq!(body, want);
        }
    }

    #[test]
    fn a_blank_run_on_a_footer_row_moves_with_it() {
        // a footer "1", a run of spaces more than an em away, "Quarterly
        // review", under two columns: the blank run leaves with the row and
        // no line of white space is left between the columns
        let pages: Vec<PageRuns> = (0..5)
            .map(|i| {
                let tag = (b'a' + i as u8) as char;
                page_of(&[
                    column(&format!("{tag}l"), 72.0, 700.0, 20),
                    column(&format!("{tag}r"), 320.0, 700.0, 20),
                    one(&(1 + i).to_string(), 72.0, 40.0, 10.0),
                    one("     ", 200.0, 40.0, 10.0),
                    one("Quarterly review", 450.0, 40.0, 10.0),
                ])
            })
            .collect();
        for (i, text) in among(&pages).iter().enumerate() {
            let lines: Vec<&str> = text.lines().collect();
            assert!(lines.iter().all(|l| !l.trim().is_empty()), "page {i}: {text}");
            assert!(lines.last().is_some_and(|l| l.starts_with(&(1 + i).to_string()) && l.ends_with("Quarterly review")), "page {i}: {text}");
        }
    }

    #[test]
    fn a_narrow_space_run_inside_a_header_or_footer_stays() {
        // every word its own run and every space its own run, narrower than
        // the gap the layout puts a space in (a tight line): the spaces are
        // part of the piece and stay, or the words would be glued
        let words = |ws: &[&str], x: f32, y: f32| -> Vec<(String, f32, f32, f32)> {
            let mut out = Vec::new();
            let mut x = x;
            for (k, w) in ws.iter().enumerate() {
                out.push((w.to_string(), x, y, 9.0));
                x += 4.5 * w.chars().count() as f32;
                if k + 1 < ws.len() {
                    out.push((" ".to_string(), x, y, 2.0));
                    x += 1.0;
                }
            }
            out
        };
        let pages: Vec<PageRuns> = (0..6)
            .map(|i| {
                let tag = (b'a' + i as u8) as char;
                page_of(&[
                    words(&["The", "Annual", "Report"], 72.0, 750.0),
                    words(&["Quarterly", "review"], 420.0, 750.0),
                    column(&format!("{tag}l"), 72.0, 720.0, 40),
                    column(&format!("{tag}r"), 320.0, 720.0, 40),
                    words(&["Page", "ten"], 72.0, 40.0),
                    words(&["The", "Annual", "Report"], 420.0, 40.0),
                ])
            })
            .collect();
        for (i, text) in among(&pages).iter().enumerate() {
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines[..2], ["The Annual Report", "Quarterly review"], "page {i}: {text}");
            assert_eq!(lines.last().copied(), Some("Page ten The Annual Report"), "page {i}: {text}");
        }
    }

    #[test]
    fn a_footer_of_two_rows_is_read_row_by_row() {
        // "Acme Corporation ... Page N" over "Confidential ... Quarterly
        // review", under two columns: one line per printed row
        let pages: Vec<PageRuns> = (0..6)
            .map(|i| {
                let tag = (b'a' + i as u8) as char;
                page_of(&[
                    column(&format!("{tag}l"), 72.0, 700.0, 40),
                    column(&format!("{tag}r"), 320.0, 700.0, 40),
                    one("Acme Corporation", 72.0, 52.0, 9.0),
                    one(&format!("Page {}", i + 1), 480.0, 52.0, 9.0),
                    one("Confidential", 72.0, 40.0, 9.0),
                    one("Quarterly review", 480.0, 40.0, 9.0),
                ])
            })
            .collect();
        for (i, text) in among(&pages).iter().enumerate() {
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines[lines.len() - 2..], [format!("Acme Corporation Page {}", i + 1).as_str(), "Confidential Quarterly review"], "page {i}");
            assert_eq!(lines.len(), 82, "page {i}");
        }
    }

    #[test]
    fn a_footer_of_blocks_whose_baselines_dont_line_up_is_read_block_by_block() {
        // "Acme Corporation" over "12 High Street, London" at the left and
        // "Page N" at the right, set between their baselines: the address
        // block stays together
        let pages: Vec<PageRuns> = (0..6)
            .map(|i| {
                let tag = (b'a' + i as u8) as char;
                page_of(&[
                    column(&format!("{tag}l"), 72.0, 720.0, 40),
                    column(&format!("{tag}r"), 320.0, 720.0, 40),
                    one("Acme Corporation", 72.0, 48.0, 9.0),
                    one("12 High Street, London", 72.0, 36.0, 9.0),
                    one(&format!("Page {}", i + 1), 480.0, 42.0, 9.0),
                ])
            })
            .collect();
        for (i, text) in among(&pages).iter().enumerate() {
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines[lines.len() - 3..], ["Acme Corporation", "12 High Street, London", format!("Page {}", i + 1).as_str()], "page {i}");
            assert_eq!(lines.len(), 83, "page {i}");
        }
    }

    #[test]
    fn a_page_whose_furniture_is_all_its_text() {
        let pages: Vec<PageRuns> = (0..5).map(|_| page_of(&[one("Intentionally left blank", 200.0, 400.0, 10.0), one("Annual report", 200.0, 380.0, 10.0)])).collect();
        for text in among(&pages) {
            assert_eq!(text, layout(&pages[0]));
        }
    }

    #[test]
    fn a_turned_margin_line_stays_last() {
        let pages: Vec<PageRuns> = (0..5)
            .map(|i| {
                let mut p = three_columns(i);
                turned(&mut p, "Draft for comment", 30.0, 300.0, 9.0, 90.0);
                p
            })
            .collect();
        for (i, text) in among(&pages).iter().enumerate() {
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines[lines.len() - 1], "Draft for comment");
            assert_eq!(lines[lines.len() - 2], format!("{} Chapter 3 Dependents Publication 17 (2025)", 26 + i));
        }
    }

    #[test]
    fn no_furniture_is_the_page_alone() {
        let pages: Vec<PageRuns> = (0..5).map(|i| page_of(&[column(&format!("p{}l", (b'a' + i as u8) as char), 72.0, 700.0, 20)])).collect();
        for (i, text) in among(&pages).iter().enumerate() {
            assert_eq!(text, &layout(&pages[i]));
        }
    }

    /// `n` lines of 10pt body text, 12pt apart: "{tag}1 aaaa aaaa ...", 200pt wide.
    fn column(tag: &str, x: f32, top: f32, n: usize) -> Vec<(String, f32, f32, f32)> {
        (0..n).map(|i| (format!("{tag}{} aaaa bbbb cccc dddd eeee ffff gggg hhhh", i + 1), x, top - 12.0 * i as f32, 10.0)).collect()
    }

    fn page_of(parts: &[Vec<(String, f32, f32, f32)>]) -> PageRuns {
        let all: Vec<(&str, f32, f32, f32)> = parts.iter().flatten().map(|(t, x, y, s)| (t.as_str(), *x, *y, *s)).collect();
        sized(&all)
    }

    fn one(t: &str, x: f32, y: f32, size: f32) -> Vec<(String, f32, f32, f32)> {
        vec![(t.to_string(), x, y, size)]
    }

    /// The text of the lines a `column` call makes.
    fn col_text(tag: &str, n: usize) -> String {
        (0..n).map(|i| format!("{tag}{} aaaa bbbb cccc dddd eeee ffff gggg hhhh", i + 1)).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn shuffled_lines_sorted() {
        let p = page(&[("third line", 72.0, 660.0), ("first line", 72.0, 700.0), ("second line", 72.0, 680.0)], 10.0);
        assert_eq!(layout(&p), "first line\nsecond line\nthird line");
    }

    #[test]
    fn word_gaps_become_spaces() {
        // "hello" ends at 72 + 25 = 97, "world" starts 3pt later
        let p = page(&[("hello", 72.0, 700.0), ("world", 100.0, 700.0)], 10.0);
        assert_eq!(layout(&p), "hello world");
        let p = page(&[("hel", 72.0, 700.0), ("lo", 87.2, 700.0)], 10.0);
        assert_eq!(layout(&p), "hello");
    }

    #[test]
    fn two_columns_read_in_order() {
        let mut items = Vec::new();
        let left = ["aaaa aaaa aaaa aaaa 1", "aaaa aaaa aaaa aaaa 2", "aaaa aaaa aaaa aaaa 3"];
        let right = ["bbbb bbbb bbbb bbbb 1", "bbbb bbbb bbbb bbbb 2", "bbbb bbbb bbbb bbbb 3"];
        for i in 0..3 {
            items.push((left[i], 50.0, 700.0 - 12.0 * i as f32));
            items.push((right[i], 320.0, 700.0 - 12.0 * i as f32));
        }
        let p = page(&items, 10.0);
        assert_eq!(layout(&p), [left.join("\n"), right.join("\n")].join("\n"));
    }

    #[test]
    fn table_rows_stay_together() {
        let mut items = Vec::new();
        for r in 0..5 {
            let y = 700.0 - 18.0 * r as f32;
            items.push(("North", 50.0, y));
            items.push(("Widget", 110.0, y));
            items.push(("1234", 180.0, y));
            items.push(("56.78", 230.0, y));
        }
        let p = page(&items, 10.0);
        let text = layout(&p);
        assert_eq!(text.lines().next().unwrap(), "North Widget 1234 56.78");
        assert_eq!(text.lines().count(), 5);
    }

    /// Geometry of the reported CV page: a heading, entries with a right-aligned
    /// date on their first line only, on a short page. Used to fail.
    #[test]
    fn right_aligned_dates_stay_on_their_rows() {
        let p = sized(&[
            ("Studies", 51.0, 730.0, 12.0),
            ("Northfield Institute", 51.0, 714.0, 11.0),
            ("Feb 2021 - Present", 471.0, 714.0, 10.0),
            ("Pure Mathematics", 51.0, 697.2, 11.0),
            ("- Focus: Algebra, Geometry, Number Theory, Analysis, Logic, Probability", 50.2, 678.7, 11.0),
            ("- Grade: A", 50.2, 663.0, 11.0),
            ("Eastbrook Academy", 51.0, 644.6, 11.0),
            ("Sep 2015 - Jun 2019", 466.0, 644.6, 10.0),
            ("History of Architecture", 51.0, 627.8, 11.0),
            ("- Grade: B", 50.2, 609.3, 11.0),
            ("- Exchange term: Lisbon", 50.2, 593.6, 11.0),
            ("- Award: Thesis of the year", 50.2, 577.9, 11.0),
            ("Summer Programme run by Four Partner Schools", 51.0, 559.5, 11.0),
            ("Apr 2018 - Oct 2018", 466.0, 559.5, 10.0),
            ("Field Statistics", 51.0, 542.7, 11.0),
            ("- Final project: passed", 50.2, 524.2, 11.0),
        ]);
        assert_eq!(
            layout(&p),
            "Studies\n\
             Northfield Institute Feb 2021 - Present\n\
             Pure Mathematics\n\
             - Focus: Algebra, Geometry, Number Theory, Analysis, Logic, Probability\n\
             - Grade: A\n\
             Eastbrook Academy Sep 2015 - Jun 2019\n\
             History of Architecture\n\
             - Grade: B\n\
             - Exchange term: Lisbon\n\
             - Award: Thesis of the year\n\
             Summer Programme run by Four Partner Schools Apr 2018 - Oct 2018\n\
             Field Statistics\n\
             - Final project: passed"
        );
    }

    /// One-line entries, a date range on every line, set flush right. Used to fail.
    #[test]
    fn flush_right_values_stay_on_their_rows() {
        let mut p = sized(&[("Awards", 51.0, 730.0, 12.0)]);
        let rows = [("Best paper at the systems workshop", "Jan 2024 - Mar 2024", 95.0), ("Honour list", "Aug 2022 - May 2023", 88.0), ("Hackathon finalist, national round", "Feb 2021 - Dec 2021", 91.0), ("Scholarship", "Sep 2019 - Jun 2020", 97.0)];
        for (i, (label, date, width)) in rows.iter().enumerate() {
            let y = 712.0 - 14.0 * i as f32;
            push(&mut p, label, 51.0, y, 51.0 + label.len() as f32 * 5.0, y, 10.0);
            push(&mut p, date, 561.0 - width, y, 561.0, y, 10.0);
        }
        assert_eq!(
            layout(&p),
            "Awards\n\
             Best paper at the systems workshop Jan 2024 - Mar 2024\n\
             Honour list Aug 2022 - May 2023\n\
             Hackathon finalist, national round Feb 2021 - Dec 2021\n\
             Scholarship Sep 2019 - Jun 2020"
        );
    }

    /// The same with the dates on the left. Used to fail (all dates came first).
    #[test]
    fn dates_on_the_left_stay_on_their_rows() {
        let p = sized(&[
            ("Feb 2021 - Present", 51.0, 714.0, 10.0),
            ("Northfield Institute", 200.0, 714.0, 10.0),
            ("detail line 1 of this entry goes here", 200.0, 701.0, 10.0),
            ("detail line 2 of this entry goes here", 200.0, 688.0, 10.0),
            ("Sep 2015 - Jun 2019", 51.0, 669.0, 10.0),
            ("Eastbrook Academy", 200.0, 669.0, 10.0),
            ("detail line 1 of this entry goes here", 200.0, 656.0, 10.0),
            ("detail line 2 of this entry goes here", 200.0, 643.0, 10.0),
            ("detail line 3 of this entry goes here", 200.0, 630.0, 10.0),
            ("Apr 2018 - Oct 2018", 51.0, 611.0, 10.0),
            ("Summer Programme", 200.0, 611.0, 10.0),
            ("detail line 1 of this entry goes here", 200.0, 598.0, 10.0),
        ]);
        assert_eq!(
            layout(&p),
            "Feb 2021 - Present Northfield Institute\n\
             detail line 1 of this entry goes here\n\
             detail line 2 of this entry goes here\n\
             Sep 2015 - Jun 2019 Eastbrook Academy\n\
             detail line 1 of this entry goes here\n\
             detail line 2 of this entry goes here\n\
             detail line 3 of this entry goes here\n\
             Apr 2018 - Oct 2018 Summer Programme\n\
             detail line 1 of this entry goes here"
        );
    }

    /// Dated entries (`n` of them), then a two-column skills block of `rows`
    /// rows, as on a CV page. Dates are right-aligned at x 561.
    fn entries_and_skills(summary: bool, n: usize, rows: usize) -> (PageRuns, String) {
        let names = ["Northfield Institute", "Eastbrook Academy", "Four Partner Schools", "Lakeside Evening College"];
        let dates = ["Feb 2021 - Present", "Sep 2015 - Jun 2019", "Apr 2018 - Oct 2018", "Jan 2012 - Dec 2014"];
        let summary_line = "Summary: engineer with ten years of experience across infrastructure, data platforms and developer tools.";
        let mut p = PageRuns::default();
        let mut want: Vec<String> = Vec::new();
        let add = |p: &mut PageRuns, t: &str, x: f32, y: f32, size: f32| push(p, t, x, y, x + t.len() as f32 * size * 0.5, y, size);
        if summary {
            add(&mut p, summary_line, 51.0, 760.0, 10.0);
            want.push(summary_line.into());
        }
        add(&mut p, "Studies", 51.0, 730.0, 12.0);
        want.push("Studies".into());
        let mut y = 712.0;
        for i in 0..n {
            add(&mut p, names[i], 51.0, y, 10.0);
            add(&mut p, dates[i], 561.0 - dates[i].len() as f32 * 5.0, y, 10.0);
            add(&mut p, "- Grade: A in every course", 51.0, y - 13.0, 10.0);
            add(&mut p, "- Focus: number theory", 51.0, y - 26.0, 10.0);
            want.push(format!("{} {}", names[i], dates[i]));
            want.push("- Grade: A in every course".into());
            want.push("- Focus: number theory".into());
            y -= 45.0;
        }
        let top = y - 17.0;
        add(&mut p, "Skills", 51.0, top, 12.0);
        want.push("Skills".into());
        for i in 0..rows {
            add(&mut p, &format!("- left skill number {} with detail", i + 1), 51.0, top - 18.0 - 13.0 * i as f32, 10.0);
            add(&mut p, &format!("- right skill number {} with detail", i + 1), 310.0, top - 18.0 - 13.0 * i as f32, 10.0);
        }
        want.extend((0..rows).map(|i| format!("- left skill number {} with detail", i + 1)));
        want.extend((0..rows).map(|i| format!("- right skill number {} with detail", i + 1)));
        (p, want.join("\n"))
    }

    /// Dates beside their entries stay on their rows when the same page also
    /// has a two-column block, and the block still reads column by column.
    #[test]
    fn dated_entries_beside_a_two_column_block() {
        for (summary, n, rows) in [(true, 3, 5), (false, 3, 5), (false, 4, 3)] {
            let (p, want) = entries_and_skills(summary, n, rows);
            assert_eq!(layout(&p), want, "summary {summary}, {n} entries, {rows} skill rows");
        }
    }

    /// "{tag}{n} aaaa bbbb ..." cut to `chars` characters.
    fn words(tag: &str, n: usize, chars: usize) -> String {
        let fill = "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn";
        let head = format!("{tag}{n} ");
        format!("{head}{}", &fill[..chars.saturating_sub(head.len()).min(fill.len())])
    }

    /// A right-aligned run ending at `right`, 10pt.
    fn flush(p: &mut PageRuns, t: &str, right: f32, y: f32) {
        push(p, t, right - t.len() as f32 * 5.0, y, right, y, 10.0);
    }

    /// A left-aligned block beside a right-aligned block of long lines on the
    /// same baselines (a letterhead) reads block by block.
    #[test]
    fn letterhead_blocks_read_one_after_the_other() {
        let left = ["Acme Corporation Limited", "12 Example Street, Suite 400", "Springfield, IL 62701", "United States of America"];
        let right = ["Invoice number: INV-2024-0042", "Invoice date: 12 March 2024", "Due date: 11 April 2024", "Customer reference: 88213"];
        let mut p = PageRuns::default();
        for i in 0..4 {
            let y = 740.0 - 12.0 * i as f32;
            push(&mut p, left[i], 60.0, y, 60.0 + left[i].len() as f32 * 5.0, y, 10.0);
            flush(&mut p, right[i], 552.0, y);
        }
        let body: Vec<String> = (1..=3).map(|i| format!("Body{i} Dear customer, please find below the summary of the services delivered in the last period.")).collect();
        for (i, b) in body.iter().enumerate() {
            let y = 660.0 - 12.0 * i as f32;
            push(&mut p, b, 60.0, y, 60.0 + b.len() as f32 * 5.0, y, 10.0);
        }
        assert_eq!(layout(&p), format!("{}\n{}\n{}", left.join("\n"), right.join("\n"), body.join("\n")));
    }

    /// A ragged-right column beside a right-aligned, ragged-left column (how
    /// unjustified right-to-left text is set) reads column by column.
    #[test]
    fn right_aligned_column_beside_left_aligned_column() {
        let lw = [44, 40, 46, 38, 45, 42, 46, 30, 44, 41];
        let rw = [40, 44, 36, 45, 41, 46, 39, 28, 43, 37];
        let title = "SERVICE AGREEMENT between the first party and the second party, as set out in the clauses below";
        for with_title in [false, true] {
            let mut p = PageRuns::default();
            if with_title {
                push(&mut p, title, 60.0, 760.0, 60.0 + title.len() as f32 * 5.0, 760.0, 10.0);
            }
            for i in 0..10 {
                let y = 700.0 - 12.0 * i as f32;
                let en = words("EN", i + 1, lw[i]);
                push(&mut p, &en, 60.0, y, 60.0 + en.len() as f32 * 5.0, y, 10.0);
                flush(&mut p, &words("AR", i + 1, rw[i]), 552.0, y);
            }
            let en: Vec<String> = (0..10).map(|i| words("EN", i + 1, lw[i])).collect();
            let ar: Vec<String> = (0..10).map(|i| words("AR", i + 1, rw[i])).collect();
            let body = format!("{}\n{}", en.join("\n"), ar.join("\n"));
            assert_eq!(layout(&p), if with_title { format!("{title}\n{body}") } else { body });
        }
    }

    /// One-line notes beside a paragraph, a little off its baselines, come
    /// after the paragraph instead of inside its lines.
    #[test]
    fn notes_off_the_baselines_follow_the_paragraph() {
        let body: Vec<String> = (0..20).map(|i| words("B", i + 1, 60)).collect();
        let notes: Vec<String> = (1..=4).map(|i| format!("Note {i} about the nearby text")).collect();
        let mut p = PageRuns::default();
        for (i, b) in body.iter().enumerate() {
            let y = 700.0 - 12.0 * i as f32;
            push(&mut p, b, 60.0, y, 60.0 + b.len() as f32 * 5.0, y, 10.0);
        }
        for (i, n) in notes.iter().enumerate() {
            let y = 697.0 - 48.0 * i as f32;
            push(&mut p, n, 400.0, y, 400.0 + n.len() as f32 * 5.0, y, 10.0);
        }
        assert_eq!(layout(&p), format!("{}\n{}", body.join("\n"), notes.join("\n")));
    }

    /// Entries with a date over a place on the right, both left-aligned at a
    /// tab stop, keep each on its row.
    #[test]
    fn date_over_place_stays_on_its_rows() {
        let entries = [("Northfield Institute", "Feb 2021 - Present", "Research Assistant", "Springfield, Ohio"), ("Eastbrook Academy of Arts", "Sep 2015 - Jun 2019", "Teaching Fellow", "Lakeside, Vermont"), ("Four Partner Schools", "Apr 2018 - Oct 2018", "Visiting Tutor", "Remote")];
        let mut items: Vec<(&str, f32, f32, f32)> = vec![("Experience", 51.0, 730.0, 12.0)];
        let mut want = vec!["Experience".to_string()];
        let mut y = 712.0;
        for (name, date, role, place) in entries {
            items.extend([(name, 51.0, y, 10.0), (date, 440.0, y, 10.0), (role, 51.0, y - 13.0, 10.0), (place, 440.0, y - 13.0, 10.0)]);
            items.extend([("- built the thing and shipped it", 51.0, y - 26.0, 10.0), ("- measured the thing afterwards", 51.0, y - 39.0, 10.0)]);
            want.extend([format!("{name} {date}"), format!("{role} {place}"), "- built the thing and shipped it".into(), "- measured the thing afterwards".into()]);
            y -= 58.0;
        }
        assert_eq!(layout(&sized(&items)), want.join("\n"));
    }

    /// Entries with a date over a place on the right, then a two-column skills
    /// block: the dates and places stay on their rows and the block reads
    /// column by column.
    #[test]
    fn date_over_place_beside_a_two_column_block() {
        let entries = [("Northfield Institute", "Research Assistant", "Feb 2021 - Present", "Springfield, Ohio"), ("Eastbrook Academy of Arts", "Teaching Fellow", "Sep 2015 - Jun 2019", "Lakeside, Vermont"), ("Four Partner Schools", "Visiting Tutor", "Apr 2018 - Oct 2018", "Remote")];
        let mut items: Vec<(String, f32, f32, f32)> = vec![("Experience".into(), 51.0, 740.0, 12.0)];
        let mut want = vec!["Experience".to_string()];
        let mut y = 716.0;
        for (name, role, date, place) in entries {
            items.extend([(name.into(), 51.0, y, 10.0), (date.into(), 430.0, y, 10.0), (role.into(), 51.0, y - 13.0, 10.0), (place.into(), 430.0, y - 13.0, 10.0)]);
            items.extend([("- built the thing and shipped it".into(), 51.0, y - 26.0, 10.0), ("- measured the thing afterwards".into(), 51.0, y - 39.0, 10.0)]);
            want.extend([format!("{name} {date}"), format!("{role} {place}"), "- built the thing and shipped it".into(), "- measured the thing afterwards".into()]);
            y -= 62.0;
        }
        items.push(("Skills".into(), 51.0, y, 12.0));
        want.push("Skills".into());
        for i in 0..5 {
            let row = y - 18.0 - 13.0 * i as f32;
            items.push((format!("- left skill number {} with detail", i + 1), 51.0, row, 10.0));
            items.push((format!("- right skill number {} with detail", i + 1), 310.0, row, 10.0));
        }
        want.extend((1..=5).map(|i| format!("- left skill number {i} with detail")));
        want.extend((1..=5).map(|i| format!("- right skill number {i} with detail")));
        assert_eq!(layout(&page_of(&[items])), want.join("\n"));
    }

    /// Two columns on one baseline grid, `n` lines of the left one and the
    /// right lines listed in `right`, plus one extra run.
    fn columns_with_a_lone_line(right: &[usize], extra: (&str, f32, f32)) -> PageRuns {
        let mut p = PageRuns::default();
        for i in 1..=30 {
            let t = words("L", i, 46);
            let y = 700.0 - 12.0 * (i - 1) as f32;
            push(&mut p, &t, 50.0, y, 50.0 + t.len() as f32 * 5.0, y, 10.0);
        }
        for &i in right {
            let t = words("R", i, 46);
            let y = 700.0 - 12.0 * (i - 1) as f32;
            push(&mut p, &t, 320.0, y, 320.0 + t.len() as f32 * 5.0, y, 10.0);
        }
        let (t, y, size) = extra;
        push(&mut p, t, 320.0, y, 320.0 + t.len() as f32 * size * 0.5, y, size);
        p
    }

    fn word_lines(tag: &str, range: impl Iterator<Item = usize>) -> String {
        range.map(|i| words(tag, i, 46)).collect::<Vec<_>>().join("\n")
    }

    /// A one-line figure caption in the right column, with space above and
    /// below it, stays in that column.
    #[test]
    fn one_line_caption_in_a_column_keeps_columns() {
        let right: Vec<usize> = (1..=10).chain(24..=30).collect();
        let caption = "Figure 2: throughput by batch size";
        let p = columns_with_a_lone_line(&right, (caption, 700.0 - 12.0 * 19.0, 10.0));
        assert_eq!(layout(&p), format!("{}\n{}\n{caption}\n{}", word_lines("L", 1..=30), word_lines("R", 1..=10), word_lines("R", 24..=30)));
    }

    /// The same columns with one more line of the right column moved to
    /// `x0..x1`.
    fn columns_with_a_set_in_line(right: &[usize], t: &str, x0: f32, line: usize) -> PageRuns {
        let mut p = columns_with_a_lone_line(right, ("", 320.0, 0.0));
        p.runs.pop();
        let y = 700.0 - 12.0 * (line - 1) as f32;
        push(&mut p, t, x0, y, x0 + t.len() as f32 * 5.0, y, 10.0);
        p
    }

    /// A one-line caption centred in the right column, on a baseline of the
    /// left column, stays in its column and both columns stay whole.
    #[test]
    fn centred_caption_in_a_column_keeps_columns() {
        let right: Vec<usize> = (1..=10).chain(24..=30).collect();
        let caption = "Figure 2: throughput by batch";
        let p = columns_with_a_set_in_line(&right, caption, 360.0, 20);
        assert_eq!(layout(&p), format!("{}\n{}\n{caption}\n{}", word_lines("L", 1..=30), word_lines("R", 1..=10), word_lines("R", 24..=30)));
    }

    /// A short line set flush right in the right column (an author line under
    /// a quote), on a baseline of the left column, stays in its column.
    #[test]
    fn right_aligned_line_in_a_column_keeps_columns() {
        let right: Vec<usize> = (1..=14).chain(20..=30).collect();
        let author = "Author Name, 2024";
        let p = columns_with_a_set_in_line(&right, author, 550.0 - author.len() as f32 * 5.0, 17);
        assert_eq!(layout(&p), format!("{}\n{}\n{author}\n{}", word_lines("L", 1..=30), word_lines("R", 1..=14), word_lines("R", 20..=30)));
    }

    /// A one-line footnote at the foot of the right column comes after that
    /// column.
    #[test]
    fn one_line_footnote_under_a_column_keeps_columns() {
        let right: Vec<usize> = (1..=24).collect();
        let note = "1 Corresponding author, see the appendix";
        let p = columns_with_a_lone_line(&right, (note, 700.0 - 12.0 * 29.0, 8.0));
        assert_eq!(layout(&p), format!("{}\n{}\n{note}", word_lines("L", 1..=30), word_lines("R", 1..=24)));
    }

    /// Dates set a little above the baseline of a larger entry name (centred
    /// on it) stay on their rows.
    #[test]
    fn date_centred_on_a_larger_name_stays_on_its_row() {
        let names = ["Northfield Institute", "Eastbrook Academy", "Four Partner Schools"];
        let dates = ["Feb 2021 - Present", "Sep 2015 - Jun 2019", "Apr 2018 - Oct 2018"];
        for (off, name_size) in [(0.0, 16.0), (1.0, 16.0), (2.0, 16.0), (2.8, 20.0)] {
            let mut items: Vec<(&str, f32, f32, f32)> = vec![("Experience", 51.0, 740.0, 12.0)];
            let mut want = vec!["Experience".to_string()];
            for i in 0..3 {
                let y = 712.0 - 60.0 * i as f32;
                items.extend([(names[i], 51.0, y, name_size), (dates[i], 440.0, y + off, 10.0)]);
                items.extend([("- built the thing and shipped it to users", 51.0, y - 16.0, 10.0), ("- measured the thing afterwards", 51.0, y - 29.0, 10.0)]);
                want.extend([format!("{} {}", names[i], dates[i]), "- built the thing and shipped it to users".into(), "- measured the thing afterwards".into()]);
            }
            assert_eq!(layout(&sized(&items)), want.join("\n"), "dates {off}pt above {name_size}pt names");
        }
    }

    /// Two columns of two-line cards (a name over a contact line) on one
    /// baseline grid read column by column, not card beside card.
    #[test]
    fn two_columns_of_two_line_cards() {
        let left = ["Alice Johnson, Sales Director", "Carol Nguyen, Finance Manager", "Erin Walsh, Support Team Lead", "Grace Okafor, Product Designer"];
        let right = ["Bob Smith, Engineering Lead", "Dan Petrov, Operations Analyst", "Frank Miller, Legal Counsel", "Hiro Tanaka, Data Scientist"];
        let mut items: Vec<(String, f32, f32, f32)> = Vec::new();
        let (mut lw, mut rw) = (Vec::new(), Vec::new());
        for i in 0..4 {
            let y = 700.0 - 40.0 * i as f32;
            let (lc, rc) = (format!("left{}@example.com, room {}", i + 1, 100 + i), format!("right{}@example.com, room {}", i + 1, 200 + i));
            items.extend([(left[i].into(), 60.0, y, 10.0), (lc.clone(), 60.0, y - 12.0, 10.0), (right[i].into(), 320.0, y, 10.0), (rc.clone(), 320.0, y - 12.0, 10.0)]);
            lw.extend([left[i].to_string(), lc]);
            rw.extend([right[i].to_string(), rc]);
        }
        assert_eq!(layout(&page_of(&[items])), format!("{}\n{}", lw.join("\n"), rw.join("\n")));
    }

    /// Two columns of two-line cards where the right column has fewer cards
    /// read column by column, not card beside card.
    #[test]
    fn two_line_cards_with_a_shorter_last_column() {
        let mut items: Vec<(String, f32, f32, f32)> = Vec::new();
        let (mut lw, mut rw) = (Vec::new(), Vec::new());
        for (x, cards, role, room, want) in [(60.0, 6, "Sales Director", 100, &mut lw), (320.0, 4, "Engineering Lead", 200, &mut rw)] {
            let tag = if x < 100.0 { "L" } else { "R" };
            for i in 0..cards {
                let y = 700.0 - 40.0 * i as f32;
                let (a, b) = (format!("{tag}{} Person Name, {role}", 2 * i + 1), format!("{tag}{} person@example.com, room {room}", 2 * i + 2));
                items.extend([(a.clone(), x, y, 10.0), (b.clone(), x, y - 12.0, 10.0)]);
                want.extend([a, b]);
            }
        }
        assert_eq!(layout(&page_of(&[items])), format!("{}\n{}", lw.join("\n"), rw.join("\n")));
    }

    /// Two columns of one-line items with a blank line between items (10pt
    /// on 13pt) read column by column.
    #[test]
    fn one_line_items_with_blank_lines_between() {
        let item = |tag: &str, i: usize| format!("{tag}{} lorem ipsum dolor sit amet consectetur elit", i + 1);
        let mut items: Vec<(String, f32, f32, f32)> = Vec::new();
        for i in 0..8 {
            let y = 700.0 - 26.0 * i as f32;
            items.extend([(item("L", i), 50.0, y, 10.0), (item("R", i), 320.0, y, 10.0)]);
        }
        let want: Vec<String> = (0..8).map(|i| item("L", i)).chain((0..8).map(|i| item("R", i))).collect();
        assert_eq!(layout(&page_of(&[items])), want.join("\n"));
    }

    const BODY: &str = "full width line of body text that runs across the whole page from the left margin to the right margin of it";

    /// A letterhead: an address block of four lines beside a block of two
    /// lines, with body text under both. The two blocks are read one after
    /// the other.
    #[test]
    fn letterhead_with_two_lines_at_the_right() {
        let address = ["Acme Corporation Limited", "12 Example Street, Suite 400", "Springfield, Ohio 45501", "accounts@example.com"];
        let invoice = ["Invoice number: INV-2024-0042", "Invoice date: 12 March 2024"];
        let mut items: Vec<(String, f32, f32, f32)> = Vec::new();
        items.extend(address.iter().enumerate().map(|(i, a)| (a.to_string(), 60.0, 760.0 - 13.0 * i as f32, 10.0)));
        items.extend(invoice.iter().enumerate().map(|(i, a)| (a.to_string(), 380.0, 760.0 - 13.0 * i as f32, 10.0)));
        let body: Vec<String> = (1..=3).map(|i| format!("B{i} {BODY}")).collect();
        items.extend(body.iter().enumerate().map(|(i, b)| (b.clone(), 60.0, 690.0 - 13.0 * i as f32, 10.0)));
        assert_eq!(layout(&page_of(&[items])), format!("{}\n{}\n{}", address.join("\n"), invoice.join("\n"), body.join("\n")));
    }

    /// A letterhead whose two lines at the right start one or two lines below
    /// the company name, at the name's size or under a larger name: the name
    /// and its address read first, then the two lines.
    #[test]
    fn letterhead_with_two_lines_below_the_name() {
        let address = ["12 Example Street, Suite 400", "Springfield, Ohio 45501", "accounts@example.com", "VAT 123 456 789"];
        let invoice = ["Invoice number: INV-2024-0042", "Invoice date: 12 March 2024"];
        for (start, name_size) in [(1, 10.0), (1, 14.0), (2, 10.0)] {
            let mut items: Vec<(String, f32, f32, f32)> = vec![("Acme Corporation Limited".into(), 60.0, 760.0, name_size)];
            items.extend(address.iter().enumerate().map(|(i, a)| (a.to_string(), 60.0, 747.0 - 13.0 * i as f32, 10.0)));
            items.extend(invoice.iter().enumerate().map(|(i, a)| (a.to_string(), 380.0, 760.0 - 13.0 * (start + i) as f32, 10.0)));
            let body: Vec<String> = (1..=3).map(|i| format!("B{i} {BODY}")).collect();
            items.extend(body.iter().enumerate().map(|(i, b)| (b.clone(), 60.0, 670.0 - 13.0 * i as f32, 10.0)));
            let want = format!("Acme Corporation Limited\n{}\n{}\n{}", address.join("\n"), invoice.join("\n"), body.join("\n"));
            assert_eq!(layout(&page_of(&[items])), want, "start {start}, name size {name_size}");
        }
    }

    /// The first page of a paper: a title, two author blocks side by side over
    /// the gutter of the columns below, then two columns with the abstract at
    /// the top of the left one. Both authors come before the columns.
    #[test]
    fn author_blocks_over_two_columns_come_first() {
        let title = "A Study of Example Things in Sample Places";
        let mut items: Vec<(String, f32, f32, f32)> = vec![(title.into(), 120.0, 730.0, 17.0)];
        for (x, k) in [(120.0, 1), (380.0, 2)] {
            let lines = [(format!("Author Number {k}"), 12.0), (format!("Institute of Things {k}"), 10.0), (format!("author{k}@example.org"), 9.0)];
            for (i, (t, size)) in lines.into_iter().enumerate() {
                items.push((t, x, 705.0 - 13.0 * i as f32, size));
            }
        }
        items.push(("Abstract".into(), 50.0, 630.0, 11.0));
        let line = |tag: &str, i: usize| format!("{tag}{i} lorem ipsum dolor sit amet consectetur elit sed");
        items.extend((1..=30).map(|i| (line("L", i), 50.0, 630.0 - 24.0 - 12.0 * (i - 1) as f32, 10.0)));
        items.extend((1..=32).map(|i| (line("R", i), 320.0, 630.0 - 12.0 * (i - 1) as f32, 10.0)));
        let mut body = vec!["Abstract".to_string()];
        body.extend((1..=30).map(|i| line("L", i)));
        body.extend((1..=32).map(|i| line("R", i)));
        let out = layout(&page_of(&[items]));
        assert!(out.starts_with(title), "title first:\n{out}");
        assert!(out.find("author2@example.org").unwrap() < out.find("Abstract").unwrap(), "authors after the abstract:\n{out}");
        assert!(out.ends_with(&body.join("\n")), "columns out of order:\n{out}");
    }

    /// A one-line heading centred over each of two columns, under a title
    /// across the page: each heading stays at the top of its own column.
    #[test]
    fn column_headings_stay_with_their_columns() {
        let title = "T1 A comparison of the two plans";
        let (left, right) = ("Before the change", "After the change");
        let centred = |t: &str, cx: f32, size: f32| cx - t.chars().count() as f32 * size * 0.25;
        let out = layout(&page_of(&[
            one(title, centred(title, 306.0, 16.0), 760.0, 16.0),
            one(left, centred(left, 170.0, 12.0), 730.0, 12.0),
            one(right, centred(right, 440.0, 12.0), 730.0, 12.0),
            column("L", 50.0, 706.0, 10),
            column("R", 320.0, 706.0, 10),
        ]));
        assert_eq!(out, format!("{title}\n{left}\n{}\n{right}\n{}", col_text("L", 10), col_text("R", 10)));
    }

    /// A short centred byline under a title and over three columns, narrower
    /// than the middle column: it comes before the columns, not after the
    /// first one.
    #[test]
    fn byline_over_three_columns_comes_first() {
        let title = "T1 The quarterly review of everything that happened in the last three months";
        let byline = "By Jane Alexandra Roe";
        let centred = |t: &str, size: f32| 306.0 - t.chars().count() as f32 * size * 0.25;
        let mut parts = vec![one(title, centred(title, 14.0), 765.0, 14.0), one(byline, centred(byline, 10.0), 742.0, 10.0)];
        let mut cols = Vec::new();
        for (tag, x) in [("L", 50.0), ("M", 227.0), ("N", 404.0)] {
            let lines: Vec<String> = (1..=10).map(|i| format!("{tag}{i} aaaa bbbb cccc dddd eeee ffff")).collect();
            parts.push(lines.iter().enumerate().map(|(i, t)| (t.clone(), x, 710.0 - 12.0 * i as f32, 10.0)).collect());
            cols.push(lines.join("\n"));
        }
        let out = layout(&page_of(&parts));
        assert_eq!(out, format!("{title}\n{byline}\n{}", cols.join("\n")));
    }

    /// Lines of `n` characters at size `size` (width half the size a
    /// character), `rows` of them from `top` down at `pitch`.
    fn block(tag: &str, x: f32, top: f32, rows: usize, chars: usize, size: f32, pitch: f32) -> Vec<(String, f32, f32, f32)> {
        (1..=rows).map(|i| (words(tag, i, chars), x, top - pitch * (i - 1) as f32, size)).collect()
    }

    fn texts(lines: &[(String, f32, f32, f32)]) -> String {
        lines.iter().map(|l| l.0.as_str()).collect::<Vec<_>>().join("\n")
    }

    /// A footer at the left edge under the first two of four columns,
    /// crossing the gutter between them: it comes after all four columns,
    /// not after the second.
    #[test]
    fn footer_under_two_of_four_columns_comes_last() {
        let cols: Vec<_> = [("A", 40.0), ("B", 175.0), ("C", 320.0), ("D", 455.0)].into_iter().map(|(tag, x)| block(tag, x, 700.0, 20, 26, 8.0, 10.0)).collect();
        let footer = words("F", 1, 55);
        let mut parts = cols.clone();
        parts.push(one(&footer, 40.0, 480.0, 8.0));
        let want: Vec<String> = cols.iter().map(|c| texts(c)).chain([footer]).collect();
        assert_eq!(layout(&page_of(&parts)), want.join("\n"));
    }

    /// A line centred on three columns of different widths that crosses the
    /// gutter between the second and third, under a title across the page:
    /// it comes before the first column, not after it.
    #[test]
    fn centred_line_over_three_columns_comes_first() {
        let title = words("T", 1, 60);
        let line = words("S", 1, 26);
        let cols = [block("L", 50.0, 700.0, 10, 30, 10.0, 12.0), block("M", 230.0, 700.0, 10, 20, 10.0, 12.0), block("N", 360.0, 700.0, 10, 40, 10.0, 12.0)];
        let mut parts = vec![one(&title, 305.0 - 30.0 * 7.0, 760.0, 14.0), one(&line, 305.0 - 13.0 * 5.0, 730.0, 10.0)];
        parts.extend(cols.iter().cloned());
        let want: Vec<String> = [title, line].into_iter().chain(cols.iter().map(|c| texts(c))).collect();
        assert_eq!(layout(&page_of(&parts)), want.join("\n"));
    }

    /// Two columns over a last row of three pieces set apart under them:
    /// `left` at the left edge, `middle` under the left column, and `right`
    /// ending at `right_end`, `gap` points under the columns.
    fn columns_over_a_row(row: &[(&str, f32)], gap: f32) -> PageRuns {
        let mut parts = vec![column("L", 50.0, 700.0, 10), column("R", 320.0, 700.0, 10)];
        parts.extend(row.iter().map(|&(t, x)| one(t, x, 700.0 - 12.0 * 9.0 - gap, 10.0)));
        page_of(&parts)
    }

    /// The right edge of the columns of [`columns_over_a_row`].
    const ROW_RIGHT: f32 = 320.0 + 42.0 * 5.0;

    /// A footer in three pieces under two columns (a form number at the
    /// left edge, a title under the left column, a page number set flush
    /// right), 3 em under them: one last line.
    #[test]
    fn footer_in_three_pieces_under_two_columns_is_one_last_line() {
        let page = "Page 5 of 12";
        let p = columns_over_a_row(&[("Form 1234", 50.0), ("Chapter 3 Dependents", 150.0), (page, ROW_RIGHT - 5.0 * page.len() as f32)], 30.0);
        assert_eq!(layout(&p), format!("{}\n{}\nForm 1234 Chapter 3 Dependents {page}", col_text("L", 10), col_text("R", 10)));
    }

    /// A last line of each column set apart under it, the right one starting
    /// at its column's left edge: each stays the last line of its column.
    #[test]
    fn last_line_of_the_right_column_set_flush_left_stays() {
        let (l, r) = (words("LX", 1, 42), words("RX", 1, 42));
        let p = columns_over_a_row(&[(&l, 50.0), (&r, 320.0)], 30.0);
        assert_eq!(layout(&p), format!("{}\n{l}\n{}\n{r}", col_text("L", 10), col_text("R", 10)));
    }

    /// A piece at the left edge and a right-aligned piece directly under the
    /// columns (2 em, under 2.5): each stays the last line of its column.
    #[test]
    fn right_aligned_last_line_close_under_the_right_column_stays() {
        let page = "Page 5 of 12";
        let p = columns_over_a_row(&[("Form 1234", 50.0), (page, ROW_RIGHT - 5.0 * page.len() as f32)], 20.0);
        assert_eq!(layout(&p), format!("{}\nForm 1234\n{}\n{page}", col_text("L", 10), col_text("R", 10)));
    }

    /// Columns of 32 characters at 10pt under a row in pieces `gap` points
    /// over them. Returns the page and the columns' text.
    fn row_over_columns(xs: &[(&str, f32)], row: &[(&str, f32)], gap: f32) -> (PageRuns, Vec<String>) {
        let cols: Vec<_> = xs.iter().map(|&(tag, x)| block(tag, x, 700.0, 10, 32, 10.0, 12.0)).collect();
        let mut parts = cols.clone();
        parts.extend(row.iter().map(|&(t, x)| one(t, x, 700.0 + gap, 10.0)));
        (page_of(&parts), cols.iter().map(|c| texts(c)).collect())
    }

    /// A newsletter's dateline, a piece at the left edge and a piece set
    /// flush right, 4 em over three columns: one line before the first
    /// column, not the first line of the first and the last.
    #[test]
    fn dateline_over_three_columns_is_one_first_line() {
        let date = "Spring 2026";
        let (p, cols) = row_over_columns(&[("L", 50.0), ("M", 227.0), ("N", 404.0)], &[("Vol. 12 No. 3", 50.0), (date, 564.0 - 5.0 * date.len() as f32)], 40.0);
        assert_eq!(layout(&p), format!("Vol. 12 No. 3 {date}\n{}", cols.join("\n")));
    }

    /// A heading over each of two columns, each starting at its column's
    /// edge, 4 em over them: each stays with its column.
    #[test]
    fn headings_over_two_columns_at_their_edges_stay() {
        let (l, r) = (words("HL", 1, 32), words("HR", 1, 32));
        let (p, cols) = row_over_columns(&[("L", 50.0), ("R", 320.0)], &[(&l, 50.0), (&r, 320.0)], 40.0);
        assert_eq!(layout(&p), format!("{l}\n{}\n{r}\n{}", cols[0], cols[1]));
    }

    /// A row of two pieces 3 em over two columns, under 3.5 (the running
    /// header of fw9 p. 5): each piece stays with the column under it.
    #[test]
    fn row_in_pieces_three_em_over_the_columns_stays() {
        let page = "Page 5";
        let (p, cols) = row_over_columns(&[("L", 50.0), ("R", 320.0)], &[("Form W-9 (Rev. 3-2024)", 50.0), (page, 480.0 - 5.0 * page.len() as f32)], 30.0);
        assert_eq!(layout(&p), format!("Form W-9 (Rev. 3-2024)\n{}\n{page}\n{}", cols[0], cols[1]));
    }

    /// A run of `t` at `size` centred on `xc`.
    fn centred(t: &str, xc: f32, y: f32, size: f32) -> Vec<(String, f32, f32, f32)> {
        one(t, xc - t.chars().count() as f32 * size * 0.25, y, size)
    }

    /// A run of `t` at `size` ending at `xr`.
    fn ending_at(t: &str, xr: f32, y: f32, size: f32) -> Vec<(String, f32, f32, f32)> {
        one(t, xr - t.chars().count() as f32 * size * 0.5, y, size)
    }

    /// A government form's header: an 18pt form number over 7pt print at the
    /// left, a 13pt title over an 8pt line in the middle, 7pt print over a
    /// 20pt year at the right, a body under it. Each block is read whole,
    /// not across the three.
    #[test]
    fn header_blocks_of_mixed_sizes_are_read_block_by_block() {
        let (fo, ti, tj, om) = (words("FO", 1, 22), words("TI", 1, 30), words("TJ", 1, 55), words("OM", 1, 16));
        let p = page_of(&[
            one("1040", 40.0, 752.0, 18.0),
            one(&fo, 40.0, 740.0, 7.0),
            centred(&ti, 306.0, 756.0, 13.0),
            centred(&tj, 306.0, 742.0, 8.0),
            ending_at(&om, 572.0, 760.0, 7.0),
            ending_at("2026", 572.0, 740.0, 20.0),
            block("B", 40.0, 712.0, 4, 70, 10.0, 12.0),
        ]);
        let body = texts(&block("B", 40.0, 712.0, 4, 70, 10.0, 12.0));
        assert_eq!(layout(&p), format!("1040\n{fo}\n{ti}\n{tj}\n{om}\n2026\n{body}"));
    }

    /// Review-5-1 finding 3: a list of 50 entries, each an 18pt word over a
    /// 7pt line at the left and a 7pt line over a 20pt number at the right,
    /// the right block set a little higher. Every entry is read the same
    /// way (as before the header-block rule, across), not the first ones
    /// block by block and the rest across.
    #[test]
    fn a_list_of_mixed_size_entries_reads_one_way() {
        let mut parts = Vec::new();
        let mut want = Vec::new();
        for k in 0..50 {
            let y = 8900.0 - 44.0 * k as f32;
            let (b, small, tiny, num) = (format!("B{k}"), format!("small{k} aaaa bbbb cccc dddd"), format!("tiny{k} aaaa bb"), format!("{}", 2000 + k));
            parts.extend([one(&b, 40.0, y, 18.0), one(&small, 40.0, y - 12.0, 7.0), ending_at(&tiny, 1200.0, y + 4.0, 7.0), ending_at(&num, 1200.0, y - 14.0, 20.0)]);
            want.push(format!("{b} {tiny}\n{small} {num}"));
        }
        assert_eq!(layout(&page_of(&parts)), want.join("\n"));
    }

    /// Review-5-2 finding 2: the same list with every other entry set apart,
    /// its number starting 100 points in or its large word at 14pt. Each
    /// entry has the shape of the one two entries away, so the whole list
    /// still reads one way, as with no alternation.
    #[test]
    fn a_list_of_alternating_mixed_size_entries_reads_one_way() {
        for alt_size in [false, true] {
            let mut parts = Vec::new();
            let mut want = Vec::new();
            for k in 0..50 {
                let y = 8900.0 - 44.0 * k as f32;
                let (b, small, tiny, num) = (format!("B{k}"), format!("small{k} aaaa bbbb cccc dddd"), format!("tiny{k} aaaa bb"), format!("{}", 2000 + k));
                let odd = k % 2 == 1;
                let big = if alt_size && odd { 14.0 } else { 18.0 };
                let number = if !alt_size && odd { one(&num, 1100.0, y - 14.0, 20.0) } else { ending_at(&num, 1200.0, y - 14.0, 20.0) };
                parts.extend([one(&b, 40.0, y, big), one(&small, 40.0, y - 12.0, 7.0), ending_at(&tiny, 1200.0, y + 4.0, 7.0), number]);
                // a 14pt word sits under the 7pt line over it, so its entry
                // reads that line first
                want.push(if alt_size && odd { format!("{tiny}\n{b}\n{small} {num}") } else { format!("{b} {tiny}\n{small} {num}") });
            }
            assert_eq!(layout(&page_of(&parts)), want.join("\n"), "alt_size {alt_size}");
        }
    }

    /// Two signature blocks on shared baselines with a small footer row right
    /// under them: the sides mix sizes, but every line has a partner on the
    /// other side, so they are rows, not blocks of a header.
    #[test]
    fn signature_blocks_with_a_small_footer_under_them_are_unchanged() {
        let p = page_of(&[
            block("B", 40.0, 712.0, 4, 70, 10.0, 12.0),
            one("By Buyer aaaaa", 40.0, 640.0, 10.0),
            one("Name aaaa", 40.0, 628.0, 10.0),
            one("Form 7 rev 26", 40.0, 618.0, 6.0),
            one("By Seller bbbb", 300.0, 640.0, 10.0),
            one("Name bbbb", 300.0, 628.0, 10.0),
            one("Page 3 of 3 bb", 300.0, 618.0, 6.0),
        ]);
        let body = texts(&block("B", 40.0, 712.0, 4, 70, 10.0, 12.0));
        assert_eq!(layout(&p), format!("{body}\nBy Buyer aaaaa\nName aaaa\nBy Seller bbbb\nName bbbb\nForm 7 rev 26 Page 3 of 3 bb"));
    }

    /// A 14pt title over a column of 8pt labels beside a column of values
    /// set a little lower, one of which wraps: the side of the labels has
    /// more than three lines and is not measured in its own ems, so the
    /// order is the one it had before.
    #[test]
    fn title_over_small_labels_beside_values_is_unchanged() {
        let mut parts = vec![one("Applicant aaaa", 40.0, 712.0, 14.0)];
        let mut y = 690.0;
        for i in 0..4 {
            parts.push(one(&words("Lb", i, 12), 40.0, y, 8.0));
            parts.push(one(&words("Value", i, 30), 200.0, y - 4.0, 10.0));
            if i == 1 {
                y -= 12.0;
                parts.push(one(&words("Wrap", i, 20), 200.0, y - 4.0, 10.0));
            }
            y -= 16.0;
        }
        let want = "Applicant aaaa\nLb0 aaaa bbb\nLb1 aaaa bbb\nValue0 aaaa bbbb cccc dddd eee\nValue1 aaaa bbbb cccc dddd eee\nWrap1 aaaa bbbb cccc\nLb2 aaaa bbb\nValue2 aaaa bbbb cccc dddd eee\nLb3 aaaa bbb\nValue3 aaaa bbbb cccc dddd eee";
        assert_eq!(layout(&page_of(&parts)), want);
    }

    /// A resume: a large name flush left over a tagline, entries with a date
    /// and a place set flush right on their rows, and a sidebar at the right.
    /// The name crosses the gap beside the dates, but it is not taken out
    /// before the columns: cut again without it, the main column would read
    /// its dates as a column of their own.
    #[test]
    fn name_flush_left_over_dated_entries_stays() {
        let (size, pitch, right) = (9.5, 13.5, 360.0);
        let name = words("NM", 1, 21);
        let tagline = words("TG", 1, 28);
        let mut main: Vec<(String, f32, f32, f32)> = vec![(name.clone(), 50.0, 775.0, 24.0), (tagline.clone(), 50.0, 755.0, 11.0)];
        let mut want = vec![name, tagline];
        let flush = |t: String, y: f32| { let x = right - t.chars().count() as f32 * size * 0.5; (t, x, y, size) };
        let mut y = 725.0;
        for (s, entries) in [(0, [(1, 4), (2, 1), (3, 3)].as_slice()), (1, [(4, 2), (5, 1)].as_slice())] {
            let heading = words("M", s, 9);
            main.push((heading.clone(), 50.0, y, 12.0));
            want.push(heading);
            y -= pitch * 1.3;
            for &(e, bullets) in entries {
                let rows = [(words("N", e, 19), words("D", e, 15)), (words("T", e, 14), words("P", e, 14))];
                for (label, value) in rows {
                    want.push(format!("{label} {value}"));
                    main.push((label, 50.0, y, size));
                    main.push(flush(value, y));
                    y -= pitch;
                }
                for b in 1..=bullets {
                    let t = words(&format!("b{e}x"), b, 20 + 4 * b);
                    main.push((t.clone(), 50.0, y, size));
                    want.push(t);
                    y -= pitch;
                }
                y -= pitch * 0.5;
            }
        }
        let side = block("S", 390.0, 722.0, 19, 16, 8.5, 11.5);
        want.push(texts(&side));
        assert_eq!(layout(&page_of(&[main, side])), want.join("\n"));
    }

    /// A two-line block at the left that starts one line below the top of a
    /// four-line block at the right: the right block is not cut in two, and
    /// each block reads as a whole.
    #[test]
    fn two_line_block_beside_a_taller_block_keeps_it_whole() {
        let bill = ["Bill to: Jane Roe, Roe and Partners", "44 Harbour Road, Lakeside"];
        let sender = ["Acme Corporation Limited", "12 Example Street, Suite 400", "Springfield, Ohio 45501", "accounts@example.com"];
        let mut items: Vec<(String, f32, f32, f32)> = Vec::new();
        items.extend(bill.iter().enumerate().map(|(i, a)| (a.to_string(), 60.0, 747.0 - 13.0 * i as f32, 10.0)));
        items.extend(sender.iter().enumerate().map(|(i, a)| (a.to_string(), 380.0, 760.0 - 13.0 * i as f32, 10.0)));
        let body: Vec<String> = (1..=3).map(|i| format!("B{i} {BODY}")).collect();
        items.extend(body.iter().enumerate().map(|(i, b)| (b.clone(), 60.0, 680.0 - 13.0 * i as f32, 10.0)));
        assert_eq!(layout(&page_of(&[items])), format!("{}\n{}\n{}", bill.join("\n"), sender.join("\n"), body.join("\n")));
    }

    /// The last page of a two-column article: a full left column beside a
    /// right column of two lines, under a running header or over a footer.
    /// The right column follows the whole left column.
    #[test]
    fn last_page_with_a_two_line_column_and_a_header_or_footer() {
        let line = |tag: &str, i: usize| format!("{tag}{i} lorem ipsum dolor sit amet consectetur elit");
        let left: Vec<String> = (1..=30).map(|i| line("L", i)).collect();
        let right: Vec<String> = (1..=2).map(|i| line("R", i)).collect();
        let full = format!("H1 {BODY}");
        for header in [true, false] {
            let mut items: Vec<(String, f32, f32, f32)> = Vec::new();
            items.push((full.clone(), 50.0, if header { 730.0 } else { 300.0 }, 10.0));
            items.extend(left.iter().enumerate().map(|(i, l)| (l.clone(), 50.0, 700.0 - 12.0 * i as f32, 10.0)));
            items.extend(right.iter().enumerate().map(|(i, l)| (l.clone(), 320.0, 700.0 - 12.0 * i as f32, 10.0)));
            let columns = format!("{}\n{}", left.join("\n"), right.join("\n"));
            let want = if header { format!("{full}\n{columns}") } else { format!("{columns}\n{full}") };
            assert_eq!(layout(&page_of(&[items])), want, "header {header}");
        }
    }

    /// Entries of three rows, each a label at the left and a value at one tab
    /// stop (a name and a date, a role and a place, a team and a contract),
    /// with long bullets under them: every value stays on its row.
    #[test]
    fn entries_of_three_rows_of_values_between_long_bullets() {
        let bullet = "- built and shipped the thing for every team in the company and then measured it for a full year afterwards";
        let mut items: Vec<(String, f32, f32, f32)> = vec![("Experience".into(), 51.0, 740.0, 12.0)];
        let mut want = vec!["Experience".to_string()];
        for i in 1..=3 {
            let y = 716.0 - 75.0 * (i - 1) as f32;
            let rows = [(format!("N{i} Institute of Things"), format!("D{i} 2021 - Present")), (format!("T{i} Research Assistant"), format!("P{i} Springfield, Ohio")), (format!("G{i} Platform team"), format!("K{i} Full time"))];
            for (r, (label, value)) in rows.into_iter().enumerate() {
                let ry = y - 13.0 * r as f32;
                want.push(format!("{label} {value}"));
                items.extend([(label, 51.0, ry, 10.0), (value, 430.0, ry, 10.0)]);
            }
            items.extend([(bullet.to_string(), 51.0, y - 39.0, 10.0), (bullet.to_string(), 51.0, y - 52.0, 10.0)]);
            want.extend([bullet.to_string(), bullet.to_string()]);
        }
        assert_eq!(layout(&page_of(&[items])), want.join("\n"));
    }

    /// A heading at the left under two columns, set closer to the text under
    /// it than to the columns, comes after the whole right column.
    #[test]
    fn heading_under_two_columns_follows_both_columns() {
        for n in [8, 20] {
            let y = 700.0 - 12.0 * (n - 1) as f32 - 24.0;
            let body: Vec<String> = (1..=3).map(|i| format!("B{i} {BODY}")).collect();
            let mut items = vec![("H1 Next section".to_string(), 60.0, y, 12.0)];
            items.extend(body.iter().enumerate().map(|(i, b)| (b.clone(), 60.0, y - 18.0 - 12.0 * i as f32, 10.0)));
            let p = page_of(&[column("L", 60.0, 700.0, n), column("R", 320.0, 700.0, n), items]);
            assert_eq!(layout(&p), format!("{}\n{}\nH1 Next section\n{}", col_text("L", n), col_text("R", n), body.join("\n")), "{n} lines per column");
        }
    }

    /// A CV page: `before` dated entries (a date over a place set flush right,
    /// two long bullets), a skills block of four rows in two columns, an
    /// optional heading, then `after` more entries. Returns the page and the
    /// expected text.
    fn entries_around_skills(before: usize, after: usize, heading_after: bool) -> (PageRuns, String) {
        let bullet = "- built and shipped the thing for every team in the company and then measured it for a full year afterwards";
        let mut p = PageRuns::default();
        let mut want: Vec<String> = Vec::new();
        let add = |p: &mut PageRuns, t: &str, x: f32, y: f32, size: f32| push(p, t, x, y, x + t.len() as f32 * size * 0.5, y, size);
        let mut y = 760.0;
        add(&mut p, "Experience", 51.0, y, 12.0);
        want.push("Experience".into());
        y -= 17.0;
        let entry = |p: &mut PageRuns, want: &mut Vec<String>, y: &mut f32, k: usize| {
            let (name, date, role, place) = (format!("N{k} Institute of Things"), format!("D{k} 2021 - Present"), format!("T{k} Research Assistant"), format!("P{k} Springfield, Ohio"));
            add(p, &name, 51.0, *y, 10.0);
            flush(p, &date, 561.0, *y);
            add(p, &role, 51.0, *y - 13.0, 10.0);
            flush(p, &place, 561.0, *y - 13.0);
            add(p, bullet, 51.0, *y - 26.0, 10.0);
            add(p, bullet, 51.0, *y - 39.0, 10.0);
            want.extend([format!("{name} {date}"), format!("{role} {place}"), bullet.into(), bullet.into()]);
            *y -= 58.0;
        };
        for k in 1..=before {
            entry(&mut p, &mut want, &mut y, k);
        }
        y -= 8.0;
        add(&mut p, "Skills", 51.0, y, 12.0);
        want.push("Skills".into());
        y -= 17.0;
        for i in 1..=4 {
            add(&mut p, &format!("L{i} left skill with a detail"), 51.0, y, 10.0);
            add(&mut p, &format!("R{i} right skill with a detail"), 310.0, y, 10.0);
            y -= 13.0;
        }
        want.extend((1..=4).map(|i| format!("L{i} left skill with a detail")));
        want.extend((1..=4).map(|i| format!("R{i} right skill with a detail")));
        y -= 14.0;
        if heading_after {
            add(&mut p, "Education", 51.0, y, 12.0);
            want.push("Education".into());
            y -= 17.0;
        }
        for k in before + 1..=before + after {
            entry(&mut p, &mut want, &mut y, k);
        }
        (p, want.join("\n"))
    }

    /// A heading under a two-column skills block, with an entry under the
    /// heading, comes after the whole skills block.
    #[test]
    fn heading_under_a_skills_block_follows_the_block() {
        let (p, want) = entries_around_skills(2, 1, true);
        let out = layout(&p);
        let skills = want.find("Skills").unwrap();
        let end = want.find("Education").unwrap() + "Education".len();
        let part = &want[skills..end];
        assert!(out.contains(part), "want\n{part}\nin\n{out}");
    }

    /// A lone dated entry under a two-column block keeps its date and place
    /// on their rows when entries like it sit above the block, with or
    /// without a heading over it.
    #[test]
    fn lone_entry_after_a_two_column_block_keeps_its_dates() {
        for heading in [false, true] {
            let (p, want) = entries_around_skills(2, 1, heading);
            assert_eq!(layout(&p), want, "heading {heading}");
        }
    }

    /// Guard: a full left column beside a right column of only two lines (the
    /// last page of an article) is still two columns.
    #[test]
    fn full_column_beside_a_two_line_column() {
        let p = page_of(&[column("L", 50.0, 700.0, 20), column("R", 320.0, 700.0, 2)]);
        assert_eq!(layout(&p), format!("{}\n{}", col_text("L", 20), col_text("R", 2)));
    }

    /// Guard: two columns of short ragged entries on one baseline grid (a book
    /// index) are still read one column after the other.
    #[test]
    fn ragged_index_columns_read_in_order() {
        let words = ["apple, 12, 45", "banana bread, 7", "cherry, 101", "damson plum jam, 3, 9", "elderflower, 77", "fig, 14", "grapefruit, 8, 19, 22", "honeydew melon, 5"];
        let mut items = Vec::new();
        for i in 0..8 {
            items.push((words[i], 60.0, 700.0 - 12.0 * i as f32, 10.0));
            items.push((words[(i + 3) % 8], 320.0, 700.0 - 12.0 * i as f32, 10.0));
        }
        let left = words.join("\n");
        let right = (0..8).map(|i| words[(i + 3) % 8]).collect::<Vec<_>>().join("\n");
        assert_eq!(layout(&sized(&items)), format!("{left}\n{right}"));
    }

    /// Guard: columns of different length whose baselines do not line up.
    #[test]
    fn uneven_columns_read_in_order() {
        let p = page_of(&[column("L", 50.0, 700.0, 8), column("R", 320.0, 694.0, 3)]);
        assert_eq!(layout(&p), format!("{}\n{}", col_text("L", 8), col_text("R", 3)));
    }

    const HEADER: &str = "Annual Report 2025 - Section 4: Financial Statements and Notes";
    const FOOTER: &str = "Company Confidential - Internal Use Only - Page 3 of 12";

    /// Used to fail: the two columns came out interleaved line by line.
    #[test]
    fn columns_between_header_and_footer() {
        let p = page_of(&[one(HEADER, 150.0, 760.0, 9.0), column("L", 50.0, 700.0, 6), column("R", 320.0, 700.0, 6), one(FOOTER, 180.0, 40.0, 9.0)]);
        assert_eq!(layout(&p), format!("{HEADER}\n{}\n{}\n{FOOTER}", col_text("L", 6), col_text("R", 6)));
    }

    /// Used to fail: the first block of columns came out interleaved.
    #[test]
    fn columns_around_a_full_width_heading() {
        let title = "A Very Long Title That Spans Both Columns Of The Page";
        let heading = "2. A Full Width Section Heading Between The Column Blocks";
        let p = page_of(&[
            one(title, 100.0, 760.0, 16.0),
            column("L", 50.0, 720.0, 5),
            column("R", 320.0, 720.0, 5),
            one(heading, 50.0, 640.0, 12.0),
            column("M", 50.0, 615.0, 5),
            column("N", 320.0, 615.0, 5),
            one(FOOTER, 180.0, 40.0, 9.0),
        ]);
        assert_eq!(
            layout(&p),
            format!("{title}\n{}\n{}\n{heading}\n{}\n{}\n{FOOTER}", col_text("L", 5), col_text("R", 5), col_text("M", 5), col_text("N", 5))
        );
    }

    /// Used to fail: the page number came out between the two columns.
    #[test]
    fn page_number_in_the_gutter_goes_last() {
        let p = page_of(&[column("L", 50.0, 700.0, 6), column("R", 320.0, 700.0, 6), one("3", 280.0, 40.0, 9.0)]);
        assert_eq!(layout(&p), format!("{}\n{}\n3", col_text("L", 6), col_text("R", 6)));
    }

    /// Guard: a title and an abstract above two columns.
    #[test]
    fn title_and_abstract_above_columns() {
        let title = "A Very Long Title That Spans Both Columns Of The Page";
        let abs = "Abstract text that runs the full width of the page, across both of the columns below it.";
        let p = page_of(&[one(title, 100.0, 760.0, 16.0), one(abs, 72.0, 730.0, 10.0), column("L", 50.0, 700.0, 6), column("R", 320.0, 700.0, 6)]);
        assert_eq!(layout(&p), format!("{title}\n{abs}\n{}\n{}", col_text("L", 6), col_text("R", 6)));
    }

    /// Guard: full-width footnotes under two columns come after both columns.
    #[test]
    fn full_width_footnotes_follow_the_columns() {
        let n1 = "1 A full width footnote that runs across both columns of the page and is quite long indeed, yes.";
        let n2 = "2 Another full width footnote that runs across both columns of the page and is long as well ok.";
        let p = page_of(&[column("L", 50.0, 700.0, 6), column("R", 320.0, 700.0, 6), one(n1, 50.0, 100.0, 8.0), one(n2, 50.0, 90.0, 8.0)]);
        assert_eq!(layout(&p), format!("{}\n{}\n{n1}\n{n2}", col_text("L", 6), col_text("R", 6)));
    }

    /// Guard: three columns.
    #[test]
    fn three_columns_read_in_order() {
        let col = |tag: &str, x: f32| -> Vec<(String, f32, f32, f32)> { (0..5).map(|i| (format!("{tag}{} aaaa bbbb cccc dddd eeee", i + 1), x, 700.0 - 12.0 * i as f32, 10.0)).collect() };
        let text = |tag: &str| (0..5).map(|i| format!("{tag}{} aaaa bbbb cccc dddd eeee", i + 1)).collect::<Vec<_>>().join("\n");
        let p = page_of(&[col("A", 40.0), col("B", 220.0), col("C", 400.0)]);
        assert_eq!(layout(&p), format!("{}\n{}\n{}", text("A"), text("B"), text("C")));
    }

    /// A middle column that is shorter than its neighbours and half a line off
    /// their baselines is still a column, not text alone in a gutter.
    #[test]
    fn short_off_grid_middle_column_reads_in_order() {
        let col = |tag: &str, x: f32, top: f32, n: usize| -> Vec<(String, f32, f32, f32)> { (0..n).map(|i| (format!("{tag}{} aaaa bbbb cccc dddd eeee", i + 1), x, top - 12.0 * i as f32, 10.0)).collect() };
        let text = |tag: &str, n: usize| (0..n).map(|i| format!("{tag}{} aaaa bbbb cccc dddd eeee", i + 1)).collect::<Vec<_>>().join("\n");
        for (top, n) in [(694.0, 20), (694.0, 29), (695.0, 20), (574.0, 20)] {
            let p = page_of(&[col("A", 40.0, 700.0, 30), col("C", 400.0, 700.0, 30), col("B", 220.0, top, n)]);
            assert_eq!(layout(&p), format!("{}\n{}\n{}", text("A", 30), text("B", n), text("C", 30)), "middle column at {top} with {n} lines");
        }
    }

    /// A small mark in the gutter between two baselines does not break the
    /// columns apart.
    #[test]
    fn mark_in_the_gutter_mid_page_keeps_columns() {
        let p = page_of(&[column("L", 50.0, 700.0, 12), column("R", 320.0, 700.0, 12), one("*", 290.0, 634.0, 9.0)]);
        let left: Vec<String> = col_text("L", 12).lines().map(String::from).collect();
        assert_eq!(layout(&p), format!("{}\n*\n{}\n{}", left[..6].join("\n"), left[6..].join("\n"), col_text("R", 12)));
    }

    /// Line numbers in the gutter every ten lines do not chop the columns.
    #[test]
    fn line_numbers_in_the_gutter_keep_columns() {
        let mut parts = vec![column("L", 50.0, 700.0, 30), column("R", 320.0, 700.0, 30)];
        for k in 1..=3 {
            parts.push(one(&format!("{}", k * 10), 288.0, 700.0 - 12.0 * (k * 10 - 1) as f32 - 6.0, 7.0));
        }
        let left: Vec<String> = col_text("L", 30).lines().map(String::from).collect();
        let want = format!("{}\n10\n{}\n20\n{}\n30\n{}", left[..10].join("\n"), left[10..20].join("\n"), left[20..].join("\n"), col_text("R", 30));
        assert_eq!(layout(&page_of(&parts)), want);
    }

    const TABLE: [(&str, &str); 5] = [
        ("Requirement description", "Implementation status note"),
        ("The system shall export all records", "Done"),
        ("Password reset", "In progress, planned for March"),
        ("Audit log keeps ninety days of data", "Not started"),
        ("Fast reports", "Done, measured at 1.4 seconds"),
    ];

    fn table(top: f32) -> Vec<(String, f32, f32, f32)> {
        let mut v = Vec::new();
        for (r, (a, b)) in TABLE.iter().enumerate() {
            let y = top - 16.0 * r as f32;
            v.push((a.to_string(), 60.0, y, 10.0));
            v.push((b.to_string(), 320.0, y, 10.0));
        }
        v
    }

    fn table_text() -> String {
        TABLE.iter().map(|(a, b)| format!("{a} {b}")).collect::<Vec<_>>().join("\n")
    }

    /// Used to fail: the first column came out whole, then the second.
    #[test]
    fn wide_cell_table_reads_row_by_row() {
        assert_eq!(layout(&page_of(&[table(700.0)])), table_text());
    }

    /// Guard: a wide-cell table between full-width paragraphs still reads row by
    /// row once column cuts can happen inside the paragraphs.
    #[test]
    fn wide_cell_table_between_paragraphs() {
        let para = |tag: &str, y: f32| one(&format!("{tag} paragraph line that runs the full width of the page, well past the table columns below."), 60.0, y, 10.0);
        let p = page_of(&[para("Intro1", 760.0), para("Intro2", 748.0), table(700.0), para("After1", 600.0), para("After2", 588.0)]);
        let line = |tag: &str| format!("{tag} paragraph line that runs the full width of the page, well past the table columns below.");
        assert_eq!(layout(&p), format!("{}\n{}\n{}\n{}\n{}", line("Intro1"), line("Intro2"), table_text(), line("After1"), line("After2")));
    }

    /// Used to fail: the last column came out after all the others.
    #[test]
    fn three_column_table_with_wide_cells() {
        let mut items = Vec::new();
        let ids = ["ID", "R1", "R2", "R3", "R4"];
        for (r, (a, b)) in TABLE.iter().enumerate() {
            let y = 700.0 - 16.0 * r as f32;
            items.push((ids[r], 60.0, y, 10.0));
            items.push((*a, 100.0, y, 10.0));
            items.push((*b, 340.0, y, 10.0));
        }
        let want = TABLE.iter().enumerate().map(|(r, (a, b))| format!("{} {a} {b}", ids[r])).collect::<Vec<_>>().join("\n");
        assert_eq!(layout(&sized(&items)), want);
    }

    /// Guard: two columns of text set with wide line spacing stay columns.
    #[test]
    fn widely_spaced_columns_stay_columns() {
        let col = |tag: &str, x: f32| -> Vec<(String, f32, f32, f32)> { (0..8).map(|i| (format!("{tag}{} aaaa bbbb cccc dddd eeee ffff gggg hhhh", i + 1), x, 700.0 - 18.0 * i as f32, 10.0)).collect() };
        let p = page_of(&[col("L", 50.0), col("R", 320.0)]);
        assert_eq!(layout(&p), format!("{}\n{}", col_text("L", 8), col_text("R", 8)));
    }

    /// Guard: a table with empty cells keeps its rows.
    #[test]
    fn table_with_missing_cells() {
        let xs = [60.0, 200.0, 280.0, 380.0];
        let rows: [[&str; 4]; 5] = [["Item", "Qty", "Price", "Total"], ["Widget", "2", "10.00", "20.00"], ["Gadget", "", "5.50", ""], ["Sprocket", "12", "", "144.00"], ["Subtotal", "", "", "164.00"]];
        let mut items = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                if !cell.is_empty() {
                    items.push((*cell, xs[c], 700.0 - 16.0 * r as f32, 10.0));
                }
            }
        }
        assert_eq!(layout(&sized(&items)), "Item Qty Price Total\nWidget 2 10.00 20.00\nGadget 5.50\nSprocket 12 144.00\nSubtotal 164.00");
    }

    /// Guard: numbers set flush right in their columns.
    #[test]
    fn right_aligned_number_columns() {
        let rows = [("Revenue", "1,234,567.00", "89.1%"), ("Cost", "4,567.00", "9.5%"), ("Net", "1,230,000.00", "100.0%")];
        let mut items = Vec::new();
        for (r, (a, b, c)) in rows.iter().enumerate() {
            let y = 700.0 - 16.0 * r as f32;
            items.push((*a, 60.0, y, 10.0));
            items.push((*b, 300.0 - b.len() as f32 * 5.0, y, 10.0));
            items.push((*c, 400.0 - c.len() as f32 * 5.0, y, 10.0));
        }
        assert_eq!(layout(&sized(&items)), "Revenue 1,234,567.00 89.1%\nCost 4,567.00 9.5%\nNet 1,230,000.00 100.0%");
    }

    /// Guard: a table whose cells were drawn column by column.
    #[test]
    fn table_drawn_column_by_column() {
        let cols = [["Year", "2023", "2024", "2025"], ["Sales", "120", "150", "190"], ["Margin", "12%", "14%", "17%"]];
        let mut items = Vec::new();
        for (c, col) in cols.iter().enumerate() {
            for (r, cell) in col.iter().enumerate() {
                items.push((*cell, [60.0, 200.0, 340.0][c], 700.0 - 16.0 * r as f32, 10.0));
            }
        }
        assert_eq!(layout(&sized(&items)), "Year Sales Margin\n2023 120 12%\n2024 150 14%\n2025 190 17%");
    }

    /// Used to fail: "2\nE = mc is famous\nnext line of text".
    #[test]
    fn superscript_stays_in_its_line() {
        let p = sized(&[("E = mc", 72.0, 700.0, 10.0), ("2", 102.0, 704.0, 7.0), (" is famous", 105.5, 700.0, 10.0), ("next line of text", 72.0, 688.0, 10.0)]);
        assert_eq!(layout(&p), "E = mc2 is famous\nnext line of text");
    }

    /// Used to fail: "1\nas shown by Smith and others.".
    #[test]
    fn footnote_marker_stays_in_its_line() {
        let p = sized(&[("as shown by Smith", 72.0, 700.0, 10.0), ("1", 157.0, 703.5, 6.5), (" and others.", 160.25, 700.0, 10.0)]);
        assert_eq!(layout(&p), "as shown by Smith1 and others.");
    }

    /// Used to fail: "x + y\ni j\nsecond line".
    #[test]
    fn subscripts_stay_in_their_line() {
        let p = sized(&[("x", 72.0, 700.0, 10.0), ("i", 77.0, 696.5, 7.0), (" + y", 80.5, 700.0, 10.0), ("j", 100.5, 696.5, 7.0), ("second line", 72.0, 688.0, 10.0)]);
        assert_eq!(layout(&p), "xi + yj\nsecond line");
    }

    /// Guard: small text right under a large line is a line of its own.
    #[test]
    fn small_line_under_large_line_stays_separate() {
        let p = sized(&[("42", 72.0, 700.0, 30.0), ("active users", 72.0, 688.0, 8.0), ("Chapter", 300.0, 700.0, 24.0), ("overview and scope", 400.0, 700.0, 10.0)]);
        assert_eq!(layout(&p), "42 Chapter overview and scope\nactive users");
    }

    /// Two small lines stacked beside large text are not both moved onto its
    /// baseline, where they would run together as one word.
    #[test]
    fn stacked_small_lines_beside_large_text_stay_apart() {
        let p = sized(&[("97%", 72.0, 700.0, 20.0), ("uptime in", 104.0, 706.0, 8.0), ("the last year", 104.0, 696.4, 8.0)]);
        assert_eq!(layout(&p), "uptime in\n97%the last year");
        let p = sized(&[("97%", 72.0, 700.0, 20.0), ("uptime in", 104.0, 706.0, 8.0), ("the last year", 104.0, 695.3, 8.0)]);
        assert_eq!(layout(&p), "97%uptime in\nthe last year");
        // a superscript right over a subscript (TeX d with both) still joins the line
        let p = sized(&[("lrate =", 160.0, 165.0, 10.0), ("d", 197.6, 165.0, 10.0), ("-0.5", 202.8, 169.2, 7.0), ("model", 202.8, 162.1, 7.0), ("times rate", 223.0, 165.0, 10.0)]);
        assert_eq!(layout(&p), "lrate = d-0.5model times rate");
    }

    /// A small run moved onto the baseline of a larger run with the same text
    /// at the same left edge is still printed: only text drawn twice at one
    /// spot is a duplicate.
    #[test]
    fn small_run_moved_onto_same_text_is_kept() {
        // the small copy has almost no advance and sits 4.2pt lower
        let mut p = PageRuns::default();
        push(&mut p, "ab", 100.0, 704.0, 112.0, 704.0, 12.0);
        push(&mut p, "ab", 100.0, 699.8, 100.5, 699.8, 8.0);
        push(&mut p, "next line", 100.0, 680.0, 145.0, 680.0, 10.0);
        let text = layout(&p);
        assert_eq!(text.matches("ab").count(), 2, "{text:?}");
        assert!(text.ends_with("next line"), "{text:?}");
        // the small copy is 4pt lower, after a run that ends where both start
        let mut p = PageRuns::default();
        push(&mut p, "zz", 215.0, 572.0, 225.0, 572.0, 10.0);
        push(&mut p, "xyz", 225.0, 572.0, 240.0, 572.0, 10.0);
        push(&mut p, "xyz", 225.0, 568.0, 235.5, 568.0, 7.0);
        let text = layout(&p);
        assert_eq!(text.matches("xyz").count(), 2, "{text:?}");
        assert!(text.contains("zz"), "{text:?}");
    }

    /// Two small lines stacked beside large text at tight leading (under 1.15
    /// em) stay two lines, while a superscript right over a subscript on one
    /// base still joins its line.
    #[test]
    fn tightly_stacked_small_lines_beside_large_text_stay_apart() {
        for pitch in [9.0, 8.8] {
            let p = sized(&[("97%", 72.0, 700.0, 20.0), ("uptime in", 104.0, 696.4 + pitch, 8.0), ("the last year", 104.0, 696.4, 8.0)]);
            assert_eq!(layout(&p), "uptime in\n97%the last year", "leading {pitch}pt");
        }
        let p = sized(&[("value x", 72.0, 700.0, 10.0), ("2", 107.5, 703.6, 7.0), ("i", 107.5, 697.5, 7.0), ("is small", 116.0, 700.0, 10.0)]);
        assert_eq!(layout(&p), "value x2i is small");
    }

    /// Guard: lines after a drop cap are not pulled onto the cap's baseline.
    #[test]
    fn drop_cap_does_not_merge_lines() {
        let p = sized(&[
            ("T", 72.0, 676.0, 36.0),
            ("he first line of the chapter", 96.0, 700.0, 10.0),
            ("continues on the second line", 96.0, 688.0, 10.0),
            ("and the third line here", 96.0, 676.0, 10.0),
            ("then full width line four", 72.0, 664.0, 10.0),
        ]);
        assert_eq!(layout(&p), "he first line of the chapter\ncontinues on the second line\nT and the third line here\nthen full width line four");
    }

    /// Used to fail: lines came out grouped by their angle (1, 6, 2, 4, 8, 3, 5, 9, 7).
    #[test]
    fn lines_of_a_skewed_scan_keep_their_order() {
        let mut p = PageRuns::default();
        let degrees = [0.8, 1.3, 1.6, 1.2, 2.2, 0.4, -1.3, 1.49, 1.51];
        for (i, d) in degrees.iter().enumerate() {
            turned(&mut p, &format!("ocr line {} of the scanned page text", i + 1), 72.0, 700.0 - 14.0 * i as f32, 10.0, *d);
        }
        let want = (1..=9).map(|i| format!("ocr line {i} of the scanned page text")).collect::<Vec<_>>().join("\n");
        assert_eq!(layout(&p), want);
    }

    /// Used to fail: each line came out as "w1x4 .. w1x8" then "w1x1 w1x2 w1x3".
    #[test]
    fn words_of_a_skewed_scan_form_lines() {
        let mut p = PageRuns::default();
        let (s, c) = 1.0f32.to_radians().sin_cos();
        for line in 0..4 {
            for w in 0..8 {
                let (x, y) = (72.0 + 55.0 * w as f32, 700.0 - 12.0 * line as f32);
                turned(&mut p, &format!("w{}x{}", line + 1, w + 1), x * c - y * s, x * s + y * c, 10.0, 1.0);
            }
        }
        let want = (1..=4).map(|l| (1..=8).map(|w| format!("w{l}x{w}")).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n");
        assert_eq!(layout(&p), want);
    }

    /// A horizontal footer under a skewed scan is not turned with the scan: it
    /// stays one line, after the body.
    #[test]
    fn horizontal_footer_under_a_skewed_scan() {
        let mut p = PageRuns::default();
        let (s, c) = (-1.5f32).to_radians().sin_cos();
        for line in 0..6 {
            for w in 0..8 {
                let (x, y) = (72.0 + 55.0 * w as f32, 700.0 - 12.0 * line as f32);
                turned(&mut p, &format!("o{}w{}", line + 1, w + 1), x * c - y * s, x * s + y * c, 10.0, -1.5);
            }
        }
        let footer = ["Downloaded", "from", "the", "archive", "on", "12", "March", "2024"];
        for (w, t) in footer.iter().enumerate() {
            push(&mut p, t, 72.0 + 58.0 * w as f32, 40.0, 72.0 + 58.0 * w as f32 + t.len() as f32 * 4.5, 40.0, 9.0);
        }
        let body = (1..=6).map(|l| (1..=8).map(|w| format!("o{l}w{w}")).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n");
        assert_eq!(layout(&p), format!("{body}\n{}", footer.join(" ")));
    }

    /// The text layer of a skewed scan where the short lines are drawn exactly
    /// straight and the long ones lean (as OCR output often is) reads in
    /// page order, the short lines in their place.
    #[test]
    fn straight_short_lines_on_a_skewed_scan_keep_their_place() {
        let mut p = PageRuns::default();
        let (s, c) = 0.4f32.to_radians().sin_cos();
        let mut want = Vec::new();
        for line in 0..16 {
            let y = 700.0 - 14.0 * line as f32;
            if line % 4 == 3 {
                // one straight line at the height of its middle on the page
                let py = (72.0 + 55.0) * s + y * c;
                for w in 0..3 {
                    let t = format!("s{}w{}", line + 1, w + 1);
                    let px = (72.0 + 55.0 * w as f32) * c - y * s;
                    push(&mut p, &t, px, py, px + t.len() as f32 * 5.0, py, 10.0);
                }
                want.push((1..=3).map(|w| format!("s{}w{w}", line + 1)).collect::<Vec<_>>().join(" "));
            } else {
                for w in 0..8 {
                    let x = 72.0 + 55.0 * w as f32;
                    turned(&mut p, &format!("o{}w{}", line + 1, w + 1), x * c - y * s, x * s + y * c, 10.0, 0.4);
                }
                want.push((1..=8).map(|w| format!("o{}w{w}", line + 1)).collect::<Vec<_>>().join(" "));
            }
        }
        assert_eq!(layout(&p), want.join("\n"));
    }

    /// Horizontal lines are not turned when most runs on the page lean (tick
    /// labels at 8 degrees).
    #[test]
    fn horizontal_lines_beside_many_leaning_labels() {
        let mut p = PageRuns::default();
        for line in 0..4 {
            for w in 0..8 {
                let t = format!("h{}w{}", line + 1, w + 1);
                let x = 72.0 + 55.0 * w as f32;
                push(&mut p, &t, x, 700.0 - 12.0 * line as f32, x + t.len() as f32 * 5.0, 700.0 - 12.0 * line as f32, 10.0);
            }
        }
        for i in 0..48 {
            turned(&mut p, &format!("tick{}", i + 1), 72.0 + 9.0 * i as f32, 300.0, 6.0, 8.0);
        }
        let text = layout(&p);
        let lines: Vec<&str> = text.lines().collect();
        for (l, line) in lines.iter().take(4).enumerate() {
            assert_eq!(*line, (1..=8).map(|w| format!("h{}w{w}", l + 1)).collect::<Vec<_>>().join(" "));
        }
        assert_eq!(lines[4..].join(" ").matches("tick").count(), 48);
    }

    /// Guard: a label turned 90 degrees comes after the upright text.
    #[test]
    fn sideways_label_follows_the_body() {
        let mut p = page_of(&[column("B", 72.0, 700.0, 3)]);
        turned(&mut p, "arXiv:0000.00000v1 [cs.CL] 2 Aug 2023", 30.0, 200.0, 20.0, 90.0);
        assert_eq!(layout(&p), format!("{}\narXiv:0000.00000v1 [cs.CL] 2 Aug 2023", col_text("B", 3)));
    }

    /// Guard: a page drawn sideways (every run at 90 degrees) reads line by line.
    #[test]
    fn sideways_page_reads_in_order() {
        let mut p = PageRuns::default();
        for i in 0..4 {
            turned(&mut p, &format!("landscape line {}", i + 1), 100.0 + 14.0 * i as f32, 100.0, 10.0, 90.0);
        }
        assert_eq!(layout(&p), "landscape line 1\nlandscape line 2\nlandscape line 3\nlandscape line 4");
    }

    /// Guard: vertical writing, columns right to left.
    #[test]
    fn vertical_columns_read_right_to_left() {
        let mut p = PageRuns::default();
        push(&mut p, "縦書き一", 500.0, 700.0, 500.0, 660.0, 10.0);
        push(&mut p, "縦書き二", 480.0, 700.0, 480.0, 660.0, 10.0);
        push(&mut p, "縦書き三", 460.0, 700.0, 460.0, 660.0, 10.0);
        assert_eq!(layout(&p), "縦書き一\n縦書き二\n縦書き三");
    }

    /// Guard: upside-down text comes after the upright text, in its own order.
    #[test]
    fn upside_down_text_follows_the_body() {
        let mut p = page_of(&[column("B", 72.0, 700.0, 3)]);
        turned(&mut p, "upside down one", 400.0, 100.0, 10.0, 180.0);
        turned(&mut p, "upside down two", 400.0, 112.0, 10.0, 180.0);
        assert_eq!(layout(&p), format!("{}\nupside down one\nupside down two", col_text("B", 3)));
    }

    /// Guard: header and footer first in the stream, single column.
    #[test]
    fn header_and_footer_drawn_first() {
        let p = page_of(&[one("Page 3 of 12", 280.0, 40.0, 9.0), one("Running Header", 270.0, 760.0, 9.0), column("B", 72.0, 700.0, 5)]);
        assert_eq!(layout(&p), format!("Running Header\n{}\nPage 3 of 12", col_text("B", 5)));
    }

    /// Guard: a footer split left and right under a single column is one line.
    #[test]
    fn split_header_and_footer_single_column() {
        let p = page_of(&[column("B", 72.0, 700.0, 5), one("Company Confidential", 72.0, 40.0, 9.0), one("Page 3 of 12", 480.0, 40.0, 9.0), one("Annual Report", 72.0, 760.0, 9.0), one("Section 4", 480.0, 760.0, 9.0)]);
        assert_eq!(layout(&p), format!("Annual Report Section 4\n{}\nCompany Confidential Page 3 of 12", col_text("B", 5)));
    }

    /// Guard: lines closer than normal leading, very small text, tiny columns.
    #[test]
    fn tight_and_tiny_text() {
        let tight: Vec<(String, f32, f32, f32)> = (0..4).map(|i| (format!("tight line {}", i + 1), 72.0, 700.0 - 9.0 * i as f32, 10.0)).collect();
        assert_eq!(layout(&page_of(&[tight])), "tight line 1\ntight line 2\ntight line 3\ntight line 4");
        let tiny: Vec<(String, f32, f32, f32)> = (0..4).map(|i| (format!("tiny line {}", i + 1), 72.0, 700.0 - 1.0 * i as f32, 0.8)).collect();
        assert_eq!(layout(&page_of(&[tiny])), "tiny line 1\ntiny line 2\ntiny line 3\ntiny line 4");
        let col = |tag: &str, x: f32| -> Vec<(String, f32, f32, f32)> { (0..6).map(|i| (format!("{tag}{} aaaa bbbb cccc dddd eeee ffff gggg hhhh", i + 1), x, 700.0 - 0.6 * i as f32, 0.5)).collect() };
        assert_eq!(layout(&page_of(&[col("L", 50.0), col("R", 80.0)])), format!("{}\n{}", col_text("L", 6), col_text("R", 6)));
    }

    /// Layout time grows about linearly: pages of many runs in shapes that
    /// make every gap a candidate cut, or every line a neighbour of the next,
    /// finish in well under the bound even in a debug build.
    #[test]
    fn large_pages_lay_out_fast() {
        let timed = |name: &str, p: PageRuns| {
            let t = std::time::Instant::now();
            let text = layout(&p);
            let took = t.elapsed();
            assert!(!text.is_empty());
            assert!(took < std::time::Duration::from_secs(4), "{name}: {} runs took {took:?}", p.runs.len());
        };
        // one line per run, stepping through 400 x positions
        let mut p = PageRuns::default();
        for i in 0..10_000 {
            let t = format!("t{i} aaaa bbbb");
            let x = (i % 400) as f32 * 90.0;
            push(&mut p, &t, x, -12.0 * i as f32, x + t.len() as f32 * 5.0, -12.0 * i as f32, 10.0);
        }
        timed("staircase", p);
        // three very long lines of wide separated segments
        let mut p = PageRuns::default();
        for i in 0..5_000 {
            for k in 0..3 {
                let x = i as f32 * 100.0;
                push(&mut p, "s aaaa bbbb cc", x, 700.0 - 12.0 * k as f32, x + 70.0, 700.0 - 12.0 * k as f32, 10.0);
            }
        }
        timed("three long lines", p);
        // two long adjacent lines of 10pt runs and raised 7pt runs
        let mut p = PageRuns::default();
        for i in 0..10_000 {
            let x = i as f32 * 20.0;
            push(&mut p, "ab", x, 700.0, x + 10.0, 700.0, 10.0);
            push(&mut p, "cd", x + 5.0, 704.0, x + 12.0, 704.0, 7.0);
        }
        timed("two long lines", p);
        // a label and a flush-right value on every line
        let mut p = PageRuns::default();
        for i in 0..10_000 {
            let y = -14.0 * i as f32;
            let (label, value) = (format!("row {i} label text"), format!("d {}", i % 97));
            push(&mut p, &label, 50.0, y, 50.0 + label.len() as f32 * 5.0, y, 10.0);
            push(&mut p, &value, 560.0 - value.len() as f32 * 5.0, y, 560.0, y, 10.0);
        }
        timed("flush-right values", p);
        // a top row of 800 pieces an em apart on five pages, every second
        // piece the same on each page and the others changing: the pieces
        // that change ask whether everything at their place repeats on the
        // other pages
        let pages: Vec<PageRuns> = (0..5)
            .map(|i| {
                let mut p = PageRuns::default();
                for k in 0..800 {
                    let t = if k % 2 == 0 { "ab".to_string() } else { format!("{}{}{}", (b'a' + i as u8) as char, (b'a' + (k % 26) as u8) as char, (b'a' + (k / 26 % 26) as u8) as char) };
                    let x = 20.0 + 12.0 * k as f32;
                    push(&mut p, &t, x, 760.0, x + 2.0 * t.len() as f32, 760.0, 2.0);
                }
                for k in 0..40 {
                    let y = 720.0 - 12.0 * k as f32;
                    for x in [72.0, 320.0] {
                        let t = format!("p{i} {x} line {k} aaaa");
                        push(&mut p, &t, x, y, x + 5.0 * t.len() as f32, y, 10.0);
                    }
                }
                p
            })
            .collect();
        let t = std::time::Instant::now();
        let text = among(&pages);
        let took = t.elapsed();
        assert!(text.iter().all(|t| !t.is_empty()));
        // about 1.3 s in a debug build on an M4 and 4 s on the Windows CI
        // runner; the cubic version this guards against takes 3.7 s in a
        // release build, many times that in debug
        assert!(took < std::time::Duration::from_secs(12), "wide row among its neighbours took {took:?}");
    }

    /// One run across the whole line (a rule of underscores, leader dots) does
    /// not make every script beside that line scan the whole line again.
    #[test]
    fn line_wide_run_beside_scripts_lays_out_fast() {
        let n = 80_000;
        let mut p = PageRuns::default();
        push(&mut p, "________", 0.0, 700.0, 20.0 * n as f32, 700.0, 10.0);
        for i in 0..n / 2 {
            let x = i as f32 * 20.0;
            push(&mut p, "ab", x, 700.0, x + 10.0, 700.0, 10.0);
            push(&mut p, "cd", x + 5.0, 704.0, x + 12.0, 704.0, 7.0);
        }
        let t = std::time::Instant::now();
        let text = layout(&p);
        let took = t.elapsed();
        assert_eq!(text.matches("cd").count(), n / 2);
        assert!(took < std::time::Duration::from_secs(4), "{} runs took {took:?}", p.runs.len());
    }

    /// Guard: empty page, one word, runs of only spaces, runs with broken coordinates.
    #[test]
    fn degenerate_pages() {
        assert_eq!(layout(&PageRuns::default()), "");
        assert_eq!(layout(&sized(&[("word", 72.0, 700.0, 10.0)])), "word");
        assert_eq!(layout(&sized(&[(" ", 72.0, 700.0, 10.0), ("   ", 72.0, 680.0, 10.0)])).trim(), "");
        let mut p = sized(&[("ok text", 72.0, 700.0, 10.0)]);
        push(&mut p, "nan", f32::NAN, 700.0, f32::NAN, 700.0, 10.0);
        push(&mut p, "inf", f32::INFINITY, 650.0, f32::INFINITY, 650.0, 10.0);
        push(&mut p, "zero", 200.0, 700.0, 200.0, 700.0, 10.0);
        let text = layout(&p);
        for word in ["ok text", "nan", "inf", "zero"] {
            assert!(text.contains(word), "{word} missing from {text:?}");
        }
    }
}

#[cfg(test)]
mod rule_tests {
    use super::*;
    use crate::text::{merge_rules, Rule};

    /// Runs of 10pt text, (text, x, y), half the size per character wide.
    fn runs(items: &[(String, f32, f32)]) -> PageRuns {
        let mut p = PageRuns::default();
        for (t, x, y) in items {
            let start = p.text.len() as u32;
            p.text.push_str(t);
            let w = t.chars().count() as f32 * 5.0;
            p.runs.push(Run { start, end: p.text.len() as u32, x0: *x, y0: *y, x1: *x + w, y1: *y, size: 10.0, space: 2.5 });
        }
        p
    }

    fn t(s: &str, x: f32, y: f32) -> (String, f32, f32) {
        (s.to_string(), x, y)
    }

    /// Right-aligned at `xr`.
    fn tr(s: &str, xr: f32, y: f32) -> (String, f32, f32) {
        (s.to_string(), xr - s.chars().count() as f32 * 5.0, y)
    }

    fn h(x0: f32, x1: f32, y: f32) -> Rule {
        Rule { x0, y0: y, x1, y1: y }
    }

    fn v(x: f32, y0: f32, y1: f32) -> Rule {
        Rule { x0: x, y0, x1: x, y1 }
    }

    fn boxed(x0: f32, y0: f32, x1: f32, y1: f32) -> [Rule; 4] {
        [h(x0, x1, y0), h(x0, x1, y1), v(x0, y0, y1), v(x1, y0, y1)]
    }

    /// The page with these rules, merged as the library merges a PDF's.
    fn with(items: &[(String, f32, f32)], rules: &[Rule]) -> PageRuns {
        let mut p = runs(items);
        p.rules = merge_rules(rules.to_vec(), &[0.0, 0.0, 612.0, 792.0]);
        p
    }

    fn lines(s: &[&str]) -> String {
        s.join("\n")
    }

    /// An invoice: a two-block letterhead right over its table of items, rules
    /// over and under the table's header row and under its last row.
    #[test]
    fn rules_round_a_header_row_keep_a_letterhead_off_the_table() {
        let mut items = vec![
            t("NM aaaa bbbb cccc dddd", 50.0, 760.0),
            t("L0 aaaa bbbb cccc", 50.0, 746.0),
            t("L1 aaaa bbbb cccc", 50.0, 732.0),
            t("L2 aaaa bbbb cccc dddd eee", 50.0, 718.0),
            tr("R0 aaaa bbbb", 560.0, 746.0),
            tr("R1 aaaa bbbb ccc", 560.0, 732.0),
            tr("R2 aaaa bbbb", 560.0, 718.0),
            t("Hd aaaa bbb", 50.0, 700.0),
            t("Hq", 330.0, 700.0),
            t("Hp a", 390.0, 700.0),
            tr("Ha aa", 560.0, 700.0),
        ];
        let desc = ["cccc dddd", "cccc dddd eeee ffff gggg", "cccc", "cccc dddd eeee ffff gggg hhhh", "cccc dddd e", "cccc dddd eeee ffff"];
        for (i, d) in desc.iter().enumerate() {
            let y = 682.0 - 18.0 * i as f32;
            items.push(t(&format!("I{i} aaaa bbbb {d}"), 50.0, y));
            items.push(t(&format!("q{i}"), 330.0, y));
            items.push(t(&format!("p{i} aaaa"), 390.0, y));
            items.push(tr(&format!("a{i} aaaa"), 560.0, y));
        }
        let mut want = vec![
            "NM aaaa bbbb cccc dddd".to_string(),
            "L0 aaaa bbbb cccc".into(),
            "L1 aaaa bbbb cccc".into(),
            "L2 aaaa bbbb cccc dddd eee".into(),
            "R0 aaaa bbbb".into(),
            "R1 aaaa bbbb ccc".into(),
            "R2 aaaa bbbb".into(),
            "Hd aaaa bbb Hq Hp a Ha aa".into(),
        ];
        for (i, d) in desc.iter().enumerate() {
            want.push(format!("I{i} aaaa bbbb {d} q{i} p{i} aaaa a{i} aaaa"));
        }
        let want = want.join("\n");
        assert_ne!(layout(&with(&items, &[])), want);
        // rules over the header row, under it and under the last row
        assert_eq!(layout(&with(&items, &[h(46.0, 565.0, 712.0), h(46.0, 565.0, 695.0), h(46.0, 565.0, 587.0)])), want);
    }

    /// A form: a label and a value on each row, a line under each row.
    #[test]
    fn a_line_under_each_row_keeps_labels_with_their_values() {
        let mut items = Vec::new();
        let mut rules = Vec::new();
        let mut want = Vec::new();
        for i in 0..7 {
            let y = 700.0 - 22.0 * i as f32;
            let label = format!("Label{i} aaaa bbbb cccc");
            let value = format!("Value{i} aaaa bbbb cccc dddd{}", " eeee".repeat(i % 3));
            items.push(t(&label, 50.0, y));
            items.push(t(&value, 300.0, y));
            rules.push(h(46.0, 565.0, y - 6.0));
            want.push(format!("{label} {value}"));
        }
        let want = want.join("\n");
        assert_ne!(layout(&with(&items, &[])), want);
        assert_eq!(layout(&with(&items, &rules)), want);
    }

    /// A form (a page of the benchmark's form family): a title, a line of
    /// instructions, two sections of a label beside each value and a line to
    /// write on under each value only, from the value's edge to the right
    /// margin. Some values wrap, and their line is under their last line.
    /// Row by row, not the labels and then the values.
    #[test]
    fn a_line_under_each_value_keeps_labels_with_their_values() {
        let fill = "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn oooo pppp";
        let txt = |tag: &str, n: usize| format!("{tag} {}", &fill[..n]);
        let sections: [&[(usize, usize, &[usize])]; 2] = [
            &[(16, 29, &[23, 29]), (8, 33, &[]), (6, 11, &[29]), (14, 24, &[19, 7]), (9, 22, &[]), (6, 18, &[]), (14, 32, &[])],
            &[(9, 21, &[14]), (9, 22, &[]), (14, 12, &[]), (8, 22, &[])],
        ];
        let (tab, pitch) = (230.0, 22.0);
        let mut items = vec![(txt("Title", 34), 50.0, 760.0), (txt("Instructions", 79), 50.0, 732.0)];
        let mut rules = Vec::new();
        let mut want = vec![txt("Title", 34), txt("Instructions", 79)];
        let mut y = 698.0;
        let mut n = 0;
        for (s, rows) in sections.iter().enumerate() {
            let head = txt(&format!("Section{s}"), 14);
            items.push((head.clone(), 50.0, y));
            want.push(head);
            y -= pitch + 2.0;
            for &(lc, vc, wraps) in rows.iter() {
                n += 1;
                let (label, value) = (txt(&format!("L{n}"), lc), txt(&format!("V{n}"), vc));
                items.push((label.clone(), 50.0, y));
                items.push((value.clone(), tab, y));
                want.push(format!("{label} {value}"));
                for (w, &wc) in wraps.iter().enumerate() {
                    y -= 12.0;
                    let wrap = txt(&format!("V{n}w{w}"), wc);
                    items.push((wrap.clone(), tab, y));
                    want.push(wrap);
                }
                rules.push(h(tab - 2.0, 561.0, y - 2.5));
                y -= pitch;
            }
        }
        let want = want.join("\n");
        assert_ne!(layout(&with(&items, &[])), want);
        assert_eq!(layout(&with(&items, &rules)), want);
    }

    /// Twelve lines of prose beside the lines `right`, one in three on a
    /// baseline of the prose and the others between two. Returns the page's
    /// runs, its text read as two columns and the shared baselines.
    fn prose_beside(right: &[&str]) -> (Vec<(String, f32, f32)>, String, Vec<f32>) {
        let prose: Vec<String> = (0..12).map(|i| format!("P{i:02} aaaa bbbb cccc dddd eeee ffff gggg hhhh i")).collect();
        let mut items: Vec<_> = prose.iter().enumerate().map(|(i, p)| t(p, 50.0, 700.0 - 12.0 * i as f32)).collect();
        let mut shared = Vec::new();
        for (k, r) in right.iter().enumerate() {
            let on = k % 3 == 0;
            let y = 700.0 - 12.0 * k as f32 - if on { 0.0 } else { 6.0 };
            items.push(t(r, 330.0, y));
            if on {
                shared.push(y);
            }
        }
        (items, format!("{}\n{}", prose.join("\n"), right.join("\n")), shared)
    }

    /// A column of prose beside a worksheet column with a line to write on
    /// under three of its lines on the prose's baselines: three entry lines
    /// beside twelve lines of prose are not a form's rows. Two columns.
    #[test]
    fn entry_lines_of_a_worksheet_beside_prose_keep_two_columns() {
        let right: Vec<String> = (0..12).map(|k| format!("W{k:02} aaaa bbbb cccc")).collect();
        let right: Vec<&str> = right.iter().map(String::as_str).collect();
        let (items, want, shared) = prose_beside(&right);
        let rules: Vec<Rule> = shared[..3].iter().map(|&y| h(330.0, 561.0, y - 3.0)).collect();
        assert_eq!(layout(&with(&items, &[])), want);
        assert_eq!(layout(&with(&items, &rules)), want);
    }

    /// A column of prose beside a drawing: horizontal strokes of the drawing
    /// every 6 points, under the baselines of its labels too. Two columns.
    #[test]
    fn strokes_of_a_drawing_beside_prose_keep_two_columns() {
        let right: Vec<String> = (0..8).map(|k| format!("Fig{k} aaaa bbbb")).collect();
        let right: Vec<&str> = right.iter().map(String::as_str).collect();
        let (items, want, _) = prose_beside(&right);
        let rules: Vec<Rule> = (0..26).map(|k| h(325.0, 540.0, 703.0 - 6.0 * k as f32)).collect();
        assert_eq!(layout(&with(&items, &[])), want);
        assert_eq!(layout(&with(&items, &rules)), want);
    }

    /// Review-5-1 finding 1: a table of a name and a code a row, set in two
    /// halves side by side, a header row over each half and a rule under
    /// each row of each half. Each half has its own rule under the text at
    /// each edge of the gutter, and the names and codes of a half have their
    /// own rule across their gap: no line to write on. Half by half.
    #[test]
    fn a_ruled_table_in_two_halves_reads_half_by_half() {
        // 9pt text, 5.4 a character (Courier)
        let mut p = PageRuns::default();
        let mut put = |s: &str, x: f32, y: f32, right: bool| {
            let w = s.chars().count() as f32 * 5.4;
            let x0 = if right { x - w } else { x };
            let start = p.text.len() as u32;
            p.text.push_str(s);
            p.runs.push(Run { start, end: p.text.len() as u32, x0, y0: y, x1: x0 + w, y1: y, size: 9.0, space: 2.25 });
        };
        let pitch = 14.0;
        let mut rules = Vec::new();
        let mut want = vec!["Country Code Country Code".to_string()];
        for (half, x) in [50.0f32, 320.0].into_iter().enumerate() {
            put("Country", x, 700.0 + pitch, false);
            put("Code", x + 230.0, 700.0 + pitch, true);
            rules.push(h(x, x + 230.0, 700.0 + pitch - 3.0));
            for k in 0..20 {
                let (y, n) = (700.0 - pitch * k as f32, half * 20 + k + 1);
                let (name, code) = (format!("N{n:02} {}", "aaaa bbbb cccc dddd"[..6 + (n * 3) % 9].trim_end()), format!("+{}", (n * 37) % 900 + 10));
                put(&name, x, y, false);
                put(&code, x + 230.0, y, true);
                rules.push(h(x, x + 230.0, y - 3.0));
                want.push(format!("{name} {code}"));
            }
        }
        p.rules = merge_rules(rules, &[0.0, 0.0, 612.0, 792.0]);
        assert_eq!(layout(&p), want.join("\n"));
    }

    /// Review-5-1 finding 1: a menu in two columns, a dish and its price a
    /// line, a hairline under each line. Column by column.
    #[test]
    fn a_menu_in_two_ruled_columns_reads_column_by_column() {
        let mut items = Vec::new();
        let mut rules = Vec::new();
        let mut want = Vec::new();
        for (half, x) in [50.0f32, 320.0].into_iter().enumerate() {
            for k in 0..18 {
                let (y, n) = (700.0 - 16.0 * k as f32, half * 18 + k + 1);
                let (dish, price) = (format!("Dish{n:02} {}", "aaaa bbbb cccc dddd eeee"[..10 + (n * 5) % 12].trim_end()), format!("{}.50", (n * 13) % 40 + 5));
                items.extend([t(&dish, x, y), tr(&price, x + 240.0, y)]);
                rules.push(h(x, x + 240.0, y - 4.0));
                want.push(format!("{dish} {price}"));
            }
        }
        assert_eq!(layout(&with(&items, &rules)), want.join("\n"));
    }

    /// Review-5-1 finding 1: boxed cards of two lines, three to a row, six
    /// rows. Each card reads whole.
    #[test]
    fn boxed_cards_in_three_columns_read_card_by_card() {
        let mut items = Vec::new();
        let mut rules = Vec::new();
        let mut cards = Vec::new();
        for r in 0..6 {
            let top = 700.0 - 50.0 * r as f32;
            for k in 0..3 {
                let (x, n) = (50.0 + 180.0 * k as f32, r * 3 + k + 1);
                let card: Vec<String> = (1..=2).map(|l| format!("C{n}l{l} {}", "aaaa bbbb cccc dddd"[..12 + (n + l) % 6].trim_end())).collect();
                for (l, s) in card.iter().enumerate() {
                    items.push(t(s, x + 8.0, top - 12.0 * l as f32));
                }
                rules.extend(boxed(x, top - 20.0, x + 160.0, top + 13.0));
                cards.push(card.join("\n"));
            }
        }
        let out = layout(&with(&items, &rules));
        for c in cards {
            assert!(out.contains(&c), "{out}");
        }
    }

    /// Review-5-1 finding 1: two short columns of three headings, a hairline
    /// under each heading across its column and a line of text under it.
    /// Column by column.
    #[test]
    fn headings_with_a_line_under_each_in_two_columns_read_column_by_column() {
        let mut items = Vec::new();
        let mut rules = Vec::new();
        let mut want = Vec::new();
        for (k, x) in [50.0f32, 320.0].into_iter().enumerate() {
            let mut y = 700.0;
            for p in 0..3 {
                let (head, line) = (format!("Head{k}{p} aaaa"), format!("h{k}{p}l0 aaaa bbbb cccc dddd e"));
                items.extend([t(&head, x, y), t(&line, x, y - 14.0)]);
                rules.push(h(x, x + 230.0, y - 4.0));
                want.extend([head, line]);
                y -= 36.0;
            }
        }
        assert_eq!(layout(&with(&items, &rules)), want.join("\n"));
    }

    /// Review-5-1 finding 1: 24 lines of prose beside a ruled table of an
    /// item and an amount a row, on the prose's baselines, a rule under
    /// each row: a column of prose is not a form's labels. Two columns.
    #[test]
    fn prose_beside_a_ruled_table_keeps_two_columns() {
        let mut items = Vec::new();
        let mut rules = Vec::new();
        let mut prose = Vec::new();
        let mut table = Vec::new();
        for k in 0..24 {
            let y = 700.0 - 12.0 * k as f32;
            let p = format!("P{:02} {}", k + 1, "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii"[..36 - (k * 5) % 4].trim_end());
            let (item, amount) = (format!("T{:02} {}", k + 1, "aaaa bbbb cccc"[..10 + (k * 3) % 5].trim_end()), format!("{}.00", (k * 37 + 11) % 900 + 100));
            items.extend([t(&p, 50.0, y), t(&item, 330.0, y), tr(&amount, 560.0, y)]);
            rules.push(h(330.0, 560.0, y - 3.0));
            prose.push(p);
            table.push(format!("{item} {amount}"));
        }
        let want = format!("{}\n{}", prose.join("\n"), table.join("\n"));
        assert_eq!(layout(&with(&items, &[])), want);
        assert_eq!(layout(&with(&items, &rules)), want);
    }

    /// Runs of Courier, (text, x, y, size): 0.6 of the size per character
    /// wide, as the crafted pages of the reviews set them.
    fn courier(items: &[(String, f32, f32, f32)], rules: Vec<Rule>) -> PageRuns {
        let mut p = PageRuns::default();
        for (s, x, y, size) in items {
            let start = p.text.len() as u32;
            p.text.push_str(s);
            let w = s.chars().count() as f32 * 0.6 * size;
            p.runs.push(Run { start, end: p.text.len() as u32, x0: *x, y0: *y, x1: *x + w, y1: *y, size: *size, space: size / 4.0 });
        }
        p.rules = merge_rules(rules, &[0.0, 0.0, 612.0, 792.0]);
        p
    }

    /// `n` characters of filler after `tag`, no trailing space.
    fn filler(tag: &str, n: usize) -> String {
        let s = format!("{tag} aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj");
        s[..n].trim_end().to_string()
    }

    /// Columns of a name at the left and a number at the right of each line,
    /// a drawn leader from the name to the number `dy` from the baseline.
    /// Returns the page and its text read column by column.
    fn leader_columns(cols: usize, rows: usize, (x0, w, gap): (f32, f32, f32), pitch: f32, size: f32, dy: f32, tag: &str) -> (PageRuns, String) {
        let cw = 0.6 * size;
        let (mut items, mut rules, mut want) = (Vec::new(), Vec::new(), Vec::new());
        for c in 0..cols {
            let x = x0 + c as f32 * (w + gap);
            for k in 0..rows {
                let (y, n) = (700.0 - pitch * k as f32, c * rows + k + 1);
                let name = filler(&format!("{tag}{n:02}"), 10 + (n * 5) % 8);
                let num = format!("{}", n * 3 + 1);
                let (nw, vw) = (name.len() as f32 * cw, num.len() as f32 * cw);
                rules.push(h(x + nw + 3.0, x + w - vw - 3.0, y + dy));
                want.push(format!("{name} {num}"));
                items.extend([(name, x, y, size), (num, x + w - vw, y, size)]);
            }
        }
        (courier(&items, rules), want.join("\n"))
    }

    /// Review-5-2 finding 1: a menu in two columns, a drawn leader from each
    /// dish to its price a point under the baseline. A leader runs from text
    /// to text on its own side of the gap and is not a line to write on.
    /// Column by column.
    #[test]
    fn a_menu_in_two_columns_with_leaders_reads_column_by_column() {
        let (p, want) = leader_columns(2, 18, (50.0, 240.0, 30.0), 16.0, 10.0, -1.0, "Dish");
        assert_eq!(layout(&p), want);
    }

    /// Review-5-3 finding 1: leaders drawn from one tab stop past the longest
    /// name, so they start up to 5 em after a short name. Column by column.
    #[test]
    fn leaders_from_one_tab_stop_read_column_by_column() {
        for (cols, rows, (x0, w, gap), pitch, size, tag) in [(2, 18, (50.0, 240.0, 30.0), 16.0, 10.0, "Dish"), (3, 30, (40.0, 160.0, 24.0), 12.0, 9.0, "Sec")] {
            let cw = 0.6 * size;
            let (mut items, mut rules, mut want) = (Vec::new(), Vec::new(), Vec::new());
            for c in 0..cols {
                let x = x0 + c as f32 * (w + gap);
                for k in 0..rows {
                    let (y, n) = (700.0 - pitch * k as f32, c * rows + k + 1);
                    let name = filler(&format!("{tag}{n:02}"), 10 + (n * 5) % 8);
                    let num = format!("{}", n * 3 + 1);
                    let vw = num.len() as f32 * cw;
                    rules.push(h(x + 17.0 * cw + 6.0, x + w - vw - 3.0, y - 1.0));
                    want.push(format!("{name} {num}"));
                    items.extend([(name, x, y, size), (num, x + w - vw, y, size)]);
                }
            }
            assert_eq!(layout(&courier(&items, rules)), want.join("\n"), "{tag}");
        }
    }

    /// Review-5-2 finding 1: a contents list in three columns, a leader from
    /// each entry to its page number. Once the first column is cut off, the
    /// other two still see its leaders. Column by column.
    #[test]
    fn a_contents_list_in_three_columns_with_leaders_reads_column_by_column() {
        let (p, want) = leader_columns(3, 30, (40.0, 160.0, 24.0), 12.0, 9.0, -0.5, "Sec");
        assert_eq!(layout(&p), want);
    }

    /// Review-5-2 finding 1: two columns of four headings, a short accent
    /// rule under each heading where its column starts and a line of text
    /// under it. Column by column.
    #[test]
    fn headings_with_a_short_rule_under_each_in_two_columns_read_column_by_column() {
        let (mut items, mut rules, mut want) = (Vec::new(), Vec::new(), Vec::new());
        for (k, x) in [50.0f32, 320.0].into_iter().enumerate() {
            let mut y = 700.0;
            for p in 0..4 {
                let (head, line) = (filler(&format!("Head{k}{p}"), 12), filler(&format!("h{k}{p}l0"), 30));
                rules.push(h(x, x + 40.0, y - 4.0));
                want.extend([head.clone(), line.clone()]);
                items.extend([(head, x, y, 11.0), (line, x, y - 14.0, 9.0)]);
                y -= 36.0;
            }
        }
        assert_eq!(layout(&courier(&items, rules)), want.join("\n"));
    }

    /// A bank statement: the customer's address beside a boxed account summary
    /// of a label and a value per row, which starts beside the address's last
    /// line; a message and the table under them.
    #[test]
    fn a_boxed_block_beside_an_address_is_a_column() {
        let mut items = vec![
            t("BK aaaa bbbb cc", 50.0, 780.0),
            tr("ST aaaa bbbb cccc dddd", 561.0, 780.0),
            t("BA0 aaaa bbbb cccc dddd eeee ffff", 50.0, 764.0),
            tr("SP aaaa bb", 561.0, 766.0),
            t("CU0 aaaa bbbb cccc dddd eee", 50.0, 720.0),
            t("CU1 aaaa bbbb cccc ddd", 50.0, 707.0),
            t("CU2 aaaa bbbb cc", 50.0, 694.0),
        ];
        let labels = ["SL0 aaaa b", "SL1 aaaa bbb", "SL2 aaaa bbbb ccc", "SL3 aaaa b", "SL4 aaaa bbbb cccc", "SL5 aaaa bbbb cccc"];
        let values = ["SV0 aa", "SV1 aaa", "SV2 aaaa", "SV3 aaaa b", "SV4 aaaa b", "SV5 aa"];
        let mut summary = Vec::new();
        for i in 0..6 {
            let y = 694.0 - 13.0 * i as f32;
            items.push(t(labels[i], 340.0, y));
            items.push(tr(values[i], 561.0, y));
            summary.push(format!("{} {}", labels[i], values[i]));
        }
        let ms = "MS0 aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn oooo pppp";
        items.push(t(ms, 50.0, 600.0));
        items.extend([t("Hd", 50.0, 570.0), t("He aaaa bb", 120.0, 570.0), tr("Hf a", 420.0, 570.0), tr("Hg aa", 490.0, 570.0), tr("Hh aaa", 561.0, 570.0)]);
        let mut table = vec!["Hd He aaaa bb Hf a Hg aa Hh aaa".to_string()];
        for i in 0..5 {
            let y = 554.0 - 16.0 * i as f32;
            let x = format!("x{i} aaaa bbbb cccc{}", " dddd".repeat(i % 3));
            items.extend([t(&format!("d{i} aaaa"), 50.0, y), t(&x, 120.0, y), tr(&format!("m{i} aaa"), 420.0, y), tr(&format!("z{i} aaaa"), 561.0, y)]);
            table.push(format!("d{i} aaaa {x} m{i} aaa z{i} aaaa"));
        }
        let plain = layout(&with(&items, &[]));
        assert!(plain.contains("CU2 aaaa bbbb cc SL0"), "{plain}");
        let boxed_text = layout(&with(&items, &boxed(334.0, 625.0, 567.0, 705.0)));
        let want = ["CU0 aaaa bbbb cccc dddd eee", "CU1 aaaa bbbb cccc ddd", "CU2 aaaa bbbb cc"].join("\n") + "\n" + &summary.join("\n") + "\n" + ms + "\n" + &table.join("\n");
        assert!(boxed_text.ends_with(&want), "{boxed_text}");
    }

    /// A grid whose cells are one line each: read row by row with the rules as
    /// without them.
    #[test]
    fn a_grid_of_single_line_cells_reads_row_by_row() {
        let mut items = Vec::new();
        let mut rules = vec![h(46.0, 300.0, 712.0)];
        for r in 0..5 {
            let y = 700.0 - 18.0 * r as f32;
            items.push(t("North", 50.0, y));
            items.push(t("Widget", 110.0, y));
            items.push(t("1234", 180.0, y));
            items.push(t("56.78", 230.0, y));
            rules.push(h(46.0, 300.0, y - 6.0));
        }
        for x in [46.0, 105.0, 175.0, 225.0, 300.0] {
            rules.push(v(x, 694.0 - 72.0, 712.0));
        }
        let want = ["North Widget 1234 56.78"; 5].join("\n");
        assert_eq!(layout(&with(&items, &[])), want);
        assert_eq!(layout(&with(&items, &rules)), want);
    }

    /// A grid row whose first cell has two lines stays a row, read line by
    /// line across its cells as without rules (reading such cells one after
    /// the other cut figures and form boxes into fragments).
    #[test]
    fn a_grid_row_with_a_two_line_cell_stays_a_row() {
        let items = vec![
            t("Name aaaa", 50.0, 700.0),
            t("Value bbbb", 250.0, 700.0),
            t("Alpha aaaa bbbb cccc", 50.0, 680.0),
            t("Beta value", 250.0, 680.0),
            t("alpha continued", 50.0, 668.0),
            t("Gamma aaaa", 50.0, 648.0),
            t("Delta value", 250.0, 648.0),
        ];
        let rules = [h(46.0, 400.0, 712.0), h(46.0, 400.0, 692.0), h(46.0, 400.0, 660.0), h(46.0, 400.0, 640.0), v(46.0, 640.0, 712.0), v(240.0, 640.0, 712.0), v(400.0, 640.0, 712.0)];
        let want = lines(&["Name aaaa Value bbbb", "Alpha aaaa bbbb cccc Beta value", "alpha continued", "Gamma aaaa Delta value"]);
        assert_eq!(layout(&with(&items, &[])), want);
        assert_eq!(layout(&with(&items, &rules)), want);
    }

    /// Two columns in a frame, a rule in the gutter: the frame crosses the
    /// gutter's rule only at its ends, so the page reads as without rules.
    #[test]
    fn a_vertical_rule_inside_a_frame_changes_nothing() {
        let mut items = Vec::new();
        for i in 0..6 {
            let y = 700.0 - 12.0 * i as f32;
            items.push(t(&format!("left{i} aaaa bbbb cccc dddd eeee"), 50.0, y));
            items.push(t(&format!("right{i} aaaa bbbb cccc dddd eeee"), 320.0, y));
        }
        let mut rules = boxed(40.0, 620.0, 572.0, 720.0).to_vec();
        rules.push(v(306.0, 620.0, 720.0));
        let plain = layout(&with(&items, &[]));
        assert!(plain.starts_with("left0"));
        assert_eq!(layout(&with(&items, &rules)), plain);
    }

    /// A heading over two columns, underlined across the gutter: an underline
    /// is not a rule across the gutter.
    #[test]
    fn an_underlined_heading_changes_nothing() {
        let mut items = vec![t("A HEADING ACROSS BOTH OF THE COLUMNS HERE AAAA BBBB CCCC", 160.0, 730.0)];
        for i in 0..6 {
            let y = 700.0 - 12.0 * i as f32;
            items.push(t(&format!("left{i} aaaa bbbb cccc dddd eeee"), 50.0, y));
            items.push(t(&format!("right{i} aaaa bbbb cccc dddd eeee"), 320.0, y));
        }
        let plain = layout(&with(&items, &[]));
        assert!(plain.contains("left5\u{20}aaaa bbbb cccc dddd eeee\nright0"), "{plain}");
        // the heading's run is 56 characters, 280 wide; its underline 1.5 under the baseline
        assert_eq!(layout(&with(&items, &[h(160.0, 440.0, 728.5)])), plain);
        // a rule at the same height but past the heading's ends is a rule across the gutter
        let walled = layout(&with(&items, &[h(40.0, 572.0, 715.0)]));
        assert_eq!(walled, plain, "a rule over both columns, above their text, stops no cut");
    }

    /// Two columns with a footer line under a bar across the page: the bar
    /// has one line under it, and the columns are still cut.
    #[test]
    fn a_bar_over_a_footer_line_stops_no_cut() {
        let mut items = Vec::new();
        for i in 0..6 {
            let y = 700.0 - 12.0 * i as f32;
            items.push(t(&format!("left{i} aaaa bbbb cccc dddd eeee"), 50.0, y));
            items.push(t(&format!("right{i} aaaa bbbb cccc dddd eeee"), 320.0, y));
        }
        items.push(t("Cat. No. 10231X", 50.0, 610.0));
        items.push(tr("Form W-9 (Rev. 3-2024)", 560.0, 610.0));
        let plain = layout(&with(&items, &[]));
        assert!(plain.starts_with("left0") && plain.contains("left5 aaaa bbbb cccc dddd eeee\nright0"), "{plain}");
        assert_eq!(layout(&with(&items, &[h(46.0, 565.0, 622.0)])), plain);
    }

    /// Two columns of prose, `n` lines each from `top`, 12 apart.
    fn two_columns(tag: (&str, &str), top: f32, n: usize) -> Vec<(String, f32, f32)> {
        let mut items = Vec::new();
        for i in 0..n {
            let y = top - 12.0 * i as f32;
            items.push(t(&format!("{}{i} aaaa bbbb cccc dddd eeee", tag.0), 50.0, y));
            items.push(t(&format!("{}{i} aaaa bbbb cccc dddd eeee", tag.1), 320.0, y));
        }
        items
    }

    /// The lines of `tag` 0 to `n`, one after the other.
    fn column(tag: &str, n: usize) -> Vec<String> {
        (0..n).map(|i| format!("{tag}{i} aaaa bbbb cccc dddd eeee")).collect()
    }

    /// Review-3-1 finding 1: a running header over the left column only, a
    /// rule under it across the page and a column rule hanging from that
    /// rule. The rule meets the column rule at its end, with no text over it
    /// on the right: the columns stay columns, not rows read across.
    #[test]
    fn a_column_rule_hanging_from_a_header_rule_keeps_the_columns() {
        let mut items = vec![t("Smith and Jones", 50.0, 730.0)];
        items.extend(two_columns(("left", "right"), 700.0, 12));
        let want = ["Smith and Jones".to_string()].into_iter().chain(column("left", 12)).chain(column("right", 12)).collect::<Vec<_>>().join("\n");
        assert_eq!(layout(&with(&items, &[])), want);
        assert_eq!(layout(&with(&items, &[h(46.0, 565.0, 718.0), v(306.0, 560.0, 718.0)])), want);
        // the header at the right only
        let mut items = vec![t("Journal of Things 117", 320.0, 730.0)];
        items.extend(two_columns(("left", "right"), 700.0, 12));
        let ruled = layout(&with(&items, &[h(46.0, 565.0, 718.0), v(306.0, 560.0, 718.0)]));
        assert!(ruled.contains(&column("left", 12).join("\n")), "{ruled}");
        assert!(ruled.contains(&column("right", 12).join("\n")), "{ruled}");
    }

    /// Review-3-1 finding 1: a heading over the left side of a framed block
    /// of two columns with a rule between them. The frame's top edge has no
    /// text over it on the right, so it doesn't make the columns rows.
    #[test]
    fn a_heading_over_a_framed_pair_of_columns_keeps_the_columns() {
        let mut items = vec![t("Heading of the box", 50.0, 730.0)];
        items.extend(two_columns(("left", "right"), 700.0, 8));
        let want = ["Heading of the box".to_string()].into_iter().chain(column("left", 8)).chain(column("right", 8)).collect::<Vec<_>>().join("\n");
        assert_eq!(layout(&with(&items, &[])), want);
        let mut rules = boxed(40.0, 610.0, 572.0, 715.0).to_vec();
        rules.push(v(306.0, 610.0, 715.0));
        assert_eq!(layout(&with(&items, &rules)), want);
    }

    /// Review-3-1 finding 2: a table with a box round one of its columns
    /// (every line in the box has its partner on both sides, and the table
    /// goes on past the box). The rows stay rows.
    #[test]
    fn a_box_round_one_column_of_a_table_keeps_the_rows() {
        let mut items = Vec::new();
        let mut want = Vec::new();
        for i in 0..6 {
            let y = 700.0 - 14.0 * i as f32;
            let d = format!("d{i} aaaa bbbb cccc dddd{}", " eeee".repeat(i % 3));
            items.extend([t(&d, 50.0, y), tr(&format!("m{i} aaaa"), 420.0, y), tr(&format!("z{i} aaaa b"), 561.0, y)]);
            want.push(format!("{d} m{i} aaaa z{i} aaaa b"));
        }
        let want = want.join("\n");
        assert_eq!(layout(&with(&items, &[])), want);
        assert_eq!(layout(&with(&items, &boxed(358.0, 625.0, 427.0, 712.0))), want);
    }

    /// `n` lines `{tag}{i} {words}` at `x`, from `top` down by `lead`.
    fn tagged_lines(tag: &str, x: f32, top: f32, lead: f32, n: usize, words: &str) -> Vec<(String, f32, f32)> {
        (0..n).map(|i| (format!("{tag}{i} {words}"), x, top - lead * i as f32)).collect()
    }

    fn texts(items: &[(String, f32, f32)]) -> Vec<String> {
        items.iter().map(|i| i.0.clone()).collect()
    }

    const P45: &str = "aaaa bbbb cccc dddd eeee ffff gggg hhhh ii";
    const P40: &str = "aaaa bbbb cccc dddd eeee ffff gggg hh";
    const P30: &str = "aaaa bbbb cccc dddd eeee ff";

    /// Review-3-2 finding 1, the shape of p17 page 29 (Table 3-1): a
    /// header row over a rule, two boxes of running text split by a rule,
    /// full-width notes, then three columns. The header row reads on one
    /// line, then each box, the notes and each column in turn.
    #[test]
    fn a_two_box_table_over_three_columns_reads_box_by_box() {
        let head = vec![t("HeadL Tests one", 50.0, 585.0), t("HeadR Tests two", 330.0, 585.0)];
        let (bl, br) = (tagged_lines("boxL", 50.0, 565.0, 12.0, 14, P45), tagged_lines("boxR", 330.0, 565.0, 12.0, 8, P40));
        let notes: Vec<(String, f32, f32)> = (0..3).map(|i| (format!("note{i} aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn oooo pppp qqqq rrrr"), 50.0, 270.0 - 12.0 * i as f32)).collect();
        let cols: Vec<Vec<(String, f32, f32)>> = [("c1.", 42.0), ("c2.", 230.0), ("c3.", 418.0)].iter().map(|&(tag, x)| tagged_lines(tag, x, 170.0, 12.0, 7, P30)).collect();
        let items: Vec<(String, f32, f32)> = [head, bl.clone(), br.clone(), notes.clone()].into_iter().chain(cols.iter().cloned()).flatten().collect();
        let mut want = vec!["HeadL Tests one HeadR Tests two".to_string()];
        for part in [&bl, &br, &notes].into_iter().chain(cols.iter()) {
            want.extend(texts(part));
        }
        assert_eq!(layout(&with(&items, &[h(42.0, 570.0, 578.0), v(317.0, 281.0, 594.0)])), want.join("\n"));
    }

    /// Review-3-2 finding 3: a heading over each of two columns of running
    /// text, a rule under the headings and a column rule under that rule.
    /// The columns read one after the other under their headings, as with
    /// no rules.
    #[test]
    fn headings_over_a_rule_and_a_column_rule_keep_the_columns() {
        let mut items = vec![t("HeadL Tests one", 50.0, 585.0), t("HeadR Tests two", 330.0, 585.0)];
        items.extend(tagged_lines("boxL", 50.0, 565.0, 12.0, 30, P45));
        items.extend(tagged_lines("boxR", 330.0, 565.0, 12.0, 30, P40));
        let plain = layout(&with(&items, &[]));
        assert!(plain.starts_with("HeadL Tests one\nboxL0"), "{plain}");
        assert_eq!(layout(&with(&items, &[h(42.0, 570.0, 578.0), v(317.0, 200.0, 594.0)])), plain);
    }

    /// Review-3-1 finding 1, still open after review 3-2: two stories over
    /// two others, a column rule between them and a rule across between
    /// the pairs. Each story reads whole, the upper pair first.
    #[test]
    fn two_stories_over_two_others_read_story_by_story() {
        let w = "aaaa bbbb cccc dddd eeee ffff";
        let parts = [tagged_lines("TL", 50.0, 700.0, 12.0, 6, w), tagged_lines("TR", 320.0, 700.0, 12.0, 6, w), tagged_lines("BL", 50.0, 600.0, 12.0, 6, w), tagged_lines("BR", 320.0, 600.0, 12.0, 6, w)];
        let items: Vec<(String, f32, f32)> = parts.iter().flatten().cloned().collect();
        let want: Vec<String> = parts.iter().flat_map(|p| texts(p)).collect();
        assert_eq!(layout(&with(&items, &[v(306.0, 520.0, 720.0), h(40.0, 572.0, 622.0)])), want.join("\n"));
    }

    /// Review-3-2 finding 1, crafted: a ruled grid of prose cells narrower
    /// than the paragraphs round it. Each cell reads whole, row by row.
    #[test]
    fn a_ruled_grid_of_prose_cells_reads_cell_by_cell() {
        let para = |tag: &str, top: f32| -> Vec<(String, f32, f32)> { (0..3).map(|i| (format!("{tag}{i} aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn oooo pppp qqqq rrrr"), 50.0, top - 12.0 * i as f32)).collect() };
        let mut items = para("para", 760.0);
        let mut want = texts(&items);
        let mut rules = Vec::new();
        for row in 0..3 {
            let top = 700.0 - 64.0 * row as f32;
            for (c, x, n, w) in [('A', 90.0, 2, "aaaa bbbb"), ('B', 200.0, 4, "aaaa bbbb cccc dddd"), ('C', 360.0, 3, "aaaa bbbb cccc dddd")] {
                let cell = tagged_lines(&format!("r{row}{c}"), x, top, 12.0, n, w);
                want.extend(texts(&cell));
                items.extend(cell);
            }
            rules.push(h(84.0, 520.0, top + 12.0));
        }
        rules.push(h(84.0, 520.0, 700.0 - 64.0 * 3.0 + 12.0));
        rules.extend([84.0, 194.0, 354.0, 520.0].map(|x| v(x, 520.0, 712.0)));
        let after = para("after", 490.0);
        want.extend(texts(&after));
        items.extend(after);
        assert_eq!(layout(&with(&items, &rules)), want.join("\n"));
    }

    /// Review-3-2 finding 2: p17 page 113, the sample tax table, from the
    /// page's runs and rules over the big table. The table's frame, a rule
    /// between the incomes and the filing statuses, three short rules in its
    /// header and a box round one amount. Each income range is read with its
    /// four amounts, as with no rules.
    #[test]
    fn the_sample_tax_table_of_p17_keeps_its_rows() {
        let page: &[(&str, f32, f32, f32, f32)] = &[
            ("2025", 46.0, 736.6, 78.3, 14.0), ("T", 46.0, 720.6, 54.6, 14.0), ("ax T", 52.8, 720.6, 80.9, 14.0), ("able", 79.1, 720.6, 107.7, 14.0),
            ("CAUTION", 133.4, 718.3, 161.1, 5.4), ("!", 144.0, 725.3, 150.4, 19.0), ("See ", 169.6, 742.6, 183.7, 7.0), ("Line ", 184.6, 742.6, 199.4, 7.0),
            ("16 ", 200.2, 742.6, 209.7, 7.0), ("in ", 210.6, 742.6, 217.7, 7.0), ("the ", 218.5, 742.6, 229.9, 7.0), ("Instructions ", 230.7, 742.6, 267.9, 7.0),
            ("for ", 268.8, 742.6, 278.4, 7.0), ("Form ", 279.3, 742.6, 296.9, 7.0), ("1040 ", 297.7, 742.6, 315.0, 7.0), ("to ", 315.8, 742.6, 323.4, 7.0),
            ("see ", 324.2, 742.6, 337.2, 7.0), ("if ", 338.0, 742.6, 343.2, 7.0), ("you ", 344.0, 742.6, 356.7, 7.0), ("must ", 357.6, 742.6, 374.4, 7.0),
            ("use ", 375.2, 742.6, 388.1, 7.0), ("the T", 169.6, 735.1, 185.3, 7.0), ("ax T", 184.4, 735.1, 197.7, 7.0), ("able below to figure your tax.", 196.8, 735.1, 284.5, 7.0),
            ("At ", 397.3, 723.8, 406.0, 6.8), ("Least", 397.3, 716.8, 414.4, 6.8), ("But ", 420.4, 723.8, 433.3, 6.8), ("Less ", 420.4, 716.8, 436.9, 6.8),
            ("Than", 420.4, 709.8, 435.9, 6.8), ("Single", 453.4, 723.8, 472.7, 6.8), ("Married ", 479.5, 723.8, 505.3, 6.8), ("filing", 479.5, 716.8, 494.1, 6.8),
            ("jointly*", 479.5, 709.8, 500.8, 6.8), ("Married ", 507.6, 723.8, 533.4, 6.8), ("filing", 507.6, 716.8, 522.1, 6.8), ("sepa-", 507.6, 709.8, 525.4, 6.8),
            ("rately", 507.6, 702.8, 524.6, 6.8), ("Head ", 535.8, 723.8, 554.4, 6.8), ("of a ", 535.8, 716.8, 549.5, 6.8), ("house-", 535.8, 709.8, 557.5, 6.8),
            ("hold", 535.8, 702.8, 549.3, 6.8), ("Your ", 479.1, 690.3, 499.3, 7.7), ("tax ", 499.8, 690.3, 513.7, 7.7), ("is-", 514.2, 690.3, 528.5, 7.7),
            ("25,200", 396.8, 680.8, 419.6, 7.7), ("25,250", 396.8, 673.1, 419.6, 7.7), ("25,300", 396.8, 665.4, 419.6, 7.7), ("25,350", 396.8, 657.7, 419.6, 7.7),
            ("2,789", 453.6, 680.8, 473.5, 7.7), ("2,795", 453.6, 673.1, 473.5, 7.7), ("2,801", 453.6, 665.4, 473.5, 7.7), ("2,807", 453.6, 657.7, 473.5, 7.7),
            ("Sample T", 394.4, 737.2, 439.3, 9.7), ("able", 438.2, 737.2, 458.3, 9.7), ("25,250", 424.4, 680.8, 447.3, 7.7), ("25,300", 424.4, 673.1, 447.3, 7.7),
            ("25,350", 424.4, 665.4, 447.3, 7.7), ("25,400", 424.4, 657.7, 447.3, 7.7), ("2,550", 482.7, 680.8, 502.6, 7.7), ("2,556", 482.7, 673.1, 502.6, 7.7),
            ("2,568", 482.7, 657.7, 502.6, 7.7), ("2,789", 511.0, 680.8, 530.9, 7.7), ("2,795", 511.0, 673.1, 530.9, 7.7), ("2,801", 511.0, 665.4, 530.9, 7.7),
            ("2,807", 511.0, 657.7, 530.9, 7.7), ("2,687", 537.7, 680.8, 557.7, 7.7), ("2,693", 537.7, 673.1, 557.7, 7.7), ("2,699", 537.7, 665.4, 557.7, 7.7),
            ("2,705", 537.7, 657.7, 557.7, 7.7), ("2,562", 482.7, 665.4, 502.6, 7.7), ("Example. ", 131.9, 698.5, 164.4, 7.0), ("A ", 165.0, 698.5, 171.3, 7.0),
            ("married ", 171.9, 698.5, 197.2, 7.0), ("couple ", 197.7, 698.5, 220.2, 7.0), ("are ", 220.7, 698.5, 232.3, 7.0), ("filing ", 232.9, 698.5, 248.9, 7.0),
            ("a ", 249.5, 698.5, 255.0, 7.0), ("joint ", 255.6, 698.5, 270.1, 7.0), ("return. ", 270.6, 698.5, 292.3, 7.0), ("Their ", 292.8, 698.5, 310.3, 7.0),
            ("taxable ", 310.9, 698.5, 335.0, 7.0), ("income ", 335.5, 698.5, 359.8, 7.0), ("on ", 360.3, 698.5, 369.8, 7.0), ("Form ", 370.4, 698.5, 388.1, 7.0),
            ("1040, ", 131.9, 691.0, 151.1, 7.0), ("line ", 151.7, 691.0, 164.2, 7.0), ("15, ", 164.7, 691.0, 176.2, 7.0), ("is ", 176.7, 691.0, 183.5, 7.0),
            ("$25,300. ", 184.0, 691.0, 212.9, 7.0), ("First, ", 213.5, 691.0, 230.6, 7.0), ("they ", 231.1, 691.0, 245.8, 7.0), ("find ", 246.3, 691.0, 259.4, 7.0),
            ("the ", 259.9, 691.0, 271.3, 7.0), ("$25,300-25,350 ", 271.8, 691.0, 323.7, 7.0), ("taxable ", 324.3, 691.0, 348.4, 7.0), ("income ", 348.9, 691.0, 373.2, 7.0),
            ("line. ", 373.7, 691.0, 388.1, 7.0), ("Next, ", 131.9, 683.5, 149.8, 7.0), ("they ", 150.2, 683.5, 164.9, 7.0), ("find ", 165.3, 683.5, 178.3, 7.0),
            ("the ", 178.7, 683.5, 190.1, 7.0), ("column ", 190.5, 683.5, 214.8, 7.0), ("for ", 215.2, 683.5, 224.9, 7.0), ("married ", 225.3, 683.5, 250.6, 7.0),
            ("filing ", 251.0, 683.5, 267.1, 7.0), ("jointly ", 267.5, 683.5, 287.0, 7.0), ("and ", 287.4, 683.5, 300.8, 7.0), ("read ", 301.2, 683.5, 316.8, 7.0),
            ("down ", 317.2, 683.5, 335.6, 7.0), ("the ", 336.0, 683.5, 347.4, 7.0), ("column. ", 347.8, 683.5, 374.0, 7.0), ("The ", 374.4, 683.5, 388.1, 7.0),
            ("amount ", 131.9, 676.0, 156.8, 7.0), ("shown ", 158.4, 676.0, 180.2, 7.0), ("where ", 181.7, 676.0, 202.3, 7.0), ("the ", 203.9, 676.0, 215.3, 7.0),
            ("taxable ", 216.8, 676.0, 240.9, 7.0), ("income ", 242.5, 676.0, 266.8, 7.0), ("line ", 268.3, 676.0, 280.9, 7.0), ("and ", 282.4, 676.0, 295.8, 7.0),
            ("filing ", 297.4, 676.0, 313.4, 7.0), ("status ", 315.0, 676.0, 335.2, 7.0), ("column ", 336.8, 676.0, 361.0, 7.0), ("meet ", 362.6, 676.0, 379.8, 7.0),
            ("is ", 381.3, 676.0, 388.1, 7.0), ("$2,562. This is the tax amount they should enter in the entry space on Form 1040, ", 131.9, 668.5, 388.1, 7.0), ("line 16.", 131.9, 661.0, 154.2, 7.0),
        ];
        let mut p = PageRuns::default();
        for &(s, x0, y, x1, size) in page {
            let start = p.text.len() as u32;
            p.text.push_str(s);
            p.runs.push(Run { start, end: p.text.len() as u32, x0, y0: y, x1, y1: y, size, space: size * 0.25 });
        }
        let rows = ["25,200 25,250 2,789 2,550 2,789 2,687", "25,250 25,300 2,795 2,556 2,795 2,693", "25,300 25,350 2,801 2,562 2,801 2,699", "25,350 25,400 2,807 2,568 2,807 2,705"];
        let rules = vec![
            h(394.38, 561.69, 654.33), h(483.57, 501.57, 663.74), h(483.57, 501.57, 671.63), h(394.38, 561.69, 732.57), h(42.0, 570.0, 753.0),
            v(394.38, 654.33, 732.57), v(450.27, 654.33, 732.57), v(476.66, 697.8, 732.57), v(505.04, 697.8, 732.57), v(533.42, 697.8, 732.57), v(561.69, 654.33, 732.57),
        ];
        p.rules = merge_rules(rules, &[0.0, 0.0, 612.0, 792.0]);
        let ruled = layout(&p);
        for r in rows {
            assert!(ruled.contains(r), "{ruled}");
        }
    }

    /// Review-3-1 finding 3: terms beside descriptions of three lines, one
    /// vertical rule between them and no rule across. Each term is read with
    /// its description, as without the rule.
    #[test]
    fn a_term_beside_a_wrapped_description_stays_a_row() {
        let mut items = Vec::new();
        let mut want = Vec::new();
        for k in 0..5 {
            let y = 700.0 - 44.0 * k as f32;
            items.push(t(&format!("Term{k} aaaa"), 50.0, y));
            for w in 0..3 {
                items.push(t(&format!("desc{k}.{w} aaaa bbbb cccc dddd eeee ffff"), 200.0, y - 12.0 * w as f32));
            }
            want.push(format!("Term{k} aaaa desc{k}.0 aaaa bbbb cccc dddd eeee ffff"));
            want.push(format!("desc{k}.1 aaaa bbbb cccc dddd eeee ffff"));
            want.push(format!("desc{k}.2 aaaa bbbb cccc dddd eeee ffff"));
        }
        let want = want.join("\n");
        assert_eq!(layout(&with(&items, &[])), want);
        assert_eq!(layout(&with(&items, &[v(190.0, 500.0, 712.0)])), want);
    }

    /// Text turned a quarter: its group is laid out turned, and rules drawn
    /// upright say nothing about it.
    #[test]
    fn a_turned_group_ignores_rules() {
        let mut p = PageRuns::default();
        let mut rules = Vec::new();
        for i in 0..7 {
            let y = 700.0 - 22.0 * i as f32;
            for (s, x) in [(format!("Label{i} aaaa bbbb cccc"), 50.0f32), (format!("Value{i} aaaa bbbb cccc dddd"), 300.0)] {
                // (x, y) turned a quarter counter-clockwise about (306, 396)
                let (tx, ty) = (306.0 - (y - 396.0), 396.0 + (x - 306.0));
                let start = p.text.len() as u32;
                p.text.push_str(&s);
                let w = s.chars().count() as f32 * 5.0;
                p.runs.push(Run { start, end: p.text.len() as u32, x0: tx, y0: ty, x1: tx, y1: ty + w, size: 10.0, space: 2.5 });
            }
            rules.push(h(46.0, 565.0, y - 6.0));
            rules.push(v(306.0 - (y - 6.0 - 396.0), 100.0, 700.0));
        }
        let plain = layout(&p);
        p.rules = merge_rules(rules, &[0.0, 0.0, 612.0, 792.0]);
        assert_eq!(layout(&p), plain);
    }
}
