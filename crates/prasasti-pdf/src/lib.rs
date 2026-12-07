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
pub mod structure;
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
        format!("<< /Type /XObject /Subtype /Form /BBox [0 0 612 792] {} /Resources << /Font << /F1 3 0 R >> >> /Length {} >>\nstream\n{}\nendstream", entries, content.len(), content)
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
        assert_eq!(marked(&p), vec![("form".into(), 1, 0), ("page".into(), 7, 0), ("after".into(), NO_TAG, 0)]);
    }

    #[test]
    fn marks_form_inside_an_mcid_belongs_to_it() {
        let c = "/P <</MCID 2>> BDC /Fm1 Do EMC";
        let f = form_xobject(&line(700, "form text"), "");
        let p = runs_of(c, "/XObject << /Fm1 6 0 R >>", &[f]);
        assert_eq!(marked(&p), vec![("form text".into(), 2, 0)]);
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

    #[test]
    fn marks_do_not_change_the_text() {
        let tagged = format!("/P <</MCID 0>> BDC {} EMC /Artifact BMC {} EMC", line(700, "body"), line(40, "footer"));
        let plain = format!("{} {}", line(700, "body"), line(40, "footer"));
        assert_eq!(page_text(&tagged), page_text(&plain));
    }
}
