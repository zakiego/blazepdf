//! The printed rows of a PDF, for the torn-rows and furniture-out counts of
//! the tagged rows (bench/block_score.py).
//!
//! ```text
//! printed-rows <file.pdf>
//! printed-rows --pieces <file.pdf>
//! ```
//!
//! Every page's runs (glyph positions, before any reading order) are grouped
//! by baseline and written left to right, one printed row per line, pages
//! split by form feed. Two runs of a row more than an em apart are written
//! with three spaces between them (a gutter, a cell, a comment set off from
//! its statement), closer ones with one. block_score.py cuts a row at three
//! spaces and asks whether the tags read the two pieces as one run.
//!
//! With --pieces, every piece (runs of a row less than an em apart) is a line
//! of its own: the row's index from the top, a tab, 1 when all its text is
//! inside /Artifact marked content and 0 when not, a tab, its text. Turned
//! runs follow, one per line, with the row -1. block_score.py finds the
//! running headers and footers among them.
//!
//! No reading order goes into this: it is the same for every order of a file.
//! This file is hashed into the tagged scorer (reading_order.py), so an edit
//! that moves a row needs --relabel.

use std::io::Write as _;
use std::process::ExitCode;

use prasasti_pdf::document::Document;
use prasasti_pdf::text::{page_runs, PageRuns, Run, ARTIFACT};

/// Two runs closer than this many points to one baseline share a row, at
/// least; a tenth of the font size when that is more.
const SAME_ROW: f32 = 0.5;
/// A gap of at least this many ems between two runs of a row cuts it.
const GAP_EM: f32 = 1.0;

fn level(r: &Run) -> bool {
    (r.y1 - r.y0).abs() <= 0.01 * (r.x1 - r.x0).abs().max(1.0)
}

/// Whether all the text of a run is inside /Artifact marked content.
fn artifact(p: &PageRuns, r: &Run) -> bool {
    if r.start >= r.end {
        return false;
    }
    p.marks.iter().enumerate().all(|(i, m)| {
        let next = p.marks.get(i + 1).map_or(u32::MAX, |n| n.at);
        let overlaps = m.at.max(r.start) < next.min(r.end);
        !overlaps || m.mcid == ARTIFACT
    }) && !p.marks.is_empty()
        && p.marks[0].at <= r.start
}

/// The printed rows of one page, one per line; with `pieces`, one piece per
/// line (see the file's doc).
pub fn rows(p: &PageRuns, pieces: bool) -> String {
    let text =
        |r: &Run| p.text[r.start as usize..r.end as usize].replace(['\n', '\r', '\x0c'], " ");
    let mut idx: Vec<usize> = (0..p.runs.len())
        .filter(|&i| level(&p.runs[i]) && p.runs[i].y0.is_finite() && p.runs[i].x0.is_finite())
        .collect();
    idx.sort_by(|&a, &b| {
        let (ra, rb) = (&p.runs[a], &p.runs[b]);
        rb.y0.total_cmp(&ra.y0).then(ra.x0.total_cmp(&rb.x0))
    });
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut base = f32::NAN;
    for i in idx {
        let r = &p.runs[i];
        let tol = SAME_ROW.max(0.1 * r.size.abs());
        match lines.last_mut() {
            Some(line) if (r.y0 - base).abs() <= tol => line.push(i),
            _ => {
                lines.push(vec![i]);
                base = r.y0;
            }
        }
    }
    let mut out = String::new();
    if pieces {
        for (row, mut line) in lines.into_iter().enumerate() {
            line.sort_by(|&a, &b| p.runs[a].x0.total_cmp(&p.runs[b].x0));
            let mut piece: Vec<usize> = Vec::new();
            let flush = |piece: &mut Vec<usize>, out: &mut String| {
                let t: Vec<String> = piece.iter().map(|&i| text(&p.runs[i]).trim().to_string()).filter(|t| !t.is_empty()).collect();
                if !t.is_empty() {
                    let art = piece.iter().all(|&i| artifact(p, &p.runs[i]));
                    out.push_str(&format!("{row}\t{}\t{}\n", art as u8, t.join(" ")));
                }
                piece.clear();
            };
            for &i in &line {
                let r = &p.runs[i];
                if let Some(&last) = piece.last() {
                    let q = &p.runs[last];
                    if r.x0 - q.x1 >= GAP_EM * q.size.abs().max(r.size.abs()) {
                        flush(&mut piece, &mut out);
                    }
                }
                piece.push(i);
            }
            flush(&mut piece, &mut out);
        }
        for r in p.runs.iter().filter(|r| !level(r)) {
            let t = text(r);
            if !t.trim().is_empty() {
                out.push_str(&format!("-1\t{}\t{}\n", artifact(p, r) as u8, t.trim()));
            }
        }
        return out;
    }
    for mut line in lines {
        line.sort_by(|&a, &b| p.runs[a].x0.total_cmp(&p.runs[b].x0));
        let mut prev: Option<&Run> = None;
        for &i in &line {
            let r = &p.runs[i];
            if let Some(q) = prev {
                let em = q.size.abs().max(r.size.abs());
                out.push_str(if r.x0 - q.x1 >= GAP_EM * em {
                    "   "
                } else {
                    " "
                });
            }
            out.push_str(text(r).trim());
            prev = Some(r);
        }
        out.push('\n');
    }
    // runs that aren't level (rotated text) on lines of their own
    for r in p.runs.iter().filter(|r| !level(r)) {
        out.push_str(text(r).trim());
        out.push('\n');
    }
    out
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pieces = args.first().is_some_and(|a| a == "--pieces");
    let Some(path) = args.get(pieces as usize).cloned() else {
        eprintln!("usage: printed-rows [--pieces] <file.pdf>");
        return ExitCode::from(2);
    };
    let doc = match Document::open(&path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("printed-rows: {path}: {e}");
            return ExitCode::from(1);
        }
    };
    let pages: Vec<String> = doc
        .pages()
        .iter()
        .map(|pg| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rows(&page_runs(&doc, pg), pieces)))
                .unwrap_or_default()
        })
        .collect();
    let mut stdout = std::io::stdout().lock();
    if stdout.write_all(pages.join("\x0c").as_bytes()).is_err() {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
