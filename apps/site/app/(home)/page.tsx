import { Install } from "@/components/landing/install"
import { SpeedRace } from "@/components/landing/speed-race"
import { Formats, ReadingOrder, Speed } from "@/components/landing/sections"
import { SiteFooter } from "@/components/landing/site-footer"
import { SiteHeader } from "@/components/landing/site-header"
import { site } from "@/lib/site"
import "@/components/landing/landing.css"

const jsonLd = {
  "@context": "https://schema.org",
  "@type": "SoftwareApplication",
  name: site.name,
  description: site.description,
  url: site.url,
  image: `${site.url}${site.image.url}`,
  applicationCategory: "DeveloperApplication",
  operatingSystem: "Linux, macOS, Windows",
  author: { "@type": "Person", name: "Zakiego", url: "https://zakiego.com" },
  sameAs: site.repo,
}

export default function Home() {
  return (
    <div className="home">
      <a className="skip" href="#main">
        Skip to content
      </a>
      <SiteHeader />
      <main id="main">
        <section className="hero wrap" aria-labelledby="headline">
          <div className="hero-copy">
            <h1 id="headline" className="enter-blur">
              {site.headline}
            </h1>
            <p className="lead enter" style={{ "--delay": "160ms" } as React.CSSProperties}>
              33,000 pages a second on one core, in reading order, from Python, Node.js, Rust or the command line
            </p>
            <div className="enter" style={{ "--delay": "200ms" } as React.CSSProperties}>
              <Install />
            </div>
            <div className="ctas enter" style={{ "--delay": "240ms" } as React.CSSProperties}>
              <a className="btn primary" href="/docs">
                Read the docs
              </a>
              <a className="btn" href="/docs/benchmarks">
                See benchmarks
              </a>
            </div>
          </div>
          <SpeedRace />
        </section>
        <Speed />
        <ReadingOrder />
        <Formats />
        <section className="band close-row" aria-labelledby="closing">
          <div className="wrap close-in">
            <h2 id="closing">Prasasti is Indonesian for a stone inscription</h2>
            <div className="ctas">
              <Install compact />
              <a className="btn primary" href="/docs">
                Read the docs
              </a>
            </div>
          </div>
        </section>
      </main>
      <SiteFooter />
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(jsonLd) }} />
    </div>
  )
}
