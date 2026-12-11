//! The edge lines of a page: the printed rows nearest its top and bottom,
//! cut into pieces and reduced to a shape that two pages of one document can
//! compare. A running header, a footer or a page number repeats at the same
//! place on neighbouring pages; the edge lines are what a page knows of its
//! neighbours.
//!
//! An [`Edge`] is a pure function of one page's runs, so the edges of a
//! document don't depend on the order its pages are read in.

use crate::layout::direction;
use crate::text::{PageRuns, Run};

/// Rows kept from the top of a page.
pub const TOP_ROWS: usize = 5;
/// Rows kept from the bottom of a page.
pub const BOTTOM_ROWS: usize = 4;
/// Two runs closer than this many points to one baseline share a row, at
/// least; a tenth of the font size when that is more.
const SAME_ROW: f32 = 0.5;
/// A gap of at least this many ems between two runs of a row cuts it into
/// pieces.
const GAP_EM: f32 = 1.0;
/// Longest roman numeral read as a page number.
const ROMAN_MAX: usize = 7;

/// The edge lines of one page.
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
}

/// One printed row: runs on one baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeRow {
    /// The baseline.
    pub y: f32,
    /// The row's pieces, left to right.
    pub pieces: Vec<EdgePiece>,
}

/// Runs of a row with less than an em between each two.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgePiece {
    pub x0: f32,
    pub x1: f32,
    pub kind: Kind,
    /// FNV-1a hash of the piece's text, lowercased, without white space, with
    /// digits folded (see [`Kind`]).
    pub shape: u64,
    /// Indices of the piece's runs in the page's runs.
    pub runs: Vec<u32>,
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
    /// Anything else (figures, punctuation), as it is.
    Exact,
}

/// The edge lines of a page whose media box is `width` wide. Only upright
/// runs count; a page whose upright text leans (a scan) has no edge lines.
pub fn edge(page: &PageRuns, width: f32) -> Edge {
    let mut idx: Vec<usize> = Vec::with_capacity(page.runs.len());
    for (i, r) in page.runs.iter().enumerate() {
        match direction(r) {
            (0, s) if s != 0.0 => return Edge { width, ..Edge::default() },
            (0, _) if r.y0.is_finite() && r.x0.is_finite() && r.x1.is_finite() => idx.push(i),
            _ => {}
        }
    }
    let runs = &page.runs;
    idx.sort_by(|&a, &b| runs[b].y0.total_cmp(&runs[a].y0).then(runs[a].x0.total_cmp(&runs[b].x0)));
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
    let row = |k: usize| {
        let (y, a, b) = lines[k];
        EdgeRow { y, pieces: pieces(page, &idx[a..b]) }
    };
    Edge {
        top: (0..n.min(TOP_ROWS)).map(row).collect(),
        bottom: (0..n.min(BOTTOM_ROWS)).map(|k| row(n - 1 - k)).collect(),
        rows: n as u32,
        width,
    }
}

/// The pieces of one row, left to right: cut where two runs are an em apart.
fn pieces(page: &PageRuns, line: &[usize]) -> Vec<EdgePiece> {
    let runs = &page.runs;
    let mut line = line.to_vec();
    line.sort_by(|&a, &b| runs[a].x0.total_cmp(&runs[b].x0));
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut prev: Option<&Run> = None;
    for &i in &line {
        let r = &runs[i];
        match (prev, groups.last_mut()) {
            (Some(q), Some(g)) if r.x0 - q.x1 < GAP_EM * q.size.abs().max(r.size.abs()) => g.push(i),
            _ => groups.push(vec![i]),
        }
        prev = Some(r);
    }
    groups
        .into_iter()
        .filter_map(|g| {
            let mut s = String::new();
            for &i in &g {
                let r = &runs[i];
                let t = page.text.get(r.start as usize..r.end as usize).unwrap_or("");
                s.extend(t.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase));
            }
            if s.is_empty() {
                return None;
            }
            let (kind, shape) = shape_of(&s);
            Some(EdgePiece {
                x0: g.iter().map(|&i| runs[i].x0.min(runs[i].x1)).fold(f32::INFINITY, f32::min),
                x1: g.iter().map(|&i| runs[i].x0.max(runs[i].x1)).fold(f32::NEG_INFINITY, f32::max),
                kind,
                shape: fnv(shape.as_bytes()),
                runs: g.into_iter().map(|i| i as u32).collect(),
            })
        })
        .collect()
}

/// Characters around a page number: "- 7 -", "[vii]", "(12)", "| 3 |", "• 4".
fn is_trim(c: char) -> bool {
    matches!(c, '-' | '\u{2013}' | '\u{2014}' | '[' | ']' | '(' | ')' | '.' | '|' | '\u{2022}' | '\u{00b7}')
}

/// The kind of a piece and the string its shape is hashed from, given its
/// text lowercased without white space.
fn shape_of(s: &str) -> (Kind, String) {
    let core = s.trim_matches(is_trim);
    if !core.is_empty() {
        let start = s.len() - s.trim_start_matches(is_trim).len();
        let folded = || format!("{}#{}", &s[..start], &s[start + core.len()..]);
        let lettered = s.chars().any(char::is_alphabetic);
        if !lettered && core.len() <= 4 && core.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(v) = core.parse() {
                return (Kind::Number(v), folded());
            }
        }
        if let Some(v) = roman(core) {
            return (Kind::Number(v), folded());
        }
    }
    if s.chars().any(char::is_alphabetic) {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            if c.is_ascii_digit() {
                if !out.ends_with('#') {
                    out.push('#');
                }
            } else {
                out.push(c);
            }
        }
        return (Kind::Text, out);
    }
    (Kind::Exact, s.to_string())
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

/// 64-bit FNV-1a: the same on every run and every platform.
fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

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
        shape_of(s).0
    }

    fn shape(s: &str) -> u64 {
        let p = page(&[(s, 72.0, 700.0, 10.0)]);
        edge(&p, 612.0).top[0].pieces[0].shape
    }

    #[test]
    fn three_pieces_on_one_baseline_are_one_row() {
        let p = page(&[("28", 72.0, 40.0, 9.0), ("Chapter 3 Dependents", 250.0, 40.0, 9.0), ("Publication 17 (2025)", 450.0, 40.2, 9.0)]);
        let e = edge(&p, 612.0);
        assert_eq!(e.rows, 1);
        assert_eq!(e.top.len(), 1);
        let row = &e.top[0];
        assert_eq!(row.pieces.len(), 3);
        assert_eq!(row.pieces[0].kind, Kind::Number(28));
        assert_eq!(row.pieces[1].kind, Kind::Text);
        assert_eq!(row.pieces[2].runs, vec![2]);
        assert!(row.pieces[0].x1 < row.pieces[1].x0);
    }

    #[test]
    fn runs_closer_than_an_em_are_one_piece() {
        let p = page(&[("Form", 72.0, 700.0, 10.0), ("W-9", 95.0, 700.0, 10.0), ("Page 2", 500.0, 700.0, 10.0)]);
        let pieces = &edge(&p, 612.0).top[0].pieces;
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].runs, vec![0, 1]);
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
        let piece = &edge(&p, 612.0).top[0].pieces[0];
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
        let all: Vec<u32> = e.top.iter().chain(&e.bottom).flat_map(|r| &r.pieces).flat_map(|p| p.runs.clone()).collect();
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
    fn a_long_page_keeps_five_rows_at_the_top_and_four_at_the_bottom() {
        let rows: Vec<String> = (0..20).map(|i| format!("Line {i}")).collect();
        let runs: Vec<(&str, f32, f32, f32)> = rows.iter().enumerate().map(|(i, t)| (t.as_str(), 72.0, 700.0 - 12.0 * i as f32, 10.0)).collect();
        let e = edge(&page(&runs), 612.0);
        assert_eq!(e.rows, 20);
        assert_eq!(e.top.iter().map(|r| r.y).collect::<Vec<_>>(), vec![700.0, 688.0, 676.0, 664.0, 652.0]);
        assert_eq!(e.bottom.iter().map(|r| r.y).collect::<Vec<_>>(), vec![472.0, 484.0, 496.0, 508.0]);
    }

    #[test]
    fn white_space_is_no_piece_and_no_row() {
        let p = page(&[("   ", 72.0, 750.0, 10.0), ("Body", 72.0, 400.0, 10.0), (" ", 300.0, 400.0, 10.0)]);
        let e = edge(&p, 612.0);
        assert_eq!(e.rows, 1);
        assert_eq!(e.top[0].pieces.len(), 1);
    }
}
