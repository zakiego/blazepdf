# blazepdf for Python

A very fast PDF text extractor with a Rust core: reading order (columns, tables), RC4/AES decryption, and recovery of damaged files.

```python
import blazepdf

doc = blazepdf.Document("paper.pdf")   # a path, bytes or bytearray
print(doc.page_count)
pages = doc.extract_text()             # list[str]
text = doc.text(threads=0)             # every core, pages joined by \f
```

See https://github.com/zakiego/blazepdf for benchmarks and details. MIT or Apache-2.0.
