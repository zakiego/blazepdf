"use client"

import { useRef, useState } from "react"

const TABS = [
  {
    id: "python",
    label: "Python",
    install: "pip install prasasti",
    code: `import prasasti

doc = prasasti.Document("report.pdf")
print(doc.format, doc.page_count)
pages = doc.extract_text(threads=0)`,
  },
  {
    id: "node",
    label: "Node.js",
    install: "npm install prasasti",
    code: `const { Document } = require("prasasti")

const doc = Document.open("report.pdf")
console.log(doc.format, doc.pageCount)
const pages = doc.extractText(0)`,
  },
  {
    id: "rust",
    label: "Rust",
    install: "cargo add prasasti",
    code: `let doc = prasasti::Document::open("report.pdf")?;
println!("{} {}", doc.format(), doc.page_count());
let pages = doc.extract_text_parallel(0);`,
  },
  {
    id: "cli",
    label: "Command line",
    install: "cargo install prasasti-cli",
    code: `prasasti info report.pdf
prasasti text report.pdf -o report.txt --threads 0`,
  },
]

// Tabs per the ARIA pattern: arrow keys move between tabs, and only the
// selected tab is in the tab order.
export function CodeTabs() {
  const [active, setActive] = useState(0)
  const refs = useRef<(HTMLButtonElement | null)[]>([])

  const onKey = (e: React.KeyboardEvent) => {
    const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0
    const to = e.key === "Home" ? 0 : e.key === "End" ? TABS.length - 1 : (active + step + TABS.length) % TABS.length
    if (step === 0 && e.key !== "Home" && e.key !== "End") return
    e.preventDefault()
    setActive(to)
    refs.current[to]?.focus()
  }

  const tab = TABS[active]!
  return (
    <div className="code-tabs">
      <div className="tabs" role="tablist" aria-label="Language" onKeyDown={onKey}>
        {TABS.map((t, i) => (
          <button
            key={t.id}
            ref={(el) => {
              refs.current[i] = el
            }}
            type="button"
            role="tab"
            id={`tab-${t.id}`}
            aria-selected={i === active}
            aria-controls={`panel-${t.id}`}
            tabIndex={i === active ? 0 : -1}
            className="tab"
            onClick={() => setActive(i)}
          >
            {t.label}
          </button>
        ))}
      </div>
      <div role="tabpanel" id={`panel-${tab.id}`} aria-labelledby={`tab-${tab.id}`} className="panel">
        <pre className="install">
          <code>
            <span aria-hidden="true" className="prompt">
              ${" "}
            </span>
            {tab.install}
          </code>
        </pre>
        <pre className="code">
          <code>{tab.code}</code>
        </pre>
      </div>
    </div>
  )
}
