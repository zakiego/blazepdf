import { ogImage } from "@/lib/og"

// Exported as out/og.png, so the host serves it as image/png.
export const dynamic = "force-static"

export function GET() {
  return ogImage({
    kicker: "by Zakiego",
    title: "The text in your documents, in reading order",
    description: "PDFs and plain text, from Python, Node.js, Rust or the command line",
  })
}
