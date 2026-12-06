// The mark: a standing stone with three carved lines, the last one in the accent.
export function Mark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 32 32" aria-hidden="true" className={className}>
      <path d="M9 28V11a7 7 0 0 1 14 0v17" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinejoin="round" />
      <path d="M5.5 28h21" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" />
      <rect x="12.5" y="12" width="7" height="2.2" rx="1.1" fill="currentColor" />
      <rect x="12.5" y="16.5" width="7" height="2.2" rx="1.1" fill="currentColor" />
      <rect x="12.5" y="21" width="4.5" height="2.2" rx="1.1" style={{ fill: "var(--chisel, #e3b47c)" }} />
    </svg>
  )
}
