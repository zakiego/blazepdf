# prasasti for Python

Fast text extraction from documents (PDF and plain text so far) with a Rust core. PDF support covers reading order (columns, tables), RC4/AES decryption and recovery of damaged files.

```python
import prasasti

doc = prasasti.Document("paper.pdf")   # a path, bytes or bytearray
print(doc.page_count)
pages = doc.extract_text()             # list[str]
text = doc.text(threads=0)             # every core, pages joined by \f
```

See https://github.com/zakiego/prasasti for benchmarks and details. MIT or Apache-2.0.
