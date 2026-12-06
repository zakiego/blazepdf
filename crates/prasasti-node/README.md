# blazepdf for Node.js

A very fast PDF text extractor with a Rust core: reading order (columns, tables), RC4/AES decryption, and recovery of damaged files. Works in Node and Bun.

```js
const { Document, extractText } = require("blazepdf");

const doc = Document.open("paper.pdf");   // or Document.fromBuffer(buf)
console.log(doc.pageCount);
const pages = doc.extractText();          // string[]
```

See https://github.com/zakiego/blazepdf for benchmarks and details. MIT or Apache-2.0.
