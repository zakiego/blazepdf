# prasasti for Node.js

Fast text extraction from documents (PDF and plain text so far) with a Rust core. PDF support covers reading order (columns, tables), RC4/AES decryption and recovery of damaged files. Works in Node and Bun.

```js
const { Document, extractText } = require("prasasti");

const doc = Document.open("paper.pdf");   // or Document.fromBuffer(buf)
console.log(doc.pageCount);
const pages = doc.extractText();          // string[]
```

See https://github.com/zakiego/prasasti for benchmarks and details. MIT or Apache-2.0.
