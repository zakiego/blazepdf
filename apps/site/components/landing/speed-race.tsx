"use client"

import { useRef } from "react"
import { RACE } from "@/lib/bench"
import { useLoopClock } from "@/lib/use-loop-clock"

// The hero: every engine starts on the same 2,000 pages at once, and each bar
// fills at that engine's measured speed, so prasasti's bar is done long before
// the rest. Played SLOW times slower than real time so the race can be seen.

const SLOW = 4
const START = 500
const LAST = Math.max(...RACE.map((r) => r.ms))
const FINAL = START + LAST * SLOW
const LENGTH = FINAL + 2600

// Real milliseconds elapsed at loop time t, in 5 ms steps so React only
// re-renders when something visible changes.
function elapsedAt(t: number) {
  if (t < START) return 0
  return Math.min(LAST, Math.round((t - START) / SLOW / 5) * 5)
}
const same = (a: number, b: number) => a === b

function fmt(ms: number) {
  return ms >= 1000 ? `${(ms / 1000).toFixed(2)} s` : `${ms} ms`
}

export function SpeedRace() {
  const ref = useRef<HTMLElement>(null)
  const { state: elapsed } = useLoopClock(ref, LENGTH, elapsedAt, same, FINAL)

  return (
    <figure ref={ref} className="stage" aria-labelledby="race-cap">
      <span className="corner tl" />
      <span className="corner tr" />
      <span className="corner bl" />
      <span className="corner br" />
      <div className="stage-head">
        <span id="race-cap">Extract the text of 2,000 pages</span>
        <span className="muted">one core</span>
      </div>
      <ol className="race hero-race" aria-hidden="true">
        {RACE.map((r) => {
          const done = elapsed >= r.ms
          const progress = Math.min(1, elapsed / r.ms)
          return (
            <li key={r.name} className={r.us ? "us" : undefined} data-done={done || undefined}>
              <span className="nm">{r.name}</span>
              <span className="track">
                <span className="bar" style={{ transform: `scaleX(${progress})` }} />
              </span>
              <span className="val">{done ? fmt(r.ms) : elapsed > 0 ? fmt(elapsed) : ""}</span>
            </li>
          )
        })}
      </ol>
      <p className="stage-note muted">Slowed down {SLOW} times · medians from CI</p>
      <p className="sr-only">
        Time to extract the text of 2,000 pages on one core:{" "}
        {RACE.map((r) => `${r.name} ${fmt(r.ms)}`).join(", ")}.
      </p>
    </figure>
  )
}
