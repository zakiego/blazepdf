import { ogImage } from "@/lib/og"

// Exported as out/og.png, so the host serves it as image/png.
export const dynamic = "force-static"

export function GET() {
  return ogImage({
    kicker: "by Zakiego",
    title: "The fastest way to get text out of a PDF",
    description: "33,000 pages a second on one core, in reading order",
  })
}
