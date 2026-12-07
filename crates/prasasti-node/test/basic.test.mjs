import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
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

// Two columns drawn row by row and tagged column by column.
function taggedColumns() {
  const rows = [[0, 72, 700, "Left one"], [2, 320, 700, "Right one"], [1, 72, 686, "Left two"], [3, 320, 686, "Right two"]];
  const content = "BT /F1 12 Tf\n" + rows.map(([m, x, y, t]) => `/P <</MCID ${m}>> BDC 1 0 0 1 ${x} ${y} Tm (${t}) Tj EMC\n`).join("") + "ET";
  const objs = [
    "<< /Type /Catalog /Pages 2 0 R /MarkInfo << /Marked true >> /StructTreeRoot 5 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 8 0 R /StructParents 0 >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    "<< /Type /StructTreeRoot /K 9 0 R >>",
    "<< /Type /StructElem /S /P /P 9 0 R /Pg 3 0 R /K [0 1] >>",
    "<< /Type /StructElem /S /P /P 9 0 R /Pg 3 0 R /K [2 3] >>",
    `<< /Length ${content.length} >>\nstream\n${content}\nendstream`,
    "<< /Type /StructElem /S /Document /P 5 0 R /K [6 0 R 7 0 R] >>",
  ];
  let out = "%PDF-1.7\n";
  const offsets = [];
  objs.forEach((body, i) => {
    offsets.push(out.length);
    out += `${i + 1} 0 obj\n${body}\nendobj\n`;
  });
  const xref = out.length;
  out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n`;
  out += offsets.map((o) => `${String(o).padStart(10, "0")} 00000 n \n`).join("");
  out += `trailer\n<< /Size ${objs.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(out, "latin1");
}

test("order", () => {
  const columns = "Left one\nLeft two\nRight one\nRight two";
  const rows = "Left one Right one\nLeft two Right two";
  const doc = Document.fromBuffer(taggedColumns());
  assert.equal(doc.isTagged, true);
  assert.equal(Document.open(hello).isTagged, false);
  assert.deepEqual(doc.extractText(), [columns]);
  assert.deepEqual(doc.extractText(1, "auto"), [columns]);
  assert.deepEqual(doc.extractText(1, "tags"), [columns]);
  assert.deepEqual(doc.extractText(1, "geometry"), [rows]);
  assert.deepEqual(doc.extractText(0, "geometry"), [rows]);
  assert.equal(doc.text(undefined, "geometry"), rows);
  assert.equal(doc.pageText(0), columns);
  assert.equal(doc.pageText(0, "geometry"), rows);
  const dir = mkdtempSync(path.join(tmpdir(), "prasasti-"));
  const file = path.join(dir, "tagged.pdf");
  writeFileSync(file, taggedColumns());
  try {
    assert.equal(extractText(file), columns);
    assert.equal(extractText(file, undefined, undefined, "geometry"), rows);
    assert.throws(() => extractText(file, undefined, undefined, "x"));
  } finally {
    rmSync(dir, { recursive: true });
  }
  assert.throws(() => doc.extractText(1, "sideways"));
  assert.throws(() => doc.text(1, ""));
  assert.throws(() => doc.pageText(0, "Auto"));
});
