import { CodeTabs } from "./code-tabs"

function More({ href, children }: { href: string; children: React.ReactNode }) {
  return (
    <a className="more" href={href}>
      {children} <span aria-hidden="true">→</span>
    </a>
  )
}

// Small line drawings for the reading-order cards. Strokes use currentColor,
// and the path prasasti reads along uses the accent.
function TwoColumns() {
  return (
    <svg viewBox="0 0 160 64" aria-hidden="true">
      {[8, 18, 28, 38, 48].map((y) => (
        <rect key={`l${y}`} x="10" y={y} width={y === 48 ? 40 : 56} height="4" rx="2" className="ill-line" />
      ))}
      {[8, 18, 28, 38, 48].map((y) => (
        <rect key={`r${y}`} x="94" y={y} width={y === 48 ? 30 : 56} height="4" rx="2" className="ill-line" />
      ))}
      <path d="M72 52c8 0 10-4 10-22S84 10 90 10" className="ill-path" />
      <path d="M86 6l4 4-4 4" className="ill-path" />
    </svg>
  )
}

function TableRows() {
  return (
    <svg viewBox="0 0 160 64" aria-hidden="true">
      {[0, 1, 2].map((r) =>
        [0, 1, 2].map((c) => <rect key={`${r}${c}`} x={14 + c * 46} y={6 + r * 18} width="40" height="14" rx="3" className="ill-cell" />),
      )}
      <path d="M22 13h118M140 13c6 0 6 18 0 18H22" className="ill-path" />
      <path d="M26 27l-4 4 4 4" className="ill-path" />
    </svg>
  )
}

function Shuffled() {
  const rows = [3, 1, 4, 2]
  return (
    <svg viewBox="0 0 160 64" aria-hidden="true">
      {rows.map((n, i) => (
        <g key={n}>
          <text x="12" y={14 + i * 14} className="ill-num">
            {n}
          </text>
          <rect x="28" y={9 + i * 14} width={[96, 120, 70, 108][i]} height="4" rx="2" className="ill-line" />
        </g>
      ))}
      <path d="M150 8v48" className="ill-path" />
      <path d="M146 52l4 4 4-4" className="ill-path" />
    </svg>
  )
}

function Glued() {
  return (
    <svg viewBox="0 0 160 64" aria-hidden="true">
      {[
        ["each", 10, 36],
        ["word", 54, 38],
        ["placed", 100, 50],
      ].map(([w, x, width]) => (
        <g key={w as string}>
          <rect x={x as number} y="6" width={width as number} height="18" rx="3" className="ill-cell" />
          <text x={(x as number) + 6} y="19" className="ill-word">
            {w}
          </text>
        </g>
      ))}
      <text x="10" y="52" className="ill-word strong">
        each word placed
      </text>
      <path d="M44 46h6M92 46h6" className="ill-path" />
    </svg>
  )
}

const ORDER = [
  {
    title: "Two columns",
    body: "The left column first, then the right, the way a paper reads",
    href: "/docs/reading-order#two-columns",
    art: <TwoColumns />,
  },
  {
    title: "Tables row by row",
    body: "Each row stays on one line instead of falling apart into columns",
    href: "/docs/reading-order#tables",
    art: <TableRows />,
  },
  {
    title: "Text stored out of order",
    body: "Text comes back by where it sits on the page, not where it sits in the file",
    href: "/docs/reading-order#text-stored-out-of-order",
    art: <Shuffled />,
  },
  {
    title: "Words without spaces",
    body: "When a file places each word on its own, the spaces come back from the gaps",
    href: "/docs/reading-order#words-without-spaces",
    art: <Glued />,
  },
]

export function ReadingOrder() {
  return (
    <section className="band" aria-labelledby="order">
      <div className="wrap">
        <div className="sec-head">
          <h2 id="order">Text in the order you read it</h2>
          <p className="muted">Scored 100% on all six test files</p>
        </div>
        <div className="cards four">
          {ORDER.map((c) => (
            <a key={c.title} className="card" href={c.href}>
              <div className="art">{c.art}</div>
              <h3>{c.title}</h3>
              <p>{c.body}</p>
            </a>
          ))}
        </div>
      </div>
    </section>
  )
}

// From the benchmark in CI (run 47596797779, GitHub Actions, Linux x86_64):
// text from 2,000 generated pages, one thread, median of repeated runs.
const RACE = [
  { name: "prasasti", ms: 60, acc: 100, us: true },
  { name: "oxidize-pdf", ms: 191, acc: 85 },
  { name: "Poppler pdftotext", ms: 475, acc: 100 },
  { name: "lopdf", ms: 684, acc: 69 },
  { name: "pypdfium2", ms: 815, acc: 85 },
  { name: "PyMuPDF", ms: 849, acc: 85 },
  { name: "pdf_oxide", ms: 1050, acc: 83 },
]
const MAX = 1050

const STATS = [
  { value: "60 ms", label: "for 2,000 pages on one core" },
  { value: "2.2 s", label: "for 60,000 pages, a 100 MB file" },
  { value: "31 ms", label: "for 2,000 pages on four threads" },
  { value: "3 of 3", label: "damaged and encrypted test files opened" },
]

function ms(n: number) {
  return n >= 1000 ? `${(n / 1000).toFixed(2)} s` : `${n} ms`
}

export function Speed() {
  return (
    <section className="band" aria-labelledby="speed">
      <div className="wrap">
        <div className="sec-head">
          <h2 id="speed">Fast on one core</h2>
          <p className="muted">Measured in CI on every push</p>
        </div>
        <div className="cards stats">
          {STATS.map((s) => (
            <a key={s.label} className="card stat" href="/docs/benchmarks">
              <b>{s.value}</b>
              <span>{s.label}</span>
            </a>
          ))}
        </div>
        <div className="card chart">
          <div className="chart-head">
            <h3>Text from 2,000 pages</h3>
            <span className="muted">time, shorter is faster · accuracy</span>
          </div>
          <ol className="race">
            {RACE.map((r, i) => (
              <li key={r.name} className={r.us ? "us" : undefined} style={{ "--i": i } as React.CSSProperties}>
                <span className="nm">{r.name}</span>
                <span className="track">
                  <span className="bar" style={{ width: `${Math.max(1.5, (r.ms / MAX) * 100)}%` }} />
                </span>
                <span className="val">{ms(r.ms)}</span>
                <span className="acc">{r.acc}%</span>
              </li>
            ))}
          </ol>
          <p className="note muted">
            pypdf took 2.9 s and pdfminer.six 16.7 s. Accuracy is words in the right order against known text.
          </p>
          <More href="/docs/benchmarks">How it was measured</More>
        </div>
      </div>
    </section>
  )
}

const FORMATS = [
  {
    title: "PDF",
    body: "Encrypted files (RC4, AES-128, AES-256) and damaged ones with a broken or missing cross-reference table",
    href: "/docs/formats#pdf",
  },
  {
    title: "Plain text",
    body: "UTF-8, UTF-16 and Windows-1252, told apart from the bytes, with form feeds as page breaks",
    href: "/docs/formats#plain-text",
  },
  {
    title: "Next: DOCX and HTML",
    body: "New formats arrive behind the same Document API, so your code stays the same",
    href: "/docs/formats#planned",
  },
]

export function Formats() {
  return (
    <section className="band" aria-labelledby="formats">
      <div className="wrap">
        <div className="sec-head">
          <h2 id="formats">One API for every format</h2>
          <p className="muted">The format is detected from the file itself</p>
        </div>
        <div className="api">
          <div className="card code-card">
            <CodeTabs />
            <More href="/docs/quickstart">Quick start</More>
          </div>
          <div className="formats">
            {FORMATS.map((f) => (
              <a key={f.title} className="card" href={f.href}>
                <h3>{f.title}</h3>
                <p>{f.body}</p>
              </a>
            ))}
          </div>
        </div>
      </div>
    </section>
  )
}
