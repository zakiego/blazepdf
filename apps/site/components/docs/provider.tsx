"use client"

import { RootProvider } from "fumadocs-ui/provider/next"
import type { ReactNode } from "react"
import DocsSearch from "./search"

// Dark is the default and light is a switch, saved in localStorage ("theme").
// The theme script runs before paint; Rocket Loader runs on the zone, so it opts out.
export function Provider({ children }: { children: ReactNode }) {
  return (
    <RootProvider
      theme={{ defaultTheme: "dark", enableSystem: false, scriptProps: { "data-cfasync": "false" } }}
      search={{ SearchDialog: DocsSearch }}
    >
      {children}
    </RootProvider>
  )
}
