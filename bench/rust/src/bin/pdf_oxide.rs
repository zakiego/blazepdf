use pdf_bench_rust::{AnyResult, Outcome, run};
use pdf_oxide::PdfDocument;

fn count(inputs: &[String], _: &str) -> AnyResult<Outcome> {
    let doc = PdfDocument::open(&inputs[0])?;
    Ok(Outcome { pages: doc.page_count()?, text: None })
}

fn extract(inputs: &[String], _: &str) -> AnyResult<Outcome> {
    let doc = PdfDocument::open(&inputs[0])?;
    let n = doc.page_count()?;
    let mut parts = Vec::with_capacity(n);
    for i in 0..n {
        parts.push(doc.extract_text(i)?);
    }
    Ok(Outcome { pages: n, text: Some(parts.join("\x0c")) })
}

fn main() {
    run(&[("count", count), ("extract", extract)], "0.3.78");
}
