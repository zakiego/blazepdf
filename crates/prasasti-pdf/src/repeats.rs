//! The edge lines of a page: the printed rows nearest its top and bottom,
//! cut into pieces and reduced to a shape that two pages of one document can
//! compare. A running header, a footer or a page number repeats at the same
//! place on neighbouring pages; the edge lines are what a page knows of its
//! neighbours.
//!
//! An [`Edge`] is a pure function of one page's runs, so the edges of a
//! document don't depend on the order its pages are read in.

use crate::layout::{direction, median};
use crate::text::PageRuns;
use std::num::NonZeroU64;

/// Rows kept from the top of a page. A header is at most 4 rows deep, but a
/// page compared with it may have other lines between the rows of a block
/// that repeats, and the block must be seen whole to be judged too deep.
pub const TOP_ROWS: usize = 12;
/// Rows kept from the bottom of a page; a footer is at most 3 rows deep.
pub const BOTTOM_ROWS: usize = 10;
/// Two runs closer than this many points to one baseline share a row, at
/// least; a tenth of the font size when that is more.
const SAME_ROW: f32 = 0.5;
/// A gap of at least this many ems between two runs of a row cuts it into
/// pieces.
const GAP_EM: f32 = 1.0;
/// Longest roman numeral read as a page number.
const ROMAN_MAX: usize = 7;

/// The edge lines of one page. The pieces of its rows and the runs of its
/// pieces are kept in two lists for the whole page: [`Edge::pieces`] and
/// [`Edge::runs`] give a row's pieces and a piece's runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edge {
    /// The first rows from the top, topmost first.
    pub top: Vec<EdgeRow>,
    /// The last rows from the bottom, lowest first.
    pub bottom: Vec<EdgeRow>,
    /// How many printed rows the page has.
    pub rows: u32,
    /// The width of the page's media box.
    pub width: f32,
    /// The left edge of the page's media box: a mirrored piece is mirrored
    /// about `left + width / 2`.
    pub left: f32,
    /// The pieces of every row, each row's left to right.
    pub all_pieces: Vec<EdgePiece>,
    /// The runs of every piece.
    pub all_runs: Vec<u32>,
}

impl Edge {
    /// The pieces of `row`, left to right.
    pub fn pieces(&self, row: &EdgeRow) -> &[EdgePiece] {
        &self.all_pieces[row.pieces.0 as usize..row.pieces.1 as usize]
    }

    /// Indices of the runs of `piece` in the page's runs.
    pub fn runs(&self, piece: &EdgePiece) -> &[u32] {
        &self.all_runs[piece.runs.0 as usize..piece.runs.1 as usize]
    }

    /// Indices of the runs of `piece` that are white space at its ends or an
    /// em or more from its text: the last of [`Edge::runs`].
    pub fn blank_runs(&self, piece: &EdgePiece) -> &[u32] {
        &self.all_runs[piece.blank as usize..piece.runs.1 as usize]
    }
}

/// One printed row: runs on one baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeRow {
    /// The baseline.
    pub y: f32,
    /// The row's pieces: a range of [`Edge::all_pieces`].
    pub pieces: (u32, u32),
}

/// Runs of a row with less than an em between each two.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgePiece {
    pub x0: f32,
    pub x1: f32,
    pub kind: Kind,
    /// Hash of the piece's text, lowercased, without white space, with digits
    /// folded (see [`Kind`]).
    pub shape: u64,
    /// For a page number written in roman letters, the hash of those letters:
    /// a word such as "mix" or "cd" that reads as a roman numeral but repeats
    /// unchanged on the pages around it still repeats as text.
    pub word: Option<NonZeroU64>,
    /// The piece's runs: a range of [`Edge::all_runs`]. Its text runs come
    /// first, from its first to its last run of text with the white space
    /// between them, then the white space around it.
    pub runs: (u32, u32),
    /// Where the white space around the piece starts in [`Edge::all_runs`].
    pub blank: u32,
}

/// What a piece's text is, which decides how its shape is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A page number: 1 to 4 digits or a roman numeral of up to 7 letters,
    /// perhaps between dashes, brackets, dots or bars. The number is `#` in
    /// the shape.
    Number(i32),
    /// Text with a letter. Every run of digits is `#` in the shape.
    Text,
    /// Two or three numbers of 1 to 4 digits without letters, joined by
    /// "/", "-", a dash or "." ("3 / 40", "3-12"), each `#` in the shape. A
    /// third number that isn't there is 0.
    Numbers([i32; 3]),
    /// Anything else (figures, punctuation), as it is.
    Exact,
}

#[cfg(test)]
thread_local! {
    /// Edges this thread built: which pages an extraction compares.
    pub(crate) static EDGES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The edge lines of a page whose media box is `width` wide. Only upright
/// runs count; a page whose upright text leans (a scan: the typical skew is
/// not zero, the test layout turns a page by) has no edge lines.
pub fn edge(page: &PageRuns, width: f32) -> Edge {
    #[cfg(test)]
    EDGES.with(|n| n.set(n.get() + 1));
    let runs = &page.runs;
    // (baseline, run) of the upright runs, top to bottom
    let mut ys: Vec<(f32, u32)> = Vec::with_capacity(runs.len());
    let mut skews: Vec<f32> = Vec::new();
    let mut upright = 0;
    for (i, r) in runs.iter().enumerate() {
        let (key, skew) = direction(r);
        if key != 0 {
            continue;
        }
        upright += 1;
        if skew != 0.0 {
            skews.push(skew);
        }
        if r.y0.is_finite() && r.x0.is_finite() && r.x1.is_finite() {
            ys.push((r.y0, i as u32));
        }
    }
    if !skews.is_empty() {
        // the median skew of the upright runs, straight ones counted as 0
        skews.resize(upright, 0.0);
        if median(skews) != 0.0 {
            return Edge { width, ..Edge::default() };
        }
    }
    ys.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let idx: Vec<usize> = ys.iter().map(|&(_, i)| i as usize).collect();
    // baselines: a run within the tolerance of the row's first baseline joins
    // it. A row is its first baseline and a range of `idx`.
    let mut lines: Vec<(f32, usize, usize)> = Vec::new();
    for (k, &i) in idx.iter().enumerate() {
        let r = &runs[i];
        let tol = SAME_ROW.max(0.1 * r.size.abs());
        match lines.last_mut() {
            Some((y, _, end)) if (r.y0 - *y).abs() <= tol => *end = k + 1,
            _ => lines.push((r.y0, k, k + 1)),
        }
    }
    // only rows with a piece of text are printed rows; their pieces are built
    // for the edge rows only
    let blank = |i: usize| page.text.get(runs[i].start as usize..runs[i].end as usize).is_none_or(|t| t.trim().is_empty());
    lines.retain(|&(_, a, b)| !idx[a..b].iter().all(|&i| blank(i)));
    let n = lines.len();
    let mut e = Edge { rows: n as u32, width, ..Edge::default() };
    let mut buf = Scratch::default();
    let mut row = |e: &mut Edge, k: usize| {
        let (y, a, b) = lines[k];
        let from = e.all_pieces.len() as u32;
        pieces(page, &idx[a..b], &mut buf, e);
        EdgeRow { y, pieces: (from, e.all_pieces.len() as u32) }
    };
    let top: Vec<EdgeRow> = (0..n.min(TOP_ROWS)).map(|k| row(&mut e, k)).collect();
    // on a short page the rows at the bottom are rows of the top too
    let bottom = (0..n.min(BOTTOM_ROWS)).map(|k| n - 1 - k).map(|k| top.get(k).cloned().unwrap_or_else(|| row(&mut e, k))).collect();
    e.top = top;
    e.bottom = bottom;
    e
}

/// Buffers reused across the rows of a page.
#[derive(Default)]
struct Scratch {
    line: Vec<usize>,
    blank: Vec<u32>,
    text: String,
    bytes: Vec<u8>,
    shape: Vec<u8>,
}

/// The pieces of one row, left to right: cut where two runs are an em apart.
/// They go to the end of `e.all_pieces`, their runs to the end of
/// `e.all_runs`.
fn pieces(page: &PageRuns, line: &[usize], buf: &mut Scratch, e: &mut Edge) {
    let runs = &page.runs;
    let sorted = &mut buf.line;
    sorted.clear();
    sorted.extend_from_slice(line);
    sorted.sort_unstable_by(|&a, &b| runs[a].x0.total_cmp(&runs[b].x0).then(a.cmp(&b)));
    // a group of white space is no piece, but its runs go with the piece
    // before it (or, before the first, the one after it), so they move with
    // the row
    let first_piece = e.all_pieces.len();
    let lead = &mut buf.blank;
    lead.clear();
    let mut start = 0;
    while start < sorted.len() {
        let mut end = start + 1;
        while end < sorted.len() {
            let (q, r) = (&runs[sorted[end - 1]], &runs[sorted[end]]);
            if r.x0 - q.x1 >= GAP_EM * q.size.abs().max(r.size.abs()) {
                break;
            }
            end += 1;
        }
        let g = &sorted[start..end];
        start = end;
        let is_blank = |i: usize| page.text.get(runs[i].start as usize..runs[i].end as usize).is_none_or(|t| t.trim().is_empty());
        // the group's first and last runs of text
        let Some(fi) = g.iter().position(|&i| !is_blank(i)) else {
            let has_prev = e.all_pieces.len() > first_piece;
            match e.all_pieces.last_mut().filter(|_| has_prev) {
                // the previous piece's runs end the list: extend them
                Some(prev) => {
                    e.all_runs.extend(g.iter().map(|&i| i as u32));
                    prev.runs.1 = e.all_runs.len() as u32;
                }
                None => lead.extend(g.iter().map(|&i| i as u32)),
            }
            continue;
        };
        let li = g.iter().rposition(|&i| !is_blank(i)).unwrap_or(fi);
        // the text lowercased without white space: bytes for ASCII runs, a
        // string as soon as one run is not
        let bytes = &mut buf.bytes;
        bytes.clear();
        let mut ascii = true;
        for &i in g {
            let r = &runs[i];
            let t = page.text.get(r.start as usize..r.end as usize).unwrap_or("");
            if !t.is_ascii() {
                ascii = false;
                break;
            }
            bytes.extend(t.bytes().filter(|b| !b.is_ascii_whitespace()).map(|b| b.to_ascii_lowercase()));
        }
        let (s, kind, shape) = if ascii {
            let s = std::str::from_utf8(bytes).unwrap_or("");
            if s.is_empty() {
                continue;
            }
            // `shape_of`, without the passes ASCII doesn't need: text with
            // no digit is its own folded shape
            let lettered = s.bytes().any(|b| b.is_ascii_lowercase());
            let (kind, shape) = match number_shape(s, lettered, &mut buf.text) {
                Some(found) => found,
                None if lettered && s.bytes().any(|b| b.is_ascii_digit()) => (Kind::Text, hash(fold_digits(s, &mut buf.shape))),
                None if lettered => (Kind::Text, hash(s.as_bytes())),
                None => numbers_shape(s, &mut buf.shape).unwrap_or_else(|| (Kind::Exact, hash(s.as_bytes()))),
            };
            (s, kind, shape)
        } else {
            let s = &mut buf.text;
            s.clear();
            for &i in g {
                let r = &runs[i];
                let t = page.text.get(r.start as usize..r.end as usize).unwrap_or("");
                s.extend(t.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase));
            }
            if s.is_empty() {
                continue;
            }
            let (kind, shape) = shape_of(s, &mut buf.shape);
            (s.as_str(), kind, shape)
        };
        let word = match kind {
            Kind::Number(_) if s.bytes().any(|b| b.is_ascii_alphabetic()) => Some(word_hash(s.as_bytes())),
            _ => None,
        };
        // the runs from the first run of text to the last, then the white
        // space at the group's ends and before the piece
        let from = e.all_runs.len() as u32;
        e.all_runs.extend(g[fi..=li].iter().map(|&i| i as u32));
        let blank = e.all_runs.len() as u32;
        e.all_runs.extend(g[..fi].iter().chain(&g[li + 1..]).map(|&i| i as u32));
        e.all_runs.append(lead);
        e.all_pieces.push(EdgePiece {
            x0: g.iter().map(|&i| runs[i].x0.min(runs[i].x1)).fold(f32::INFINITY, f32::min),
            x1: g.iter().map(|&i| runs[i].x0.max(runs[i].x1)).fold(f32::NEG_INFINITY, f32::max),
            kind,
            shape,
            word,
            runs: (from, e.all_runs.len() as u32),
            blank,
        });
    }
}

/// Two matching pieces have baselines, and one of their left edges, right
/// edges or centres, at most this many points apart.
const NEAR: f32 = 1.5;
/// A piece mirrored about the page centre (odd and even pages) matches when
/// its left edge is this close to the mirror of the other's right edge.
const MIRROR: f32 = 2.5;
/// Deepest header, in rows. A repeating block deeper than this at the top is a
/// letterhead, a table header or a form, not a header.
const DEEP_TOP: usize = 4;
/// Deepest footer, in rows.
const DEEP_BOTTOM: usize = 3;

/// The runs of a page's header and footer rows: indices into its runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Furniture {
    /// Runs of the rows at the top that repeat on the pages around it.
    pub top: Vec<u32>,
    /// Runs of the rows at the bottom that repeat on the pages around it.
    pub bottom: Vec<u32>,
    /// The runs of `top` and `bottom` that are white space around a piece:
    /// they move with their row and are left out.
    pub blank: Vec<u32>,
}

impl Furniture {
    /// No header and no footer.
    pub fn is_empty(&self) -> bool {
        self.top.is_empty() && self.bottom.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Top,
    Bottom,
}

fn side_rows(e: &Edge, side: Side) -> &[EdgeRow] {
    match side {
        Side::Top => &e.top,
        Side::Bottom => &e.bottom,
    }
}

/// Whether piece `a` on a page whose media box starts at `left` and is
/// `width` wide, with baseline `ay`, is the same furniture as piece `b` with
/// baseline `by` on a page `d` pages after it.
/// `constant` is whether `a`, a number, repeats unchanged on the pages of
/// its parity (see [`by_text`]).
fn matches(a: &EdgePiece, ay: f32, b: &EdgePiece, by: f32, d: i32, (left, width): (f32, f32), constant: bool) -> bool {
    let same = match (a.kind, b.kind) {
        // a page number counts up with the pages; a roman word that doesn't
        // count ("mix") repeats as it is, and so does a number that doesn't
        // change ("2025") where the pages of its parity have it too
        (Kind::Number(x), Kind::Number(y)) => a.shape == b.shape && (y - x == d || (a.word.is_some() && a.word == b.word) || (constant && x == y)),
        // "3 / 40": one number counts with the pages and the others stay, or
        // none changes
        (Kind::Numbers(x), Kind::Numbers(y)) => {
            let mut changed = (0..3).filter(|&k| x[k] != y[k]);
            a.shape == b.shape
                && match (changed.next(), changed.next()) {
                    (None, _) => true,
                    (Some(k), None) => y[k] - x[k] == d,
                    _ => false,
                }
        }
        (Kind::Text, Kind::Text) | (Kind::Exact, Kind::Exact) => a.shape == b.shape,
        _ => false,
    };
    same && placed(a, ay, b, by, (left, width))
}

/// Whether piece `a` with baseline `ay` is at the place of piece `b` with
/// baseline `by` on a page whose media box starts at `left` and is `width`
/// wide.
fn placed(a: &EdgePiece, ay: f32, b: &EdgePiece, by: f32, (left, width): (f32, f32)) -> bool {
    if (ay - by).abs() > NEAR {
        return false;
    }
    let centre = |p: &EdgePiece| 0.5 * (p.x0 + p.x1);
    (a.x0 - b.x0).abs() <= NEAR || (a.x1 - b.x1).abs() <= NEAR || (centre(a) - centre(b)).abs() <= NEAR || (a.x0 - (2.0 * left + width - b.x1)).abs() <= MIRROR
}

/// Rule 1 for row `row` of page `p` of the window: for each of its pieces,
/// whether the same piece is on at least `need` other pages.
fn by_text(window: &[&Edge], p: usize, row: &EdgeRow, side: Side, need: usize) -> Vec<bool> {
    let bx = (window[p].left, window[p].width);
    window[p]
        .pieces(row)
        .iter()
        .map(|q| {
            // a bare number that doesn't change counts as text when every
            // other page of its parity in the window has it unchanged
            let constant = matches!(q.kind, Kind::Number(_)) && q.word.is_none() && {
                let mut same = window.iter().enumerate().filter(|&(j, _)| j != p && (j as i32 - p as i32) % 2 == 0).peekable();
                same.peek().is_some() && same.all(|(_, other)| side_rows(other, side).iter().filter(|r| (r.y - row.y).abs() <= NEAR).any(|r| other.pieces(r).iter().any(|o| o.kind == q.kind && o.shape == q.shape && placed(q, row.y, o, r.y, bx))))
            };
            let mut hits = 0;
            for (j, other) in window.iter().enumerate() {
                if j == p {
                    continue;
                }
                let d = j as i32 - p as i32;
                let found = side_rows(other, side).iter().filter(|r| (r.y - row.y).abs() <= NEAR).any(|r| other.pieces(r).iter().any(|o| matches(q, row.y, o, r.y, d, bx, constant)));
                if found {
                    hits += 1;
                    if hits >= need {
                        return true;
                    }
                }
            }
            false
        })
        .collect()
}

/// A line of a column sits at most this many of the column's line pitches
/// from the column's next line.
const PITCH: f32 = 1.6;
/// A column whose pitch is more than this many times a line's distance from
/// it is no column the line goes on: the rows after its next line are far
/// apart (a page of few lines). A two-line footnote under a column has a
/// ratio of 3.6.
const SPARSE: f32 = 4.0;

/// The column that a line from `x0` to `x1` on row `k` of `rows` (one side
/// of `e`, from the edge inwards) goes on: the first row further in with a
/// piece across the line holds the column's next line, nothing of that
/// column lies between them, and the line is within [`PITCH`] line pitches
/// of it. The pitch is the smallest gap between two lines of a column further
/// in, and at most [`SPARSE`] times the line's distance. The line starts where the column's next
/// line or the one after it starts, or lies inside the two. Gives the index
/// of the column's next row and the column's left and right edges.
fn column_at(e: &Edge, rows: &[EdgeRow], k: usize, x0: f32, x1: f32) -> Option<(usize, f32, f32)> {
    let (j1, q1) = rows.iter().enumerate().skip(k + 1).find_map(|(j, r)| e.pieces(r).iter().find(|q| q.x0 < x1 && x0 < q.x1).map(|q| (j, q)))?;
    let across = |r: &EdgeRow| e.pieces(r).iter().find(|q| q.x0 < q1.x1 && q1.x0 < q.x1);
    if rows[k + 1..j1].iter().any(|r| across(r).is_some()) {
        return None;
    }
    let (r2, q2) = rows[j1 + 1..].iter().find_map(|r| across(r).map(|q| (r, q)))?;
    let y1 = rows[j1].y;
    // the pitch: the smallest gap between a row further in and the next row
    // under it with a piece across one of its pieces. A heading or a
    // paragraph gap at the head of the column doesn't double it, nor does a
    // column set with blank lines between its first lines. A gap counts only
    // between two rows that each hold a piece at least twice as wide as the
    // gap: a footnote mark or a superscript over its line is no line
    let widest = |ps: &[EdgePiece]| ps.iter().map(|p| p.x1 - p.x0).fold(0.0f32, f32::max);
    let mut pitch = (y1 - r2.y).abs();
    for (a, ra) in rows.iter().enumerate().skip(k + 1) {
        let pa = e.pieces(ra);
        if let Some(rb) = rows[a + 1..].iter().find(|rb| e.pieces(rb).iter().any(|q| pa.iter().any(|p| p.x0 < q.x1 && q.x0 < p.x1))) {
            let g = (ra.y - rb.y).abs();
            if g > 0.0 && widest(pa) >= 2.0 * g && widest(e.pieces(rb)) >= 2.0 * g {
                pitch = pitch.min(g);
            }
        }
    }
    let gap = (rows[k].y - y1).abs();
    // and on a page of few lines no pitch at all: the row after the
    // column's next line may be one at the other end of the page
    if pitch <= 0.0 || gap > PITCH * pitch || pitch > SPARSE * gap {
        return None;
    }
    let (cx0, cx1) = (q1.x0.min(q2.x0), q1.x1.max(q2.x1));
    let inside = (x0 - q1.x0).abs() <= NEAR || (x0 - cx0).abs() <= NEAR || (x0 >= cx0 - NEAR && x1 <= cx1);
    inside.then_some((j1, cx0, cx1))
}

/// Whether row `k` of `rows` (one side of `e`, from the edge inwards) is a
/// line of one column of the body, with another column beside it: the last
/// line of a column that ends lower than the one beside it, or the first of
/// one that starts higher. Gives the index of the column's next row.
fn continues_column(e: &Edge, rows: &[EdgeRow], k: usize) -> Option<usize> {
    let row = &rows[k];
    let ps = e.pieces(row);
    let (first, last) = (ps.first()?, ps.last()?);
    if let Some((j, cx0, cx1)) = column_at(e, rows, k, first.x0, last.x1) {
        // another column: a piece clear of this one on another edge row
        let (lo, hi) = (cx0.min(first.x0), cx1.max(last.x1));
        let beside = e.top.iter().chain(&e.bottom).filter(|r| r.y != row.y).any(|r| e.pieces(r).iter().any(|q| q.x1 < lo || q.x0 > hi));
        if beside {
            return Some(j);
        }
    }
    if ps.len() < 2 {
        return None;
    }
    // each piece heads (or ends) a column of its own: a head over each
    // column on one baseline
    let mut next = usize::MAX;
    let mut cols: Vec<(f32, f32)> = Vec::new();
    for p in ps {
        let (j, cx0, cx1) = column_at(e, rows, k, p.x0, p.x1)?;
        if cols.iter().any(|&(a, b)| a < cx1 && cx0 < b) {
            return None;
        }
        cols.push((cx0, cx1));
        next = next.min(j);
    }
    Some(next)
}

/// How many rows of `side` peel as furniture, from the edge inwards.
fn peel(window: &[&Edge], at: usize, side: Side, need: usize) -> usize {
    let e = window[at];
    let rows = side_rows(e, side);
    let deep = match side {
        Side::Top => DEEP_TOP,
        Side::Bottom => DEEP_BOTTOM,
    };
    let mut peeled = 0;
    let mut conts: Vec<(usize, usize)> = Vec::new();
    for (k, row) in rows.iter().enumerate() {
        let mut rep = by_text(window, at, row, side, need);
        if !rep.iter().any(|&r| r) {
            break;
        }
        // slot-mate: on a row where two pieces repeat by text (a page number
        // and a publication title), a piece that changes from page to page
        // (the chapter title between them) counts when on `need` other pages
        // everything at its place repeats too. There, a piece repeats when
        // one other page of this window has it: the window holds only part
        // of a neighbour's own, and a title of a two-page chapter is on one
        // other page. A row with one repeated piece takes nothing more.
        let missing = rep.iter().any(|&r| !r);
        if missing && rep.iter().filter(|&&r| r).count() < 2 {
            break;
        }
        // the flags of the other pages' rows at this baseline, taken once for
        // the row: per piece they would cost the row's pieces cubed
        let mates: Vec<Vec<(&[EdgePiece], Vec<bool>)>> = if missing {
            window
                .iter()
                .enumerate()
                .map(|(j, other)| {
                    if j == at {
                        return Vec::new();
                    }
                    side_rows(other, side).iter().filter(|r| (r.y - row.y).abs() <= NEAR).map(|r| (other.pieces(r), by_text(window, j, r, side, 1))).collect()
                })
                .collect()
        } else {
            Vec::new()
        };
        for (m, q) in e.pieces(row).iter().enumerate().filter(|_| missing) {
            if rep[m] {
                continue;
            }
            let mut hits = 0;
            for (j, rows) in mates.iter().enumerate() {
                if j == at {
                    continue;
                }
                let mut over = 0;
                let mut all = true;
                for (pieces, flags) in rows {
                    for (o, &f) in pieces.iter().zip(flags) {
                        if o.x0 < q.x1 && q.x0 < o.x1 {
                            over += 1;
                            all &= f;
                        }
                    }
                }
                if over > 0 && all {
                    hits += 1;
                }
            }
            if hits >= need {
                rep[m] = true;
            }
        }
        if !rep.iter().all(|&r| r) {
            break;
        }
        // a row that goes on a column of the body; the rows after it still
        // count towards the depth, so a deep block stays no furniture
        if let Some(j) = continues_column(e, rows, k) {
            conts.push((k, j));
        }
        peeled += 1;
        // a block deeper than a header is no furniture, unless it is the
        // whole page
        if peeled > deep && e.rows as usize > rows.len() {
            return 0;
        }
    }
    if peeled > deep && peeled < e.rows as usize {
        return 0;
    }
    // furniture stops at the first row that goes on a column whose next line
    // is not furniture too (a letterhead's first line goes on its second)
    conts.iter().find(|&&(_, j)| j >= peeled).map_or(peeled, |&(k, _)| peeled.min(k))
}

/// The header and footer of page `at` of `window`, which holds the edge lines
/// of the pages around it in page order (up to two either side). A row is
/// furniture when, from the edge of the page inwards, every piece of it and of
/// the rows before it repeats at the same place on the other pages: on two of
/// them, or one when the window has three pages or fewer. Page numbers repeat
/// when they count with the pages. A block deeper than four rows at the top or
/// three at the bottom is not furniture, unless it is the whole page. A row
/// that is a line of one column, with another column beside it, is body even
/// when it repeats: the last line of a column that ends lower than the one
/// beside it, or the first of one that starts higher.
pub fn furniture(window: &[&Edge], at: usize) -> Furniture {
    let Some(e) = window.get(at) else {
        return Furniture::default();
    };
    if window.len() < 2 || e.rows == 0 {
        return Furniture::default();
    }
    let need = if window.len() <= 3 { 1 } else { 2 };
    let top = peel(window, at, Side::Top, need);
    let bottom = peel(window, at, Side::Bottom, need);
    let mut f = Furniture::default();
    let tops = &e.top[..top];
    for row in tops {
        f.top.extend(e.pieces(row).iter().flat_map(|p| e.runs(p).iter().copied()));
        f.blank.extend(e.pieces(row).iter().flat_map(|p| e.blank_runs(p).iter().copied()));
    }
    // on a short page the top and bottom rows are the same rows: a row peeled
    // from both edges goes to the top
    for row in e.bottom[..bottom].iter().rev() {
        if tops.iter().any(|t| t.y == row.y) {
            continue;
        }
        f.bottom.extend(e.pieces(row).iter().flat_map(|p| e.runs(p).iter().copied()));
        f.blank.extend(e.pieces(row).iter().flat_map(|p| e.blank_runs(p).iter().copied()));
    }
    f
}

/// Characters around a page number: "- 7 -", "[vii]", "(12)", "| 3 |", "• 4".
fn is_trim(c: char) -> bool {
    matches!(c, '-' | '\u{2013}' | '\u{2014}' | '[' | ']' | '(' | ')' | '.' | '|' | '\u{2022}' | '\u{00b7}')
}

/// The kind of a piece and the hash of its shape, given its text lowercased
/// without white space.
fn shape_of(s: &str, out: &mut Vec<u8>) -> (Kind, u64) {
    let lettered = s.chars().any(char::is_alphabetic);
    let mut tmp = String::new();
    if let Some(found) = number_shape(s, lettered, &mut tmp) {
        return found;
    }
    if lettered {
        return (Kind::Text, hash(fold_digits(s, out)));
    }
    numbers_shape(s, out).unwrap_or_else(|| (Kind::Exact, hash(s.as_bytes())))
}

/// The kind and shape of `s`, without letters, when it is two or three
/// numbers (see [`Kind::Numbers`]). `out` is a buffer.
fn numbers_shape(s: &str, out: &mut Vec<u8>) -> Option<(Kind, u64)> {
    let core = s.trim_matches(is_trim);
    let start = s.len() - s.trim_start_matches(is_trim).len();
    let mut values = [0i32; 3];
    let mut n = 0;
    let (mut digits, mut v) = (0, 0i32);
    out.clear();
    out.extend_from_slice(&s.as_bytes()[..start]);
    for c in core.chars() {
        if let Some(d) = c.to_digit(10).filter(|_| c.is_ascii_digit()) {
            digits += 1;
            if digits > 4 {
                return None;
            }
            v = v * 10 + d as i32;
        } else if matches!(c, '/' | '-' | '\u{2013}' | '\u{2014}' | '.') {
            if digits == 0 || n == 2 {
                return None;
            }
            values[n] = v;
            n += 1;
            (digits, v) = (0, 0);
            out.push(b'#');
            let mut b = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
        } else {
            return None;
        }
    }
    if digits == 0 || n == 0 {
        return None;
    }
    values[n] = v;
    out.push(b'#');
    out.extend_from_slice(&s.as_bytes()[start + core.len()..]);
    Some((Kind::Numbers(values), hash(out)))
}

/// `s` with every run of digits one '#' (a digit after a '#' joins it), in
/// `out`.
fn fold_digits<'a>(s: &str, out: &'a mut Vec<u8>) -> &'a [u8] {
    out.clear();
    let mut digits = false;
    for &b in s.as_bytes() {
        let d = b.is_ascii_digit();
        if !(d && digits) {
            out.push(if d { b'#' } else { b });
        }
        digits = d || b == b'#';
    }
    out
}

/// The kind and shape of `s` when it is a page number (see [`Kind::Number`]);
/// `lettered` is whether it has a letter. `out` is a buffer.
fn number_shape(s: &str, lettered: bool, out: &mut String) -> Option<(Kind, u64)> {
    let core = s.trim_matches(is_trim);
    if core.is_empty() || core.len() > ROMAN_MAX {
        return None;
    }
    let start = s.len() - s.trim_start_matches(is_trim).len();
    let v = (!lettered && core.len() <= 4 && core.bytes().all(|b| b.is_ascii_digit()))
        .then(|| core.parse().ok())
        .flatten()
        .or_else(|| core.bytes().all(|b| b"ivxlcdm".contains(&b)).then(|| roman(core)).flatten())?;
    out.clear();
    out.push_str(&s[..start]);
    out.push('#');
    out.push_str(&s[start + core.len()..]);
    Some((Kind::Number(v), hash(out.as_bytes())))
}

/// The value of a lowercase roman numeral of up to [`ROMAN_MAX`] letters,
/// written the usual way ("iv", not "iiii").
fn roman(s: &str) -> Option<i32> {
    if s.is_empty() || s.len() > ROMAN_MAX {
        return None;
    }
    let value = |c: u8| match c {
        b'i' => Some(1),
        b'v' => Some(5),
        b'x' => Some(10),
        b'l' => Some(50),
        b'c' => Some(100),
        b'd' => Some(500),
        b'm' => Some(1000),
        _ => None,
    };
    let digits: Vec<i32> = s.bytes().map(value).collect::<Option<_>>()?;
    let mut total = 0;
    for (k, &d) in digits.iter().enumerate() {
        if digits.get(k + 1).is_some_and(|&next| next > d) {
            total -= d;
        } else {
            total += d;
        }
    }
    (total > 0 && to_roman(total) == s).then_some(total)
}

fn to_roman(mut v: i32) -> String {
    const TABLE: [(i32, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for (n, s) in TABLE {
        while v >= n {
            out.push_str(s);
            v -= n;
        }
    }
    out
}

/// A 64-bit hash of a shape, eight bytes at a time: the same on every run and
/// every platform (no random state).
/// [`hash`], never 0.
fn word_hash(bytes: &[u8]) -> NonZeroU64 {
    NonZeroU64::new(hash(bytes)).unwrap_or(NonZeroU64::MIN)
}

fn hash(bytes: &[u8]) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut h: u64 = bytes.len() as u64;
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        let w = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        h = (h.rotate_left(5) ^ w).wrapping_mul(K);
    }
    let mut tail = [0u8; 8];
    tail[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
    h = (h.rotate_left(5) ^ u64::from_le_bytes(tail)).wrapping_mul(K);
    // spread the high bits down, so nearby inputs differ in every bit
    h ^= h >> 32;
    h = h.wrapping_mul(K);
    h ^ (h >> 29)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::Run;

    /// A page from (text, x, y, size) runs, upright, about half an em per letter.
    fn page(runs: &[(&str, f32, f32, f32)]) -> PageRuns {
        let mut p = PageRuns::default();
        for &(t, x, y, size) in runs {
            let start = p.text.len() as u32;
            p.text.push_str(t);
            let w = 0.5 * size * t.chars().count() as f32;
            p.runs.push(Run { start, end: p.text.len() as u32, x0: x, y0: y, x1: x + w, y1: y, size, space: 0.25 * size });
        }
        p
    }

    fn kind(s: &str) -> Kind {
        shape_of(s, &mut Vec::new()).0
    }

    fn shape(s: &str) -> u64 {
        let p = page(&[(s, 72.0, 700.0, 10.0)]);
        let e = edge(&p, 612.0);
        e.pieces(&e.top[0])[0].shape
    }

    #[test]
    fn three_pieces_on_one_baseline_are_one_row() {
        let p = page(&[("28", 72.0, 40.0, 9.0), ("Chapter 3 Dependents", 250.0, 40.0, 9.0), ("Publication 17 (2025)", 450.0, 40.2, 9.0)]);
        let e = edge(&p, 612.0);
        assert_eq!(e.rows, 1);
        assert_eq!(e.top.len(), 1);
        let row = e.pieces(&e.top[0]);
        assert_eq!(row.len(), 3);
        assert_eq!(row[0].kind, Kind::Number(28));
        assert_eq!(row[1].kind, Kind::Text);
        assert_eq!(e.runs(&row[2]), [2]);
        assert!(row[0].x1 < row[1].x0);
    }

    #[test]
    fn runs_closer_than_an_em_are_one_piece() {
        let p = page(&[("Form", 72.0, 700.0, 10.0), ("W-9", 95.0, 700.0, 10.0), ("Page 2", 500.0, 700.0, 10.0)]);
        let e = edge(&p, 612.0);
        let pieces = e.pieces(&e.top[0]);
        assert_eq!(pieces.len(), 2);
        assert_eq!(e.runs(&pieces[0]), [0, 1]);
        assert_eq!(pieces[0].shape, shape("formw-#"));
    }

    #[test]
    fn page_numbers() {
        assert_eq!(kind("vii"), Kind::Number(7));
        assert_eq!(kind("xiv"), Kind::Number(14));
        assert_eq!(kind("12"), Kind::Number(12));
        assert_eq!(kind("-12-"), Kind::Number(12));
        assert_eq!(kind("[iv]"), Kind::Number(4));
        assert_eq!(kind("\u{2014}3\u{2014}"), Kind::Number(3));
        assert_eq!(kind("12345"), Kind::Exact);
        assert_eq!(kind("iiii"), Kind::Text);
        assert_eq!(kind("viiiiiii"), Kind::Text);
        assert_eq!(kind("page"), Kind::Text);
        // the number is folded: pages count up with one shape
        assert_eq!(shape("- 3 -"), shape("- 4 -"));
        assert_eq!(shape("vii"), shape("ix"));
        assert_eq!(shape("vii"), shape("12"));
        assert_ne!(shape("(3)"), shape("3"));
    }

    #[test]
    fn a_piece_is_shaped_as_its_text() {
        // the pieces of a row take their shape in one pass over ASCII runs:
        // the same kind and shape as the text lowercased without white space
        for t in ["Page 5 of 142", "- 12 -", "[IV]", "MIX", "vii", "12345", "12,000 12,050", "Publication 17 (2025)", "a1b22c333", "##7##", "#1", "1#2", "(3)", "-", "x", "Ünïcode 12 page", "Chapter IV", "2025", "3 / 40", "iiii"] {
            let p = page(&[(t, 72.0, 700.0, 10.0)]);
            let e = edge(&p, 612.0);
            let piece = &e.pieces(&e.top[0])[0];
            let s: String = t.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
            assert_eq!((piece.kind, piece.shape), shape_of(&s, &mut Vec::new()), "{t}");
            let word = matches!(piece.kind, Kind::Number(_)) && s.bytes().any(|b| b.is_ascii_alphabetic());
            assert_eq!(piece.word, word.then(|| word_hash(s.as_bytes())), "{t}");
        }
    }

    #[test]
    fn digits_fold_in_text() {
        assert_eq!(kind("Page 5 of 142"), Kind::Text);
        assert_eq!(shape("Page 5 of 142"), shape("Page 6 of 142"));
        assert_eq!(shape("Page 5 of 142"), shape("page 77 of 9"));
        assert_ne!(shape("Page 5 of 142"), shape("Page 5 to 142"));
    }

    #[test]
    fn figures_without_letters_are_exact() {
        assert_eq!(kind("12,00012,0501,205"), Kind::Exact);
        let p = page(&[("12,000 12,050 1,205", 72.0, 700.0, 10.0)]);
        let e = edge(&p, 612.0);
        let piece = &e.pieces(&e.top[0])[0];
        assert_eq!(piece.kind, Kind::Exact);
        assert_ne!(piece.shape, shape("12,000 12,050 1,206"));
    }

    #[test]
    fn a_turned_run_is_in_no_row() {
        let mut p = page(&[("Header", 72.0, 750.0, 10.0), ("Body", 72.0, 400.0, 10.0)]);
        let start = p.text.len() as u32;
        p.text.push_str("Margin note");
        p.runs.push(Run { start, end: p.text.len() as u32, x0: 20.0, y0: 300.0, x1: 20.0, y1: 360.0, size: 10.0, space: 2.5 });
        let e = edge(&p, 612.0);
        assert_eq!(e.rows, 2);
        let all: Vec<u32> = e.top.iter().chain(&e.bottom).flat_map(|r| e.pieces(r)).flat_map(|p| e.runs(p).iter().copied()).collect();
        assert!(!all.contains(&2));
    }

    #[test]
    fn a_skewed_page_has_no_edge() {
        let mut p = page(&[("Header", 72.0, 750.0, 10.0)]);
        let start = p.text.len() as u32;
        p.text.push_str("Scanned line");
        p.runs.push(Run { start, end: p.text.len() as u32, x0: 72.0, y0: 400.0, x1: 200.0, y1: 404.0, size: 10.0, space: 2.5 });
        let e = edge(&p, 612.0);
        assert_eq!(e, Edge { width: 612.0, ..Edge::default() });
    }

    #[test]
    fn one_leaning_run_on_a_straight_page_keeps_the_edge() {
        // a label drawn at a slight angle in a figure: the page is not a
        // scan, and layout reads it straight
        let mut p = page(&[("Header", 72.0, 750.0, 10.0), ("Body one", 72.0, 400.0, 10.0), ("Body two", 72.0, 388.0, 10.0), ("Footer", 72.0, 40.0, 10.0)]);
        let start = p.text.len() as u32;
        p.text.push_str("Axis");
        p.runs.push(Run { start, end: p.text.len() as u32, x0: 300.0, y0: 500.0, x1: 330.0, y1: 500.5, size: 10.0, space: 2.5 });
        let e = edge(&p, 612.0);
        assert_eq!(e.rows, 5);
        assert_eq!(e.top[0].y, 750.0);
        assert_eq!(e.bottom[0].y, 40.0);
    }

    #[test]
    fn a_short_page_has_the_same_rows_at_both_edges() {
        let p = page(&[("One", 72.0, 700.0, 10.0), ("Two", 72.0, 600.0, 10.0), ("Three", 72.0, 500.0, 10.0)]);
        let e = edge(&p, 612.0);
        assert_eq!(e.rows, 3);
        assert_eq!(e.top.len(), 3);
        assert_eq!(e.bottom.len(), 3);
        let mut bottom = e.bottom.clone();
        bottom.reverse();
        assert_eq!(e.top, bottom);
    }

    #[test]
    fn a_long_page_keeps_twelve_rows_at_the_top_and_ten_at_the_bottom() {
        let rows: Vec<String> = (0..30).map(|i| format!("Line {i}")).collect();
        let runs: Vec<(&str, f32, f32, f32)> = rows.iter().enumerate().map(|(i, t)| (t.as_str(), 72.0, 700.0 - 12.0 * i as f32, 10.0)).collect();
        let e = edge(&page(&runs), 612.0);
        assert_eq!(e.rows, 30);
        assert_eq!(e.top.iter().map(|r| r.y).collect::<Vec<_>>(), (0..12).map(|i| 700.0 - 12.0 * i as f32).collect::<Vec<_>>());
        assert_eq!(e.bottom.iter().map(|r| r.y).collect::<Vec<_>>(), (0..10).map(|i| 700.0 - 12.0 * (29 - i) as f32).collect::<Vec<_>>());
    }

    #[test]
    fn white_space_is_no_piece_and_no_row() {
        let p = page(&[("   ", 72.0, 750.0, 10.0), ("Body", 72.0, 400.0, 10.0), (" ", 300.0, 400.0, 10.0)]);
        let e = edge(&p, 612.0);
        assert_eq!(e.rows, 1);
        assert_eq!(e.pieces(&e.top[0]).len(), 1);
    }

    /// Letters only, different for every seed: body text that never repeats.
    fn word(seed: usize) -> String {
        let mut v = seed * 7919 + 104_729;
        (0..7)
            .map(|_| {
                let c = (b'a' + (v % 26) as u8) as char;
                v /= 26;
                v += 13;
                c
            })
            .collect()
    }

    type Spec = Vec<(String, f32, f32, f32)>;

    /// Two columns of body text, `rows` lines each, different on every page.
    fn columns(i: usize, rows: usize) -> Spec {
        let mut v = Vec::new();
        for k in 0..rows {
            let y = 700.0 - 12.0 * k as f32;
            v.push((format!("{} {}", word(i * 1000 + k), word(i * 1000 + k + 500)), 72.0, y, 10.0));
            v.push((format!("{} {}", word(i * 1000 + k + 200), word(i * 1000 + k + 700)), 320.0, y, 10.0));
        }
        v
    }

    fn pages(n: usize, f: impl Fn(usize) -> Spec) -> Vec<PageRuns> {
        (0..n)
            .map(|i| {
                let spec = f(i);
                let runs: Vec<(&str, f32, f32, f32)> = spec.iter().map(|(t, x, y, s)| (t.as_str(), *x, *y, *s)).collect();
                page(&runs)
            })
            .collect()
    }

    /// The texts of the header and footer runs of page `at`.
    fn furniture_of(ps: &[PageRuns], at: usize) -> (Vec<String>, Vec<String>) {
        let lo = at.saturating_sub(2);
        let hi = (at + 2).min(ps.len() - 1);
        let edges: Vec<Edge> = ps[lo..=hi].iter().map(|p| edge(p, 612.0)).collect();
        let window: Vec<&Edge> = edges.iter().collect();
        let f = furniture(&window, at - lo);
        let text = |v: &[u32]| {
            let mut out: Vec<String> = v.iter().map(|&r| {
                let r = &ps[at].runs[r as usize];
                ps[at].text[r.start as usize..r.end as usize].to_string()
            }).collect();
            out.sort();
            out
        };
        (text(&f.top), text(&f.bottom))
    }

    fn s(v: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = v.iter().map(|t| t.to_string()).collect();
        v.sort();
        v
    }

    #[test]
    fn a_three_piece_footer_under_three_columns() {
        let ps = pages(5, |i| {
            let mut v = Spec::new();
            for k in 0..30 {
                let y = 700.0 - 12.0 * k as f32;
                for (c, x) in [72.0, 250.0, 430.0].into_iter().enumerate() {
                    v.push((word(i * 1000 + k * 3 + c), x, y, 9.0));
                }
            }
            v.push(((26 + i).to_string(), 72.0, 40.0, 9.0));
            v.push(("Chapter 3 Dependents".into(), 250.0, 40.0, 9.0));
            v.push(("Publication 17 (2025)".into(), 450.0, 40.0, 9.0));
            v
        });
        for at in 0..5 {
            let (top, bottom) = furniture_of(&ps, at);
            assert!(top.is_empty(), "page {at}");
            assert_eq!(bottom, s(&[&(26 + at).to_string(), "Chapter 3 Dependents", "Publication 17 (2025)"]), "page {at}");
        }
    }

    #[test]
    fn a_header_over_the_right_column_only() {
        let ps = pages(5, |i| {
            let mut v = columns(i, 30);
            v.push(("DIGITAL IDENTITY GUIDELINES".into(), 320.0, 750.0, 9.0));
            v
        });
        let (top, bottom) = furniture_of(&ps, 2);
        assert_eq!(top, s(&["DIGITAL IDENTITY GUIDELINES"]));
        assert!(bottom.is_empty());
    }

    #[test]
    fn page_numbers_mirrored_on_odd_and_even_pages() {
        // "3" ends at the right margin on odd pages, "4" starts at the left on even ones
        let ps = pages(5, |i| {
            let mut v = columns(i, 30);
            let n = (3 + i).to_string();
            let x = if i % 2 == 0 { 540.0 - 5.0 * n.len() as f32 } else { 72.0 };
            v.push((n, x, 40.0, 10.0));
            v
        });
        for at in 0..5 {
            let (_, bottom) = furniture_of(&ps, at);
            assert_eq!(bottom, s(&[&(3 + at).to_string()]), "page {at}");
        }
    }

    #[test]
    fn page_numbers_mirrored_on_a_media_box_that_does_not_start_at_0() {
        // the pages of the test above, drawn on /MediaBox [-30 -30 582 762]
        let ps = pages(5, |i| {
            let mut v = columns(i, 30);
            let n = (3 + i).to_string();
            let x = if i % 2 == 0 { 540.0 - 5.0 * n.len() as f32 } else { 72.0 };
            v.push((n, x, 40.0, 10.0));
            v.into_iter().map(|(t, x, y, size)| (t, x - 30.0, y - 30.0, size)).collect()
        });
        let edges: Vec<Edge> = ps.iter().map(|p| Edge { left: -30.0, ..edge(p, 612.0) }).collect();
        for at in 0..5usize {
            let lo = at.saturating_sub(2);
            let window: Vec<&Edge> = edges[lo..=(at + 2).min(4)].iter().collect();
            let f = furniture(&window, at - lo);
            let r = &ps[at].runs[*f.bottom.first().unwrap_or_else(|| panic!("page {at}: no footer")) as usize];
            assert_eq!(&ps[at].text[r.start as usize..r.end as usize], (3 + at).to_string(), "page {at}");
        }
    }

    #[test]
    fn roman_page_numbers_count() {
        let numerals = ["v", "vi", "vii", "viii", "ix"];
        let ps = pages(5, |i| {
            let mut v = columns(i, 20);
            v.push((numerals[i].into(), 300.0, 40.0, 10.0));
            v
        });
        let (_, bottom) = furniture_of(&ps, 2);
        assert_eq!(bottom, s(&["vii"]));
    }

    #[test]
    fn a_roman_word_that_repeats_unchanged_is_text() {
        // "mix" and "cd" read as roman numerals, but they don't count: they
        // repeat as words. A lone "mix" between other words on the page
        // around it is not furniture.
        let ps = pages(5, |i| {
            let mut v = columns(i, 20);
            v.push(("MIX".into(), 72.0, 750.0, 10.0));
            v.push(("CD".into(), 500.0, 750.0, 10.0));
            v
        });
        assert_eq!(kind("mix"), Kind::Number(1009));
        let (top, _) = furniture_of(&ps, 2);
        assert_eq!(top, s(&["MIX", "CD"]));
        let ps = pages(5, |i| {
            let mut v = columns(i, 20);
            v.push((if i == 2 { "mix".into() } else { word(i + 77) }, 72.0, 750.0, 10.0));
            v
        });
        assert!(furniture_of(&ps, 2).0.is_empty());
    }

    #[test]
    fn a_footer_whose_middle_piece_changes() {
        let footer = |title: fn(usize) -> String| {
            move |i: usize| {
                let mut v = columns(i, 30);
                v.push(((10 + i).to_string(), 72.0, 40.0, 9.0));
                v.push((title(i), 250.0, 40.0, 9.0));
                v.push(("Publication 17".into(), 450.0, 40.0, 9.0));
                v
            }
        };
        // page 2 has a title of its own; on the pages around it the slot
        // holds a title that repeats, beside the number and the publication
        let ps = pages(5, footer(|i| if i == 2 { "Filing Status".into() } else { "Chapter 3 Dependents".into() }));
        assert_eq!(furniture_of(&ps, 2).1, s(&["12", "Filing Status", "Publication 17"]));
        // where the chapter changes, each title still repeats on two other
        // pages of the window
        let ps = pages(7, footer(|i| if i <= 3 { "Chapter 3 Dependents".into() } else { "Chapter 4 Filing Status".into() }));
        assert_eq!(furniture_of(&ps, 3).1, s(&["13", "Chapter 3 Dependents", "Publication 17"]));
        assert_eq!(furniture_of(&ps, 4).1, s(&["14", "Chapter 4 Filing Status", "Publication 17"]));
        // a chapter of two pages (p17 pages 108 and 109): its title is on
        // one other page of the window, and so are the titles beside it. The
        // number and the publication repeat, so one other page is enough for
        // the titles around it
        let ps = pages(7, footer(|i| match i {
            0..=2 => "Chapter 3 Dependents".into(),
            3 | 4 => "Chapter 4 Filing Status".into(),
            _ => "Chapter 5 Standard Deduction".into(),
        }));
        assert_eq!(furniture_of(&ps, 3).1, s(&["13", "Chapter 4 Filing Status", "Publication 17"]));
        assert_eq!(furniture_of(&ps, 4).1, s(&["14", "Chapter 4 Filing Status", "Publication 17"]));
    }

    /// Six pages of two columns over a footer: "Acme Corporation", `middle(i)`
    /// and "Quarterly review" in three pieces.
    fn acme(middle: fn(usize) -> String) -> Vec<PageRuns> {
        pages(6, move |i| {
            let mut v = columns(i, 30);
            v.push(("Acme Corporation".into(), 72.0, 40.0, 9.0));
            v.push((middle(i), 300.0, 40.0, 9.0));
            v.push(("Quarterly review".into(), 480.0, 40.0, 9.0));
            v
        })
    }

    #[test]
    fn page_numbers_written_with_two_or_three_numbers() {
        // "3 / 40", "3-12", "2.4": one number counts with the pages, the
        // others stay
        for middle in [(|i| format!("{} / 40", i + 1)) as fn(usize) -> String, |i| format!("3-{}", i + 1), |i| format!("{}.4", i + 2), |i| format!("1 \u{2013} {} \u{2013} 9", i + 1), |i| format!("{} of 40", i + 1)] {
            let ps = acme(middle);
            for at in 0..6 {
                assert_eq!(furniture_of(&ps, at).1, s(&["Acme Corporation", &middle(at), "Quarterly review"]), "page {at}: {}", middle(at));
            }
        }
        // alone on the row
        let ps = pages(6, |i| {
            let mut v = columns(i, 30);
            v.push((format!("{} / 40", i + 1), 72.0, 40.0, 9.0));
            v
        });
        for at in 0..6 {
            assert_eq!(furniture_of(&ps, at).1, s(&[&format!("{} / 40", at + 1)]), "page {at}");
        }
        assert!(matches!(kind("3/40"), Kind::Numbers(_)));
        assert_eq!(shape("3 / 40"), shape("4 / 40"));
        assert_ne!(shape("3 / 40"), shape("3 - 40"));
        assert_eq!(kind("1/2/3/4"), Kind::Exact);
        assert_eq!(kind("12345/6"), Kind::Exact);
    }

    #[test]
    fn numbers_that_dont_count_with_the_pages_are_not_furniture() {
        // both numbers change, or the one that changes doesn't count by one
        // a page
        for middle in [(|i| format!("{} / {}", i + 1, 40 + i)) as fn(usize) -> String, |i| format!("3-{}", 2 * i + 1), |i| format!("{}.{}", 7 * i % 5, i)] {
            let ps = acme(middle);
            assert_eq!(furniture_of(&ps, 2), (vec![], vec![]), "{}", middle(2));
        }
    }

    #[test]
    fn a_year_that_repeats_on_every_page() {
        // a bare number that doesn't change counts as text that repeats when
        // the pages of the same parity in the window have it too
        let ps = acme(|_| "2025".into());
        for at in 0..6 {
            assert_eq!(furniture_of(&ps, at).1, s(&["Acme Corporation", "2025", "Quarterly review"]), "page {at}");
        }
        let ps = pages(6, |i| {
            let mut v = columns(i, 30);
            v.push(("2025".into(), 72.0, 40.0, 9.0));
            v
        });
        for at in 0..6 {
            assert_eq!(furniture_of(&ps, at).1, s(&["2025"]), "page {at}");
        }
        // where the year is on one page of the same parity and not the other
        let ps = pages(6, |i| {
            let mut v = columns(i, 30);
            v.push((if i == 4 { word(99) } else { "2025".into() }, 72.0, 40.0, 9.0));
            v
        });
        assert!(furniture_of(&ps, 2).1.is_empty());
    }

    #[test]
    fn a_piece_beside_one_repeated_piece_needs_text_of_its_own() {
        // a bank statement's page 2 copies the statement title at the right
        // of the first row; the bank name at the left changes, and on three
        // pages around it other lines that happen to read the same fill its
        // slot. One repeated piece on the row is not enough to take the rest
        let ps = pages(5, |i| {
            let mut v = columns(i, 20);
            let left = if i == 2 { "First National Bank".to_string() } else if i == 1 { word(4242) } else { "Quarterly summary of accounts".into() };
            v.push((left, 50.0, 780.0, 10.0));
            v.push(("Statement of account".into(), 449.0, 780.0, 10.0));
            v
        });
        assert_eq!(furniture_of(&ps, 2), (vec![], vec![]));
    }

    #[test]
    fn a_repeated_line_under_one_that_doesnt_is_not_furniture() {
        let ps = pages(5, |i| {
            let mut v = columns(i, 20);
            v.push((word(i + 900), 72.0, 760.0, 10.0));
            v.push(("Section heading".into(), 72.0, 740.0, 10.0));
            v
        });
        assert_eq!(furniture_of(&ps, 2), (vec![], vec![]));
    }

    #[test]
    fn seven_repeating_rows_at_the_top_are_none() {
        let ps = pages(5, |i| {
            let mut v = columns(i, 20);
            for k in 0..7 {
                v.push((format!("Letterhead line {}", word(k)), 72.0, 800.0 - 12.0 * k as f32, 10.0));
            }
            v
        });
        assert_eq!(furniture_of(&ps, 2), (vec![], vec![]));
    }

    #[test]
    fn table_figures_with_one_digit_pattern_are_not_furniture() {
        let ps = pages(5, |i| {
            let mut v = columns(i, 20);
            let a = 12_000 + 50 * i;
            v.push((format!("{},{:03} {},{:03}", a / 1000, a % 1000, (a + 50) / 1000, (a + 50) % 1000), 72.0, 450.0, 10.0));
            v
        });
        assert_eq!(furniture_of(&ps, 2), (vec![], vec![]));
    }

    #[test]
    fn the_first_and_last_pages_and_short_files() {
        let footer = |i: usize| {
            move |j: usize| {
                let mut v = columns(j + 10 * i, 20);
                v.push(("Annual report".into(), 72.0, 40.0, 10.0));
                v
            }
        };
        // first page, two pages after it
        let ps = pages(6, footer(0));
        assert_eq!(furniture_of(&ps, 0).1, s(&["Annual report"]));
        assert_eq!(furniture_of(&ps, 5).1, s(&["Annual report"]));
        // a 2-page file: one other page is enough
        let ps = pages(2, footer(1));
        assert_eq!(furniture_of(&ps, 0).1, s(&["Annual report"]));
        assert_eq!(furniture_of(&ps, 1).1, s(&["Annual report"]));
        // a 1-page file has nothing to compare with
        let ps = pages(1, footer(2));
        assert_eq!(furniture_of(&ps, 0), (vec![], vec![]));
    }

    #[test]
    fn a_page_of_one_row_goes_to_the_top() {
        let ps = pages(5, |_| vec![("Intentionally left blank".into(), 200.0, 400.0, 10.0)]);
        assert_eq!(furniture_of(&ps, 2), (s(&["Intentionally left blank"]), vec![]));
    }

    #[test]
    fn a_deep_block_with_other_lines_between_its_rows_on_the_neighbours() {
        // six rows copied at the top of every page; on the pages around the
        // scored one, other lines fall between them, so the block reaches
        // further down there than five rows
        let ps = pages(5, |i| {
            let mut v = columns(i, 20);
            for k in 0..6 {
                v.push((format!("Title block {}", word(k)), 72.0, 790.0 - 14.0 * k as f32, 10.0));
                if i != 2 {
                    v.push((word(i * 50 + k), 72.0, 783.0 - 14.0 * k as f32, 10.0));
                }
            }
            v
        });
        assert_eq!(furniture_of(&ps, 2), (vec![], vec![]));
    }

    #[test]
    fn a_table_header_row_beside_body_text_is_not_furniture() {
        // the right column of pages 1 to 3 starts with the same header row,
        // beside the first line of the left column
        let ps = pages(5, |i| {
            let mut v = columns(i, 20);
            if (1..=3).contains(&i) {
                v.push(("Term Definition".into(), 320.0, 712.0, 10.0));
                v.push((word(i + 300), 72.0, 712.0, 10.0));
            }
            v
        });
        assert_eq!(furniture_of(&ps, 2), (vec![], vec![]));
    }

    #[test]
    fn a_line_that_repeats_at_the_end_of_one_column_is_body() {
        // the left column ends lower than the right one with the same note
        // on every page, 16 points under its last line (12 apart); the page
        // number under both columns is furniture
        let ps = pages(6, |i| {
            let mut v = columns(i, 30);
            v.push(("* Prices exclude tax and delivery.".into(), 72.0, 700.0 - 12.0 * 29.0 - 16.0, 9.0));
            v.push(((i + 1).to_string(), 300.0, 40.0, 9.0));
            v
        });
        for at in 0..6 {
            assert_eq!(furniture_of(&ps, at), (vec![], s(&[&(at + 1).to_string()])), "page {at}");
        }
        // a two-page file: the same line 18 points under the left column
        let ps = pages(2, |i| {
            let mut v = columns(i, 30);
            v.push(("Please initial here:".into(), 72.0, 700.0 - 12.0 * 29.0 - 18.0, 10.0));
            v
        });
        assert_eq!(furniture_of(&ps, 0), (vec![], vec![]));
        assert_eq!(furniture_of(&ps, 1), (vec![], vec![]));
    }

    #[test]
    fn a_footnote_mark_near_the_edge_does_not_set_the_pitch() {
        // a 6 point mark 4 points over a line of the right column, five lines
        // from its end: its gap to that line isn't a line pitch, so the note
        // one line under the left column stays body
        let ps = pages(6, |i| {
            let mut v = columns(i, 30);
            v.push(("Continued on the next page".into(), 72.0, 700.0 - 12.0 * 30.0, 10.0));
            v.push(("2".into(), 340.0, 700.0 - 12.0 * 25.0 + 4.0, 6.0));
            v.push(((i + 1).to_string(), 300.0, 40.0, 9.0));
            v
        });
        for at in 0..6 {
            assert_eq!(furniture_of(&ps, at), (vec![], s(&[&(at + 1).to_string()])), "page {at}");
        }
        // the top side: the right column starts a line higher with the same
        // line on every page, and a mark sits in the left column's 4th line
        let ps = pages(6, |i| {
            let mut v = columns(i, 30);
            v.push(("Running header".into(), 72.0, 760.0, 9.0));
            v.push(("Table 3 (continued)".into(), 320.0, 712.0, 10.0));
            v.push(("2".into(), 100.0, 700.0 - 12.0 * 3.0 + 4.0, 6.0));
            v
        });
        for at in 0..6 {
            assert_eq!(furniture_of(&ps, at).0, s(&["Running header"]), "page {at}");
        }
    }

    #[test]
    fn a_line_that_repeats_at_the_top_of_one_column_is_body() {
        // the right column starts one line higher than the left one, with a
        // line that repeats on every page; the running header above both is
        // furniture
        let ps = pages(5, |i| {
            let mut v = columns(i, 40);
            v.push(("Running header".into(), 72.0, 760.0, 9.0));
            v.push(("Term Meaning".into(), 320.0, 712.0, 10.0));
            v
        });
        assert_eq!(furniture_of(&ps, 2).0, s(&["Running header"]));
        // a head over each column on one baseline, 18 points over the columns
        let ps = pages(5, |i| {
            let mut v = columns(i, 40);
            v.push(("Glossary (continued)".into(), 72.0, 718.0, 11.0));
            v.push(("Term Meaning".into(), 320.0, 718.0, 11.0));
            v
        });
        assert_eq!(furniture_of(&ps, 2), (vec![], vec![]));
    }

    #[test]
    fn furniture_near_one_column_stays_furniture() {
        // a header at the right, 40 points above the columns, over only the
        // longer lines of the right column: those lines are 36 points apart,
        // but the column's own pitch is 12
        let ps = pages(5, |i| {
            let mut v = columns(i, 40);
            for k in [1usize, 4] {
                let y = 700.0 - 12.0 * k as f32;
                let at = v.iter().position(|r| r.1 == 320.0 && r.2 == y).unwrap();
                v[at].0 = format!("{} {} {}", word(i * 1000 + k + 300), word(i * 1000 + k + 600), word(i * 1000 + k + 800));
            }
            v.push(("Chapter Two".into(), 420.0, 740.0, 9.0));
            v
        });
        assert_eq!(furniture_of(&ps, 2).0, s(&["Chapter Two"]));
        // a letterhead of two lines 10 points apart over a table of two
        // columns: the first line goes on the second, which repeats too
        let ps = pages(5, |i| {
            let mut v = columns(i, 40);
            v.push(("Acme Bank".into(), 72.0, 744.0, 8.0));
            v.push(("1 Main Street".into(), 72.0, 734.0, 8.0));
            v
        });
        assert_eq!(furniture_of(&ps, 2).0, s(&["1 Main Street", "Acme Bank"]));
        // a page number under one column of a one-column page is furniture
        let ps = pages(5, |i| {
            let mut v: Spec = (0..40).map(|k| (format!("{} {} {}", word(i * 1000 + k), word(i * 1000 + k + 500), word(i * 1000 + k + 900)), 72.0, 700.0 - 12.0 * k as f32, 10.0)).collect();
            v.push(((i + 1).to_string(), 90.0, 700.0 - 12.0 * 39.0 - 16.0, 9.0));
            v
        });
        assert_eq!(furniture_of(&ps, 2).1, s(&["3"]));
    }

    /// `n` lines of one column, 12 points apart from `top`, different on
    /// every page.
    fn column(i: usize, c: usize, x: f32, top: f32, n: usize) -> Spec {
        (0..n).map(|k| (format!("{} {} {}", word(i * 1000 + c * 100 + k), word(i * 1000 + c * 100 + k + 50), word(i * 1000 + c * 100 + k + 90)), x, top - 12.0 * k as f32, 10.0)).collect()
    }

    #[test]
    fn a_header_over_columns_that_start_with_a_heading() {
        // a header in two pieces 30 points over two columns, each starting
        // with a heading and a blank line: the column's first gap is two
        // lines, its pitch is one
        let ps = pages(6, |i| {
            let mut v = vec![("Form W-9 (Rev. 3-2024)".to_string(), 72.0, 750.0, 9.0), (format!("Page {}", i + 2), 320.0, 750.0, 9.0)];
            for (c, x) in [72.0, 320.0].into_iter().enumerate() {
                v.push((format!("Heading {}", word(i * 3 + c + 900)), x, 720.0, 10.0));
                v.extend(column(i, c, x, 696.0, 38));
            }
            v.push(("Quarterly review".into(), 250.0, 40.0, 9.0));
            v
        });
        for at in 0..6 {
            assert_eq!(furniture_of(&ps, at), (s(&["Form W-9 (Rev. 3-2024)", &format!("Page {}", at + 2)]), s(&["Quarterly review"])), "page {at}");
        }
        // a header over the right column only, which starts with a heading
        let ps = pages(6, |i| {
            let mut v = vec![("The Annual Report".to_string(), 320.0, 750.0, 9.0)];
            v.extend(column(i, 0, 72.0, 720.0, 40));
            v.push((format!("Heading {}", word(i + 900)), 320.0, 720.0, 10.0));
            v.extend(column(i, 1, 320.0, 696.0, 38));
            v.push(((i + 1).to_string(), 300.0, 40.0, 9.0));
            v
        });
        for at in 0..6 {
            assert_eq!(furniture_of(&ps, at), (s(&["The Annual Report"]), s(&[&(at + 1).to_string()])), "page {at}");
        }
    }

    /// A statement's letterhead: a name and two lines under it at the left,
    /// two address lines at the right; `body` lines and a footer.
    fn letterhead(i: usize, body: usize) -> Spec {
        let mut v: Spec = vec![
            ("Northwind Traders Ltd".into(), 50.0, 760.0, 16.0),
            ("12 High Street, Leeds".into(), 440.0, 760.0, 10.0),
            ("LS1 4AB, United Kingdom".into(), 446.0, 748.0, 10.0),
            ("Account 4471-2209".into(), 50.0, 742.4, 10.0),
            ("Statement for March 2025".into(), 50.0, 730.4, 10.0),
        ];
        for k in 0..body {
            v.push((format!("{} {} {} {}", word(i * 100 + k), word(i * 100 + k + 30), word(i * 100 + k + 60), word(i * 100 + k + 80)), 50.0, 721.8 - 12.7 * (body - 1 - k) as f32 - (721.8 - 670.9 - 12.7 * (body - 1) as f32), 10.0));
        }
        v.push(("Registered in England and Wales, company 0123456".into(), 150.0, 60.0, 8.0));
        v
    }

    #[test]
    fn a_letterhead_over_a_short_page_stays_whole() {
        // one line of body: the row after it is the footer, hundreds of
        // points away, and is no pitch of a column
        let head = s(&["Northwind Traders Ltd", "12 High Street, Leeds", "LS1 4AB, United Kingdom", "Account 4471-2209", "Statement for March 2025"]);
        let foot = s(&["Registered in England and Wales, company 0123456"]);
        let ps = pages(6, |i| letterhead(i, 1));
        for at in 0..6 {
            assert_eq!(furniture_of(&ps, at), (head.clone(), foot.clone()), "page {at}");
        }
        // a short page among pages of five lines of body (page 383 of the
        // benchmark's invoices)
        let ps = pages(5, |i| letterhead(i, if i == 2 { 1 } else { 5 }));
        assert_eq!(furniture_of(&ps, 2), (head, foot));
    }

    #[test]
    fn a_footer_close_under_columns_stays_in_them() {
        // the documented limit: a footer 1.5 line pitches under three
        // columns, with no gap that tells it from a column's last line, is
        // read as the columns' last lines (IRS Publication 17 sets it 1.84
        // pitches under, and there it is found)
        let three = |drop: f32| {
            pages(6, move |i| {
                let mut v: Spec = [60.0, 240.0, 420.0].into_iter().enumerate().flat_map(|(c, x)| column(i, c, x, 720.0, 40)).collect();
                let y = 720.0 - 12.0 * 39.0 - drop;
                v.push(((26 + i).to_string(), 60.0, y, 9.0));
                v.push(("Chapter 3 Dependents".into(), 250.0, y, 9.0));
                v.push(("Publication 17 (2025)".into(), 440.0, y, 9.0));
                v
            })
        };
        let ps = three(18.0);
        assert_eq!(furniture_of(&ps, 2), (vec![], vec![]));
        let ps = three(22.0);
        assert_eq!(furniture_of(&ps, 2), (vec![], s(&["28", "Chapter 3 Dependents", "Publication 17 (2025)"])));
        // a page number 1.5 pitches under the middle of three columns
        let mid = |drop: f32| {
            pages(6, move |i| {
                let mut v: Spec = [60.0, 240.0, 420.0].into_iter().enumerate().flat_map(|(c, x)| column(i, c, x, 720.0, 40)).collect();
                v.push(((i + 1).to_string(), 300.0, 720.0 - 12.0 * 39.0 - drop, 9.0));
                v
            })
        };
        assert_eq!(furniture_of(&mid(18.0), 2), (vec![], vec![]));
        assert_eq!(furniture_of(&mid(30.0), 2), (vec![], s(&["3"])));
    }
}
