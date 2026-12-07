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
pub mod text;
#[allow(clippy::all)]
mod tables;

pub use document::{Document, PageInfo};
pub use error::{Error, Result};
pub use object::{Dict, ObjRef, Object, Stream};

/// Library version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn extract_page(doc: &Document, page: &PageInfo) -> String {
    let run = std::panic::AssertUnwindSafe(|| {
        let runs = text::page_runs(doc, page);
        layout::layout(&runs)
    });
    std::panic::catch_unwind(run).unwrap_or_default()
}

impl Document {
    /// Text of one page (0-based), in reading order.
    pub fn page_text(&self, index: usize) -> Result<String> {
        let page = self.pages().get(index).ok_or(Error::PageOutOfRange(index))?;
        Ok(extract_page(self, page))
    }

    /// Text of every page, in reading order. Pages that fail to parse come
    /// back empty rather than failing the whole document.
    pub fn extract_text(&self) -> Vec<String> {
        self.pages().iter().map(|p| extract_page(self, p)).collect()
    }

    /// Like [`Document::extract_text`], on several threads. `threads == 0`
    /// uses every core.
    #[cfg(feature = "parallel")]
    pub fn extract_text_parallel(&self, threads: usize) -> Vec<String> {
        use rayon::prelude::*;
        let pages = self.pages();
        let run = || pages.par_iter().map(|p| extract_page(self, p)).collect::<Vec<String>>();
        if threads == 0 {
            return run();
        }
        match rayon::ThreadPoolBuilder::new().num_threads(threads).build() {
            Ok(pool) => pool.install(run),
            Err(_) => run(),
        }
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
        let mut out = b"%PDF-1.7\n".to_vec();
        let n = pages.len();
        // 1: catalog, 2: pages, 3: font, then page/content pairs, then `extra`
        let mut objs: Vec<String> = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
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

    /// FAILS on 28579f2 (work order 1): the dates came out after the last line.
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

    /// FAILS on 28579f2 (work order 2): the columns came out interleaved.
    #[test]
    fn e2e_columns_between_header_and_footer() {
        let header = "Annual Report 2025 - Section 4: Financial Statements and Notes to the Accounts";
        let footer = "Company Confidential - Internal Use Only - Do Not Distribute - Page 3 of 12";
        let c = format!("BT /F1 9 Tf 1 0 0 1 150 760 Tm ({header}) Tj ET {} {} BT /F1 9 Tf 1 0 0 1 150 40 Tm ({footer}) Tj ET", body(50.0, 700.0, "L", 5), body(320.0, 700.0, "R", 5));
        assert_eq!(page_text(&c), format!("{header}\n{}\n{}\n{footer}", body_text("L", 5), body_text("R", 5)));
    }

    /// FAILS on 28579f2 (work order 4): "2\nE = mc is famous\nH2O is water\nplain line".
    #[test]
    fn e2e_superscript_and_subscript_rise() {
        let c = "BT /F1 10 Tf 72 700 Td (E = mc) Tj 4 Ts /F1 7 Tf (2) Tj 0 Ts /F1 10 Tf ( is famous) Tj 0 -12 Td (H) Tj -2.5 Ts /F1 7 Tf (2) Tj 0 Ts /F1 10 Tf (O is water) Tj 0 -12 Td (plain line) Tj ET";
        assert_eq!(page_text(c), "E = mc2 is famous\nH2O is water\nplain line");
    }

    /// FAILS on 28579f2 (work order 5): every line came out as its right part, then its left part.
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
}
