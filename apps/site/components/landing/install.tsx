"use client"

import { useEffect, useRef, useState } from "react"

const MANAGERS = [
  { id: "pip", cmd: "pip install prasasti" },
  { id: "uv", cmd: "uv add prasasti" },
  { id: "npm", cmd: "npm install prasasti" },
  { id: "pnpm", cmd: "pnpm add prasasti" },
  { id: "bun", cmd: "bun add prasasti" },
  { id: "cargo", cmd: "cargo add prasasti" },
] as const

// The install command for each package manager, with a copy button. The pick
// is remembered per visitor (the page renders fine without storage) and shared
// with the other copy on the page through a window event.
export function Install({ compact = false }: { compact?: boolean }) {
  const [active, setActive] = useState(0)
  const [copied, setCopied] = useState(false)
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)

  useEffect(() => {
    try {
      const saved = MANAGERS.findIndex((m) => m.id === localStorage.getItem("install"))
      if (saved > 0) setActive(saved)
    } catch {}
    const onPick = (e: Event) => setActive((e as CustomEvent<number>).detail)
    window.addEventListener("install-pick", onPick)
    return () => {
      window.removeEventListener("install-pick", onPick)
      clearTimeout(timer.current)
    }
  }, [])

  const pick = (i: number) => {
    setCopied(false)
    window.dispatchEvent(new CustomEvent("install-pick", { detail: i }))
    try {
      localStorage.setItem("install", MANAGERS[i]!.id)
    } catch {}
  }

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(MANAGERS[active]!.cmd)
      setCopied(true)
      clearTimeout(timer.current)
      timer.current = setTimeout(() => setCopied(false), 1600)
    } catch {}
  }

  const cmd = MANAGERS[active]!.cmd
  return (
    <div className={compact ? "install compact" : "install"}>
      <div className="pm" role="group" aria-label="Package manager">
        {MANAGERS.map((m, i) => (
          <button key={m.id} type="button" aria-pressed={i === active} onClick={() => pick(i)}>
            {m.id}
          </button>
        ))}
      </div>
      <div className="cmd">
        <code>
          <span aria-hidden="true" className="prompt">
            ${" "}
          </span>
          {cmd}
        </code>
        <button type="button" className="copy" onClick={copy} aria-label={copied ? "Copied" : `Copy ${cmd}`}>
          {copied ? (
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d="M20 6 9 17l-5-5" />
            </svg>
          ) : (
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <rect width="14" height="14" x="8" y="8" rx="2" />
              <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />
            </svg>
          )}
        </button>
        <span className="sr-only" aria-live="polite">
          {copied ? "Copied to the clipboard" : ""}
        </span>
      </div>
    </div>
  )
}
