# prasasti site: design contract

The contract for `apps/site`: the landing page and the docs at prasasti.zakiego.com. The shared look lives in the sibling projects' `docs/style/ui.md` and the two-theme frame pdf-bench introduced. This file only holds what is specific to prasasti.

## Audience and task

Developers who need the text out of PDFs (and soon other documents) from Python, Node.js, Rust or a shell, and care that it comes back fast and in the right order.

Primary task: see in one screen that prasasti is the fastest way to get text out of a PDF, copy the install command, then get to the docs or the benchmark.

## Category default and its opposite

- Default: a "PDF SDK" landing with a gradient hero, a feature grid of eight icon cards, a logo wall and "Contact sales".
- Predictable opposite: the README rendered as a page.
- Neither. prasasti's idea is the inscription read correctly: the hero shows one page with a title, two columns and a table whose blocks sit in the file out of order, and prasasti reading them back top to bottom, left column first, as text appears beside it.

## Landing page shape

- Hero: the headline "The fastest way to get text out of a PDF", the sentence "33,000 pages a second on one core, in reading order, from Python, Node.js, Rust or the command line", the install command with a package manager switch (pip, uv, npm, pnpm, bun, cargo) and a copy button, two buttons (`/docs` first, `/docs/benchmarks`), and the speed race in a framed stage: every engine starts on the same 2,000 pages, each bar fills at its measured speed, played four times slower than real time.
- Middle: "Fast on one core" (four measured numbers linking to `/docs/benchmarks`), "Text in the order you read it" (the reading demo, a page stored out of order read back top to bottom, beside four cards linking to `/docs/reading-order`), "One API for every format" (code in four languages and three format cards).
- Closing: "Prasasti is Indonesian for a stone inscription", with the install command (no switch, it follows the hero's pick) and Read the docs.

## Content rules

- Numbers come only from the CI benchmark named on `/docs/benchmarks`. When the benchmark changes, update `apps/site/lib/bench.ts`, the stat cards, the hero sentence, the social card and the docs table in the same PR.
- No invented users, logos, prices or numbers. Naming other PDF libraries is fine in the benchmark, since the comparison is the point.
- No library or framework names for what the site or prasasti is built with in visible copy.

## Look

- Two themes: dark by default, light from the switch in the header, saved in `localStorage` (`theme`).
- Stone neutrals with one sandstone accent (`--chisel`), used only for what prasasti is reading or has read: the active block, the extracted line, the prasasti bar and the mark's last line.
- The mark is a standing stone with three carved lines.

## Docs

- Fumadocs with the landing neutrals in both themes (`apps/site/app/global.css`).
- The sidebar ends with the changelog. Every page has its own social card at `/og/docs/<slug>/image.png`, and `/llms.txt` lists every page.

## States and sizes

Static page, so no loading or error states. Works at 390, 768, 1024 and 1440 wide. On a phone the copy comes first, and the reading demo with its caption fits in one screen.
