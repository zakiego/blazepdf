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


def row_window(out: str, s: str, cells: list[str] | None = None) -> int:
    """Where a table row is in `out` read line by line across its cells, or -1.

    `s` is the row's squashed text and `cells` its cells' texts. The row is
    whole at the first window of `out` as long as `s` that holds exactly the
    letters of `s`, and in which every cell is read whole (cell_runs). A foreign word inside the row, or a table cut into
    columns (other rows' cells inside every row's window), leaves no such
    window. So does a row whose cells of several lines are read line by line
    across each other (one line of each cell, then the next line of each):
    the letters are all there, but no cell of two lines is one run.

    The order of the cells inside the window is not checked. Requiring the
    start of each cell in cell order was tried: it flags a cell set in the
    middle of its row's height (a row label beside three lines) and read on
    the line it sits on, which is a fair reading of the printed row. Such a
    cell is on one line, so it is one run wherever it lands, and cell_runs
    takes it out before it asks the cell it splits to be one run.
    """
    n = len(s)
    if n == 0 or n > len(out):
        return -1
    need = Counter(s)
    have = Counter(out[:n])
    diff = sum(1 for c in need.keys() | have.keys() if need[c] != have[c])
    if diff == 0 and cell_runs(out[:n], cells):
        return 0
    for k in range(n, len(out)):
        for c, d in ((out[k], 1), (out[k - n], -1)):
            before = have[c] == need[c]
            have[c] += d
            diff += before - (have[c] == need[c])
        if diff == 0 and cell_runs(out[k - n + 1 : k + 1], cells):
            return k - n + 1
    return -1


# The letters a cell needs before row_window asks it to be one run: a
# shorter cell (a number, a code, "Yes") is on one line anyway.
MIN_CELL = 4


def cell_runs(window: str, cells: list[str] | None) -> bool:
    """Whether the cells of a row are read whole in `window` (squashed): every
    cell of MIN_CELL letters or more is one run, once the cells that are one
    run are taken out. A cell set in the middle of its row's height (a label,
    "3 years.") and read on the printed line it sits on splits its
    neighbour's lines and is taken out first; two cells of several lines
    read line by line across each other stay torn."""
    sq = [c for c in (squash(cell) for cell in cells or ()) if c]
    torn = [c for c in sq if len(c) >= MIN_CELL and c not in window]
    if not torn:
        return True
    # take the whole cells out, longest first. A text found more than once
    # ("na" of "N/A" is also in "uNAuthorized") is tried at each place, and
    # the row is whole when some choice leaves every torn cell one run. The
    # tries are bounded, so a long row of repeated short cells costs little.
    whole = sorted((c for c in sq if c in window), key=len, reverse=True)
    budget = [CELL_TRIES]

    def take(rest: str, k: int) -> bool:
        if all(c in rest for c in torn):
            return True
        if k == len(whole) or budget[0] <= 0:
            return False
        c = whole[k]
        pos = rest.find(c)
        if pos < 0:
            return take(rest, k + 1)
        many = rest.find(c, pos + 1) >= 0
        while pos >= 0 and budget[0] > 0:
            budget[0] -= 1
            if take(rest[:pos] + rest[pos + len(c) :], k + 1):
                return True
            pos = rest.find(c, pos + 1)
        # or left in, as before the search, when it is found more than once
        return many and take(rest, k + 1)

    return take(window, 0)


# Ways cell_runs tries to take the whole cells out of one window.
CELL_TRIES = 2000


def page_score(blocks: list[str], out_text: str, artifact: str = "", rows: list | None = None) -> tuple[int, int, int, int]:
    """(scored blocks, broken, order breaks, repeated) for one page.

    Broken: a block's letters are not one run in the output, and for a table
    row (`rows`, from the truth: per block None, or the row's cells) not
    either read line by line across its cells with each cell one run
    (row_window). Order break:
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
            pos = row_window(out, s, rows[i])
        scored.append((i, pos if pos >= 0 else None))
    broken = sum(1 for _, p in scored if p is None)
    found = sorted((p, i) for i, p in scored if p is not None)
    nxt = {found[k][1]: found[k + 1][1] for k in range(len(found) - 1)}
    placed = [i for i, p in scored if p is not None]
    breaks = sum(1 for a, b in zip(placed, placed[1:]) if nxt.get(a) != b)
    return len(scored), broken, breaks, repeated


def torn_cells(blocks: list[str], out_text: str, artifact: str = "", rows: list | None = None) -> int:
    """Cells of MIN_LETTERS letters or more, in the scored table rows of a
    page that are not whole (page_score), whose letters are not one run of
    the output: a cell read line by line across its neighbours.

    The row score can't tell a row cut into columns (each cell whole, the
    row's cells apart) from a row whose cells are torn into each other's
    lines: both are a broken row. This count tells them apart, so a layout
    change that turns the first into the second is a worse number."""
    if not rows:
        return 0
    out = squash(out_text)
    n = 0
    for i, s in scored_blocks(blocks, artifact):
        if i >= len(rows) or not rows[i] or s in out or row_window(out, s, rows[i]) >= 0:
            continue
        n += sum(1 for c in (squash(cell) for cell in rows[i]) if len(c) >= MIN_LETTERS and c not in out)
    return n


def file_score(pages: list[dict], texts: list[str], artifacts: list[str] | None = None) -> dict:
    tot = {"pages": 0, "bad_pages": 0, "blocks": 0, "broken": 0, "order_breaks": 0, "repeated": 0, "torn_cells": 0}
    for i, t in enumerate(pages):
        artifact = artifacts[i] if artifacts and i < len(artifacts) else ""
        text = texts[i] if i < len(texts) else ""
        n, broken, breaks, repeated = page_score(t["blocks"], text, artifact, t.get("rows"))
        if n == 0:
            continue
        tot["torn_cells"] += torn_cells(t["blocks"], text, artifact, t.get("rows"))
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


# Running headers and footers (furniture): the pieces of a page that are
# /Artifact marked content and printed above or below all of its other text
# (target/release/printed-rows --pieces). A piece under 4 characters only
# matches a whole word of a line.
SHORT_PIECE = 4


def nospace(text: str) -> str:
    return re.sub(r"\s+", "", text)


def parse_pieces(page: str) -> list[tuple[int, bool, str]]:
    """(row, artifact, text) of each printed piece of a page; row -1 is a
    turned run."""
    out = []
    for line in page.split("\n"):
        parts = line.split("\t", 2)
        if len(parts) == 3 and nospace(parts[2]):
            out.append((int(parts[0]), parts[1] == "1", parts[2]))
    return out


def cover(line: str, words: list[str]) -> tuple[int, bool]:
    """Fewest characters of `line` (white space dropped) not covered by
    `words`, and whether any word was used. A word under SHORT_PIECE
    characters only matches whole tokens of the line."""
    toks = line.split()
    s = "".join(toks)
    edge = {0}
    n = 0
    for t in toks:
        n += len(t)
        edge.add(n)
    best = [0] * (len(s) + 1)
    used = [False] * (len(s) + 1)
    for i in range(1, len(s) + 1):
        best[i] = best[i - 1] + 1
        used[i] = used[i - 1]
        for w in words:
            j = i - len(w)
            if j < 0 or s[j:i] != w:
                continue
            if len(w) < SHORT_PIECE and not (i in edge and j in edge):
                continue
            if best[j] < best[i] or (best[j] == best[i] and not used[i]):
                best[i] = best[j]
                used[i] = True
    return best[-1], used[-1]


def made_of(s: str, words: list[str]) -> bool:
    """Whether `s` can be cut into a sequence of `words`."""
    ok = [True] + [False] * len(s)
    for i in range(1, len(s) + 1):
        ok[i] = any(len(w) <= i and ok[i - len(w)] and s[i - len(w) : i] == w for w in words)
    return ok[-1]


def furniture_out(pieces: str, out_text: str) -> int:
    """Artifact pieces of a page printed above or below all of its other
    upright text that the output has body text on the wrong side of: a header
    piece after body text, a footer piece before it, or either glued to a line
    of body text. Turned text is neither body nor furniture here: it follows
    the footer by design. An artifact inside the body (a table title marked as
    one) is not furniture and counts nothing."""
    ps = parse_pieces(pieces)
    furn = [(r, t) for r, a, t in ps if a and r >= 0]
    body_rows = [r for r, a, t in ps if not a and r >= 0]
    if not furn or not body_rows:
        return 0
    top_row, bottom_row = min(body_rows), max(body_rows)
    words = sorted({nospace(t) for _, t in furn}, key=len, reverse=True)
    # a line is turned text when it can be cut into whole turned runs of the
    # page (a turned run is often a piece per glyph, so any of them may join
    # inside a token), not when its letters are merely among theirs
    turned = sorted({nospace(t) for r, _, t in ps if r < 0} - {""}, key=len, reverse=True)
    lines = [l for l in out_text.split("\n") if nospace(l)]
    kinds, body = [], []
    for line in lines:
        here = nospace(line)
        rest, hit = cover(line, [w for w in words if w in here])
        if rest and turned and made_of(here, turned):
            kinds.append("T")
            body.append(0)
            continue
        kinds.append("F" if hit and not rest else ("M" if hit else "B"))
        body.append(rest)
    n = 0
    for row, t in furn:
        where = "top" if row < top_row else ("bottom" if row > bottom_row else "inside")
        if where == "inside":
            continue
        f = nospace(t)
        if len(f) >= SHORT_PIECE:
            at = [i for i, l in enumerate(lines) if f in nospace(l)]
        else:
            at = [i for i, l in enumerate(lines) if f in l.split() and kinds[i] in "FM"]
        if not at:
            continue
        # a header at its first line of furniture, a footer at its last
        order = at if where == "top" else at[::-1]
        pick = next((i for i in order if kinds[i] == "F"), order[0])
        before, after = sum(body[:pick]), sum(body[pick + 1 :])
        if kinds[pick] == "M" or (where == "top" and before) or (where == "bottom" and after):
            n += 1
    return n
