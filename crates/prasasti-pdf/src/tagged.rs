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
    /// Characters other than white space.
    pub letters: u32,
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
                    letters: letters(page, &head),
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
            letters: letters(page, &cur),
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
fn order(pieces: &[Piece], leaves: &[Leaf]) -> Ordered {
    let mut by: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    let mut stats = Stats::default();
    let mut loose = Vec::new();
    for (i, p) in pieces.iter().enumerate() {
        if p.mcid == ARTIFACT {
            loose.push(i as u32);
        } else if p.mcid == NO_TAG {
            loose.push(i as u32);
            stats.untagged += p.letters;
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
        let inked = |i: &&u32| pieces[**i as usize].letters > 0;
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
            g.letters += pieces[i as usize].letters;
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
            stats.orphan += pieces[i as usize].letters;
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
        rules: Vec::new(),
        marks: Vec::new(),
    };
    let s = layout::layout(&sub);
    page.text = sub.text;
    s
}

/// Whether the pieces of a block (`ids`, in tree order) can be written in the
/// order they come: every piece upright and, with `check`, the order goes
/// down the page and left to right along each line.
///
/// Inside one marked-content sequence, and between the sequences of one block
/// whose tags copy the drawing order, nothing else checks that order. Text
/// drawn by font (a formula), right to left, row by row over two columns or
/// shuffled would be written in that order. A piece that goes back on its
/// line (more than an em left of where the one before ended, and not drawn
/// over it like an accent or a bold copy) or up a line (not as the top of a
/// column to the right) says the block is better read by position. Text that
/// isn't upright always is: lines are formed from upright baselines below.
///
/// A wide gap along a line is not a sign: a statement and its comment, or the
/// cells of a row, are drawn that way and read that way. So two columns drawn
/// row by row inside one sequence are written row by row (a known limit).
fn in_order(pieces: &[Piece], ids: &[(u32, u32)], check: bool) -> bool {
    let mut prev: Option<Run> = None;
    for &(i, _) in ids {
        let r = pieces[i as usize].run;
        if !upright(&r) {
            return false;
        }
        if !check || pieces[i as usize].letters == 0 {
            continue;
        }
        if let Some(p) = prev {
            let em = p.size.max(r.size);
            if back_on_line(&p, &r) {
                return false;
            }
            // up a line, and not as the top of a column right of the piece before
            if r.y0 > p.y0 + UP * em && r.x0 < p.x1 - COLUMN_SLACK * em {
                return false;
            }
        }
        prev = Some(r);
    }
    true
}

fn same_line(p: &Run, r: &Run) -> bool {
    (r.y0 - p.y0).abs() <= 0.5 * p.size.max(r.size)
}

/// `r` starts on the line of `p` more than an em left of where `p` ended, and
/// isn't drawn over `p` (an accent, a bold copy). Upright text only.
fn back_on_line(p: &Run, r: &Run) -> bool {
    let em = p.size.max(r.size);
    upright(p) && upright(r) && same_line(p, r) && !over(p, r) && r.x0 < p.x1 - LEFT * em
}

/// `r` lies within the width of `p`: drawn over it, like an accent or a bold copy.
fn over(p: &Run, r: &Run) -> bool {
    let em = p.size.max(r.size);
    r.x0 >= p.x0 - 0.5 * em && r.x1 <= p.x1 + 0.5 * em
}

/// A combining mark: an accent written over or under the letter before it.
fn combining(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Text that is nothing but combining marks and spaces (and has a mark).
fn marks_only(t: &str) -> bool {
    t.chars().any(combining) && t.chars().all(|c| c.is_whitespace() || combining(c))
}

/// The start of the last line of a group of blocks that grows at its end,
/// kept as it grows so each block that joins costs only its own pieces.
struct LineStart {
    /// The group's end when `x` was found.
    end: usize,
    /// Its last piece with letters then.
    last: Run,
    x: f32,
}

/// Where the last line of `body[k..end]` starts: the leftmost piece with
/// letters on the line of `last`, its last piece with letters, walking back
/// from the end. Only the pieces added since `cache` was kept are read: the
/// walk stops at the first piece off the line of `last`, and when it gets
/// through the new pieces the next one is the cached `last`. When that one is
/// on the line too, the cached start stands for the rest (each line compared
/// with its own last piece). So a long line of blocks that each start back
/// inside the one before costs linear time, not quadratic (review-2-3
/// finding 4).
fn line_start_kept(pieces: &[Piece], body: &[(u32, u32)], k: usize, end: usize, last: &Run, cache: &mut Option<LineStart>) -> f32 {
    let kept = cache.take().filter(|c| c.end > k && c.end <= end);
    let from = kept.as_ref().map_or(k, |c| c.end);
    let mut x = last.x0;
    let mut whole = true;
    for e in body[from..end].iter().rev() {
        let r = pieces[e.0 as usize].run;
        if pieces[e.0 as usize].letters == 0 {
            continue;
        }
        if !same_line(last, &r) {
            whole = false;
            break;
        }
        x = x.min(r.x0);
    }
    if whole {
        if let Some(c) = kept.filter(|c| same_line(last, &c.last)) {
            x = x.min(c.x);
        }
    }
    *cache = Some(LineStart { end, last: *last, x });
    x
}

/// The last and the first piece with letters of `ids`.
fn inked(pieces: &[Piece], ids: &[(u32, u32)]) -> (Option<Run>, Option<Run>) {
    let ink = |e: &&(u32, u32)| pieces[e.0 as usize].letters > 0;
    let run = |e: &(u32, u32)| pieces[e.0 as usize].run;
    (ids.iter().rev().find(ink).map(run), ids.iter().find(ink).map(run))
}

/// The line being written: its baseline, size and direction.
struct Line {
    y: f32,
    size: f32,
    dir: i32,
}

/// Loose text above the body, the body in tree order, the rest of the loose
/// text. A block that isn't `in_order` is written in its place in tree order
/// the way the whole page laid out by position reads it (`Whole`). With
/// `check`, so is a block together with the blocks after it that start back
/// inside its last line, and with the accents on that line tagged as blocks
/// of their own.
fn emit(page: &mut PageRuns, pieces: &[Piece], o: &Ordered, check: bool) -> String {
    let mut out = String::with_capacity(page.text.len() + page.text.len() / 8);
    let body_top = o
        .body
        .iter()
        .map(|&(i, _)| pieces[i as usize].run.y0)
        .fold(f32::NEG_INFINITY, f32::max);
    // Upright loose text above the body goes before it. Text that isn't
    // upright goes after it as a whole, as geometry puts it: a line that runs
    // up the margin has a new baseline start for every piece, and split at the
    // top body line its first half came before the body (review-2-2 finding 3).
    let (head, tail): (Vec<u32>, Vec<u32>) = o
        .loose
        .iter()
        .partition(|&&i| upright(&pieces[i as usize].run) && pieces[i as usize].run.y0 > body_top);
    out.push_str(&lay(page, pieces, &head));
    // the page laid out by position, made the first time a block needs it
    let mut whole: Option<Whole> = None;
    let mut line: Option<Line> = None;
    let mut prev: Option<(Run, u32)> = None;
    let mut k = 0;
    // with `check`, a block that sits inside a printed line of a block near it
    // is moved next to that block and read with it
    let moved = if check { inline_blocks(pieces, &o.body) } else { None };
    let (body, joins): (&[(u32, u32)], &[usize]) = match &moved {
        Some((b, j)) => (b, j),
        None => (&o.body, &[]),
    };
    let block_end = |k: usize| k + body[k..].iter().take_while(|e| e.1 == body[k].1).count();
    while k < body.len() {
        // a block, with the blocks after it that start back inside its last
        // line: tags that cut one printed line in two and put the second part
        // first, or follow a drawing order that goes back (a formula drawn by
        // font). A block wholly left of that line, such as a table's number
        // tagged after its title, is a reading of its own and stays.
        let mut end = block_end(k);
        let mut last_block = k;
        let mut start: Option<LineStart> = None;
        while check && end < body.len() {
            let next = block_end(end);
            if joins.binary_search(&last_block).is_ok() {
                last_block = end;
                end = next;
                continue;
            }
            let (last, _) = inked(pieces, &body[k..end]);
            let (_, first) = inked(pieces, &body[end..next]);
            last_block = end;
            match (last, first) {
                (Some(p), Some(r)) if back_on_line(&p, &r) && r.x1 > line_start_kept(pieces, body, k, end, &p, &mut start) =>
                {
                    end = next
                }
                // an accent tagged as a block of its own, before or after its line
                (Some(p), Some(r))
                    if upright(&p)
                        && upright(&r)
                        && same_line(&p, &r)
                        && (marks_only(text_of(page, &p))
                            || body[end..next].iter().all(|e| marks_only(text_of(page, &pieces[e.0 as usize].run)))) =>
                {
                    end = next
                }
                _ => break,
            }
        }
        let ids = &body[k..end];
        k = end;
        if in_order(pieces, ids, check) {
            for &(i, block) in ids {
                write_piece(page, pieces, i, block, &mut out, &mut line, &mut prev);
            }
            continue;
        }
        let whole = whole.get_or_insert_with(|| Whole::new(page, pieces));
        let mut ids: Vec<u32> = ids.iter().map(|e| e.0).filter(|&i| whole.at[i as usize] != u32::MAX).collect();
        if ids.is_empty() {
            continue;
        }
        ids.sort_unstable_by_key(|&i| whole.at[i as usize]);
        new_line(&mut out);
        whole.write(pieces, &ids, &mut out);
        // the next piece starts a line of its own
        line = None;
        prev = None;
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

/// A body with blocks moved, and the starts of the blocks whose group goes
/// on into the next one.
type Moved = (Vec<(u32, u32)>, Vec<usize>);

/// Blocks a block may look ahead to for a printed line it sits inside.
const INLINE_AHEAD: usize = 3;

/// The inked pieces of `ids`, when they are all upright and on the line of
/// the first one: (first piece, left edge, right edge).
fn on_one_line(pieces: &[Piece], ids: &[(u32, u32)]) -> Option<(Run, f32, f32)> {
    let mut first: Option<Run> = None;
    let (mut x0, mut x1) = (f32::INFINITY, f32::NEG_INFINITY);
    for &(i, _) in ids {
        let p = &pieces[i as usize];
        if p.letters == 0 {
            continue;
        }
        if !upright(&p.run) || first.is_some_and(|f| !same_line(&f, &p.run)) {
            return None;
        }
        first.get_or_insert(p.run);
        x0 = x0.min(p.run.x0);
        x1 = x1.max(p.run.x1);
    }
    first.map(|f| (f, x0, x1))
}

/// In ems, how far from a block the text of the line around it may stop or
/// start: a word space and some, not the gap between two cells of a form.
const NEAR: f32 = 1.5;

/// Whether `c` has text of `b`'s size on its line that ends right before
/// it, and text that starts right after it.
fn beside(pieces: &[Piece], b: (Run, f32, f32), c: &[(u32, u32)]) -> (bool, bool) {
    let (first, x0, x1) = b;
    let em = first.size;
    let (mut left, mut right) = (false, false);
    for e in c {
        let p = &pieces[e.0 as usize];
        // text of the same size: a form's big year beside its title is no word of it
        let alike = (p.run.size - first.size).abs() <= 0.25 * p.run.size.max(first.size);
        if p.letters > 0 && upright(&p.run) && same_line(&first, &p.run) && alike {
            left |= p.run.x1 <= x0 + 0.5 * em && p.run.x1 >= x0 - NEAR * em;
            right |= p.run.x0 >= x1 - 0.5 * em && p.run.x0 <= x1 + NEAR * em;
        }
    }
    (left, right)
}

/// The body with every block that sits inside a printed line of the next
/// `INLINE_AHEAD` blocks moved right before the block that line starts in, and
/// the starts of the blocks (in the new body) whose group goes on into the
/// block after them: a moved block, and the blocks up to where its line ends. Tags put a formula or a link ahead of the sentence it is
/// printed in (review-2-2 finding 4: FIPS 203 "∈ 𝔹384𝑘+32" before "Output:
/// encryption key ekPKE .", CSWP 29 "Fig. 3" two blocks before its sentence).
/// A block wholly left of the line, such as a table's number tagged after its
/// title, has nothing of the line on its left and stays.
/// `None` when no block moves.
fn inline_blocks(pieces: &[Piece], body: &[(u32, u32)]) -> Option<Moved> {
    let mut ranges = Vec::new();
    let mut k = 0;
    while k < body.len() {
        let e = k + body[k..].iter().take_while(|e| e.1 == body[k].1).count();
        ranges.push((k, e));
        k = e;
    }
    let n = ranges.len();
    let line: Vec<_> = ranges.iter().map(|&(a, b)| on_one_line(pieces, &body[a..b])).collect();
    // target[j]: the block j moves in front of. The line it sits in can be
    // one block, or the end of one and the start of a later one (CSWP 29
    // p. 11 tags "The steps shown in" and "and summarized below" apart):
    // then the blocks up to that later one are read as one group (`through`).
    let mut target: Vec<Option<usize>> = vec![None; n];
    let mut through: Vec<usize> = (0..n).collect();
    for j in 0..n {
        let Some(b) = line[j] else { continue };
        let mut left = None;
        for c in j + 1..n.min(j + 1 + INLINE_AHEAD) {
            let (l, r) = beside(pieces, b, &body[ranges[c].0..ranges[c].1]);
            if l && left.is_none() {
                left = Some(c);
            }
            if r {
                if let Some(lc) = left {
                    target[j] = Some(lc);
                    through[lc] = c;
                }
                break;
            }
        }
    }
    // a block that moves takes no others with it
    for j in 0..n {
        if target[j].is_some_and(|c| target[c].is_some()) {
            target[j] = None;
        }
    }
    if target.iter().all(Option::is_none) {
        return None;
    }
    let mut ahead: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (j, t) in target.iter().enumerate() {
        if let Some(c) = *t {
            ahead[c].push(j);
        }
    }
    let mut out = Vec::with_capacity(body.len());
    let mut joins = Vec::new();
    // the last block a group that has started reaches
    let mut reach = 0;
    for c in 0..n {
        if target[c].is_some() {
            continue;
        }
        for &j in &ahead[c] {
            joins.push(out.len());
            out.extend_from_slice(&body[ranges[j].0..ranges[j].1]);
        }
        // inside a line that runs on into a later block
        reach = reach.max(through[c]);
        if reach > c {
            joins.push(out.len());
        }
        out.extend_from_slice(&body[ranges[c].0..ranges[c].1]);
    }
    Some((out, joins))
}

/// End the text written so far with a line break, trailing spaces dropped.
fn new_line(out: &mut String) {
    while out.ends_with(' ') {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

/// The whole page, every piece of it, laid out by position as geometry reads
/// it: a block that isn't in order is written as this reads it, so it keeps
/// the columns, rows and lines the page around it gives it. Laid out on its
/// own, a few rows whose comments line up by chance looked like two columns
/// (review-2-2 finding 1).
struct Whole {
    text: String,
    /// Per piece: where its text starts in `text`, or `u32::MAX` when the
    /// layout dropped it (a duplicate drawn for a bold effect).
    at: Vec<u32>,
    end: Vec<u32>,
}

impl Whole {
    fn new(page: &mut PageRuns, pieces: &[Piece]) -> Whole {
        let sub = PageRuns {
            text: std::mem::take(&mut page.text),
            runs: pieces.iter().map(|p| p.run).collect(),
            rules: std::mem::take(&mut page.rules),
            marks: Vec::new(),
        };
        let (text, spans) = layout::layout_spans(&sub);
        page.text = sub.text;
        page.rules = sub.rules;
        let mut at = vec![u32::MAX; pieces.len()];
        let mut end = vec![0; pieces.len()];
        for sp in spans {
            at[sp.run as usize] = sp.start;
            end[sp.run as usize] = sp.end;
        }
        Whole { text, at, end }
    }

    /// Write pieces `ids`, sorted by where the layout put them, with the
    /// breaks it put between them: a new line where a line ends between two
    /// of them, a space where other text or a space stands between them. Two
    /// pieces in a row on one printed line stay on one line: a block of one
    /// row whose two halves the page reads as two columns (a statement and
    /// its comment, each row tagged on its own) is still one row.
    fn write(&self, pieces: &[Piece], ids: &[u32], out: &mut String) {
        let mut prev: Option<u32> = None;
        for &i in ids {
            let (a, b) = (self.at[i as usize] as usize, self.end[i as usize] as usize);
            if let Some(p) = prev {
                let gap = &self.text[self.end[p as usize] as usize..a];
                if gap.contains('\n') && !same_line(&pieces[p as usize].run, &pieces[i as usize].run) {
                    while out.ends_with(' ') {
                        out.pop();
                    }
                    out.push('\n');
                } else if !gap.is_empty() && !out.ends_with(' ') && !self.text[a..b].starts_with(' ') {
                    out.push(' ');
                }
            }
            out.push_str(&self.text[a..b]);
            prev = Some(i);
        }
    }
}

/// Write one piece of the body: on the line being written, or on a new one.
fn write_piece(
    page: &PageRuns,
    pieces: &[Piece],
    i: u32,
    block: u32,
    out: &mut String,
    line: &mut Option<Line>,
    prev: &mut Option<(Run, u32)>,
) {
    let r = pieces[i as usize].run;
    let text = text_of(page, &r);
    let dir = layout::direction(&r).0;
    let Some((p, pb)) = *prev else {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(text);
        *line = Some(Line {
            y: r.y0,
            size: r.size,
            dir,
        });
        *prev = Some((r, block));
        return;
    };
    // text drawn twice at one spot (a bold effect)
    if (r.x0 - p.x0).abs() < 0.05 * r.size
        && (r.y0 - p.y0).abs() < 0.05 * r.size
        && text == text_of(page, &p)
    {
        return;
    }
    let l = line.as_mut().expect("a line once a piece is written");
    let off = (r.y0 - l.y).abs();
    // on the line, after the piece before or drawn over it (an accent placed after its line)
    let level = off <= 0.45 * r.size.min(l.size).max(0.5 * r.size.max(l.size))
        && (r.x0 >= p.x1 - 0.5 * p.size.max(r.size) || (same_line(&p, &r) && over(&p, &r)));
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
    *prev = Some((r, block));
}

/// The text of a page in the order of `leaves`, its leaves in tree order.
/// `None` (read it by position) when no leaf has text on the page, or, with
/// `gate`, when the tags can't be trusted.
pub fn page_text(page: &mut PageRuns, leaves: &[Leaf], gate: bool) -> Option<String> {
    let plan = plan(page, leaves, gate)?;
    Some(plan.emit(page))
}

/// A page to read in the order of its tags: [`page_text`] decided, not yet
/// written.
pub(crate) struct Plan {
    pieces: Vec<Piece>,
    o: Ordered,
    gate: bool,
}

/// Whether [`page_text`] reads the page by its tags, without touching it.
pub(crate) fn plan(page: &PageRuns, leaves: &[Leaf], gate: bool) -> Option<Plan> {
    let pieces = pieces(page);
    let o = order(&pieces, leaves);
    if o.stats.tagged == 0 || (gate && !trusted(&o.stats)) {
        return None;
    }
    Some(Plan { pieces, o, gate })
}

impl Plan {
    /// The text of the page the plan was made from.
    pub(crate) fn emit(&self, page: &mut PageRuns) -> String {
        emit(page, &self.pieces, &self.o, self.gate)
    }
}
