import { readFile } from "node:fs/promises"
import { join } from "node:path"
import { ImageResponse } from "next/og"

// Social cards, 1200 x 630, in the landing's dark tokens (components/landing/
// landing.css). Satori can't read CSS variables, so the values are copied here.
// It reads woff but not woff2, and @fontsource ships both. Inter's static cuts
// stop at 500 and 600, so 500 stands in for the landing's 510.
const GROUND = "#08090a"
const INK = "#f7f8f8"
const DUST = "#8a8f98"
const SEAM = "#202122"
const CHISEL = "#e3b47c"

export const ogSize = { width: 1200, height: 630 }

async function font(pkg: string, file: string) {
  return readFile(join(process.cwd(), "node_modules/@fontsource", pkg, "files", file))
}

// The mark: a standing stone with three carved lines.
function Mark({ size }: { size: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32">
      <path d="M9 28V11a7 7 0 0 1 14 0v17" fill="none" stroke={INK} strokeWidth="2.2" strokeLinejoin="round" />
      <path d="M5.5 28h21" stroke={INK} strokeWidth="2.2" strokeLinecap="round" />
      <rect x="12.5" y="12" width="7" height="2.2" rx="1.1" fill={INK} />
      <rect x="12.5" y="16.5" width="7" height="2.2" rx="1.1" fill={INK} />
      <rect x="12.5" y="21" width="4.5" height="2.2" rx="1.1" fill={CHISEL} />
    </svg>
  )
}

export async function ogImage({ title, description, kicker }: { title: string; description: string; kicker: string }) {
  const [medium, semibold, regular, mono] = await Promise.all([
    font("inter", "inter-latin-500-normal.woff"),
    font("inter", "inter-latin-600-normal.woff"),
    font("inter", "inter-latin-400-normal.woff"),
    font("jetbrains-mono", "jetbrains-mono-latin-400-normal.woff"),
  ])
  return new ImageResponse(
    <div
      style={{
        display: "flex",
        flexDirection: "column",
        width: "100%",
        height: "100%",
        padding: 72,
        background: GROUND,
        color: INK,
        fontFamily: "Inter",
      }}
    >
      <div style={{ display: "flex", alignItems: "center", gap: 18 }}>
        <Mark size={56} />
        <div style={{ display: "flex", fontSize: 40, fontWeight: 600, letterSpacing: "-0.02em" }}>prasasti</div>
        <div style={{ display: "flex", fontSize: 32, color: DUST, marginLeft: 6 }}>{kicker}</div>
      </div>
      <div style={{ display: "flex", flexDirection: "column", gap: 24, marginTop: "auto" }}>
        <div
          style={{
            display: "flex",
            fontSize: title.length > 40 ? 64 : 76,
            fontWeight: 500,
            letterSpacing: "-0.022em",
            lineHeight: 1.06,
            maxWidth: 1000,
          }}
        >
          {title}
        </div>
        <div style={{ display: "flex", fontSize: 32, color: DUST, lineHeight: 1.35, maxWidth: 980 }}>{description}</div>
      </div>
      <div
        style={{
          display: "flex",
          marginTop: 48,
          paddingTop: 28,
          borderTop: `2px solid ${SEAM}`,
          fontFamily: "JetBrains Mono",
          fontSize: 28,
          color: DUST,
        }}
      >
        prasasti.zakiego.com
      </div>
    </div>,
    {
      ...ogSize,
      fonts: [
        { name: "Inter", data: regular, weight: 400, style: "normal" },
        { name: "Inter", data: medium, weight: 500, style: "normal" },
        { name: "Inter", data: semibold, weight: 600, style: "normal" },
        { name: "JetBrains Mono", data: mono, weight: 400, style: "normal" },
      ],
    },
  )
}

export function markImage(size: number) {
  return new ImageResponse(
    <div style={{ display: "flex", width: "100%", height: "100%", alignItems: "center", justifyContent: "center", background: GROUND }}>
      <Mark size={Math.round(size * 0.7)} />
    </div>,
    { width: size, height: size },
  )
}
