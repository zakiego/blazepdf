import { notFound } from "next/navigation"

import { docsLlms, getPageMarkdownUrl, source } from "@/lib/source"

export const revalidate = false

export async function GET(_req: Request, { params }: RouteContext<"/llms.mdx/docs/[[...slug]]">) {
  const { slug } = await params
  // Drop the trailing "content.md" to get the page's slug.
  const page = source.getPage(slug?.slice(0, -1))
  if (!page) notFound()

  return new Response(await docsLlms.page(page), {
    headers: { "Content-Type": "text/markdown; charset=utf-8" },
  })
}

export function generateStaticParams() {
  return source.getPages().map((page) => ({
    slug: getPageMarkdownUrl(page).segments,
  }))
}
