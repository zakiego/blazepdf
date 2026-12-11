//! # prasasti-pdf
//!
//! The PDF engine behind [prasasti](https://crates.io/crates/prasasti): a fast PDF reader focused on getting text out quickly and correctly:
//!
//! - text in reading order (columns, tables, shuffled content streams, words
//!   placed without space characters)
//! - RC4 and AES (128 and 256 bit) decryption
//! - recovery of damaged files (broken or missing cross-reference tables)
//! - zero-copy loading through a memory map, lazy object parsing
//! - optional page-parallel extraction
//!
//! ```no_run
//! let doc = prasasti_pdf::Document::open("paper.pdf")?;
//! println!("{} pages", doc.page_count());
//! for (i, text) in doc.extract_text().iter().enumerate() {
//!     println!("--- page {} ---\n{}", i + 1, text);
//! }
//! # Ok::<(), prasasti_pdf::Error>(())
//! ```

pub mod cmap;
pub mod content;
pub mod crypt;
pub mod document;
pub mod error;
pub mod filters;
pub mod font;
pub mod layout;
pub mod lex;
pub mod object;
pub mod parser;
pub mod repeats;
pub mod structure;
pub mod tagged;
pub mod text;
#[allow(clippy::all)]
mod tables;

pub use document::{Document, PageInfo};
pub use error::{Error, Result};
pub use object::{Dict, ObjRef, Object, Stream};

/// Library version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How the text of a page is put in reading order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Order {
    /// The order of the structure tree on a page of a tagged file whose tags
    /// cover its text and agree with where and in what order the text is
    /// drawn; [`Order::Geometry`] on every other page.
    #[default]
    Auto,
    /// Rebuilt from where the text sits on the page. The structure tree is
    /// never read.
    Geometry,
    /// The order of the structure tree on every page that has tagged text,
    /// whatever it looks like (`/MarkInfo` is ignored too); geometry on the rest.
    Tags,
}

impl Order {
    /// `"auto"`, `"geometry"` or `"tags"`.
    pub fn name(self) -> &'static str {
        match self {
            Order::Auto => "auto",
            Order::Geometry => "geometry",
            Order::Tags => "tags",
        }
    }
}

impl std::fmt::Display for Order {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// An order name that is not `auto`, `geometry` or `tags`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownOrder(pub String);

impl std::fmt::Display for UnknownOrder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown order {:?} (expected auto, geometry or tags)", self.0)
    }
}

impl std::error::Error for UnknownOrder {}

impl std::str::FromStr for Order {
    type Err = UnknownOrder;

    fn from_str(s: &str) -> std::result::Result<Order, UnknownOrder> {
        match s {
            "auto" => Ok(Order::Auto),
            "geometry" => Ok(Order::Geometry),
            "tags" => Ok(Order::Tags),
            other => Err(UnknownOrder(other.to_string())),
        }
    }
}

/// Options for text extraction.
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextOptions {
    pub order: Order,
}

impl TextOptions {
    /// The default options with `order`.
    pub fn with_order(order: Order) -> TextOptions {
        TextOptions { order }
    }
}

fn extract_page(doc: &Document, index: usize, opts: &TextOptions) -> String {
    let runs = page_runs(doc, index);
    let window = || {
        let lo = index.saturating_sub(WINDOW);
        let hi = (index + WINDOW).min(doc.pages().len() - 1);
        ((lo..=hi).map(|j| doc.edge(j)).collect(), index - lo)
    };
    finish_read(doc, index, runs, opts, &window)
}

/// The runs of a page; `None` when reading it panicked. Runs read ahead for
/// a neighbour's edge lines are taken, not read again. A page that can't be
/// read keeps its empty edge lines in the document; one that can keeps them
/// when it is read by position (see [`finish_page`]).
fn page_runs(doc: &Document, index: usize) -> Option<text::PageRuns> {
    if let Some(runs) = doc.take_ahead(index) {
        return Some(runs);
    }
    let runs = read_runs(doc, index);
    if runs.is_none() {
        doc.fill_edge(index, None);
    }
    runs
}

/// The runs of a page read from its content; `None` when reading panicked.
pub(crate) fn read_runs(doc: &Document, index: usize) -> Option<text::PageRuns> {
    let run = std::panic::AssertUnwindSafe(|| text::page_runs(doc, &doc.pages()[index]));
    std::panic::catch_unwind(run).ok()
}

/// The edge lines of the pages around a page, in page order, and which of
/// them is the page.
type Window<'a> = dyn Fn() -> (Vec<&'a repeats::Edge>, usize) + 'a;

/// [`finish_page`] of runs that may have failed to read.
fn finish_read<'a>(doc: &Document, index: usize, runs: Option<text::PageRuns>, opts: &TextOptions, window: &Window<'a>) -> String {
    match runs {
        Some(runs) => finish_page(doc, index, runs, opts, window),
        None => String::new(),
    }
}

/// Pages either side of a page whose edge lines it is laid out among.
const WINDOW: usize = 2;

/// The text of a page from its runs, in the order `opts` asks for. A page
/// read by position is laid out among the edge lines `window` gives.
fn finish_page<'a>(doc: &Document, index: usize, mut runs: text::PageRuns, opts: &TextOptions, window: &Window<'a>) -> String {
    let run = std::panic::AssertUnwindSafe(|| {
        let by_position = |runs: &text::PageRuns| {
            // the page's own edge lines from its runs as read: a page read by
            // its tags builds none
            doc.fill_edge(index, Some(runs));
            let (edges, at) = window();
            layout::layout_among(runs, &edges, at)
        };
        let tree = match opts.order {
            Order::Geometry => None,
            Order::Auto => doc.structure(),
            Order::Tags => doc.struct_tree(),
        };
        match tree.and_then(|t| t.pages.get(index)).filter(|l| !l.is_empty()) {
            Some(leaves) => match tagged::page_text(&mut runs, leaves, opts.order == Order::Auto) {
                Some(text) => text,
                None => by_position(&runs),
            },
            None => by_position(&runs),
        }
    });
    std::panic::catch_unwind(run).unwrap_or_default()
}

/// Pages of a serial whole-document extraction whose runs are held at once:
/// a chunk is read, plus the [`WINDOW`] pages after it for their edge lines,
/// then finished. The pages read ahead are carried into the next chunk. The
/// window is two pages, so a small chunk costs no time and keeps memory low.
const CHUNK_PAGES: usize = 16;

/// Most pages a parallel extraction of a tagged file reads while the
/// structure tree is walked.
#[cfg(feature = "parallel")]
const WALK_PAGES: usize = 1024;

/// A function over a list, on one thread or several, results in order.
trait Each {
    fn each<T: Send, R: Send>(&self, items: Vec<T>, f: &(dyn Fn(T) -> R + Sync)) -> Vec<R>;
}

/// [`Each`] on the calling thread.
struct Serial;

impl Each for Serial {
    fn each<T: Send, R: Send>(&self, items: Vec<T>, f: &(dyn Fn(T) -> R + Sync)) -> Vec<R> {
        items.into_iter().map(f).collect()
    }
}

/// How a page of a whole-document extraction is read, decided before any
/// page is written: by its tags, by position, or not at all (its runs could
/// not be read, or deciding panicked).
enum How {
    Nothing,
    Tags(tagged::Plan),
    Position,
}

/// How page `index` with `runs` is read in the order `opts` asks for: what
/// [`finish_page`] does, without writing the page.
fn plan_page(doc: &Document, index: usize, runs: Option<&text::PageRuns>, opts: &TextOptions) -> How {
    let Some(runs) = runs else {
        return How::Nothing;
    };
    let tree = match opts.order {
        Order::Geometry => None,
        Order::Auto => doc.structure(),
        Order::Tags => doc.struct_tree(),
    };
    let Some(leaves) = tree.and_then(|t| t.pages.get(index)).filter(|l| !l.is_empty()) else {
        return How::Position;
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tagged::plan(runs, leaves, opts.order == Order::Auto))) {
        Ok(Some(plan)) => How::Tags(plan),
        Ok(None) => How::Position,
        Err(_) => How::Nothing,
    }
}

/// The text of page `index` of a whole-document extraction, read as `how`
/// says: `edges` holds the edge lines of the pages from `first` on, at least
/// of the pages around every page read by position.
fn finish_planned(doc: &Document, index: usize, runs: Option<text::PageRuns>, how: How, first: usize, edges: &[Option<repeats::Edge>]) -> String {
    let (Some(mut runs), false) = (runs, matches!(how, How::Nothing)) else {
        return String::new();
    };
    let run = std::panic::AssertUnwindSafe(|| match how {
        How::Tags(plan) => plan.emit(&mut runs),
        _ => {
            let lo = index.saturating_sub(WINDOW);
            let hi = (index + WINDOW).min(doc.pages().len() - 1);
            // every page around one read by position has its edge lines;
            // read a page again rather than lay it out wrong if one hasn't
            let missing: Vec<(usize, repeats::Edge)> = (lo..=hi).filter(|&j| edges[j - first].is_none()).map(|j| (j, doc.edge_of(j, read_runs(doc, j).as_ref()))).collect();
            debug_assert!(missing.is_empty(), "page {index}: no edge lines for {missing:?}");
            let window: Vec<&repeats::Edge> = (lo..=hi).map(|j| edges[j - first].as_ref().or_else(|| missing.iter().find(|m| m.0 == j).map(|m| &m.1))).collect::<Option<_>>().unwrap_or_default();
            layout::layout_among(&runs, &window, index - lo)
        }
    });
    std::panic::catch_unwind(run).unwrap_or_default()
}

/// Whether a page of a parallel extraction gets edge lines.
#[cfg(feature = "parallel")]
enum EdgeState {
    /// Not decided: a page around it is not planned yet.
    Unknown,
    /// Being built, from its runs taken out meanwhile.
    Building,
    /// No page around it is read by position, or none still to finish.
    NotNeeded,
    Built(std::sync::Arc<repeats::Edge>),
}

/// What a parallel extraction knows of a page while it runs.
#[cfg(feature = "parallel")]
struct Pending {
    /// Whether it is read by position, once planned.
    position: Option<bool>,
    edge: EdgeState,
    /// Its runs and how it is read, from when it is read until it is
    /// finished.
    held: Option<(Option<text::PageRuns>, How)>,
    finished: bool,
}

/// A page ready to finish: its index, runs, how it is read and the edge
/// lines around it when it is read by position.
#[cfg(feature = "parallel")]
type Ready = (usize, Option<text::PageRuns>, How, Vec<std::sync::Arc<repeats::Edge>>);

/// Every page's text on the current rayon pool, each page read once, with no
/// wait between pages. A page is read and planned; one read by position gets
/// its edge lines then, and another once the pages within [`WINDOW`] of it
/// are planned and one of them is read by position. A page is finished by
/// whichever thread completes the last thing it waits for. `early` holds the
/// runs of the first pages, read while the structure tree was walked.
#[cfg(feature = "parallel")]
fn extract_parallel(doc: &Document, opts: &TextOptions, early: Vec<Option<text::PageRuns>>) -> Vec<String> {
    use rayon::prelude::*;
    use std::sync::{Arc, Mutex, OnceLock};
    let n = doc.pages().len();
    let around = |k: usize| k.saturating_sub(WINDOW)..=(k + WINDOW).min(n.saturating_sub(1));
    let early: Vec<Mutex<Option<Option<text::PageRuns>>>> = early.into_iter().map(|r| Mutex::new(Some(r))).collect();
    let book: Mutex<Vec<Pending>> = Mutex::new((0..n).map(|_| Pending { position: None, edge: EdgeState::Unknown, held: None, finished: false }).collect());
    let lock = || book.lock().unwrap_or_else(|e| e.into_inner());
    // the pages around `c` whose pages around are all planned now: those
    // that need edge lines are taken out to build them
    let decide = |b: &mut [Pending], c: usize, build: &mut Vec<(usize, (Option<text::PageRuns>, How))>| {
        for k in around(c) {
            if !matches!(b[k].edge, EdgeState::Unknown) || b[k].held.is_none() || around(k).any(|j| b[j].position.is_none()) {
                continue;
            }
            if around(k).any(|j| b[j].position == Some(true)) {
                if let Some(held) = b[k].held.take() {
                    b[k].edge = EdgeState::Building;
                    build.push((k, held));
                }
            } else {
                b[k].edge = EdgeState::NotNeeded;
            }
        }
    };
    // the pages around `c` that have all they wait for
    let ready = |b: &mut [Pending], c: usize, out: &mut Vec<Ready>| {
        for k in around(c) {
            if b[k].held.is_none() || matches!(b[k].edge, EdgeState::Unknown | EdgeState::Building) {
                continue;
            }
            let edges: Vec<Arc<repeats::Edge>> = if b[k].position == Some(true) {
                let edges: Vec<Arc<repeats::Edge>> = around(k).filter_map(|j| if let EdgeState::Built(e) = &b[j].edge { Some(e.clone()) } else { None }).collect();
                if edges.len() < around(k).count() {
                    continue;
                }
                edges
            } else {
                Vec::new()
            };
            if let Some((runs, how)) = b[k].held.take() {
                out.push((k, runs, how, edges));
            }
        }
    };
    let out: Vec<OnceLock<String>> = (0..n).map(|_| OnceLock::new()).collect();
    (0..n).into_par_iter().for_each(|i| {
        let runs = early.get(i).and_then(|m| m.lock().unwrap_or_else(|e| e.into_inner()).take()).unwrap_or_else(|| held_runs(doc, i));
        let how = plan_page(doc, i, runs.as_ref(), opts);
        let position = matches!(how, How::Position);
        let edge = position.then(|| Arc::new(doc.edge_of(i, runs.as_ref())));
        let mut build = Vec::new();
        let mut todo = Vec::new();
        {
            let mut b = lock();
            b[i].position = Some(position);
            b[i].edge = edge.map_or(EdgeState::Unknown, EdgeState::Built);
            b[i].held = Some((runs, how));
            decide(&mut b, i, &mut build);
            ready(&mut b, i, &mut todo);
        }
        for (k, (runs, how)) in build {
            let edge = Arc::new(doc.edge_of(k, runs.as_ref()));
            let mut b = lock();
            b[k].edge = EdgeState::Built(edge);
            b[k].held = Some((runs, how));
            ready(&mut b, k, &mut todo);
        }
        for (k, runs, how, edges) in todo {
            let window: Vec<&repeats::Edge> = edges.iter().map(|e| e.as_ref()).collect();
            let text = finish_among(runs, how, &window, k - k.saturating_sub(WINDOW));
            let _ = out[k].set(text);
            drop(edges);
            // drop the edge lines no page still to finish looks at
            let mut b = lock();
            b[k].finished = true;
            for j in around(k) {
                if around(j).all(|m| b[m].finished) {
                    b[j].edge = EdgeState::NotNeeded;
                }
            }
        }
    });
    out.into_iter()
        .enumerate()
        .map(|(i, t)| {
            debug_assert!(t.get().is_some(), "page {i} was never finished");
            t.into_inner().unwrap_or_default()
        })
        .collect()
}

/// The text of a page of a parallel extraction, read as `how` says; a page
/// read by position is laid out among `window`, where it is at `at`.
#[cfg(feature = "parallel")]
fn finish_among(runs: Option<text::PageRuns>, how: How, window: &[&repeats::Edge], at: usize) -> String {
    let (Some(mut runs), false) = (runs, matches!(how, How::Nothing)) else {
        return String::new();
    };
    let run = std::panic::AssertUnwindSafe(|| match how {
        How::Tags(plan) => plan.emit(&mut runs),
        _ => layout::layout_among(&runs, window, at),
    });
    std::panic::catch_unwind(run).unwrap_or_default()
}

/// Every page's text, a chunk of pages at a time: `read` gives the runs of a
/// range of pages, `each` runs the work of a chunk. Each page is read once.
/// A chunk's pages are planned first (see [`How`]), then only the pages
/// within [`WINDOW`] of a page read by position get edge lines, from their
/// runs as read, and the edge lines are dropped once no page still to finish
/// looks at them.
fn extract_chunked(doc: &Document, opts: &TextOptions, chunk: usize, each: &impl Each, read: &dyn Fn(std::ops::Range<usize>) -> Vec<Option<text::PageRuns>>) -> Vec<String> {
    let n = doc.pages().len();
    let chunk = chunk.max(WINDOW);
    let mut out = Vec::with_capacity(n);
    // pages from `start` on, read ahead with the chunk before
    let mut held: Vec<(Option<text::PageRuns>, How)> = Vec::new();
    let mut by_position = vec![false; n];
    // edge lines of the pages from `first` on
    let mut edges: Vec<Option<repeats::Edge>> = Vec::new();
    let mut first = 0;
    let mut start = 0;
    while start < n {
        let end = (start + chunk).min(n);
        let to = (end + WINDOW).min(n);
        let from = start + held.len();
        let runs: Vec<(usize, Option<text::PageRuns>)> = (from..).zip(read(from..to)).collect();
        let planned = each.each(runs, &|(i, runs)| {
            let how = plan_page(doc, i, runs.as_ref(), opts);
            (runs, how)
        });
        for (i, (_, how)) in (from..).zip(&planned) {
            by_position[i] = matches!(how, How::Position);
        }
        held.extend(planned);
        // the edge lines of the pages around one read by position, while
        // their runs are held: a page before `start` got its own with the
        // chunk before, which knew every page within WINDOW of it
        edges.resize_with(to - first, || None);
        let near = |j: usize| (j.saturating_sub(WINDOW)..(j + WINDOW + 1).min(n)).any(|k| by_position[k]);
        let wanted: Vec<usize> = (start.max(first)..to).filter(|&j| edges[j - first].is_none() && near(j)).collect();
        let held_ref = &held;
        let built = each.each(wanted.clone(), &|j| doc.edge_of(j, held_ref[j - start].0.as_ref()));
        for (j, e) in wanted.into_iter().zip(built) {
            edges[j - first] = Some(e);
        }
        let rest = held.split_off(end - start);
        let pages: Vec<(usize, (Option<text::PageRuns>, How))> = (start..).zip(std::mem::replace(&mut held, rest)).collect();
        let edges_ref = &edges;
        out.extend(each.each(pages, &|(i, (runs, how))| finish_planned(doc, i, runs, how, first, edges_ref)));
        // the next chunk looks back at most WINDOW pages
        let keep = end.saturating_sub(WINDOW).max(first);
        edges.drain(..keep - first);
        first = keep;
        start = end;
    }
    out
}

/// The runs of pages for a whole-document extraction. Runs read ahead by an
/// earlier `page_text` are taken, not read again.
fn held_runs(doc: &Document, index: usize) -> Option<text::PageRuns> {
    doc.take_ahead(index).or_else(|| read_runs(doc, index))
}

/// The order of `page_text`, `extract_text` and `extract_text_parallel`:
/// tag order on pages whose tags can be trusted, positions elsewhere.
const DEFAULT_ORDER: Order = Order::Auto;

impl Document {
    /// Text of one page (0-based), in reading order.
    pub fn page_text(&self, index: usize) -> Result<String> {
        self.page_text_with(index, &TextOptions::with_order(DEFAULT_ORDER))
    }

    /// Text of one page (0-based), with options.
    pub fn page_text_with(&self, index: usize, opts: &TextOptions) -> Result<String> {
        if index >= self.pages().len() {
            return Err(Error::PageOutOfRange(index));
        }
        Ok(extract_page(self, index, opts))
    }

    /// Text of every page, in reading order. Pages that fail to parse come
    /// back empty rather than failing the whole document.
    pub fn extract_text(&self) -> Vec<String> {
        self.extract_text_with(&TextOptions::with_order(DEFAULT_ORDER))
    }

    /// Text of every page, with options.
    pub fn extract_text_with(&self, opts: &TextOptions) -> Vec<String> {
        extract_chunked(self, opts, CHUNK_PAGES, &Serial, &|pages| pages.map(|i| held_runs(self, i)).collect())
    }

    /// Like [`Document::extract_text`], on several threads. `threads == 0`
    /// uses every core.
    #[cfg(feature = "parallel")]
    pub fn extract_text_parallel(&self, threads: usize) -> Vec<String> {
        self.extract_text_parallel_with(threads, &TextOptions::with_order(DEFAULT_ORDER))
    }

    /// Like [`Document::extract_text_with`], on several threads. `threads == 0`
    /// uses every core.
    #[cfg(feature = "parallel")]
    pub fn extract_text_parallel_with(&self, threads: usize, opts: &TextOptions) -> Vec<String> {
        let tagged = opts.order != Order::Geometry && self.catalog().is_some_and(|c| c.get(b"StructTreeRoot").is_some());
        let run = || {
            // The tree walk is one thread's work, and every page waits for it:
            // the other threads read pages from the first on meanwhile.
            let early = if tagged { self.read_during_walk(self.pages().len().min(WALK_PAGES)) } else { Vec::new() };
            extract_parallel(self, opts, early)
        };
        if threads == 0 {
            return run();
        }
        match rayon::ThreadPoolBuilder::new().num_threads(threads).build() {
            Ok(pool) => pool.install(run),
            Err(_) => run(),
        }
    }

    /// Walk the structure tree on this thread while the pool's other
    /// threads read the runs of pages from the first on, at most `max`: the
    /// runs of the pages read, in page order.
    #[cfg(feature = "parallel")]
    fn read_during_walk(&self, max: usize) -> Vec<Option<text::PageRuns>> {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let done = AtomicBool::new(false);
        let claimed = AtomicUsize::new(0);
        let got = std::sync::Mutex::new(Vec::new());
        rayon::scope(|s| {
            for _ in 1..rayon::current_num_threads() {
                s.spawn(|_| {
                    let mut mine = Vec::new();
                    while !done.load(Ordering::Relaxed) {
                        let i = claimed.fetch_add(1, Ordering::Relaxed);
                        if i >= max {
                            break;
                        }
                        mine.push((i, held_runs(self, i)));
                    }
                    got.lock().unwrap_or_else(|e| e.into_inner()).extend(mine);
                });
            }
            self.struct_tree();
            done.store(true, Ordering::Relaxed);
        });
        // every page claimed was read: the pages read are the first ones
        let mut got = got.into_inner().unwrap_or_else(|e| e.into_inner());
        got.sort_unstable_by_key(|g| g.0);
        debug_assert!(got.iter().enumerate().all(|(k, g)| g.0 == k));
        got.into_iter().map(|g| g.1).collect()
    }

    /// Metadata from the document information dictionary.
    pub fn metadata(&self) -> Vec<(String, String)> {
        self.info()
    }
}

/// Open a file and return the text of all pages joined by form feeds.
pub fn extract_text(path: impl AsRef<std::path::Path>) -> Result<String> {
    let doc = Document::open(path)?;
    Ok(doc.extract_text().join("\x0c"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal PDF with the given page content streams.
    pub(crate) fn make_pdf(pages: &[&str]) -> Vec<u8> {
        make_pdf_ext(&pages.iter().map(|c| (*c, "", "")).collect::<Vec<_>>(), &[])
    }

    /// Like `make_pdf`, with extra page entries, extra resources and extra objects.
    /// pages: (content stream, page dictionary entries, resource entries).
    /// `extra` objects are numbered from `4 + 2 * pages.len()`.
    fn make_pdf_ext(pages: &[(&str, &str, &str)], extra: &[String]) -> Vec<u8> {
        make_pdf_cat("", pages, extra)
    }

    /// Like `make_pdf_ext`, with extra catalog entries.
    pub(crate) fn make_pdf_cat(catalog: &str, pages: &[(&str, &str, &str)], extra: &[String]) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n".to_vec();
        let n = pages.len();
        // 1: catalog, 2: pages, 3: font, then page/content pairs, then `extra`
        let mut objs: Vec<String> = vec![
            format!("<< /Type /Catalog /Pages 2 0 R {catalog} >>"),
            format!("<< /Type /Pages /Count {} /Kids [{}] >>", n, (0..n).map(|i| format!("{} 0 R", 4 + 2 * i)).collect::<Vec<_>>().join(" ")),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
        ];
        for (i, (content, page, resources)) in pages.iter().enumerate() {
            objs.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] {} /Resources << /Font << /F1 3 0 R >> {} >> /Contents {} 0 R >>",
                page,
                resources,
                5 + 2 * i
            ));
            objs.push(format!("<< /Length {} >>\nstream\n{}\nendstream", content.len(), content));
        }
        objs.extend(extra.iter().cloned());
        let mut offsets = Vec::new();
        for (i, o) in objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
        for off in offsets {
            out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
        }
        out.extend_from_slice(
            format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", objs.len() + 1, xref).as_bytes(),
        );
        out
    }

    fn form_xobject(content: &str, entries: &str) -> String {
        let bbox = if entries.contains("/BBox") { "" } else { "/BBox [0 0 612 792]" };
        format!("<< /Type /XObject /Subtype /Form {bbox} {} /Resources << /Font << /F1 3 0 R >> >> /Length {} >>\nstream\n{}\nendstream", entries, content.len(), content)
    }

    fn page_text(content: &str) -> String {
        pages_text(&[(content, "", "")], &[]).remove(0)
    }

    fn pages_text(pages: &[(&str, &str, &str)], extra: &[String]) -> Vec<String> {
        Document::from_bytes(make_pdf_ext(pages, extra)).unwrap().extract_text()
    }

    const FILL: &str = "lorem ipsum dolor sit amet consectetur elit";

    /// `n` lines of 10pt text at `x`, 12pt apart, one `Tm` each.
    fn body(x: f32, top: f32, tag: &str, n: usize) -> String {
        let mut s = String::from("BT /F1 10 Tf ");
        for i in 0..n {
            s.push_str(&format!("1 0 0 1 {} {} Tm ({}{} {FILL}) Tj ", x, top - 12.0 * i as f32, tag, i + 1));
        }
        s.push_str("ET ");
        s
    }

    fn body_text(tag: &str, n: usize) -> String {
        (0..n).map(|i| format!("{tag}{} {FILL}", i + 1)).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn simple_document() {
        let pdf = make_pdf(&[
            "BT /F1 12 Tf 72 700 Td (Hello world) Tj 0 -14 Td (Second line) Tj ET",
            "BT /F1 12 Tf 72 700 Td [(Kern)-20(ing) -300 (works)] TJ ET",
        ]);
        let doc = Document::from_bytes(pdf).unwrap();
        assert_eq!(doc.page_count(), 2);
        let t = doc.extract_text();
        assert_eq!(t[0], "Hello world\nSecond line");
        assert_eq!(t[1], "Kerning works");
    }

    #[test]
    fn broken_xref_is_recovered() {
        let mut pdf = make_pdf(&["BT /F1 12 Tf 72 700 Td (Recovered text) Tj ET"]);
        // corrupt startxref
        let pos = pdf.windows(9).rposition(|w| w == b"startxref").unwrap();
        pdf.truncate(pos);
        pdf.extend_from_slice(b"startxref\n999999\n%%EOF\n");
        let doc = Document::from_bytes(pdf).unwrap();
        assert!(doc.was_recovered());
        assert_eq!(doc.extract_text(), vec!["Recovered text".to_string()]);
    }

    #[test]
    fn truncated_file_still_yields_pages() {
        let pdf = make_pdf(&[
            "BT /F1 12 Tf 72 700 Td (Page one text) Tj ET",
            "BT /F1 12 Tf 72 700 Td (Page two text) Tj ET",
        ]);
        // cut off the xref table and trailer
        let cut = pdf.windows(4).position(|w| w == b"xref").unwrap();
        let doc = Document::from_bytes(pdf[..cut].to_vec()).unwrap();
        let t = doc.extract_text();
        assert_eq!(t, vec!["Page one text".to_string(), "Page two text".to_string()]);
    }

    #[test]
    fn shuffled_and_positioned_words() {
        let pdf = make_pdf(&[
            "BT /F1 10 Tf 1 0 0 1 72 680 Tm (third) Tj 1 0 0 1 72 700 Tm (first) Tj 1 0 0 1 72 690 Tm (second) Tj ET",
            // words placed one by one without spaces; Helvetica 'one' = 0.556+0.556+0.556 em
            "BT /F1 10 Tf 1 0 0 1 72 700 Tm (one) Tj 1 0 0 1 91.46 700 Tm (two) Tj ET",
        ]);
        let doc = Document::from_bytes(pdf).unwrap();
        let t = doc.extract_text();
        assert_eq!(t[0], "first\nsecond\nthird");
        assert_eq!(t[1], "one two");
    }

    /// Used to fail: the dates came out after the last line.
    #[test]
    fn e2e_right_aligned_dates() {
        let mut c = String::from("BT /F1 12 Tf 1 0 0 1 51 730 Tm (Studies) Tj /F1 10 Tf ");
        let mut y = 714.0;
        for (name, date, lines) in [("Northfield Institute", "Feb 2021 - Present", 3), ("Eastbrook Academy", "Sep 2015 - Jun 2019", 4), ("Summer Programme run by Four Partner Schools", "Apr 2018 - Oct 2018", 2)] {
            c.push_str(&format!("1 0 0 1 51 {y} Tm ({name}) Tj 1 0 0 1 470 {y} Tm ({date}) Tj "));
            for k in 1..lines {
                c.push_str(&format!("1 0 0 1 51 {} Tm (- detail {k} of this entry) Tj ", y - 14.0 * k as f32));
            }
            y -= 14.0 * lines as f32 + 4.0;
        }
        c.push_str("ET");
        assert_eq!(
            page_text(&c),
            "Studies\n\
             Northfield Institute Feb 2021 - Present\n\
             - detail 1 of this entry\n\
             - detail 2 of this entry\n\
             Eastbrook Academy Sep 2015 - Jun 2019\n\
             - detail 1 of this entry\n\
             - detail 2 of this entry\n\
             - detail 3 of this entry\n\
             Summer Programme run by Four Partner Schools Apr 2018 - Oct 2018\n\
             - detail 1 of this entry"
        );
    }

    /// Dates beside their entries stay on their rows when a two-column skills
    /// block follows on the same page.
    #[test]
    fn e2e_dated_entries_and_a_two_column_block() {
        let mut c = String::from("BT /F1 12 Tf 1 0 0 1 51 730 Tm (Studies) Tj /F1 10 Tf ");
        let mut want = vec!["Studies".to_string()];
        let mut y = 712;
        for (name, date) in [("Northfield Institute", "Feb 2021 - Present"), ("Eastbrook Academy", "Sep 2015 - Jun 2019"), ("Four Partner Schools", "Apr 2018 - Oct 2018")] {
            c.push_str(&format!("1 0 0 1 51 {y} Tm ({name}) Tj 1 0 0 1 470 {y} Tm ({date}) Tj "));
            c.push_str(&format!("1 0 0 1 51 {} Tm (- Grade: A in every course) Tj 1 0 0 1 51 {} Tm (- Focus: number theory) Tj ", y - 13, y - 26));
            want.extend([format!("{name} {date}"), "- Grade: A in every course".into(), "- Focus: number theory".into()]);
            y -= 45;
        }
        c.push_str("/F1 12 Tf 1 0 0 1 51 560 Tm (Skills) Tj /F1 10 Tf ");
        want.push("Skills".into());
        for i in 0..5 {
            c.push_str(&format!("1 0 0 1 51 {y} Tm (- left skill number {n} with detail) Tj 1 0 0 1 310 {y} Tm (- right skill number {n} with detail) Tj ", y = 542 - 13 * i, n = i + 1));
        }
        c.push_str("ET");
        want.extend((1..=5).map(|n| format!("- left skill number {n} with detail")));
        want.extend((1..=5).map(|n| format!("- right skill number {n} with detail")));
        assert_eq!(page_text(&c), want.join("\n"));
    }

    /// Entries with a date over a place at a tab stop, each followed by two
    /// bullets long enough to cross under the dates: every date and place
    /// stays on its row instead of being cut into a column of its own.
    #[test]
    fn e2e_date_over_place_between_long_bullets() {
        let bullet = "- built and shipped the thing for every team in the company and then measured it for a full year afterwards";
        let mut c = String::from("BT /F1 12 Tf 1 0 0 1 51 740 Tm (Experience) Tj /F1 10 Tf ");
        let mut want = vec!["Experience".to_string()];
        let mut y = 716;
        for (name, role, date, place) in [("Northfield Institute", "Research Assistant", "Feb 2021 - Present", "Springfield, Ohio"), ("Eastbrook Academy of Arts", "Teaching Fellow", "Sep 2015 - Jun 2019", "Lakeside, Vermont"), ("Four Partner Schools", "Visiting Tutor", "Apr 2018 - Oct 2018", "Remote")] {
            c.push_str(&format!("1 0 0 1 51 {y} Tm ({name}) Tj 1 0 0 1 430 {y} Tm ({date}) Tj "));
            c.push_str(&format!("1 0 0 1 51 {r} Tm ({role}) Tj 1 0 0 1 430 {r} Tm ({place}) Tj ", r = y - 13));
            c.push_str(&format!("1 0 0 1 51 {} Tm ({bullet}) Tj 1 0 0 1 51 {} Tm ({bullet}) Tj ", y - 26, y - 39));
            want.extend([format!("{name} {date}"), format!("{role} {place}"), bullet.into(), bullet.into()]);
            y -= 62;
        }
        c.push_str("ET");
        assert_eq!(page_text(&c), want.join("\n"));
    }

    /// Used to fail: the columns came out interleaved.
    #[test]
    fn e2e_columns_between_header_and_footer() {
        let header = "Annual Report 2025 - Section 4: Financial Statements and Notes to the Accounts";
        let footer = "Company Confidential - Internal Use Only - Do Not Distribute - Page 3 of 12";
        let c = format!("BT /F1 9 Tf 1 0 0 1 150 760 Tm ({header}) Tj ET {} {} BT /F1 9 Tf 1 0 0 1 150 40 Tm ({footer}) Tj ET", body(50.0, 700.0, "L", 5), body(320.0, 700.0, "R", 5));
        assert_eq!(page_text(&c), format!("{header}\n{}\n{}\n{footer}", body_text("L", 5), body_text("R", 5)));
    }

    /// Used to fail: "2\nE = mc is famous\nH2O is water\nplain line".
    #[test]
    fn e2e_superscript_and_subscript_rise() {
        let c = "BT /F1 10 Tf 72 700 Td (E = mc) Tj 4 Ts /F1 7 Tf (2) Tj 0 Ts /F1 10 Tf ( is famous) Tj 0 -12 Td (H) Tj -2.5 Ts /F1 7 Tf (2) Tj 0 Ts /F1 10 Tf (O is water) Tj 0 -12 Td (plain line) Tj ET";
        assert_eq!(page_text(c), "E = mc2 is famous\nH2O is water\nplain line");
    }

    /// Used to fail: every line came out as its right part, then its left part.
    #[test]
    fn e2e_skewed_scan_with_one_run_per_word() {
        let mut c = String::from("BT /F1 10 Tf ");
        let (s, co) = (1.0f64.to_radians().sin(), 1.0f64.to_radians().cos());
        for line in 0..4 {
            for w in 0..8 {
                let (x, y) = (72.0 + 55.0 * w as f64, 700.0 - 12.0 * line as f64);
                c.push_str(&format!("{co:.5} {s:.5} {:.5} {co:.5} {:.2} {:.2} Tm (w{}x{}) Tj ", -s, x * co - y * s, x * s + y * co, line + 1, w + 1));
            }
        }
        c.push_str("ET");
        let want = (1..=4).map(|l| (1..=8).map(|w| format!("w{l}x{w}")).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n");
        assert_eq!(page_text(&c), want);
    }

    /// Guard: header and footer drawn first, through a form XObject.
    #[test]
    fn e2e_header_and_footer_in_a_form_xobject() {
        let c = format!("q /Fm1 Do Q {}", body(72.0, 700.0, "B", 4));
        let f = form_xobject("BT /F1 9 Tf 1 0 0 1 250 40 Tm (Page 3 of 12) Tj 1 0 0 1 72 760 Tm (Company Confidential) Tj ET", "");
        let t = pages_text(&[(&c, "", "/XObject << /Fm1 6 0 R >>")], &[f]);
        assert_eq!(t[0], format!("Company Confidential\n{}\nPage 3 of 12", body_text("B", 4)));
    }

    /// Guard: a form with its own matrix, drawn inside nested q and cm. The form's
    /// line lands at y = (300 + 10) * 2 - 100 = 520, between the body and the last line.
    #[test]
    fn e2e_form_matrix_and_nested_state() {
        let c = format!("{} q 1 0 0 1 0 -100 cm q 2 0 0 2 0 0 cm /Fm1 Do Q Q BT /F1 10 Tf 72 500 Td (after form) Tj ET", body(72.0, 700.0, "B", 2));
        let f = form_xobject("BT /F1 5 Tf 36 300 Td (inside form scaled) Tj ET", "/Matrix [1 0 0 1 0 10]");
        let t = pages_text(&[(&c, "", "/XObject << /Fm1 6 0 R >>")], &[f]);
        assert_eq!(t[0], format!("{}\ninside form scaled\nafter form", body_text("B", 2)));
    }

    /// Guard: top-left origin, the way Chrome and Skia write pages.
    #[test]
    fn e2e_flipped_page_matrix() {
        let c = "1 0 0 -1 0 792 cm BT /F1 10 Tf 1 0 0 -1 72 100 Tm (first line) Tj 1 0 0 -1 72 114 Tm (second line) Tj 1 0 0 -1 72 760 Tm (footer line) Tj 1 0 0 -1 72 128 Tm (third line) Tj ET";
        assert_eq!(page_text(c), "first line\nsecond line\nthird line\nfooter line");
    }

    /// Guard: pages with /Rotate whose text is turned to read upright on screen.
    #[test]
    fn e2e_rotated_pages() {
        let up = "BT /F1 10 Tf 0 1 -1 0 100 72 Tm (rotated first) Tj 0 1 -1 0 114 72 Tm (rotated second) Tj 0 1 -1 0 128 72 Tm (rotated third) Tj ET";
        let down = "BT /F1 10 Tf 0 -1 1 0 500 720 Tm (down first) Tj 0 -1 1 0 486 720 Tm (down second) Tj ET";
        let t = pages_text(&[(up, "/Rotate 90", ""), (down, "/Rotate 270", "")], &[]);
        assert_eq!(t, vec!["rotated first\nrotated second\nrotated third".to_string(), "down first\ndown second".to_string()]);
    }

    /// Guard: footer first, body bottom to top, header last in the stream.
    #[test]
    fn e2e_reverse_stream_order() {
        let c = "BT /F1 10 Tf 1 0 0 1 250 40 Tm (Page 1) Tj 1 0 0 1 72 676 Tm (line three) Tj 1 0 0 1 72 688 Tm (line two) Tj 1 0 0 1 72 700 Tm (line one) Tj 1 0 0 1 72 760 Tm (Header) Tj ET";
        assert_eq!(page_text(c), "Header\nline one\nline two\nline three\nPage 1");
    }

    /// Guard: no content, only spaces, one word, operators but no text.
    #[test]
    fn e2e_empty_and_tiny_pages() {
        let t = pages_text(&[("", "", ""), ("BT /F1 10 Tf 72 700 Td ( ) Tj 0 -12 Td (   ) Tj ET", "", ""), ("BT /F1 10 Tf 72 700 Td (word) Tj ET", "", ""), ("BT ET q Q", "", "")], &[]);
        assert_eq!(t.len(), 4);
        assert_eq!(t[0], "");
        assert_eq!(t[1].trim(), "");
        assert_eq!(t[2], "word");
        assert_eq!(t[3], "");
    }

    /// Guard: every way to start a new line.
    #[test]
    fn e2e_line_operators() {
        let c = "BT /F1 10 Tf 12 TL 72 700 Td (one) Tj T* (two) Tj (three) ' 0 0 (four) \" 0 -14 TD (five) Tj T* (six) Tj ET";
        assert_eq!(page_text(c), "one\ntwo\nthree\nfour\nfive\nsix");
    }

    /// Guard: a table whose cells were written column by column.
    #[test]
    fn e2e_table_written_column_by_column() {
        let mut c = String::from("BT /F1 10 Tf ");
        for (ci, col) in [["Item", "Widget", "Gadget"], ["Qty", "2", "14"], ["Price", "10.00", "5.50"]].iter().enumerate() {
            for (ri, cell) in col.iter().enumerate() {
                c.push_str(&format!("1 0 0 1 {} {} Tm ({cell}) Tj ", 72 + 120 * ci, 700 - 16 * ri));
            }
        }
        c.push_str("ET");
        assert_eq!(page_text(&c), "Item Qty Price\nWidget 2 10.00\nGadget 14 5.50");
    }

    /// Guard: text in render mode 3 (the invisible layer of a scan) is extracted.
    #[test]
    fn e2e_invisible_text_is_extracted() {
        let c = "BT /F1 10 Tf 3 Tr 72 700 Td (invisible ocr text) Tj 0 Tr 0 -12 Td (visible text) Tj ET";
        assert_eq!(page_text(c), "invisible ocr text\nvisible text");
    }

    /// Guard: 300 nested q. Text after the matching Q is back in place.
    #[test]
    fn e2e_deep_state_nesting() {
        let mut c = String::new();
        for _ in 0..300 {
            c.push_str("q 1 0 0 1 0 -1 cm ");
        }
        c.push_str("BT /F1 10 Tf 72 700 Td (deep text) Tj ET ");
        for _ in 0..300 {
            c.push_str("Q ");
        }
        c.push_str("BT /F1 10 Tf 72 500 Td (after restore) Tj ET BT /F1 10 Tf 72 450 Td (last line) Tj ET");
        assert_eq!(page_text(&c), "after restore\nlast line\ndeep text");
    }

    // ---- marked content (PageRuns::marks) ----

    use crate::text::{ARTIFACT, NO_TAG};

    fn runs_of(content: &str, resources: &str, extra: &[String]) -> text::PageRuns {
        let doc = Document::from_bytes(make_pdf_ext(&[(content, "", resources)], extra)).unwrap();
        text::page_runs(&doc, &doc.pages()[0])
    }

    /// (text from the mark to the next one, mcid, scope) per mark.
    fn marked(p: &text::PageRuns) -> Vec<(String, u32, u32)> {
        let m = &p.marks;
        (0..m.len())
            .map(|i| {
                let end = m.get(i + 1).map_or(p.text.len(), |n| n.at as usize);
                (p.text[m[i].at as usize..end].to_string(), m[i].mcid, m[i].scope)
            })
            .collect()
    }

    fn line(y: u32, t: &str) -> String {
        format!("BT /F1 10 Tf 72 {y} Td ({t}) Tj ET")
    }

    #[test]
    fn marks_inline_mcid() {
        let c = format!("/P <</MCID 3>> BDC {} EMC {}", line(700, "tagged"), line(680, "plain"));
        let p = runs_of(&c, "", &[]);
        assert_eq!(marked(&p), vec![("tagged".into(), 3, 0), ("plain".into(), NO_TAG, 0)]);
        assert_eq!((p.marks[0].x, p.marks[0].y), (72.0, 700.0));
    }

    #[test]
    fn marks_named_property_list() {
        let c = format!("/P /MC0 BDC {} EMC /P /MC1 BDC {} EMC", line(700, "first"), line(680, "second"));
        let p = runs_of(&c, "/Properties << /MC0 << /MCID 5 >> /MC1 6 0 R >>", &["<< /MCID 9 >>".into()]);
        assert_eq!(marked(&p), vec![("first".into(), 5, 0), ("second".into(), 9, 0)]);
    }

    #[test]
    fn marks_artifacts() {
        let c = format!(
            "/Artifact BMC {} EMC /Artifact <</Type /Pagination /Subtype /Footer>> BDC {} EMC {}",
            line(760, "header"),
            line(40, "footer"),
            line(700, "body")
        );
        let p = runs_of(&c, "", &[]);
        assert_eq!(marked(&p), vec![("headerfooter".into(), ARTIFACT, 0), ("body".into(), NO_TAG, 0)]);
    }

    #[test]
    fn marks_nested_sequences_innermost_wins() {
        let c = format!(
            "/Artifact BMC /P <</MCID 1>> BDC {} EMC EMC /P <</MCID 2>> BDC /Artifact BMC {} EMC /Span BMC {} EMC {} EMC",
            line(700, "a"),
            line(680, "b"),
            line(660, "c"),
            line(640, "d")
        );
        let p = runs_of(&c, "", &[]);
        assert_eq!(marked(&p), vec![("a".into(), 1, 0), ("b".into(), ARTIFACT, 0), ("cd".into(), 2, 0)]);
    }

    #[test]
    fn marks_unbalanced_emc_is_ignored() {
        let c = format!("EMC EMC /P <</MCID 4>> BDC {} EMC EMC {}", line(700, "in"), line(680, "out"));
        let p = runs_of(&c, "", &[]);
        assert_eq!(marked(&p), vec![("in".into(), 4, 0), ("out".into(), NO_TAG, 0)]);
    }

    #[test]
    fn marks_sequence_left_open_in_a_form_is_closed_after_it() {
        // the form opens MCID 1 and never closes it, then EMCs more than it opened
        let c = format!("/P <</MCID 7>> BDC /Fm1 Do {} EMC {}", line(680, "page"), line(660, "after"));
        let f = form_xobject(&format!("EMC /P <</MCID 1>> BDC {}", line(700, "form")), "/StructParents 3");
        let p = runs_of(&c, "/XObject << /Fm1 6 0 R >>", &[f]);
        // painted inside MCID 7, the form's text is 7's, its own MCID 1 aside
        assert_eq!(marked(&p), vec![("formpage".into(), 7, 0), ("after".into(), NO_TAG, 0)]);
    }

    #[test]
    fn marks_form_inside_an_mcid_belongs_to_it() {
        let c = "/P <</MCID 2>> BDC /Fm1 Do EMC";
        let f = form_xobject(&line(700, "form text"), "");
        let p = runs_of(c, "/XObject << /Fm1 6 0 R >>", &[f]);
        assert_eq!(marked(&p), vec![("form text".into(), 2, 0)]);
    }

    #[test]
    fn marks_form_inside_an_mcid_keeps_it_over_its_own_mcids() {
        // review-2-1 finding 9: the form's MCID 1 is not the page's MCID 1
        let c = format!("/P <</MCID 0>> BDC {} /Fm1 Do EMC", line(700, "page"));
        let f = form_xobject(&format!("/Span <</MCID 1>> BDC {} EMC /Artifact BMC {} EMC", line(680, "form"), line(660, "decor")), "");
        let p = runs_of(&c, "/XObject << /Fm1 6 0 R >>", &[f]);
        assert_eq!(marked(&p), vec![("pageform".into(), 0, 0), ("decor".into(), ARTIFACT, 0)]);
        // inside an artifact, the form's MCIDs stay artifacts
        let c = "/Artifact BMC /Fm1 Do EMC";
        let f = form_xobject(&format!("/Span <</MCID 1>> BDC {} EMC", line(680, "form")), "");
        let p = runs_of(c, "/XObject << /Fm1 6 0 R >>", &[f]);
        assert_eq!(marked(&p), vec![("form".into(), ARTIFACT, 0)]);
    }

    #[test]
    fn marks_form_with_its_own_mcids_has_its_own_scope() {
        let c = format!("/P <</MCID 0>> BDC {} EMC /Fm1 Do", line(700, "page"));
        let f = form_xobject(&format!("/P <</MCID 0>> BDC {} EMC {}", line(680, "form"), line(660, "loose")), "/StructParents 1");
        let p = runs_of(&c, "/XObject << /Fm1 6 0 R >>", &[f]);
        assert_eq!(marked(&p), vec![("page".into(), 0, 0), ("form".into(), 0, 6), ("loose".into(), NO_TAG, 0)]);
    }

    #[test]
    fn marks_two_sequences_merged_into_one_run() {
        let c = "BT /F1 10 Tf 72 700 Td /Span <</MCID 0>> BDC (Hello ) Tj EMC /Span <</MCID 1>> BDC (world) Tj EMC ET";
        let p = runs_of(c, "", &[]);
        assert_eq!(p.runs.len(), 1);
        assert_eq!(marked(&p), vec![("Hello ".into(), 0, 0), ("world".into(), 1, 0)]);
        // Helvetica "Hello ": H .722, e .556, l .222, l .222, o .556, space .278 = 2.556 em
        assert!((p.marks[1].x - (72.0 + 25.56)).abs() < 0.01, "{}", p.marks[1].x);
        assert_eq!(p.marks[1].y, 700.0);
    }

    // ---- reading order from the structure tree ----

    const TAG_CAT: &str = "/MarkInfo << /Marked true >> /StructTreeRoot 6 0 R";

    /// (auto, geometry, tags) of a one-page file. `extra` starts at object 6,
    /// the root of the tree.
    fn orders(catalog: &str, content: &str, resources: &str, extra: &[String]) -> (String, String, String) {
        let d = Document::from_bytes(make_pdf_cat(catalog, &[(content, "", resources)], extra)).unwrap();
        let t = |o| d.page_text_with(0, &TextOptions::with_order(o)).unwrap();
        let geometry = t(Order::Geometry);
        assert_eq!(d.page_text(0).unwrap(), t(Order::Auto), "the default is auto");
        assert_eq!(d.extract_text()[0], t(Order::Auto));
        let all = d.extract_text_with(&TextOptions::with_order(Order::Auto));
        assert_eq!(all[0], t(Order::Auto));
        // the parallel path walks the tree while it reads the pages
        #[cfg(feature = "parallel")]
        for o in [Order::Auto, Order::Geometry, Order::Tags] {
            assert_eq!(d.extract_text_parallel_with(2, &TextOptions::with_order(o))[0], t(o));
        }
        (t(Order::Auto), geometry, t(Order::Tags))
    }

    /// A tree root whose kids are block elements on page 4: (role, MCIDs).
    fn tree(blocks: &[(&str, Vec<u32>)]) -> String {
        let kids: Vec<String> = blocks.iter().map(|(s, m)| format!("<< /S /{s} /Pg 4 0 R /K [{}] >>", m.iter().map(u32::to_string).collect::<Vec<_>>().join(" "))).collect();
        format!("<< /Type /StructTreeRoot /K [{}] >>", kids.join(" "))
    }

    /// One line of 10pt text in sequence `mcid`.
    fn tl(mcid: u32, x: f32, y: f32, t: &str) -> String {
        format!("/P <</MCID {mcid}>> BDC BT /F1 10 Tf 1 0 0 1 {x} {y} Tm ({t}) Tj ET EMC ")
    }

    /// Two columns 9pt apart, `rows` lines each, drawn row by row: left
    /// lines are MCIDs 0.., right ones `rows`.. . Geometry reads them as rows.
    fn two_columns(rows: u32) -> (String, Vec<String>, Vec<String>) {
        let mut c = String::new();
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for i in 0..rows {
            let y = 700.0 - 12.0 * i as f32;
            let (l, r) = (format!("L{i}xxxxxxxx"), format!("R{i}yyyyyyyy"));
            c.push_str(&tl(i, 72.0, y, &l));
            c.push_str(&tl(rows + i, 132.0, y, &r));
            left.push(l);
            right.push(r);
        }
        (c, left, right)
    }

    #[test]
    fn tags_two_columns_drawn_row_by_row() {
        let (c, left, right) = two_columns(5);
        let t = tree(&[("P", (0..5).collect()), ("P", (5..10).collect())]);
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[t]);
        let want = [left.clone(), right.clone()].concat().join("\n");
        assert_eq!(tags, want);
        assert_eq!(auto, want);
        assert!(geometry.starts_with(&format!("{} {}", left[0], right[0])), "{geometry}");
    }

    #[test]
    fn tags_one_paragraph_over_two_columns() {
        let (c, left, right) = two_columns(5);
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[tree(&[("P", (0..10).collect())])]);
        let want = [left, right].concat().join("\n");
        assert_eq!((auto.as_str(), tags.as_str()), (want.as_str(), want.as_str()));
        assert_ne!(geometry, want);
    }

    #[test]
    fn tags_link_hoisted_before_its_paragraph() {
        // Word: the link comes first in the tags, last on the page
        let c = format!("{}{}", tl(0, 72.0, 700.0, "OMB Circular A-130, available at:"), tl(1, 250.0, 700.0, "https://x.gov/a.pdf"));
        let t = "<< /Type /StructTreeRoot /K << /S /P /Pg 4 0 R /K [<< /S /Link /K 1 >> 0] >> >>".to_string();
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[t]);
        assert_eq!(geometry, "OMB Circular A-130, available at: https://x.gov/a.pdf");
        assert_eq!(auto, geometry);
        assert_eq!(tags, "https://x.gov/a.pdf\nOMB Circular A-130, available at:");
    }

    #[test]
    fn tags_shuffled_one_block_per_line() {
        let c: String = (0..8).map(|i| tl(i, 72.0, 700.0 - 12.0 * i as f32, &format!("line {i} text"))).collect();
        let shuffled = [3, 0, 6, 1, 7, 2, 5, 4];
        let t = tree(&shuffled.iter().map(|&i| ("P", vec![i])).collect::<Vec<_>>());
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[t]);
        assert_eq!(geometry, (0..8).map(|i| format!("line {i} text")).collect::<Vec<_>>().join("\n"));
        assert_eq!(auto, geometry);
        assert_eq!(tags, shuffled.iter().map(|i| format!("line {i} text")).collect::<Vec<_>>().join("\n"));
    }

    #[test]
    fn tags_accent_drawn_after_its_letter() {
        // an accent over the start of the first left line, drawn and tagged
        // right after it: up and to the left, but the drawing agrees
        let (mut c, left, right) = two_columns(5);
        c.push_str(&tl(10, 74.0, 703.0, "^"));
        let t = tree(&[("P", [0, 10, 1, 2, 3, 4].to_vec()), ("P", (5..10).collect())]);
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[t]);
        assert_eq!(auto, tags);
        assert_ne!(auto, geometry);
        assert!(tags.starts_with(&left[0]) && tags.ends_with(&right[4]), "{tags}");
    }

    #[test]
    fn tags_superscript_in_its_own_sequence_stays_on_the_line() {
        let c = "BT /F1 10 Tf 72 700 Td /Span <</MCID 0>> BDC (E = mc) Tj EMC 4 Ts /F1 7 Tf /Span <</MCID 1>> BDC (2) Tj EMC 0 Ts /F1 10 Tf /Span <</MCID 2>> BDC ( is famous) Tj EMC ET";
        let (auto, geometry, tags) = orders(TAG_CAT, c, "", &[tree(&[("P", vec![0, 1, 2])])]);
        assert_eq!(geometry, "E = mc2 is famous");
        assert_eq!((auto.as_str(), tags.as_str()), ("E = mc2 is famous", "E = mc2 is famous"));
    }

    #[test]
    fn tags_header_and_footer_artifacts_go_first_and_last() {
        let (body, left, right) = two_columns(3);
        let c = format!("/Artifact BMC BT /F1 9 Tf 1 0 0 1 72 40 Tm (Page 1 of 9) Tj ET EMC {body} /Artifact BMC BT /F1 9 Tf 1 0 0 1 72 760 Tm (Annual Report) Tj ET EMC");
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[tree(&[("P", (0..3).collect()), ("P", (3..6).collect())])]);
        let want = format!("Annual Report\n{}\nPage 1 of 9", [left, right].concat().join("\n"));
        assert_eq!((auto.as_str(), tags.as_str()), (want.as_str(), want.as_str()));
        assert!(geometry.starts_with("Annual Report\n") && geometry.ends_with("\nPage 1 of 9"));
    }

    #[test]
    fn tags_untagged_text_over_one_percent_falls_back() {
        // 200 tagged letters
        let (c, left, right) = two_columns(10);
        let t = tree(&[("P", (0..10).collect()), ("P", (10..20).collect())]);
        let columns = [left, right].concat().join("\n");
        // 5 letters outside the tree: 2.5%
        let (auto, geometry, tags) = orders(TAG_CAT, &format!("{c} BT /F1 10 Tf 72 500 Td (abcde) Tj ET"), "", std::slice::from_ref(&t));
        assert_eq!(auto, geometry);
        assert_eq!(tags, format!("{columns}\nabcde"));
        // 1 letter: 0.5%, read in tag order with the loose text after the body
        let (auto, geometry, tags) = orders(TAG_CAT, &format!("{c} BT /F1 10 Tf 72 500 Td (a) Tj ET"), "", &[t]);
        assert_eq!(auto, format!("{columns}\na"));
        assert_eq!(tags, auto);
        assert_ne!(geometry, auto);
    }

    #[test]
    fn tags_tree_without_leaves_on_the_page() {
        let (c, ..) = two_columns(3);
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &["<< /Type /StructTreeRoot /K << /S /P /Pg 4 0 R >> >>".into()]);
        assert_eq!((auto.as_str(), tags.as_str()), (geometry.as_str(), geometry.as_str()));
    }

    #[test]
    fn tags_table_rows_are_one_line_each() {
        let c = format!("{}{}{}{}", tl(0, 72.0, 700.0, "A1"), tl(1, 200.0, 700.0, "B1"), tl(2, 72.0, 688.0, "A2"), tl(3, 200.0, 688.0, "B2"));
        let row = |a: u32, b: u32| format!("<< /S /TR /K [<< /S /TD /K {a} >> << /S /TD /K {b} >>] >>");
        let t = format!("<< /Type /StructTreeRoot /K << /S /Table /Pg 4 0 R /K [{} {}] >> >>", row(0, 1), row(2, 3));
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[t]);
        assert_eq!(geometry, "A1 B1\nA2 B2");
        assert_eq!((auto.as_str(), tags.as_str()), ("A1 B1\nA2 B2", "A1 B1\nA2 B2"));
    }

    #[test]
    fn tags_form_xobject_with_its_own_sequences() {
        let c = format!("{} /Fm1 Do", tl(0, 72.0, 600.0, "page line"));
        let f = form_xobject(&format!("{}{}", tl(0, 72.0, 700.0, "form a"), tl(1, 72.0, 680.0, "form b")), "/StructParents 1");
        let mcr = |m: u32| format!("<< /S /P /Pg 4 0 R /K << /Type /MCR /Stm 7 0 R /MCID {m} >> >>");
        let t = format!("<< /Type /StructTreeRoot /K [<< /S /P /Pg 4 0 R /K 0 >> {} {}] >>", mcr(0), mcr(1));
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "/XObject << /Fm1 7 0 R >>", &[t, f]);
        assert_eq!(geometry, "form a\nform b\npage line");
        assert_eq!((auto.as_str(), tags.as_str()), ("page line\nform a\nform b", "page line\nform a\nform b"));
    }

    #[test]
    fn tags_suspects_true_is_not_trusted() {
        let (c, left, right) = two_columns(5);
        let t = tree(&[("P", (0..5).collect()), ("P", (5..10).collect())]);
        let (auto, geometry, tags) = orders("/MarkInfo << /Marked true /Suspects true >> /StructTreeRoot 6 0 R", &c, "", &[t]);
        assert_eq!(auto, geometry);
        assert_eq!(tags, [left, right].concat().join("\n"));
    }

    #[test]
    fn tags_untagged_file_reads_the_same_in_every_order() {
        let c = body(72.0, 700.0, "B", 4);
        let (auto, geometry, tags) = orders("", &c, "", &[]);
        assert_eq!((auto.as_str(), tags.as_str()), (geometry.as_str(), geometry.as_str()));
    }

    #[test]
    fn tags_form_painted_inside_an_mcid_stays_with_it() {
        // review-2-1 finding 9 (form_in_mcid.pdf): tree order 0, 2, 1
        let f = form_xobject(&format!("/Span <</MCID 1>> BDC {} EMC", line(680, "text of the form in the first block")), "");
        let c = format!(
            "{}/P <</MCID 0>> BDC /Fm1 Do EMC {}{}",
            tl(0, 72.0, 700.0, "First block starts here"),
            tl(2, 72.0, 660.0, "Second block of the page"),
            tl(1, 72.0, 640.0, "Third block of the page")
        );
        let t = tree(&[("P", vec![0]), ("P", vec![2]), ("P", vec![1])]);
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "/XObject << /Fm1 7 0 R >>", &[t, f]);
        let want = "First block starts here\ntext of the form in the first block\nSecond block of the page\nThird block of the page";
        assert_eq!(geometry, want);
        assert_eq!((auto.as_str(), tags.as_str()), (want, want));
    }

    /// Lines of one or two characters: what a word cut into pieces looks like.
    fn short_lines(s: &str) -> usize {
        s.lines().filter(|l| (1..=2).contains(&l.trim().chars().count())).count()
    }

    // review-2-1 finding 1: text that isn't upright, in tag order

    #[test]
    fn tags_turned_lines_one_block_each() {
        let c: String = ["rotated first line", "rotated second line", "rotated third line"]
            .iter()
            .enumerate()
            .map(|(i, t)| format!("/P <</MCID {i}>> BDC BT /F1 10 Tf 0 1 -1 0 {} 72 Tm ({t}) Tj ET EMC\n", 100 + 14 * i))
            .collect();
        let d = Document::from_bytes(make_pdf_cat(TAG_CAT, &[(&c, "/Rotate 90", "")], &[tree(&[("P", vec![0]), ("P", vec![1]), ("P", vec![2])])])).unwrap();
        let t = |o| d.page_text_with(0, &TextOptions::with_order(o)).unwrap();
        assert_eq!(t(Order::Geometry).lines().count(), 3, "{}", t(Order::Geometry));
        assert_eq!(t(Order::Auto), t(Order::Geometry));
        assert_eq!(t(Order::Tags).lines().count(), 3, "{}", t(Order::Tags));
    }

    #[test]
    fn tags_turned_kerned_lines_stay_whole() {
        let c = "/P <</MCID 0>> BDC BT /F1 10 Tf 0 1 -1 0 100 72 Tm [(rota) -80 (ted fi) 60 (rst li) -90 (ne)] TJ ET EMC\n\
                 /P <</MCID 1>> BDC BT /F1 10 Tf 0 1 -1 0 114 72 Tm [(sec) -80 (ond li) 70 (ne)] TJ ET EMC\n";
        let d = Document::from_bytes(make_pdf_cat(TAG_CAT, &[(c, "/Rotate 90", "")], &[tree(&[("P", vec![0]), ("P", vec![1])])])).unwrap();
        let t = |o| d.page_text_with(0, &TextOptions::with_order(o)).unwrap();
        let geometry = t(Order::Geometry);
        assert_eq!(geometry.lines().count(), 2, "{geometry}");
        assert_eq!(t(Order::Auto), geometry);
        assert_eq!(t(Order::Tags), geometry);
    }

    #[test]
    fn tags_turned_heads_in_an_upright_page() {
        // a table whose column heads run up the page (NIST SP 800-63B, Table 10-1)
        let mut c = String::new();
        let heads = ["Memorized secrets", "Look-up Secrets", "Out of Band"];
        for (i, h) in heads.iter().enumerate() {
            c.push_str(&format!("/TH <</MCID {i}>> BDC BT /F1 10 Tf 0 1 -1 0 {} 600 Tm [({}) -60 ({})] TJ ET EMC\n", 200 + 40 * i, &h[..4], &h[4..]));
        }
        let mut body = Vec::new();
        for i in 0..20u32 {
            let t = format!("Body line {i} of the page with enough letters to count");
            c.push_str(&tl(3 + i, 72.0, 560.0 - 12.0 * i as f32, &t));
            body.push(t);
        }
        let t = tree(&[("TH", vec![0]), ("TH", vec![1]), ("TH", vec![2]), ("P", (3..23).collect())]);
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[t]);
        for h in heads {
            assert!(geometry.contains(h), "{geometry}");
            assert!(auto.contains(h), "{auto}");
            assert!(tags.contains(h), "{tags}");
        }
        assert_eq!(short_lines(&auto), 0, "{auto}");
        assert_eq!(short_lines(&tags), 0, "{tags}");
    }

    #[test]
    fn tags_vertical_font_kerned_line_stays_whole() {
        // Identity-V: two vertical lines, each drawn with a kerned TJ array in a
        // form (the page's resources can only name F1), right line first
        let font = "<< /Type /Font /Subtype /Type0 /BaseFont /Vert /Encoding /Identity-V /DescendantFonts [7 0 R] /ToUnicode 8 0 R >>";
        let cid = "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Vert /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /DW 1000 >>";
        let cmap = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /U def 1 begincodespacerange <0000> <FFFF> endcodespacerange 1 beginbfrange <0041> <005A> <0041> endbfrange endcmap CMapName currentdict /CMap defineresource pop end end";
        let cmap = format!("<< /Length {} >>\nstream\n{cmap}\nendstream", cmap.len());
        let form = |c: &str| format!("<< /Type /XObject /Subtype /Form /BBox [0 0 612 792] /Resources << /Font << /F2 9 0 R >> >> /Length {} >>\nstream\n{c}\nendstream", c.len());
        let f0 = form("BT /F2 10 Tf 1 0 0 1 300 700 Tm [<00410042> 50 <00430044> -40 <0045>] TJ ET");
        let f1 = form("BT /F2 10 Tf 1 0 0 1 280 700 Tm [<0046> 30 <00470048>] TJ ET");
        let c = "/P <</MCID 0>> BDC /Fm0 Do EMC /P <</MCID 1>> BDC /Fm1 Do EMC";
        let t = tree(&[("P", vec![0]), ("P", vec![1])]);
        let (auto, geometry, tags) = orders(TAG_CAT, c, "/XObject << /Fm0 10 0 R /Fm1 11 0 R >>", &[t, cid.into(), cmap, font.into(), f0, f1]);
        assert!(geometry.contains("ABCDE") && geometry.contains("FGH"), "{geometry}");
        for s in [&auto, &tags] {
            assert!(s.contains("ABCDE") && s.contains("FGH"), "{s}");
            assert_eq!(short_lines(s), 0, "{s}");
        }
    }

    // review-2-1 finding 2: drawing order inside a block followed blind

    #[test]
    fn tags_one_sequence_drawn_shuffled() {
        let order = [3, 0, 6, 1, 7, 2, 5, 4];
        let body: String = order.iter().map(|i| format!("BT /F1 10 Tf 1 0 0 1 72 {} Tm (line {i} text) Tj ET\n", 700 - 12 * i)).collect();
        let c = format!("/P <</MCID 0>> BDC\n{body}EMC\n");
        let (auto, geometry, _) = orders(TAG_CAT, &c, "", &[tree(&[("P", vec![0])])]);
        assert_eq!(geometry, (0..8).map(|i| format!("line {i} text")).collect::<Vec<_>>().join("\n"));
        assert_eq!(auto, geometry);
    }

    #[test]
    fn tags_one_block_drawn_shuffled() {
        let order = [3u32, 0, 6, 1, 7, 2, 5, 4];
        let c: String = order.iter().enumerate().map(|(k, &i)| tl(k as u32, 72.0, 700.0 - 12.0 * i as f32, &format!("line {i} text"))).collect();
        let (auto, geometry, _) = orders(TAG_CAT, &c, "", &[tree(&[("P", (0..8).collect())])]);
        assert_eq!(auto, geometry);
    }

    #[test]
    fn tags_one_sequence_two_columns_drawn_row_by_row() {
        let mut c = "/Sect <</MCID 0>> BDC\n".to_string();
        for i in 0..12 {
            let y = 700 - 12 * i;
            c.push_str(&format!("BT /F1 10 Tf 1 0 0 1 72 {y} Tm (Left column line {i} of the text) Tj ET BT /F1 10 Tf 1 0 0 1 330 {y} Tm (Right column line {i} of the text) Tj ET\n"));
        }
        c.push_str("EMC\n");
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[tree(&[("P", vec![0])])]);
        assert!(geometry.starts_with("Left column line 0 of the text\nLeft column line 1"), "{geometry}");
        // a known limit (review-2-3 finding 2): a gap along a line doesn't
        // flag a block, so the drawing order is kept, row by row. No page of
        // the corpus has this shape; code with a comment on each line does.
        assert!(auto.starts_with("Left column line 0 of the text Right column line 0 of the text\n"), "{auto}");
        assert_eq!(auto, tags);
    }

    #[test]
    fn tags_row_drawn_right_first() {
        let mut c = String::new();
        for i in 0..6u32 {
            let y = 700.0 - 14.0 * i as f32;
            c.push_str(&format!("/P <</MCID {i}>> BDC BT /F1 10 Tf 1 0 0 1 400 {y} Tm (100.00) Tj ET BT /F1 10 Tf 1 0 0 1 72 {y} Tm (Item number {i}) Tj ET EMC\n"));
        }
        let (auto, geometry, _) = orders(TAG_CAT, &c, "", &[tree(&(0..6).map(|i| ("P", vec![i])).collect::<Vec<_>>())]);
        assert!(geometry.starts_with("Item number 0 100.00\n"), "{geometry}");
        assert_eq!(auto, geometry);
    }

    #[test]
    fn tags_words_drawn_right_to_left() {
        let mut c = String::new();
        for i in 0..3 {
            let y = 700 - 14 * i;
            c.push_str(&format!("/P <</MCID {i}>> BDC BT /F1 10 Tf 1 0 0 1 300 {y} Tm (w{i}a) Tj 1 0 0 1 250 {y} Tm (w{i}b) Tj 1 0 0 1 200 {y} Tm (w{i}c) Tj ET EMC\n"));
        }
        let (auto, geometry, _) = orders(TAG_CAT, &c, "", &[tree(&[("P", vec![0]), ("P", vec![1]), ("P", vec![2])])]);
        assert_eq!(geometry.lines().count(), 3, "{geometry}");
        assert_eq!(auto, geometry);
    }

    #[test]
    fn tags_spans_drawn_right_to_left() {
        let mut c = String::new();
        let mut t = Vec::new();
        for i in 0..3u32 {
            let y = 700 - 14 * i;
            for (k, x) in [300, 250, 200].iter().enumerate() {
                let m = 3 * i + k as u32;
                c.push_str(&format!("/Span <</MCID {m}>> BDC BT /F1 10 Tf 1 0 0 1 {x} {y} Tm (w{i}{k}) Tj ET EMC\n"));
            }
            t.push(("P", vec![3 * i, 3 * i + 1, 3 * i + 2]));
        }
        let (auto, geometry, _) = orders(TAG_CAT, &c, "", &[tree(&t)]);
        assert_eq!(geometry.lines().count(), 3, "{geometry}");
        assert_eq!(auto, geometry);
    }

    #[test]
    fn tags_formula_drawn_by_font_keeps_its_line() {
        // the letters of a line, then its accents and signs: drawn by font, not in reading order
        let mut c = String::new();
        let mut want = Vec::new();
        for i in 0..4u32 {
            let y = 700.0 - 14.0 * i as f32;
            c.push_str(&format!("/P <</MCID {i}>> BDC BT /F1 10 Tf 1 0 0 1 72 {y} Tm (let l) Tj 1 0 0 1 110 {y} Tm (Lum) Tj ET BT /F1 10 Tf 1 0 0 1 98 {y} Tm (=) Tj 1 0 0 1 128 {y} Tm (\\(C\\)) Tj ET EMC\n"));
            want.push("let l = Lum(C)");
        }
        let (auto, geometry, _) = orders(TAG_CAT, &c, "", &[tree(&(0..4).map(|i| ("P", vec![i])).collect::<Vec<_>>())]);
        assert_eq!(geometry, want.join("\n"));
        assert_eq!(auto, geometry);
    }

    // review-2-2 finding 1: a flagged block is read as geometry reads the whole page

    /// Full-width paragraphs around an algorithm of `n` rows, each a numbered
    /// statement at x=90 and a comment, drawn row by row. The comments start
    /// at x=330 or, `ragged`, where their statement ends plus a gutter, so no
    /// gap runs down the block (FIPS 203). With `one_block` the rows are one
    /// P (MCID 1), else one P per row.
    fn algorithm(n: u32, one_block: bool, ragged: bool) -> (String, String, Vec<String>) {
        let para = |mcid: u32, y: f32, stem: &str| -> String {
            let lines: String = (0..4).map(|i| format!("BT /F1 10 Tf 1 0 0 1 72 {} Tm ({stem} line {i} runs across the whole width of the page and goes on and on until it reaches the right margin) Tj ET\n", y - 12.0 * i as f32)).collect();
            format!("/P <</MCID {mcid}>> BDC\n{lines}EMC\n")
        };
        let mut c = para(0, 720.0, "Intro");
        let mut rows = Vec::new();
        let mut kids = vec![("P", vec![0])];
        if one_block {
            c.push_str("/P <</MCID 1>> BDC\n");
            kids.push(("P", vec![1]));
        }
        for i in 0..n {
            let y = 650.0 - 13.0 * i as f32;
            // ragged: short and long statements in turn, each comment set off
            // from its own statement by more than the gutter, so the long
            // statements run past where the short ones' comments start
            let (s, x, k) = if !ragged {
                (format!("{}: value{i} = compute alpha{i} beta{i}", i + 1), 330, format!("> comment about step {} of the algorithm", i + 1))
            } else if i % 2 == 0 {
                (format!("{}: v{i} = f(a{i})", i + 1), 260, format!("> comment about step {}", i + 1))
            } else {
                (format!("{}: v{i} = compute the long expression alpha{i} plus beta{i}", i + 1), 450, format!("> note {}", i + 1))
            };
            let row = format!("BT /F1 10 Tf 1 0 0 1 90 {y} Tm ({s}) Tj ET BT /F1 10 Tf 1 0 0 1 {x} {y} Tm ({k}) Tj ET\n");
            if one_block {
                c.push_str(&row);
            } else {
                c.push_str(&format!("/P <</MCID {}>> BDC\n{row}EMC\n", 1 + i));
                kids.push(("P", vec![1 + i]));
            }
            rows.push(format!("{s} {k}"));
        }
        if one_block {
            c.push_str("EMC\n");
        }
        let last = if one_block { 2 } else { 1 + n };
        c.push_str(&para(last, 650.0 - 13.0 * n as f32 - 20.0, "Outro"));
        kids.push(("P", vec![last]));
        (c, tree(&kids), rows)
    }

    #[test]
    fn tags_algorithm_in_one_block_keeps_each_comment_on_its_row() {
        // laid out alone the block looked like two columns (statements, then
        // comments) where the page reads rows
        let (c, t, rows) = algorithm(10, true, true);
        let (auto, geometry, _) = orders(TAG_CAT, &c, "", &[t]);
        for r in &rows {
            assert!(geometry.contains(&format!("{r}\n")), "{geometry}");
            assert!(auto.contains(&format!("{r}\n")), "{auto}");
        }
    }

    #[test]
    fn tags_algorithm_rows_flagged_together_keep_their_comments() {
        // FIPS 203 p. 38, steps 17 to 19: a few rows tagged as one block, whose
        // comments line up by chance (a gutter flags the block), among rows
        // whose statements cross that gutter. Laid out alone, the block was
        // two columns; the page around it reads rows.
        let mut c = String::new();
        let mut kids = Vec::new();
        let mut rows = Vec::new();
        for i in 0..10u32 {
            let y = 700.0 - 13.0 * i as f32;
            let (s, x, k) = if (5..8).contains(&i) {
                (format!("{}: w{i} = SamplePoly(PRF(s{i}, N))", i + 1), 330, format!("> run the transform {} times, one per coordinate", i + 1))
            } else if i < 4 && i % 2 == 0 {
                (format!("{}: v{i} = f(a{i})", i + 1), 260, format!("> comment about step {}", i + 1))
            } else {
                (format!("{}: v{i} = compute the long expression alpha{i} plus beta{i}", i + 1), 450, format!("> note {}", i + 1))
            };
            let row = format!("BT /F1 10 Tf 1 0 0 1 90 {y} Tm ({s}) Tj ET BT /F1 10 Tf 1 0 0 1 {x} {y} Tm ({k}) Tj ET\n");
            let mcid = if i < 5 { i } else if i < 8 { 5 } else { i - 2 };
            c.push_str(&format!("/P <</MCID {mcid}>> BDC\n{row}EMC\n"));
            if kids.last().is_none_or(|(_, m): &(&str, Vec<u32>)| m[0] != mcid) {
                kids.push(("P", vec![mcid]));
            }
            rows.push(format!("{s} {k}"));
        }
        let (auto, geometry, _) = orders(TAG_CAT, &c, "", &[tree(&kids)]);
        for r in &rows {
            assert!(geometry.contains(r.as_str()), "{geometry}");
            assert!(auto.contains(r.as_str()), "{auto}");
        }
    }

    #[test]
    fn tags_artifact_line_up_the_margin_stays_whole() {
        // review-2-2 finding 3 (SP 800-63-3 p. 40): a notice printed up the
        // left margin, as an artifact, on a page whose body starts low. Its
        // pieces were split at the top body baseline, half before the body.
        // two runs up the page: the first starts below the top body line, the second above it
        let note = "/Artifact BMC BT /F1 8 Tf 0 1 -1 0 30 300 Tm (This publication is available free of charge from:) Tj 0 1 -1 0 30 492 Tm (https://doi.org/10.6028/NIST.SP.800-63-3) Tj ET EMC\n";
        let body: String = (0..6).map(|i| tl(i, 72.0, 480.0 - 12.0 * i as f32, &format!("Body line {i} of the page"))).collect();
        let c = format!("{note}{body}");
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[tree(&[("P", (0..6).collect())])]);
        let whole = "This publication is available free of charge from: https://doi.org/10.6028/NIST.SP.800-63-3";
        assert!(geometry.contains(whole), "{geometry}");
        assert!(auto.contains(whole), "{auto}");
        assert!(tags.contains(whole), "{tags}");
        assert!(auto.starts_with("Body line 0"), "{auto}");
    }

    // review-2-2 finding 4: a block that sits inside a printed line of a block after it

    #[test]
    fn tags_block_inside_the_line_of_the_next_block() {
        // FIPS 203 p. 38: "∈ B384" tagged before "Output: encryption key ek ."
        let c = format!(
            "{}{}{}{}",
            tl(0, 72.0, 720.0, "Algorithm 13 generates a key pair from the seed"),
            tl(1, 200.0, 700.0, "in B384k"),
            tl(2, 72.0, 700.0, "Output: encryption key ek"),
            tl(2, 250.0, 700.0, ".")
        );
        let t = format!("<< /Type /StructTreeRoot /K [{}] >>", ["<< /S /P /Pg 4 0 R /K 0 >>", "<< /S /Formula /Pg 4 0 R /K 1 >>", "<< /S /P /Pg 4 0 R /K 2 >>"].join(" "));
        let (auto, geometry, _) = orders(TAG_CAT, &c, "", &[t]);
        assert_eq!(geometry, "Algorithm 13 generates a key pair from the seed\nOutput: encryption key ek in B384k .");
        assert_eq!(auto, geometry);
    }

    #[test]
    fn tags_long_line_of_blocks_going_back_is_not_quadratic() {
        // review-2-3 finding 4 (back_N.pdf): blocks of one word on one
        // baseline, each starting 30 points left of the one before, all joined
        // into one group. Looking for the start of the line again for every
        // block was quadratic: 128,000 blocks took 8 s in a release build.
        let n = 80_000u32;
        let c: String = (0..n).map(|i| tl(i, 1_000_000.0 - 30.0 * i as f32, 700.0, "abcdefgh")).collect();
        let t = tree(&(0..n).map(|i| ("P", vec![i])).collect::<Vec<_>>());
        let d = Document::from_bytes(make_pdf_cat(TAG_CAT, &[(&c, "", "")], &[t])).unwrap();
        d.struct_tree();
        let started = std::time::Instant::now();
        let auto = d.page_text_with(0, &TextOptions::with_order(Order::Auto)).unwrap();
        let took = started.elapsed();
        assert_eq!(auto.matches("abcdefgh").count(), n as usize);
        // linear here is under a second unoptimized, quadratic about half a minute
        assert!(took < std::time::Duration::from_secs(10), "{took:?}");
    }

    #[test]
    fn tags_link_two_blocks_ahead_of_its_sentence() {
        // CSWP 29 p. 11: "Fig. 3" tagged before a paragraph and the sentence it sits in
        let mut c = tl(0, 166.0, 600.0, "Fig. 3");
        let mut kids = vec!["<< /S /Link /Pg 4 0 R /K 0 >>".to_string()];
        let mut want = Vec::new();
        for i in 0..4u32 {
            let l = format!("Paragraph line {i} above the sentence with the figure");
            c.push_str(&tl(1, 72.0, 660.0 - 12.0 * i as f32, &l));
            want.push(l);
        }
        kids.push("<< /S /P /Pg 4 0 R /K 1 >>".into());
        c.push_str(&tl(2, 72.0, 600.0, "The steps shown in"));
        c.push_str(&tl(2, 196.0, 600.0, "and summarized below illustrate the flow"));
        kids.push("<< /S /P /Pg 4 0 R /K 2 >>".into());
        want.push("The steps shown in Fig. 3 and summarized below illustrate the flow".into());
        let t = format!("<< /Type /StructTreeRoot /K [{}] >>", kids.join(" "));
        let (auto, geometry, _) = orders(TAG_CAT, &c, "", &[t]);
        assert_eq!(geometry, want.join("\n"));
        assert_eq!(auto, geometry);
    }

    #[test]
    fn tags_table_number_left_of_its_title_stays() {
        // a block wholly left of the next block's line is a reading of its own
        let c = format!("{}{}{}", tl(0, 72.0, 700.0, "Table 1-2."), tl(1, 140.0, 700.0, "Who must file a return"), tl(2, 72.0, 680.0, "Body text under the table title"));
        let (auto, _, tags) = orders(TAG_CAT, &c, "", &[tree(&[("Caption", vec![1]), ("Lbl", vec![0]), ("P", vec![2])])]);
        assert_eq!(auto, tags);
    }

    /// A page of a corpus file in two orders, after
    /// `uv run --project bench bench/fetch.py --set reading-order`.
    fn corpus_page(name: &str, page: usize) -> (String, String) {
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/corpus/download").join(name);
        let d = Document::open(&f).expect("bench/corpus/download");
        let t = |o| d.page_text_with(page - 1, &TextOptions::with_order(o)).unwrap();
        (t(Order::Auto), t(Order::Geometry))
    }

    #[test]
    #[ignore = "needs bench/corpus/download"]
    fn corpus_fips203_comments_stay_on_their_rows() {
        // review-2-2 finding 1: lines that start with the comment sign are a
        // comment torn off its statement (geometry has none on these pages)
        for page in [32, 35, 36, 38, 39] {
            let (auto, geometry) = corpus_page("NIST.FIPS.203.pdf", page);
            let torn = |s: &str| s.lines().filter(|l| l.trim_start().starts_with('\u{25b7}')).count();
            assert_eq!(torn(&auto), torn(&geometry), "p. {page}:\n{auto}");
        }
        let (auto, _) = corpus_page("NIST.FIPS.203.pdf", 38);
        assert!(auto.contains("18: 𝐭̂ ← 𝐀̂ ∘ 𝐬̂ +𝐞̂ ▷ noisy linear system in NTT domain"), "{auto}");
    }

    #[test]
    #[ignore = "needs bench/corpus/download"]
    fn corpus_pdf32000_code_comments_stay_on_their_lines() {
        // review-2-3 finding 2: a line that starts with the comment sign is a
        // comment torn off its code line; the tags keep them on their lines
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/corpus/download/PDF32000_2008.pdf");
        let d = Document::open(&f).expect("bench/corpus/download");
        let torn = |s: &str| s.lines().filter(|l| l.trim_start().starts_with('%')).count();
        for page in [186, 188, 580] {
            let t = |o| d.page_text_with(page - 1, &TextOptions::with_order(o)).unwrap();
            let (auto, tags) = (t(Order::Auto), t(Order::Tags));
            assert!(torn(&auto) <= torn(&tags), "p. {page}:\n{auto}");
        }
        // p. 598 draws the statements of a block, then its comments: the
        // block is out of drawing order and read as the whole page reads it,
        // statements then comments (a known limit), as geometry does
        let t = |o| d.page_text_with(597, &TextOptions::with_order(o)).unwrap();
        assert!(torn(&t(Order::Auto)) <= torn(&t(Order::Geometry)));
        let auto = d.page_text_with(579, &TextOptions::with_order(Order::Auto)).unwrap();
        assert!(auto.contains("/ParentTree 400 0 R % Number tree for parent elements"), "{auto}");
    }

    #[test]
    #[ignore = "needs bench/corpus/download"]
    fn corpus_sp800_63_3_margin_notice_stays_whole() {
        // review-2-2 finding 3: cut after "N", "https://doi" and "from" before
        for page in [40, 43, 45] {
            let (auto, geometry) = corpus_page("NIST.SP.800-63-3.pdf", page);
            let notice = "This publication is available free of charge from: https://doi.org/10.6028/NIST.SP.800-63-3";
            assert!(geometry.contains(notice), "p. {page}:\n{geometry}");
            assert!(auto.contains(notice), "p. {page}:\n{auto}");
        }
    }

    #[test]
    #[ignore = "needs bench/corpus/download"]
    fn corpus_blocks_inside_a_line_of_a_later_block() {
        // review-2-2 finding 4
        let (auto, _) = corpus_page("NIST.CSWP.29.pdf", 11);
        assert!(auto.contains("The steps shown in Fig. 3 and summarized below"), "{auto}");
        let (auto, _) = corpus_page("NIST.FIPS.203.pdf", 38);
        assert!(auto.contains("Output: decryption key dkPKE ∈ 𝔹384𝑘 ."), "{auto}");
        let (auto, _) = corpus_page("NIST.FIPS.203.pdf", 40);
        assert!(auto.contains("Input: decryption key dkPKE ∈ 𝔹384𝑘 ."), "{auto}");
    }

    #[test]
    fn tags_algorithm_in_one_block_keeps_its_rows() {
        // algo_block_10.pdf: comments in a straight column. Geometry reads two
        // columns (statements, then comments); the tags and auto read rows
        // (review-2-3 finding 2).
        let (c, t, rows) = algorithm(10, true, false);
        let (auto, geometry, tags) = orders(TAG_CAT, &c, "", &[t]);
        assert!(!geometry.contains(&format!("{}\n", rows[0])), "{geometry}");
        for r in &rows {
            assert!(auto.contains(&format!("{r}\n")), "{auto}");
        }
        assert_eq!(auto, tags);
    }

    #[test]
    fn tags_algorithm_one_block_per_row() {
        for ragged in [false, true] {
            let (c, t, rows) = algorithm(10, false, ragged);
            let (auto, _, tags) = orders(TAG_CAT, &c, "", &[t]);
            for s in [&auto, &tags] {
                for r in &rows {
                    assert!(s.contains(&format!("{r}\n")), "{s}");
                }
            }
        }
    }

    /// A page kept in an object stream whose index gives the object after it
    /// offset `next` (review-2-2 finding 6, objstm_bad_next_offset.pdf). No
    /// usable cross-reference table: the file is read by scanning.
    fn page_in_object_stream(next: Option<usize>) -> Vec<u8> {
        let content = b"BT /F1 12 Tf 72 700 Td (hello from a page kept in an object stream) Tj ET";
        let page = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R /Resources << /Font << /F1 3 0 R >> >> >>";
        let head = format!("4 0 7 {} ", next.unwrap_or(page.len() + 1));
        let mut body = head.clone().into_bytes();
        body.extend_from_slice(page);
        body.extend_from_slice(b" << /Producer (x) >>");
        let objs: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Count 1 /Kids [4 0 R] >>".to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
            [format!("<< /Length {} >>\nstream\n", content.len()).into_bytes(), content.to_vec(), b"\nendstream".to_vec()].concat(),
            [format!("<< /Type /ObjStm /N 2 /First {} /Length {} >>\nstream\n", head.len(), body.len()).into_bytes(), body, b"\nendstream".to_vec()].concat(),
        ];
        let mut out = b"%PDF-1.7\n".to_vec();
        for (n, o) in [1, 2, 3, 5, 6].iter().zip(objs) {
            out.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
            out.extend_from_slice(&o);
            out.extend_from_slice(b"\nendobj\n");
        }
        out.extend_from_slice(b"trailer\n<< /Size 8 /Root 1 0 R >>\nstartxref\n999999\n%%EOF\n");
        out
    }

    #[test]
    fn object_stream_with_a_too_small_next_offset_still_reads() {
        for next in [None, Some(12)] {
            let d = Document::from_bytes(page_in_object_stream(next)).unwrap();
            for o in [Order::Auto, Order::Geometry, Order::Tags] {
                assert_eq!(d.page_text_with(0, &TextOptions::with_order(o)).unwrap(), "hello from a page kept in an object stream", "{next:?} {o:?}");
            }
        }
    }

    #[test]
    fn order_names_round_trip() {
        for o in [Order::Auto, Order::Geometry, Order::Tags] {
            assert_eq!(o.name().parse::<Order>(), Ok(o));
        }
        assert!("columns".parse::<Order>().is_err());
        assert_eq!(TextOptions::default().order, Order::Auto);
    }

    // ---- drawn rules (PageRuns::rules) ----

    use crate::text::Rule;

    fn rules_of(content: &str) -> Vec<Rule> {
        runs_of(content, "", &[]).rules
    }

    fn h(x0: f32, x1: f32, y: f32) -> Rule {
        Rule { x0, y0: y, x1, y1: y }
    }

    fn v(x: f32, y0: f32, y1: f32) -> Rule {
        Rule { x0: x, y0, x1: x, y1 }
    }

    #[test]
    fn rules_stroked_rectangle_gives_its_four_sides() {
        assert_eq!(
            rules_of("72 600 200 100 re S"),
            vec![h(72.0, 272.0, 600.0), h(72.0, 272.0, 700.0), v(72.0, 600.0, 700.0), v(272.0, 600.0, 700.0)]
        );
    }

    #[test]
    fn rules_thin_filled_bar_is_one_rule_along_its_middle() {
        assert_eq!(rules_of("72 600 200 1 re f"), vec![h(72.0, 272.0, 600.5)]);
        assert_eq!(rules_of("300 100 2 400 re f"), vec![v(301.0, 100.0, 500.0)]);
    }

    #[test]
    fn rules_large_fill_gives_none() {
        assert_eq!(rules_of("72 600 200 20 re f"), vec![]);
        assert_eq!(rules_of("0 0 612 792 re f* 72 600 200 12 re F"), vec![]);
    }

    #[test]
    fn rules_white_paint_gives_none() {
        assert_eq!(rules_of("1 G 72 600 m 272 600 l S"), vec![]);
        assert_eq!(rules_of("1 1 1 RG 72 600 m 272 600 l S"), vec![]);
        assert_eq!(rules_of("0 0 0 0 K 72 600 m 272 600 l S"), vec![]);
        assert_eq!(rules_of("1 g 72 600 200 1 re f"), vec![]);
        assert_eq!(rules_of("1 1 1 rg 72 600 200 1 re f"), vec![]);
        assert_eq!(rules_of("/DeviceRGB cs 1 1 1 sc 72 600 200 1 re f"), vec![]);
        // black, grey and colours are kept
        assert_eq!(rules_of("0.5 G 72 600 m 272 600 l S").len(), 1);
        assert_eq!(rules_of("1 0 0 RG 72 600 m 272 600 l S").len(), 1);
        assert_eq!(rules_of("0 0 0 1 k 72 600 200 1 re f").len(), 1);
        // a white stroke leaves the fill of B to be seen
        assert_eq!(rules_of("1 G 0 g 72 600 200 1 re B"), vec![h(72.0, 272.0, 600.5)]);
    }

    #[test]
    fn rules_colour_spaces_from_the_resources() {
        let res = "/ColorSpace << /Sp [/Separation /Spot /DeviceCMYK 6 0 R] /N3 [/ICCBased 7 0 R] /N1 [/ICCBased 8 0 R] /P0 /Pattern /Dn [/DeviceN [/A /B] /DeviceCMYK 6 0 R] >>";
        let extra = [
            "<< /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [1 0 0 0] /N 1 >>".to_string(),
            "<< /N 3 /Length 0 >>\nstream\n\nendstream".to_string(),
            "<< /N 1 /Length 0 >>\nstream\n\nendstream".to_string(),
        ];
        let n = |c: &str| runs_of(&format!("{c} 72 600 m 272 600 l S"), res, &extra).rules.len();
        // a tint of 0 is white, 1 is not
        assert_eq!(n("/Sp CS 0 SCN"), 0);
        assert_eq!(n("/Sp CS 1 SCN"), 1);
        assert_eq!(n("/Dn CS 0 0 SCN"), 0);
        assert_eq!(n("/Dn CS 0 0.5 SCN"), 1);
        // ICCBased by the number of components
        assert_eq!(n("/N3 CS 1 1 1 SC"), 0);
        assert_eq!(n("/N1 CS 1 SC"), 0);
        assert_eq!(n("/N1 CS 0.2 SC"), 1);
        // a pattern is never white; a space set anew starts at black
        assert_eq!(n("/P0 CS /Pat1 SCN"), 1);
        assert_eq!(n("1 G /DeviceGray CS"), 1);
    }

    #[test]
    fn rules_follow_the_ctm() {
        assert_eq!(rules_of("q 2 0 0 2 10 20 cm 50 100 m 150 100 l S Q"), vec![h(110.0, 310.0, 220.0)]);
        // turned by 90 degrees: the horizontal line becomes vertical
        assert_eq!(rules_of("q 0 1 -1 0 300 0 cm 100 0 m 200 0 l S Q"), vec![v(300.0, 100.0, 200.0)]);
        // a scale that makes a thin stroke wide: a band, not a rule
        assert_eq!(rules_of("q 10 0 0 10 0 0 cm 1 w 10 60 m 30 60 l S Q"), vec![]);
    }

    #[test]
    fn rules_turned_45_degrees_give_none() {
        assert_eq!(rules_of("q 0.7071 0.7071 -0.7071 0.7071 300 300 cm 0 0 100 50 re S Q"), vec![]);
    }

    #[test]
    fn rules_open_path_closed_with_h() {
        // a triangle: two straight sides and a slanted one, closed by h
        assert_eq!(rules_of("100 100 m 300 100 l 300 200 l h S"), vec![h(100.0, 300.0, 100.0), v(300.0, 100.0, 200.0)]);
        // the same path not closed has the same two rules; s closes it too
        assert_eq!(rules_of("100 100 m 300 100 l 300 200 l 100 100 l S").len(), 2);
        assert_eq!(rules_of("100 200 m 100 100 l 300 100 l s"), vec![h(100.0, 300.0, 100.0), v(100.0, 100.0, 200.0)]);
    }

    #[test]
    fn rules_rectangle_clip_cuts_a_line() {
        assert_eq!(rules_of("q 100 0 200 792 re W n 0 400 m 612 400 l S Q 0 300 m 612 300 l S"), vec![h(0.0, 612.0, 300.0), h(100.0, 300.0, 400.0)]);
        // a line outside the clip is gone
        assert_eq!(rules_of("q 100 0 200 792 re W n 400 100 m 400 500 l S Q"), vec![]);
    }

    #[test]
    fn rules_dashed_and_collinear_pieces_are_one_rule() {
        assert_eq!(rules_of("[3 2] 0 d 72 600 m 272 600 l S"), vec![h(72.0, 272.0, 600.0)]);
        let mut c = String::new();
        for i in 0..10 {
            let x = 72 + 20 * i;
            c.push_str(&format!("{x} 600 m {} 600 l S ", x + 18));
        }
        assert_eq!(rules_of(&c), vec![h(72.0, 270.0, 600.0)]);
        // cell borders drawn cell by cell on one line join; a wide gap doesn't
        assert_eq!(rules_of("72 600 m 172 600 l S 172 600 m 272 600 l S 290 600 m 390 600 l S").len(), 2);
    }

    #[test]
    fn rules_on_one_line_join_whatever_the_drawing_order() {
        // two pieces a hair off the first one's line, joined to each other first
        let c = "100 190 m 100 210 l S 100.01 150 m 100.01 170 l S 100.01 170 m 100.01 190 l S";
        assert_eq!(rules_of(c), vec![v(100.0, 150.0, 210.0)]);
        // a merged list merges to itself
        let once = rules_of("72 600 m 172 600 l S 172.5 600.3 m 272 600.3 l S 300 600 m 400 600 l S 100 100 m 100 200 l S");
        assert_eq!(text::merge_rules(once.clone(), &[0.0, 0.0, 612.0, 792.0]), once);
        assert_eq!(once.len(), 3);
    }

    #[test]
    fn rules_curves_give_none() {
        assert_eq!(rules_of("100 100 m 150 100 200 150 200 200 c S"), vec![]);
        assert_eq!(rules_of("100 100 m 200 100 300 100 v S 100 300 m 200 300 300 300 y S"), vec![]);
        // a straight line after a curve still counts
        assert_eq!(rules_of("100 100 m 150 100 200 150 200 200 c 200 300 l S"), vec![v(200.0, 200.0, 300.0)]);
    }

    #[test]
    fn rules_from_a_form_with_a_matrix() {
        let form = form_xobject("0 0 m 100 0 l S", "/Matrix [1 0 0 1 50 400]");
        let p = runs_of("q /Fm0 Do Q", "/XObject << /Fm0 6 0 R >>", &[form]);
        assert_eq!(p.rules, vec![h(50.0, 150.0, 400.0)]);
    }

    /// Review-3-1 finding 7: a form's /BBox clips what it draws.
    #[test]
    fn rules_clipped_to_a_form_bbox() {
        let form = form_xobject("0 0 m 100 0 l S 0 50 m 100 50 l S", "/Matrix [1 0 0 1 50 400] /BBox [0 0 10 10]");
        let p = runs_of("q /Fm0 Do Q", "/XObject << /Fm0 6 0 R >>", &[form]);
        // the line at y 0 is cut to the box's 10 points, the one at 50 is outside it
        assert_eq!(p.rules, vec![h(50.0, 60.0, 400.0)]);
        let form = form_xobject("0 0 m 100 0 l S", "/Matrix [1 0 0 1 50 400] /BBox [0 -5 60 5]");
        let p = runs_of("q /Fm0 Do Q", "/XObject << /Fm0 6 0 R >>", &[form]);
        assert_eq!(p.rules, vec![h(50.0, 110.0, 400.0)]);
    }

    /// Review-3-1 finding 7: Lab white and the /None separation paint
    /// nothing anyone sees.
    #[test]
    fn rules_in_lab_white_or_a_none_separation_give_none() {
        let res = "/ColorSpace << /L [/Lab << /WhitePoint [0.95 1 1.09] >>] /No [/Separation /None /DeviceGray 6 0 R] /Dn [/DeviceN [/None /None] /DeviceCMYK 6 0 R] >>";
        let extra = ["<< /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [1] /N 1 >>".to_string()];
        let n = |c: &str| runs_of(&format!("{c} 72 600 m 272 600 l S"), res, &extra).rules.len();
        assert_eq!(n("/L CS 100 0 0 SC"), 0);
        assert_eq!(n("/L CS 30 0 0 SC"), 1);
        // review-3-2 finding 8: L 100 with a strong tint is a light colour
        assert_eq!(n("/L CS 100 80 60 SC"), 1);
        assert_eq!(n("/L CS 100 0.5 -0.5 SC"), 0);
        assert_eq!(n("/No CS 1 SCN"), 0);
        assert_eq!(n("/Dn CS 1 1 SCN"), 0);
    }

    /// Review-3-1 finding 7: line width and opacity set through an ExtGState.
    #[test]
    fn rules_follow_line_width_and_opacity_from_gs() {
        let res = "/ExtGState << /Wide << /LW 40 >> /Clear << /CA 0 /ca 0 >> /Half << /CA 0.5 >> /Thin << /LW 0.5 >> >>";
        let n = |c: &str| runs_of(c, res, &[]).rules.len();
        // a stroke 40 wide is a band, as `40 w` is
        assert_eq!(n("/Wide gs 72 600 m 272 600 l S"), 0);
        assert_eq!(n("40 w 72 600 m 272 600 l S"), 0);
        assert_eq!(n("/Thin gs 72 600 m 272 600 l S"), 1);
        // fully transparent strokes and fills paint nothing; half is seen
        assert_eq!(n("/Clear gs 72 600 m 272 600 l S"), 0);
        assert_eq!(n("/Clear gs 72 600 200 1 re f"), 0);
        assert_eq!(n("/Half gs 72 600 m 272 600 l S"), 1);
        // q and Q restore them
        assert_eq!(n("q /Clear gs Q 72 600 m 272 600 l S"), 1);
    }

    #[test]
    fn rules_capped_on_a_drawing() {
        let mut c = String::with_capacity(25_000 * 32);
        for i in 0..25_000 {
            let y = 10.0 + (i % 700) as f64 + (i / 700) as f64 * 0.001;
            let x = 10 + 10 * (i / 700);
            c.push_str(&format!("{x} {y:.3} m {} {y:.3} l S ", x + 5));
        }
        let rules = rules_of(&c);
        assert!(!rules.is_empty() && rules.len() <= 20_000, "{}", rules.len());
    }

    #[test]
    fn rules_off_the_page_are_dropped() {
        assert_eq!(rules_of("100 900 m 300 900 l S -50 100 m -50 300 l S"), vec![]);
        // one that runs off the page is cut at its edge
        assert_eq!(rules_of("500 100 m 700 100 l S"), vec![h(500.0, 612.0, 100.0)]);
    }

    #[test]
    fn rules_short_pieces_are_dropped() {
        assert_eq!(rules_of("100 100 3 3 re S 200 100 m 202 100 l S"), vec![]);
    }

    #[test]
    fn rules_bad_operands_dont_panic() {
        assert_eq!(rules_of("1e308 0 0 1e308 0 0 cm 1e308 0 0 1e308 0 0 cm 0 0 m 100 0 l S"), vec![]);
        assert_eq!(rules_of("l S m re f c h S W n 100 S"), vec![]);
        assert_eq!(rules_of("/Unknown cs 1 1 1 sc 72 600 200 1 re f").len(), 0);
    }

    #[test]
    fn rules_do_not_change_the_text() {
        let ruled = format!("72 690 m 300 690 l S {} 0.5 w 72 600 200 100 re S {}", line(700, "head"), line(680, "body"));
        let plain = format!("{} {}", line(700, "head"), line(680, "body"));
        assert_eq!(page_text(&ruled), page_text(&plain));
        assert!(!runs_of(&ruled, "", &[]).rules.is_empty());
    }

    #[test]
    fn marks_do_not_change_the_text() {
        let tagged = format!("/P <</MCID 0>> BDC {} EMC /Artifact BMC {} EMC", line(700, "body"), line(40, "footer"));
        let plain = format!("{} {}", line(700, "body"), line(40, "footer"));
        assert_eq!(page_text(&tagged), page_text(&plain));
    }

    /// Six pages of two columns under a running header in two pieces and over
    /// a page number.
    fn six_pages() -> Vec<u8> {
        numbered_pages(6)
    }

    /// [`six_pages`] with `pages` pages.
    fn numbered_pages(pages: usize) -> Vec<u8> {
        let contents: Vec<String> = (1..=pages)
            .map(|n| {
                format!(
                    "BT /F1 9 Tf 1 0 0 1 72 760 Tm (Digital Identity) Tj 1 0 0 1 420 760 Tm (Guidelines: page {n}) Tj ET {}{}BT /F1 9 Tf 1 0 0 1 300 40 Tm ({n}) Tj ET",
                    body(72.0, 700.0, &format!("p{n}l"), 8),
                    body(320.0, 700.0, &format!("p{n}r"), 8)
                )
            })
            .collect();
        make_pdf(&contents.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// Six pages of two columns that differ from page to page, under a
    /// running header in two pieces and over a centred page number. Pages 3
    /// to 5 start their right column with the same table header row, beside
    /// the first line of the left column.
    fn six_pages_with_furniture() -> Vec<u8> {
        let contents: Vec<String> = (1..=6)
            .map(|n| {
                let tag = (b'a' + n as u8) as char;
                let head = (3..=5).contains(&n);
                format!(
                    "BT /F1 9 Tf 1 0 0 1 72 760 Tm (Digital Identity) Tj 1 0 0 1 420 760 Tm (Guidelines) Tj ET {}{}{}BT /F1 9 Tf 1 0 0 1 300 40 Tm ({n}) Tj ET",
                    if head { "BT /F1 10 Tf 1 0 0 1 320 712 Tm (Term Definition) Tj ET " } else { "" },
                    body(72.0, 712.0, &format!("p{tag}l"), 9),
                    body(320.0, if head { 700.0 } else { 712.0 }, &format!("p{tag}r"), if head { 8 } else { 9 })
                )
            })
            .collect();
        make_pdf(&contents.iter().map(String::as_str).collect::<Vec<_>>())
    }

    #[test]
    fn a_running_header_and_page_number_come_first_and_last() {
        let pdf = six_pages_with_furniture();
        let all = Document::from_bytes(pdf.clone()).unwrap().extract_text();
        assert_eq!(Document::from_bytes(pdf.clone()).unwrap().extract_text_parallel(4), all);
        let doc = Document::from_bytes(pdf.clone()).unwrap();
        assert_eq!((0..6).map(|i| doc.page_text(i).unwrap()).collect::<Vec<_>>(), all);
        for (i, text) in all.iter().enumerate() {
            assert_eq!(&Document::from_bytes(pdf.clone()).unwrap().page_text(i).unwrap(), text);
            let n = i + 1;
            let tag = (b'a' + n as u8) as char;
            let lines: Vec<&str> = text.lines().collect();
            // the header's two pieces come first, in the order the columns
            // are read
            assert_eq!(lines[..2], ["Digital Identity", "Guidelines"], "page {n}:\n{text}");
            assert_eq!(lines[lines.len() - 1], n.to_string(), "page {n}:\n{text}");
            // the table header row stays at the top of the right column
            let head = (3..=5).contains(&n);
            let mut want = vec!["Digital Identity".to_string(), "Guidelines".to_string()];
            want.extend(body_text(&format!("p{tag}l"), 9).lines().map(String::from));
            if head {
                want.push("Term Definition".into());
            }
            want.extend(body_text(&format!("p{tag}r"), if head { 8 } else { 9 }).lines().map(String::from));
            want.push(n.to_string());
            assert_eq!(lines, want, "page {n}");
        }
    }

    fn reads() -> usize {
        text::READS.with(|r| r.get())
    }

    #[test]
    fn every_entry_point_gives_one_page_the_same_text() {
        let pdf = six_pages();
        let all = Document::from_bytes(pdf.clone()).unwrap().extract_text();
        assert_eq!(all.len(), 6);
        assert!(all[2].contains("p3l1"));
        assert_eq!(Document::from_bytes(pdf.clone()).unwrap().extract_text_parallel(4), all);
        let geometry = TextOptions::with_order(Order::Geometry);
        assert_eq!(Document::from_bytes(pdf.clone()).unwrap().extract_text_parallel_with(4, &geometry), all);
        let doc = Document::from_bytes(pdf.clone()).unwrap();
        assert_eq!((0..6).map(|i| doc.page_text(i).unwrap()).collect::<Vec<_>>(), all);
        let doc = Document::from_bytes(pdf.clone()).unwrap();
        let mut back: Vec<String> = (0..6).rev().map(|i| doc.page_text(i).unwrap()).collect();
        back.reverse();
        assert_eq!(back, all);
        for (i, text) in all.iter().enumerate() {
            assert_eq!(&Document::from_bytes(pdf.clone()).unwrap().page_text(i).unwrap(), text);
        }
    }

    #[test]
    fn extraction_reads_each_page_once() {
        let pdf = six_pages();
        let doc = Document::from_bytes(pdf.clone()).unwrap();
        let before = reads();
        doc.extract_text();
        assert_eq!(reads() - before, 6);
        // a whole-document extraction keeps no edge lines: a page read again
        // reads its neighbours as on a fresh document
        let before = reads();
        doc.page_text(3).unwrap();
        assert_eq!(reads() - before, 5);

        let doc = Document::from_bytes(pdf.clone()).unwrap();
        let before = reads();
        for i in 0..6 {
            doc.page_text(i).unwrap();
        }
        assert_eq!(reads() - before, 6);

        let doc = Document::from_bytes(pdf.clone()).unwrap();
        let before = reads();
        for i in (0..6).rev() {
            doc.page_text(i).unwrap();
        }
        assert_eq!(reads() - before, 6);

        // one page alone reads its neighbours' edge lines: two pages either side
        let doc = Document::from_bytes(pdf).unwrap();
        let before = reads();
        doc.page_text(3).unwrap();
        assert_eq!(reads() - before, 5);

        // a page further on read first keeps four neighbours; a loop from the
        // start then drops those furthest from it, not the pages it reads
        // ahead, and reads each page it reaches once
        let doc = Document::from_bytes(numbered_pages(10)).unwrap();
        doc.page_text(5).unwrap();
        let before = reads();
        for i in 0..4 {
            doc.page_text(i).unwrap();
        }
        assert_eq!(reads() - before, 3);
        // the same backwards
        let doc = Document::from_bytes(numbered_pages(10)).unwrap();
        doc.page_text(4).unwrap();
        let before = reads();
        for i in (6..10).rev() {
            doc.page_text(i).unwrap();
        }
        assert_eq!(reads() - before, 3);

        // two loops interleaved on one thread, pages i and 10 + i: each
        // page is read once
        let doc = Document::from_bytes(numbered_pages(20)).unwrap();
        let before = reads();
        for i in 0..10 {
            doc.page_text(i).unwrap();
            doc.page_text(10 + i).unwrap();
        }
        assert_eq!(reads() - before, 20);
        // two threads, half the pages each, in step
        let doc = Document::from_bytes(numbered_pages(20)).unwrap();
        let step = std::sync::Barrier::new(2);
        let total: usize = std::thread::scope(|sc| {
            let loops: Vec<_> = [0, 10]
                .into_iter()
                .map(|from| {
                    let (doc, step) = (&doc, &step);
                    sc.spawn(move || {
                        let before = reads();
                        for i in from..from + 10 {
                            step.wait();
                            doc.page_text(i).unwrap();
                        }
                        reads() - before
                    })
                })
                .collect();
            loops.into_iter().map(|h| h.join().unwrap()).sum()
        });
        assert_eq!(total, 20);
    }

    fn edges_built() -> usize {
        repeats::EDGES.with(|n| n.get())
    }

    /// Six tagged pages of two columns under a running header and over a
    /// page number, drawn row by row. Pages in `untagged` have no tags, so
    /// they are read by position.
    fn six_tagged_pages(untagged: &[usize]) -> Vec<u8> {
        tagged_pages(6, untagged)
    }

    /// [`six_tagged_pages`] with `n` pages.
    fn tagged_pages(n: usize, untagged: &[usize]) -> Vec<u8> {
        let mut contents = Vec::new();
        let mut kids = Vec::new();
        for i in 0..n {
            let mut c = String::from("/Artifact BMC BT /F1 9 Tf 1 0 0 1 72 760 Tm (Digital Identity) Tj 1 0 0 1 420 760 Tm (Guidelines) Tj ET EMC ");
            for k in 0..8u32 {
                let y = 700.0 - 12.0 * k as f32;
                c.push_str(&tl(k, 72.0, y, &format!("p{i}l{k} {FILL}")));
                c.push_str(&tl(8 + k, 320.0, y, &format!("p{i}r{k} {FILL}")));
            }
            c.push_str(&format!("/Artifact BMC BT /F1 9 Tf 1 0 0 1 300 40 Tm ({}) Tj ET EMC", i + 1));
            contents.push(c);
            if !untagged.contains(&i) {
                for m in [0..8u32, 8..16] {
                    kids.push(format!("<< /S /P /Pg {} 0 R /K [{}] >>", 4 + 2 * i, m.map(|k| k.to_string()).collect::<Vec<_>>().join(" ")));
                }
            }
        }
        let pages: Vec<(&str, &str, &str)> = contents.iter().map(|c| (c.as_str(), "", "")).collect();
        let root = format!("<< /Type /StructTreeRoot /K [{}] >>", kids.join(" "));
        make_pdf_cat(&format!("/MarkInfo << /Marked true >> /StructTreeRoot {} 0 R", 4 + 2 * n), &pages, &[root])
    }

    #[test]
    fn pages_read_by_their_tags_build_no_edge_lines() {
        let auto = TextOptions::with_order(Order::Auto);
        let geometry = TextOptions::with_order(Order::Geometry);
        // every page by its tags: no page is compared with another
        let doc = Document::from_bytes(six_tagged_pages(&[])).unwrap();
        let before = edges_built();
        let all = doc.extract_text_with(&auto);
        assert_eq!(edges_built() - before, 0);
        assert!(all[2].starts_with("Digital Identity Guidelines\np2l0"), "{}", all[2]);
        let before = edges_built();
        doc.extract_text_with(&geometry);
        assert_eq!(edges_built() - before, 6);
        // page 3 by position: the pages within two of it
        let doc = Document::from_bytes(six_tagged_pages(&[3])).unwrap();
        let before = edges_built();
        let all = doc.extract_text_with(&auto);
        assert_eq!(edges_built() - before, 5);
        assert_eq!(all[3], Document::from_bytes(six_tagged_pages(&[3])).unwrap().page_text_with(3, &geometry).unwrap());
        assert_eq!(all[2], Document::from_bytes(six_tagged_pages(&[])).unwrap().page_text_with(2, &auto).unwrap());
        // a page_text loop: the same, a page read by its tags builds none
        let doc = Document::from_bytes(six_tagged_pages(&[])).unwrap();
        let before = edges_built();
        for i in 0..6 {
            doc.page_text_with(i, &auto).unwrap();
        }
        assert_eq!(edges_built() - before, 0);
        let doc = Document::from_bytes(six_tagged_pages(&[3])).unwrap();
        let before = edges_built();
        let looped: Vec<String> = (0..6).map(|i| doc.page_text_with(i, &auto).unwrap()).collect();
        assert_eq!(edges_built() - before, 5);
        assert_eq!(looped, all);
    }

    #[test]
    fn chunks_carry_the_pages_read_ahead() {
        // the text doesn't depend on the chunk size, in either order, and
        // each page is read once
        let files = [
            (six_pages(), Order::Auto),
            (six_pages_with_furniture(), Order::Geometry),
            (six_pages_with_furniture(), Order::Auto),
            (six_tagged_pages(&[0, 3]), Order::Auto),
            (six_tagged_pages(&[0, 3]), Order::Tags),
            (six_tagged_pages(&[4, 5]), Order::Auto),
            (six_tagged_pages(&[]), Order::Geometry),
        ];
        for (pdf, order) in files {
            let opts = TextOptions::with_order(order);
            let all = Document::from_bytes(pdf.clone()).unwrap().extract_text_with(&opts);
            // the same as each page read alone
            for (i, text) in all.iter().enumerate() {
                assert_eq!(&Document::from_bytes(pdf.clone()).unwrap().page_text_with(i, &opts).unwrap(), text, "page {i}, {order}");
            }
            for chunk in [1, 2, 3, 4, 5, 6, 7] {
                let doc = Document::from_bytes(pdf.clone()).unwrap();
                let before = reads();
                let got = extract_chunked(&doc, &opts, chunk, &Serial, &|pages| pages.map(|i| held_runs(&doc, i)).collect());
                assert_eq!(got, all, "chunk {chunk}, {order}");
                assert_eq!(reads() - before, 6, "chunk {chunk}, {order}");
            }
            #[cfg(feature = "parallel")]
            for threads in [0, 1, 2, 3, 4, 8] {
                assert_eq!(Document::from_bytes(pdf.clone()).unwrap().extract_text_parallel_with(threads, &opts), all, "{threads} threads, {order}");
            }
        }
    }

    #[cfg(feature = "parallel")]
    #[test]
    fn parallel_extraction_gives_the_serial_text_on_any_thread_count() {
        // pages read by position among pages read by their tags, at the
        // start, the end, alone and side by side, and a file read by
        // position throughout: each page waits for different neighbours
        let files = [
            (tagged_pages(40, &[0, 1, 7, 13, 14, 20, 26, 27, 28, 33, 39]), Order::Auto),
            (tagged_pages(40, &[0, 1, 7, 13, 14, 20, 26, 27, 28, 33, 39]), Order::Tags),
            (tagged_pages(40, &[5]), Order::Auto),
            (tagged_pages(40, &[]), Order::Geometry),
            (numbered_pages(41), Order::Auto),
        ];
        for (pdf, order) in files {
            let opts = TextOptions::with_order(order);
            let all = Document::from_bytes(pdf.clone()).unwrap().extract_text_with(&opts);
            assert!(all.iter().all(|t| !t.is_empty()), "{order}");
            for threads in [0, 1, 2, 3, 4, 5, 7, 8, 16] {
                for round in 0..4 {
                    assert_eq!(Document::from_bytes(pdf.clone()).unwrap().extract_text_parallel_with(threads, &opts), all, "{threads} threads, round {round}, {order}");
                }
            }
            // the same document read again in parallel, and after a page
            let doc = Document::from_bytes(pdf.clone()).unwrap();
            assert_eq!(doc.extract_text_parallel_with(4, &opts), all, "{order}");
            assert_eq!(doc.extract_text_parallel_with(4, &opts), all, "{order}");
            let doc = Document::from_bytes(pdf.clone()).unwrap();
            assert_eq!(doc.page_text_with(17, &opts).unwrap(), all[17]);
            assert_eq!(doc.extract_text_parallel_with(3, &opts), all, "{order}");
        }
    }
}
