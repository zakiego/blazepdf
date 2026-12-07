# prasasti

Fast text extraction from documents, with a Rust core and bindings for Python and Node.js. One API for every format; the format is detected from the file's content.

Prasasti are the stone inscriptions of the Indonesian archipelago, its oldest written documents.

| Format | Rust crate | Status |
|---|---|---|
| PDF | `prasasti-pdf` | text extraction, page count, decryption, recovery |
| Plain text | `prasasti-txt` | UTF-8, UTF-16 and Windows-1252 detection |
| More (DOCX, HTML, ...) | `prasasti-*` | planned |

The `prasasti` package includes every format. Each format is also its own Rust crate, for when you only need one.

PDF engine highlights:

- Text in reading order: two-column layouts, tables row by row, content streams written out of order, and words placed without space characters
- Opens encrypted files (RC4, AES-128, AES-256) and damaged ones (broken or missing cross-reference tables, truncated files)
- Zero-copy loading through a memory map, lazy object parsing, a font cache shared across pages
- Optional page-parallel extraction
- MIT or Apache-2.0, no C dependencies, no AGPL engine underneath

Status: early (0.1). Text extraction and page counting work. Converting between formats, rendering and writing are not done yet.

## Python

```bash
pip install prasasti
```

```python
import prasasti

doc = prasasti.Document("paper.pdf")      # a path, bytes or bytearray
print(doc.format, doc.page_count)       # "pdf", 15
pages = doc.extract_text()                # list[str], one per page
everything = doc.text(threads=0)          # all pages, every core
prasasti.extract_text("notes.txt")        # any format, pages joined by \f
```

The GIL is released while prasasti works, so threads run in parallel.

## Node.js and Bun

```bash
npm install prasasti
```

```js
const { Document, extractText } = require("prasasti");

const doc = Document.open("paper.pdf");   // or Document.fromBuffer(buf)
console.log(doc.pageCount);
const pages = doc.extractText();          // string[]
const all = extractText("paper.pdf");     // pages joined by \f
```

## Rust

```rust
let doc = prasasti::Document::open("paper.pdf")?;
for text in doc.extract_text() {
    println!("{text}");
}
```

## Command line

```bash
cargo install prasasti-cli
prasasti text paper.pdf -o paper.txt --threads 0
prasasti count paper.pdf
prasasti info paper.pdf
```

## Benchmarks (PDF)

GitHub Actions, Linux x86_64, 4 CPUs (CI run 47596797779). Accuracy is token edit similarity against known text over six test files (prose, Unicode, two columns, tables, words without spaces, shuffled lines). Times are medians of repeated runs in a fresh process, one thread unless noted.

| Engine | Accuracy | 2,000 pages | 60,000 pages (100 MB) | 72 scans (200 MB) | Opens damaged/encrypted |
|---|---|---|---|---|---|
| prasasti | 100% | 60 ms | 2.2 s | 3 ms | 3/3 |
| prasasti, 4 threads | 100% | 31 ms | 1.1 s | 2 ms | 3/3 |
| Poppler pdftotext | 100% | 475 ms | 16.9 s | 32 ms | 2/3 |
| pdfminer.six | 98% | 16.7 s | | | 2/3 |
| oxidize-pdf | 85% | 191 ms | 36.8 s | 209 ms | 2/3 |
| PyMuPDF (MuPDF) | 85% | 849 ms | 31.9 s | 544 ms | 3/3 |
| pypdfium2 (PDFium) | 85% | 815 ms | 26.8 s | 141 ms | 3/3 |
| pypdf | 85% | 2.9 s | | | 2/3 |
| pdf_oxide | 83% | 1.05 s | 45.2 s | 429 ms | 3/3 |
| lopdf | 69% | 684 ms | timeout | 142 ms | 3/3 |

The Python binding runs within 5% of the Rust numbers. Every engine's output on the stress files was checked against the known text, and prasasti recovered 100% of the words in all three.

The comparison runs in CI on every push (`bench/compare.py`, job "Accuracy and speed vs other libraries") against PyMuPDF, pypdfium2, Poppler, pypdf, pdfminer.six, oxidize-pdf, pdf_oxide and lopdf. It uses the corpus and scoring from [pdf-bench](https://github.com/zakiego/pdf-bench): accuracy is token edit similarity against known text, and speed is the median of repeated runs in a fresh process.

Reading order is measured on its own, on 17 families of generated pages and four real tagged files, and CI fails when any of them gets worse. The numbers are on the [benchmarks page](https://prasasti.zakiego.com/docs/benchmarks#reading-order) and come from `uv run bench/reading_order.py`.

Run it yourself:

```bash
uv run --project bench bench/fetch.py
uv run --project bench bench/generate.py
cargo build --release -p prasasti-cli
uv run --project bench bench/compare.py
```

## How it is fast

- The file is memory-mapped and objects are parsed only when something asks for them. Opening a 60,000-page file and counting its pages reads the cross-reference table and one dictionary.
- Content streams are tokenized without allocating per token; strings and names go into one reused buffer.
- Fonts are parsed once per document, and their code-to-Unicode and width tables are flat arrays.
- Text runs that continue each other are merged while interpreting, so layout works on lines, not glyphs.
- Pages are independent, so `threads=0` spreads them across every core.

## How the reading order works

Runs on the same baseline form lines, and a line splits into segments at gaps wider than about one em. Superscripts and subscripts join the line of the text they touch, and a slightly skewed scan is turned straight first. Segments are then ordered by a restricted XY-cut: a vertical cut is only taken where both sides look like real columns (wide segments over several lines), and a full-width header or footer around the columns doesn't block it. When the two sides share their baselines the way table rows or a date beside a heading do, they stay on one line. That keeps table rows and dated entries together while two-column articles still read left column first. Spaces between separately placed words are inferred from the gap and the font's space width.

## License

MIT or Apache-2.0, at your option. Font metrics and glyph tables are generated from [pdf.js](https://github.com/mozilla/pdf.js) (Apache-2.0).
