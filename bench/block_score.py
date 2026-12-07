"""Scoring a reader's text against the blocks of a tagged file.

Everything that turns an output into a tagged row's numbers lives in this
file, and a run carries a hash of it (reading_order.py, "scorers"/"tagged"):
a change here that moves a row is named in --relabel, the same as a change to
the truth.
"""

from __future__ import annotations

import unicodedata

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


def page_score(blocks: list[str], out_text: str, artifact: str = "") -> tuple[int, int, int, int]:
    """(scored blocks, broken, order breaks, repeated) for one page.

    Broken: a block's letters are not one run in the output. Order break:
    among the blocks found, the next one in the output is not the next one in
    the truth. Repeated: a block that is in the output more than once.
    """
    out = squash(out_text)
    scored: list[tuple[int, int | None]] = []
    repeated = 0
    for i, s in scored_blocks(blocks, artifact):
        pos = out.find(s)
        if pos >= 0 and out.find(s, pos + 1) >= 0:
            repeated += 1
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
        n, broken, breaks, repeated = page_score(t["blocks"], texts[i] if i < len(texts) else "", artifact)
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
