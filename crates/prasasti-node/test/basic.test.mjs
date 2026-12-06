import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import path from "node:path";

const require = createRequire(import.meta.url);
const { Document, extractText, pageCount, version } = require("../index.js");
const here = path.dirname(fileURLToPath(import.meta.url));
const hello = path.join(here, "..", "..", "..", "tests", "fixtures", "hello.pdf");

test("open a file and extract text", () => {
  const doc = Document.open(hello);
  assert.equal(doc.pageCount, 2);
  assert.equal(doc.format, "pdf");
  const pages = doc.extractText();
  assert.deepEqual(pages, ["Hello world\nSecond line", "Kerning works"]);
  assert.deepEqual(doc.extractText(0), pages);
  assert.equal(doc.pageText(1), "Kerning works");
});

test("open a buffer", () => {
  const doc = Document.fromBuffer(readFileSync(hello));
  assert.equal(doc.text(), "Hello world\nSecond line\fKerning works");
});

test("text files", () => {
  const doc = Document.fromBuffer(Buffer.from("first page\fsecond page"));
  assert.equal(doc.format, "txt");
  assert.deepEqual(doc.extractText(), ["first page", "second page"]);
});

test("module functions and errors", () => {
  assert.equal(pageCount(hello), 2);
  assert.equal(extractText(hello), "Hello world\nSecond line\fKerning works");
  assert.equal(typeof version(), "string");
  assert.throws(() => Document.open("/nonexistent.pdf"));
  assert.throws(() => Document.fromBuffer(Buffer.from([0, 1, 2, 3])));
});
