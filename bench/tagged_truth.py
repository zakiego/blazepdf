"""The text of a tagged PDF in the order of its structure tree: a reading-order truth.

Usage (needs pdfminer.six, which bench/reading_order.py pins):
  uv run --with pdfminer.six==20260107 bench/tagged_truth.py <in.pdf> [out.json]

truth(pdf) returns {"pages": [{"page": 1, "blocks": ["...", ...]}, ...],
"artifacts": ["...", ...], "stats": {...}}.
A block is the text of one block element of the tree (a paragraph, heading,
list item or table cell): the marked-content sequences (MCIDs) under it joined
in tree order. Inline roles (Span, Link, ...) don't start a block. Blocks are
listed in the order a depth-first walk of the structure tree reaches them,
grouped by the page they sit on. Text under /Artifact (running headers and
footers) is not part of any block; "artifacts" holds it per page, so a scorer
can tell a block that is also printed in a running header.

inside="drawn" (truth(pdf, inside="drawn")) keeps the same blocks in the same
order, but joins the sequences of each block in the order the page draws them
(the first text of each sequence) instead of tree order. It is for files whose
tags are wrong inside a block: Word hoists a link in front of the text of its
paragraph, so its tags read "[A-130] OMB Circular A-130, https://...pdfManaging
Federal Information ..." where the page prints the address last. The drawn
truth is not independent of the drawing order inside a block; see the usage
text of reading_order.py for why it is trusted.

A file whose text is not almost all reachable from the tree is refused:
untagged plus orphan characters must stay within 1% of the tagged ones.
"""

from __future__ import annotations

import hashlib
import json
import sys
from collections import defaultdict
from importlib.metadata import version
from pathlib import Path

from pdfminer.pdfdevice import PDFTextDevice
from pdfminer.pdfdocument import PDFDocument
from pdfminer.pdfinterp import PDFPageInterpreter, PDFResourceManager
from pdfminer.pdfpage import PDFPage
from pdfminer.pdfparser import PDFParser
from pdfminer.pdftypes import PDFObjRef, resolve1
from pdfminer.psparser import PSLiteral

TRUTH_DIR = Path(__file__).resolve().parent / "corpus" / "truth"
MAX_UNREACHED = 0.01
INLINE = {
    "Span", "Link", "Quote", "Reference", "Code", "Em", "Strong", "Annot", "Sub", "Sup", "BibEntry",
    "Note", "Lbl", "NonStruct", "Ruby", "RB", "RT", "RP", "Warichu", "WT", "WP", "FENote",
}


class NotTagged(Exception):
    """The file has no structure tree, or too much text outside it."""


class McidText(PDFTextDevice):
    """Collects the text drawn inside each marked-content sequence of a page."""

    def __init__(self, rsrcmgr):
        super().__init__(rsrcmgr)
        self.begin_page(None, None)

    def begin_page(self, page, ctm):
        self.stack: list[tuple[str, int | None]] = []
        # per open form: whether it was painted inside an MCID or an artifact
        self.forms: list[bool] = []
        self.by_mcid: dict[int, list[str]] = defaultdict(list)
        self.untagged = 0
        self.artifact = 0
        self.artifact_text: list[str] = []

    def begin_tag(self, tag, props=None):
        name = tag.name if isinstance(tag, PSLiteral) else str(tag)
        mcid = None
        props = resolve1(props) if props is not None else None
        # a form painted inside an MCID or an artifact belongs to it: its own
        # MCIDs don't take its text (prasasti's text.rs does the same)
        owned = bool(self.forms) and self.forms[-1]
        if isinstance(props, dict) and "MCID" in props and not owned:
            mcid = int(resolve1(props["MCID"]))
        self.stack.append((name, mcid))

    def begin_figure(self, name, bbox, matrix):
        # pdfminer calls this around the content of a form XObject
        self.forms.append((bool(self.forms) and self.forms[-1]) or self._current() is not None)

    def end_figure(self, name):
        if self.forms:
            self.forms.pop()

    def end_tag(self):
        if self.stack:
            self.stack.pop()

    def do_tag(self, tag, props=None):
        pass

    def _current(self):
        for name, mcid in reversed(self.stack):
            if name == "Artifact":
                return "artifact"
            if mcid is not None:
                return mcid
        return None

    def render_string(self, textstate, seq, ncs, graphicstate):
        font = textstate.font
        if font is None:
            return
        out = []
        for obj in seq:
            if isinstance(obj, (int, float)):
                # a kern wider than a fifth of an em reads as a word space
                if obj < -200:
                    out.append(" ")
                continue
            for cid in font.decode(obj):
                try:
                    out.append(font.to_unichr(cid))
                except Exception:  # noqa: BLE001 - a glyph without a Unicode mapping
                    out.append("�")
        text = "".join(out)
        where = self._current()
        if where == "artifact":
            self.artifact += len(text.strip())
            self.artifact_text.append(text)
        elif where is None:
            self.untagged += len(text.strip())
        else:
            self.by_mcid[where].append(text)


class Walker:
    """Depth-first walk of the structure tree, listing (page, mcid, block id)."""

    def __init__(self, page_of: dict[int, int], rolemap: dict[str, str]):
        self.page_of = page_of
        self.rolemap = rolemap
        self.out: list[tuple[int, int, int]] = []
        self.seen: set[int] = set()
        self.blocks = 0

    def walk(self, node, page, role, block, depth=0):
        if depth > 200:
            return
        if isinstance(node, PDFObjRef):
            if node.objid in self.seen:
                return
            self.seen.add(node.objid)
        node = resolve1(node)
        if isinstance(node, int):
            if page is not None and block is not None:
                self.out.append((page, node, block))
            return
        if isinstance(node, list):
            for k in node:
                self.walk(k, page, role, block, depth + 1)
            return
        if not isinstance(node, dict):
            return
        typ = node.get("Type")
        typ = typ.name if isinstance(typ, PSLiteral) else None
        pg = node.get("Pg")
        here = self.page_of.get(pg.objid) if isinstance(pg, PDFObjRef) else page
        if typ == "MCR":
            if here is not None and "MCID" in node and block is not None:
                self.out.append((here, int(resolve1(node["MCID"])), block))
            return
        if typ == "OBJR":
            return
        s = node.get("S")
        s = s.name if isinstance(s, PSLiteral) else role
        s = self.rolemap.get(s, s)
        if s in INLINE and block is not None:
            s = role
        else:
            self.blocks += 1
            block = self.blocks
        if "K" in node:
            self.walk(node["K"], here, s, block, depth + 1)


INSIDE = ("tags", "drawn")


def page_blocks(leaves: list[tuple[int, int]], texts: dict[int, str], inside: str = "tags") -> list[str]:
    """The blocks of one page.

    leaves: (mcid, block) in tree order. texts: mcid -> text, in the order the
    page draws them (the first text of each sequence). A run of leaves of one
    block is one block, its sequences joined in tree order ("tags") or in
    drawing order ("drawn"). A sequence reached twice, or with no text, is
    skipped; one with only white space doesn't break the run.
    """
    if inside not in INSIDE:
        raise ValueError(f"inside must be one of {INSIDE}, not {inside!r}")
    used: set[int] = set()
    runs: list[tuple[int, list[int]]] = []
    for mcid, block in leaves:
        text = texts.get(mcid)
        if text is None or mcid in used:
            continue
        used.add(mcid)
        if not text.strip():
            continue
        if runs and runs[-1][0] == block:
            runs[-1][1].append(mcid)
        else:
            runs.append((block, [mcid]))
    drawn = {m: i for i, m in enumerate(texts)}
    out = []
    for _, mcids in runs:
        if inside == "drawn":
            mcids = sorted(mcids, key=drawn.__getitem__)
        out.append("".join(texts[m] for m in mcids))
    return out


def read(pdf: Path, inside: str = "tags") -> dict:
    with open(pdf, "rb") as f:
        doc = PDFDocument(PDFParser(f))
        root = resolve1(doc.catalog.get("StructTreeRoot"))
        if not isinstance(root, dict):
            raise NotTagged(f"{pdf.name}: no structure tree")
        rsrc = PDFResourceManager()
        dev = McidText(rsrc)
        interp = PDFPageInterpreter(rsrc, dev)
        pages = list(PDFPage.create_pages(doc))
        per_page = []
        for p in pages:
            interp.process_page(p)
            per_page.append(({k: "".join(v) for k, v in dev.by_mcid.items()}, dev.untagged, dev.artifact, " ".join(dev.artifact_text)))
        rolemap = {}
        for k, v in (resolve1(root.get("RoleMap")) or {}).items():
            v = resolve1(v)
            rolemap[k] = v.name if isinstance(v, PSLiteral) else str(v)
        w = Walker({p.pageid: i for i, p in enumerate(pages)}, rolemap)
        w.walk(root.get("K"), None, None, None)
    leaves: list[list[tuple[int, int]]] = [[] for _ in pages]
    for page, mcid, block in w.out:
        leaves[page].append((mcid, block))
    blocks = [page_blocks(leaves[i], per_page[i][0], inside) for i in range(len(pages))]
    used = [{m for m, _ in leaves[i] if m in per_page[i][0]} for i in range(len(pages))]
    stats = {"pages": len(pages), "tagged_chars": 0, "untagged_chars": 0, "artifact_chars": 0, "orphan_chars": 0}
    for i, (by, untagged, artifact, _) in enumerate(per_page):
        stats["tagged_chars"] += sum(len(b.strip()) for b in blocks[i])
        stats["untagged_chars"] += untagged
        stats["artifact_chars"] += artifact
        stats["orphan_chars"] += sum(len(t.strip()) for k, t in by.items() if k not in used[i])
    pages_out = [{"page": i + 1, "blocks": b} for i, b in enumerate(blocks)]
    return {"pages": pages_out, "artifacts": [a for *_, a in per_page], "stats": stats}


def digest(pages: list) -> str:
    """SHA-256 of the truth's pages, the value pinned in reading_order.py."""
    canon = json.dumps(pages, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(canon.encode("utf-8")).hexdigest()


def made_by() -> dict:
    """What a cached truth depends on besides the PDF: pdfminer and this file."""
    return {"pdfminer": version("pdfminer.six"), "script_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}


def truth(pdf: Path, inside: str = "tags") -> dict:
    """The truth of one file, cached in bench/corpus/truth/<name>.json
    (<name>.drawn.json for inside="drawn").

    The cache is used only when the PDF's hash, the pdfminer version and the
    hash of this file all match the ones it was made with, so a new pdfminer
    or a change here recomputes the truth and meets the digest check.
    """
    sha = hashlib.sha256(pdf.read_bytes()).hexdigest()
    cache = TRUTH_DIR / (f"{pdf.name}.json" if inside == "tags" else f"{pdf.name}.{inside}.json")
    if cache.exists():
        data = json.loads(cache.read_text(encoding="utf-8"))
        if data.get("source_sha256") == sha and data.get("made_by") == made_by():
            return data
    data = read(pdf, inside)
    s = data["stats"]
    unreached = s["untagged_chars"] + s["orphan_chars"]
    if unreached > MAX_UNREACHED * s["tagged_chars"]:
        raise NotTagged(f"{pdf.name}: {unreached} characters outside the tree, over 1% of {s['tagged_chars']} tagged")
    data["source_sha256"] = sha
    data["made_by"] = made_by()
    TRUTH_DIR.mkdir(parents=True, exist_ok=True)
    cache.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
    return data


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        data = read(Path(sys.argv[1]))
    except NotTagged as e:
        print(e, file=sys.stderr)
        return 1
    if len(sys.argv) > 2:
        Path(sys.argv[2]).write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
    print(json.dumps({**data["stats"], "digest": digest(data["pages"])}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
