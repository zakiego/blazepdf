import { DocsLayout } from "fumadocs-ui/layouts/docs"
import { Mark } from "@/components/mark"
import { site } from "@/lib/site"
import { source } from "@/lib/source"

export default function Layout({ children }: LayoutProps<"/docs">) {
  return (
    <DocsLayout
      tree={source.getPageTree()}
      nav={{
        title: (
          <span className="flex items-center gap-2 text-[15px] font-[590] tracking-[-0.011em]">
            <Mark className="size-6 text-fd-foreground" />
            {site.name}
          </span>
        ),
        url: "/",
      }}
      githubUrl={site.repo}
    >
      {children}
    </DocsLayout>
  )
}
