// From the benchmark in CI (run 47596797779, GitHub Actions, Linux x86_64):
// text from 2,000 generated pages, one thread, median of repeated runs.
// docs/site-contract.md: update these, the stat cards and the docs table together.
export type Entry = { name: string; ms: number; acc: number; us?: boolean }

export const RACE: readonly Entry[] = [
  { name: "prasasti", ms: 60, acc: 100, us: true },
  { name: "oxidize-pdf", ms: 191, acc: 85 },
  { name: "Poppler pdftotext", ms: 475, acc: 100 },
  { name: "lopdf", ms: 684, acc: 69 },
  { name: "pypdfium2", ms: 815, acc: 85 },
  { name: "PyMuPDF", ms: 849, acc: 85 },
  { name: "pdf_oxide", ms: 1050, acc: 83 },
]
