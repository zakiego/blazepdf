import { Mark } from "@/components/mark"
import { site } from "@/lib/site"
import { version } from "@/lib/version"

export function SiteFooter() {
  return (
    <footer className="foot">
      <div className="wrap foot-grid">
        <div className="foot-brand">
          <span className="brand">
            <Mark className="mark" />
            {site.name}
          </span>
          <p className="muted">Version {version}, still experimental</p>
        </div>
        <nav aria-label="Docs">
          <b>Docs</b>
          <a href="/docs/quickstart">Quick start</a>
          <a href="/docs/python">Python</a>
          <a href="/docs/node">Node.js</a>
          <a href="/docs/rust">Rust</a>
          <a href="/docs/cli">Command line</a>
        </nav>
        <nav aria-label="Project">
          <b>Project</b>
          <a href="/docs/benchmarks">Benchmarks</a>
          <a href="/docs/changelog">Changelog</a>
          <a href={site.repo}>GitHub ↗</a>
          <a href="/llms.txt">llms.txt</a>
        </nav>
        <nav aria-label="About">
          <b>About</b>
          <a href="https://zakiego.com">Built by Zakiego</a>
        </nav>
      </div>
    </footer>
  )
}
