# blazepdf

A very fast PDF text extractor with a Rust core and bindings for Python and Node.js.

- Text in reading order: two-column layouts, tables row by row, content streams written out of order, and words placed without space characters
- Opens encrypted files (RC4, AES-128, AES-256) and damaged ones (broken or missing cross-reference tables, truncated files)
- Zero-copy loading through a memory map, lazy object parsing, a font cache shared across pages
- Optional page-parallel extraction
- MIT or Apache-2.0, no C dependencies, no AGPL engine underneath

Status: early (0.1). Text extraction and page counting work; rendering, writing and merging are not done yet.

## Python

```bash
pip install blazepdf
```

```python
import blazepdf

doc = blazepdf.Document("paper.pdf")      # a path, bytes or bytearray
print(doc.page_count)
pages = doc.extract_text()                # list[str], one per page
everything = doc.text(threads=0)          # all pages, every core
blazepdf.extract_text("paper.pdf")        # one call, pages joined by \f
```

The GIL is released while blazepdf works, so threads run in parallel.

## Node.js and Bun

```bash
npm install blazepdf
```

```js
const { Document, extractText } = require("blazepdf");

const doc = Document.open("paper.pdf");   // or Document.fromBuffer(buf)
console.log(doc.pageCount);
const pages = doc.extractText();          // string[]
const all = extractText("paper.pdf");     // pages joined by \f
```

## Rust

```rust
let doc = blazepdf::Document::open("paper.pdf")?;
for text in doc.extract_text() {
    println!("{text}");
}
```

## Command line

```bash
cargo install blazepdf-cli
blazepdf text paper.pdf -o paper.txt --threads 0
blazepdf count paper.pdf
blazepdf info paper.pdf
```

## Benchmarks

The comparison runs in CI on every push (`bench/compare.py`, job "Accuracy and speed vs other libraries") against PyMuPDF, pypdfium2, Poppler, pypdf, pdfminer.six, oxidize-pdf, pdf_oxide and lopdf. It uses the corpus and scoring from [pdf-bench](https://github.com/zakiego/pdf-bench): accuracy is token edit similarity against known text, and speed is the median of repeated runs in a fresh process.

Run it yourself:

```bash
uv run --project bench bench/fetch.py
uv run --project bench bench/generate.py
cargo build --release -p blazepdf-cli
uv run --project bench bench/compare.py
```

## How it is fast

- The file is memory-mapped and objects are parsed only when something asks for them. Opening a 60,000-page file and counting its pages reads the cross-reference table and one dictionary.
- Content streams are tokenized without allocating per token; strings and names go into one reused buffer.
- Fonts are parsed once per document, and their code-to-Unicode and width tables are flat arrays.
- Text runs that continue each other are merged while interpreting, so layout works on lines, not glyphs.
- Pages are independent, so `threads=0` spreads them across every core.

## How the reading order works

Runs on the same baseline form lines, and a line splits into segments at gaps wider than about one em. Segments are then ordered by a restricted XY-cut: a vertical cut is only taken where both sides look like real columns (wide segments over several lines). That keeps table rows together while two-column articles still read left column first. Spaces between separately placed words are inferred from the gap and the font's space width.

## License

MIT or Apache-2.0, at your option. Font metrics and glyph tables are generated from [pdf.js](https://github.com/mozilla/pdf.js) (Apache-2.0).
