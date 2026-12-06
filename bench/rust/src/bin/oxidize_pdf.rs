use oxidize_pdf::operations::merge::merge_pdf_files;
use oxidize_pdf::{PdfDocument, PdfReader};
use pdf_bench_rust::{AnyResult, Outcome, run};

fn count(inputs: &[String], _: &str) -> AnyResult<Outcome> {
    let doc = PdfDocument::new(PdfReader::open(&inputs[0])?);
    Ok(Outcome { pages: doc.page_count()? as usize, text: None })
}

fn extract(inputs: &[String], _: &str) -> AnyResult<Outcome> {
    let doc = PdfDocument::new(PdfReader::open(&inputs[0])?);
    let pages = doc.extract_text()?;
    let n = pages.len();
    let text = pages.into_iter().map(|p| p.text).collect::<Vec<_>>().join("\x0c");
    Ok(Outcome { pages: n, text: Some(text) })
}

fn merge(inputs: &[String], output: &str) -> AnyResult<Outcome> {
    merge_pdf_files(inputs, output)?;
    let doc = PdfDocument::new(PdfReader::open(output)?);
    Ok(Outcome { pages: doc.page_count()? as usize, text: None })
}

fn main() {
    run(&[("count", count), ("extract", extract), ("merge", merge)], "5.7.0");
}
