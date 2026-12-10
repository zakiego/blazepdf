"""Scoring a reader's text against the blocks of a tagged file.

Everything that turns an output into a tagged row's numbers lives in this
file, and a run carries a hash of it (reading_order.py, "scorers"/"tagged"):
a change here that moves a row is named in --relabel, the same as a change to
the truth.
"""

from __future__ import annotations

import re
import unicodedata
from collections import Counter

MIN_LETTERS = 12


def squash(text: str) -> str:
    """Letters and digits only, NFKC, lower case: hides spacing, hyphens and ligatures."""
    text = unicodedata.normalize("NFKC", text)
    return "".join(c for c in text if c.isalnum()).lower()


def scored_blocks(blocks: list[str], artifact: str = "") -> list[tuple[int, str]]:
    """(index, squashed text) of the blocks of a page that are scored.

    Decided from the truth alone, never from the output, so every reader is
    scored on the same blocks: 12 letters or more, the text is found once in
    the page's blocks read in the truth's order (not inside another block, not
    across two neighbours) and not in its running headers and footers
    (artifacts). Such a text is in a correct output once.
    """
    sq = [squash(b) for b in blocks]
    page = "".join(sq)
    art = squash(artifact)
    out = []
    for i, s in enumerate(sq):
        if len(s) < MIN_LETTERS or s in art:
            continue
        first = page.find(s)
        if page.find(s, first + 1) >= 0:
            continue
        out.append((i, s))
    return out


def row_window(out: str, s: str) -> int:
    """Where a table row is in `out` read line by line across its cells, or -1.

    `s` is the row's squashed text. The row is whole at the first window of
    `out` as long as `s` that holds exactly the letters of `s`, in any order:
    the lines of its cells interleaved. A foreign word inside the row, or a
    table cut into columns (other rows' cells inside every row's window),
    leaves no such window.

    The order of the cells inside the window is not checked. Requiring the
    start of each cell in cell order was tried: it flags a cell set in the
    middle of its row's height (a row label beside three lines) and read on
    the line it sits on, which is a fair reading of the printed row.
    """
    n = len(s)
    if n == 0 or n > len(out):
        return -1
    need = Counter(s)
    have = Counter(out[:n])
    diff = sum(1 for c in need.keys() | have.keys() if need[c] != have[c])
    if diff == 0:
        return 0
    for k in range(n, len(out)):
        for c, d in ((out[k], 1), (out[k - n], -1)):
            before = have[c] == need[c]
            have[c] += d
            diff += before - (have[c] == need[c])
        if diff == 0:
            return k - n + 1
    return -1


def page_score(blocks: list[str], out_text: str, artifact: str = "", rows: list | None = None) -> tuple[int, int, int, int]:
    """(scored blocks, broken, order breaks, repeated) for one page.

    Broken: a block's letters are not one run in the output, and for a table
    row (`rows`, from the truth: per block None, or the row's cells) not
    either read line by line across its cells (row_window). Order break:
    among the blocks found, the next one in the output is not the next one in
    the truth; a row read line by line is where its window starts. Repeated:
    a block that is in the output more than once.
    """
    out = squash(out_text)
    scored: list[tuple[int, int | None]] = []
    repeated = 0
    for i, s in scored_blocks(blocks, artifact):
        pos = out.find(s)
        if pos >= 0 and out.find(s, pos + 1) >= 0:
            repeated += 1
        if pos < 0 and rows and i < len(rows) and rows[i]:
            pos = row_window(out, s)
        scored.append((i, pos if pos >= 0 else None))
    broken = sum(1 for _, p in scored if p is None)
    found = sorted((p, i) for i, p in scored if p is not None)
    nxt = {found[k][1]: found[k + 1][1] for k in range(len(found) - 1)}
    placed = [i for i, p in scored if p is not None]
    breaks = sum(1 for a, b in zip(placed, placed[1:]) if nxt.get(a) != b)
    return len(scored), broken, breaks, repeated


def file_score(pages: list[dict], texts: list[str], artifacts: list[str] | None = None) -> dict:
    tot = {"pages": 0, "bad_pages": 0, "blocks": 0, "broken": 0, "order_breaks": 0, "repeated": 0}
    for i, t in enumerate(pages):
        artifact = artifacts[i] if artifacts and i < len(artifacts) else ""
        n, broken, breaks, repeated = page_score(t["blocks"], texts[i] if i < len(texts) else "", artifact, t.get("rows"))
        if n == 0:
            continue
        tot["pages"] += 1
        tot["bad_pages"] += broken + breaks + repeated > 0
        tot["blocks"] += n
        tot["broken"] += broken
        tot["order_breaks"] += breaks
        tot["repeated"] += repeated
    return tot


def short_lines(text: str) -> int:
    """Lines of 1 or 2 characters, spaces left out: a word or a formula cut
    into pieces, one per line, which the block scores can't see (squash drops
    white space)."""
    return sum(1 for line in text.split("\n") if 0 < len(line.strip()) <= 2)


def detached_marks(text: str) -> int:
    """Combining marks with no letter before them (at the start of the text,
    of a line, or after a space): an accent written away from its letter."""
    return sum(1 for i, c in enumerate(text) if unicodedata.combining(c) and (i == 0 or text[i - 1].isspace()))


def line_shape(texts: list[str]) -> dict:
    """The line-shape numbers of a reader's pages. They need no truth: the
    same count for two orders of one file says which one shreds lines."""
    return {"short_lines": sum(map(short_lines, texts)), "detached_marks": sum(map(detached_marks, texts))}


# A printed row (target/release/printed-rows: a page's runs grouped by
# baseline, left to right) is cut into pieces where 3 or more spaces stand in
# it: two runs more than an em apart (a gutter, a cell, a comment set off from
# its statement).
ROW_GAP = re.compile(r"\s{3,}")
# Letters a piece needs to count, and the two pieces together.
MIN_PART = 3
MIN_PAIR = 10


def bare(text: str) -> str:
    """Letters and digits only, NFKD, lower case. Unlike squash, an accent
    is dropped rather than composed with the letter before it: where it lands
    differs between readers, and it is not what makes a line one line."""
    return "".join(c for c in unicodedata.normalize("NFKD", text) if c.isalnum()).lower()


def row_pairs(printed: str) -> list[str]:
    """Two pieces next to each other on one printed row, joined, for every
    such pair of a page with enough letters."""
    out = []
    for line in printed.split("\n"):
        parts = [p for p in (bare(x) for x in ROW_GAP.split(line.strip())) if p]
        out += [a + b for a, b in zip(parts, parts[1:]) if len(a) >= MIN_PART and len(b) >= MIN_PART and len(a + b) >= MIN_PAIR]
    return out


def torn_rows(printed: str, text: str, reference: str) -> int:
    """Pairs of row_pairs that the tags read as one run (the left piece, then
    the right piece, in `reference`: the page's tagged blocks in tag order)
    and that are not one run in a reader's page: a statement and its comment,
    or the two halves of one sentence, with other text between them.

    The tags decide, not the row: two columns, two cells read one after the
    other, or a header beside the body are never one run in the tags, so a
    reader that reads them apart tears nothing."""
    out, ref = bare(text), bare(reference)
    return sum(1 for p in row_pairs(printed) if p in ref and p not in out)


def page_measures(text: str, printed: str, blocks: list[str] | None = None, artifact: str = "", reference: str | None = None, rows: list | None = None) -> tuple[int, int, int, int]:
    """(block errors, short lines, detached marks, torn rows) of one page.
    The block errors (broken, order breaks and repeated) are 0 without a
    truth; `rows` are the truth's table rows (page_score). Torn rows are
    judged against `reference`, the tag reading of the page; by default the
    truth's blocks joined in their order, and nothing (no torn rows) without
    a truth."""
    errors = sum(page_score(blocks, text, artifact, rows)[1:]) if blocks is not None else 0
    if reference is None:
        reference = "".join(blocks) if blocks is not None else ""
    return errors, short_lines(text), detached_marks(text), torn_rows(printed, text, reference)


def worse_page(geometry: tuple, auto: tuple) -> bool:
    """Whether `auto` reads a page worse than `geometry`: more block errors,
    or as many and more of another page_measures number."""
    if auto[0] != geometry[0]:
        return auto[0] > geometry[0]
    return any(x > y for x, y in zip(auto[1:], geometry[1:]))


def worse_pages(geometry: list[tuple], auto: list[tuple]) -> list[int]:
    """The pages (1-based) where `auto` is worse than `geometry` (worse_page)."""
    return [i + 1 for i, (g, a) in enumerate(zip(geometry, auto)) if worse_page(g, a)]
