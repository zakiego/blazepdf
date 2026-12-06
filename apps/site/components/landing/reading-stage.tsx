"use client"

import { useRef } from "react"
import { useLoopClock } from "@/lib/use-loop-clock"

// The hero: one page with a title, two columns and a table, whose blocks are
// stored in the file out of order. prasasti reads them top to bottom, left
// column first, and the text appears on the right as each block is read.

type Block = { id: number; area: string; lines: number; text?: string; rows?: string[][] }

const BLOCKS: Block[] = [
  { id: 1, area: "title", lines: 1, text: "Inscriptions of the archipelago" },
  { id: 2, area: "a1", lines: 3, text: "The oldest written records here are carved in stone." },
  { id: 3, area: "a2", lines: 2, text: "Most are royal decrees, land grants and oaths." },
  { id: 4, area: "b1", lines: 3, text: "Early ones use a script from South India." },
  { id: 5, area: "b2", lines: 2, text: "Many still stand where they were carved." },
  {
    id: 6,
    area: "table",
    lines: 0,
    rows: [
      ["Yupa", "Sanskrit", "Kalimantan"],
      ["Kedukan Bukit", "Old Malay", "Sumatra"],
      ["Canggal", "Sanskrit", "Java"],
    ],
  },
]

// The order the blocks sit in the file's content stream.
const STORED = [4, 1, 6, 2, 5, 3]

const START = 600
const STEP = 650
const FINAL = START + BLOCKS.length * STEP
const LENGTH = FINAL + 2800

// How many blocks have been read at time t.
function readAt(t: number) {
  if (t < START) return 0
  return Math.min(BLOCKS.length, Math.floor((t - START) / STEP) + 1)
}
const same = (a: number, b: number) => a === b

export function ReadingStage() {
  const ref = useRef<HTMLElement>(null)
  const { state: read } = useLoopClock(ref, LENGTH, readAt, same, FINAL)

  const status = (id: number) => (id < read ? "read" : id === read ? "now" : "wait")

  return (
    <figure ref={ref} className="stage" aria-labelledby="stage-cap">
      <span className="corner tl" />
      <span className="corner tr" />
      <span className="corner bl" />
      <span className="corner br" />
      <div className="stage-head">
        <span id="stage-cap">Two columns and a table, stored out of order</span>
        <span className="muted">reading order</span>
      </div>
      <div className="reader">
        <div className="paper" aria-hidden="true">
          {BLOCKS.map((b) => (
            <div key={b.id} className={`blk blk-${b.area}`} data-s={status(b.id)}>
              <span className="badge">{b.id}</span>
              {b.rows ? (
                <div className="cells">
                  {b.rows.flat().map((_, i) => (
                    <i key={i} />
                  ))}
                </div>
              ) : (
                Array.from({ length: b.lines }, (_, i) => <i key={i} className="ln" />)
              )}
            </div>
          ))}
        </div>
        <div className="out" aria-label="Extracted text">
          {BLOCKS.map((b) =>
            b.rows ? (
              <div key={b.id} className="out-table" data-s={status(b.id)}>
                {b.rows.map((r) => (
                  <div key={r[0]} className="out-row">
                    {r.map((c) => (
                      <span key={c}>{c}</span>
                    ))}
                  </div>
                ))}
              </div>
            ) : (
              <p key={b.id} className={b.area === "title" ? "out-title" : undefined} data-s={status(b.id)}>
                {b.text}
              </p>
            ),
          )}
        </div>
      </div>
      <div className="stage-foot">
        <span className="muted">In the file</span>
        <ol className="order" aria-label="Blocks in file order">
          {STORED.map((id) => (
            <li key={id} data-s={status(id)}>
              {id}
            </li>
          ))}
        </ol>
      </div>
    </figure>
  )
}
