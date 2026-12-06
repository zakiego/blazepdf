import { Mark } from "@/components/mark"
import { site } from "@/lib/site"
import { ThemeToggle } from "./theme-toggle"

export function SiteHeader() {
  return (
    <header className="top">
      <div className="wrap top-in">
        <a className="brand" href="/" aria-label={`${site.name} home`}>
          <Mark className="mark" />
          {site.name}
        </a>
        <nav className="nav" aria-label="Main">
          <a href="/docs">Docs</a>
          <a className="gh" href={site.repo}>
            GitHub ↗
          </a>
          <ThemeToggle />
        </nav>
      </div>
    </header>
  )
}
