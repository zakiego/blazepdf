import { markImage } from "@/lib/og"

export const dynamic = "force-static"

export function GET() {
  return markImage(180)
}
