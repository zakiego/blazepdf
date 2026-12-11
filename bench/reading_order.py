# /// script
# requires-python = ">=3.10"
# dependencies = ["rapidfuzz==3.14.7", "pdfminer.six==20260107"]
# ///
"""Reading-order numbers for prasasti in one command.

Usage:
  uv run bench/reading_order.py [--pages N] [--only families,files,tagged] [--json PATH] [--no-build]
  uv run bench/reading_order.py --check
  uv run bench/reading_order.py --update [--accept-worse row,row] [--relabel row,row [--library-changed]] [--from results.json]
  uv run bench/reading_order.py --init [--from results.json]
  uv run bench/reading_order.py --diff-baseline <git ref>
  uv run bench/reading_order.py --admit <pdf> [--inside tags|drawn]

Sections:
  families  generated pages per layout family (bench/reading-order), errors per family
  files     the six generated PDFs with a known text, order and content scores
  tagged    real tagged PDFs, scored by blocks against the order of their tags,
            twice: tagged-geometry rows read by position alone (prasasti text
            --order geometry), tagged-auto rows in the order of the tags on
            pages whose tags can be trusted (--order auto)

--check compares every number with bench/reading-order-baseline.json and exits
1 when any is worse, or better without the baseline updated (the baseline only
ratchets down, and every improvement shows in a diff). --update rewrites the
baseline from a run of all three sections, refusing a worse number, or a row
the run doesn't have, unless --accept-worse names its row (a family id,
files:<name>, tagged-geometry:<file> or tagged-auto:<file>). --from takes the numbers from a
results file instead of running, for copying the Linux numbers from the CI
artifact. --init writes the baseline when there is none, and refuses when git
has it at HEAD.

The baseline also keeps each family's bad pages per cluster ("clusters", one
line per family). A cluster whose bad pages rose by more than 1% of its pages,
on the same pages, is a WORSE-CLUSTER line in --check, --update and
--diff-baseline: a family total can hide one layout newly broken behind
another fixed. It is reported, not enforced.

--diff-baseline lists every row of the baseline that differs from the one at a
git ref (worse, relabeled, gone, new, better) and a changed library or scorer.
CI runs it against the base branch and writes the list into the step summary,
so a review reads one list however the baseline was written. It never fails.

The baseline also keeps what each row was measured on, none of it from the
library. A family row: a fingerprint of its generated pages and their truths,
and the plain top-to-bottom reader's bad pages and breaks. A tagged row: the
numbers of the truth's own blocks read backwards, and the digest of the truth
("truth", which also pins the order of its blocks). At the top, a hash of each scorer ("scorers": score.rs for the
families, block_score.py for the tagged files) and of the library's crates
("library"). A difference is `LABELS <row>`: the benchmark changed, not the
library. That is a moved fingerprint or probe number, or a changed scorer
under a row whose numbers moved. --check fails on it, and --update takes it
only when --relabel names the row. --relabel is refused when the library
differs from the baseline's, so a relabel is measured on the library the
baseline was: a step records its layout change with a plain --update and its
benchmark change in a second one. The one exception is a library change that
itself moves what rows are measured on (a new field of PageRuns written into
every page's fingerprint): --relabel <rows> --library-changed names both, and
is refused when any count of a relabeled row moved.

A step that gives the layout a new input (drawn rules, several pages read as
one document) lands in three updates, so its gain is a BETTER line under the
normal ratchet and not part of a relabel:
  1. Library: add the input and read nothing from it. The page fingerprint
     writes it only when it isn't empty. Plain --update, no number moves (or
     --relabel <rows> --library-changed if every page carries it).
  2. Benchmark: the generators draw the input. --update --relabel <rows>, and
     no count may move: the new pages are the old pages plus the input.
  3. Library: read the input. Plain --update; the BETTER lines are the gain.
In the other order (read first, draw second) the whole gain lands as a
relabel together with whatever else the generator edit changed. A relabeled row that gets worse still needs
--accept-worse, and a run that lost what a row is measured on (an older
results file) is refused whatever the flags. So every change to bench/ that
moves a number is named in the command, the commit and the PR.

The baseline names the platform its numbers come from (CI's). scan-skew's
counts are the one place that can differ between platforms (the layout's
atan2): a local --check on another platform only warns about them, while
--check in CI fails when the baseline's platform isn't the run's. --update
keeps the baseline's platform and refuses a scan-skew count change from
another platform; take that row from CI with --from. What every row is
measured on (fingerprint, top-to-bottom numbers) is the same on every
platform, scan-skew's included, and is enforced everywhere.

--admit scores one tagged file with prasasti, pdftotext and pdftotext -raw
(content order). A file is admitted when content order has at most 1 error per
100 blocks: two independent records of the author's order agree. Run by hand.
--inside picks the truth it scores against (tags by default).

Two truths come from a tagged file (bench/tagged_truth.py). "tags": the blocks
of the structure tree, each one's marked-content sequences joined in tree
order. "drawn": the same blocks in the same order, each one's sequences joined
in the order the page draws them. The drawn truth is for files whose tags are
wrong inside a block, where a truth from the tags would score a tag reader as
perfect: NIST SP 800-63-3 (Word) hoists each link in front of the text of its
paragraph on 11 pages, and the printed page (p. 49, read off the render) has
the address last. Inside a block the drawn truth is content order, so there it
is not independent of the drawing order; it is trusted because the printed
page agrees with it and the geometric reader, which ignores the drawing order,
agrees on all 11 pages. A file is admitted on the drawn truth the same way
(content order within 1 error per 100 blocks), and its rows are the ones a
tag reader can lose on.

A table row (TR) is one block in both truths: nothing under it starts
another, and the truth keeps the text of each of its cells ("rows"). A row is
whole when its letters are one run of the output (read cell by cell), or
when some stretch of the output as long as the row holds exactly its letters
and every cell of 4 letters or more is one run in it, once the cells that
are one run are taken out (read line by line, a cell of one line set in the
middle of the row's height read on its printed line); its place for order
breaks is where that stretch starts. A table cut into columns breaks every
row, a row whose cells of several lines are read line by line across each
other is broken, and a table read across two tables side by side breaks
their order. Scored per cell, a table read row by row with cells of several
lines was broken in every cell and one cut into columns scored fine.

A broken row is either cut apart (its cells whole) or torn (its cells read
into each other's lines). torn_cells counts the second: cells of 12 letters
or more, in rows that are not whole, whose letters are not one run. It
ratchets like broken, so turning a table cut into columns into one whose
cells interleave is a WORSE line even though both rows were broken.

The baseline also keeps each tagged row's block errors per page (broken,
order breaks, repeated and torn cells; "page-errors"). A page whose errors
rose, on the same truth and scorer, is a WORSE-PAGES line in --check,
--update and --diff-baseline: a file's total can hide one page newly broken
behind another fixed. It is reported, not enforced, like WORSE-CLUSTER.

On the files whose truth is their tags, a tagged-auto row measures agreement
with the truth reader, not correctness: it guards the gate, where untagged and
artifact text go, and the cut of runs that cross two sequences. The rows a tag
reader can lose on are the ones on the drawn truth. Not a score either: the
same files read in tag order on every page (--order tags), printed and
written under "informational"/"tag-order", show what the gate saves.

The block scores drop white space, so a word cut into one piece per line
scores the same as the word, and inside a block the truth is the tag or the
drawing order, which on math is not the printed order. So every tagged row
also counts its line shape, from the output alone: lines of 1 or 2
characters (short_lines) and combining marks with no letter before them
(detached_marks). Both ratchet like the block numbers, and the same count
for geometry is the yardstick for auto. PDF 32000 (SHAPE_ONLY) has those
numbers and torn_rows, and no block scores: no truth, so no pdfminer in CI.

Neither count sees a printed line torn in two with other text between its
halves (an algorithm step whose comment comes out three steps later, review-2-2
finding 1), and both can be lowered by gluing fragments onto one wrong line.
So every tagged row also counts torn_rows. The printed rows of a page come
from target/release/printed-rows (the page's glyph runs grouped by baseline,
before any reading order, the same for every order), cut where two runs stand
more than an em apart. Two neighbouring pieces (3 letters each, 10 together,
accents left out) count only when the tags read them as one run: the left
piece, then the right one, in the truth's blocks joined in tag order, or for
PDF 32000 (no truth) in `prasasti text --order tags`. Such a pair that is not
one run in the output is torn. Two columns, two cells read one after the
other, or a header beside the body are never one run in the tags, so reading
them apart tears nothing. torn_rows ratchets like the rest; printed-rows.rs is
part of the tagged scorer's hash.

furniture_out counts the running headers and footers out of place, on every
tagged row and PDF 32000: pieces of /Artifact text printed above or below all
of a page's other upright text (printed-rows --pieces) with body text on the
wrong side of them in the output, or glued to a line of it. The block scores
skip artifact text, so without it a footer sent back between two columns of a
file with short paragraphs would move no number. Turned text after the footer
is not body text here. It ratchets like broken.

Not ratcheted: each file's pages where auto is worse than geometry (more block
errors, or as many and more short lines, detached marks or torn rows), under
"informational"/"worse-pages". The count moves when geometry gets better on a
page auto leaves alone, so a step that improves geometry would trip it.

Not a score: when pdftotext is on PATH, the mean per-page token similarity to
its output on three real files is printed and written under "informational".
It never enters the baseline (its default mode is wrong on the same layouts).
With the families section, the same pages read by a plain top-to-bottom reader
(reading-order-bench --reader raster) are written under
"informational"/"top-to-bottom": the floor a layout should beat.

The tagged section needs `uv run --project bench bench/fetch.py --set reading-order`.
The files section needs the generated corpus. A missing PDF or truth stops the
run with exit 2. To make it:
  mkdir -p bench/corpus/fonts
  curl -sfL -o bench/corpus/fonts/unifont.otf https://unifoundry.com/pub/unifont/unifont-18.0.02/font-builds/unifont-18.0.02.otf
  uv run --project bench bench/generate.py prose unicode columns tables nospaces shuffled
and build the CLI with `cargo build --release -p prasasti-cli`.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from rapidfuzz.distance import Levenshtein

sys.path.insert(0, str(Path(__file__).resolve().parent))
from block_score import bare, file_score, furniture_out, line_shape, page_measures, row_pairs, torn_cells, torn_rows, worse_page, worse_pages  # noqa: E402,F401
from compare import ACCURACY, DOCS, content_f1, order_score, tokens  # noqa: E402
from tagged_truth import INSIDE, NotTagged, digest, page_blocks, read, truth  # noqa: E402,F401

ROOT = Path(__file__).resolve().parent.parent
BENCH = ROOT / "bench"
GEN = BENCH / "corpus" / "generated"
DL = BENCH / "corpus" / "download"
CLI = ROOT / "target" / "release" / "prasasti"
FAMILIES_BIN = ROOT / "target" / "release" / "reading-order-bench"
DEFAULT_JSON = BENCH / "results" / "reading-order.json"
BASELINE = BENCH / "reading-order-baseline.json"
# The one family whose counts depend on the platform's math library (atan2 and
# sin_cos in the layout; its generator uses bench/reading-order/src/trig.rs,
# the same bits everywhere). In a local run off the baseline's platform a
# count difference there is a warning; in CI, and everywhere else, it fails.
PLATFORM_ROW = "scan-skew"
# The line-shape numbers of a tagged row (block_score.line_shape): lines of 1
# or 2 characters, and combining marks with no letter before them. They need
# no truth, and see what the block scores can't (a word cut into one piece
# per line, an accent away from its letter).
LINE_SHAPE = ("short_lines", "detached_marks")
LOWER_IS_BETTER = {"bad_pages", "breaks", "missing", "broken", "order_breaks", "repeated", "torn_cells", *LINE_SHAPE, "torn_rows", "furniture_out"}
HIGHER_IS_BETTER = {"order", "content"}
# What a tagged row is measured on. It depends on the truth alone, so it moves
# only when the truth or the scorer changes, and a move counts as worse.
EXACT = {"pages", "blocks"}
# What a row is measured on, none of it from the library. A family row: the
# hash of its pages and truths, and the top-to-bottom reader's numbers. A
# tagged row: the numbers of the truth's own blocks read backwards per page
# (truth and scorer, no prasasti), and the truth's digest, which also pins the
# order of its blocks (the reversed numbers don't depend on it). A move is a
# relabel and needs --relabel <row>.
LABEL_METRICS = ("fingerprint", "raster_bad_pages", "raster_breaks", "reversed_bad_pages", "reversed_order_breaks", "truth")
# The digest of a tagged truth as a row keeps it: the first 16 hex digits.
TRUTH_DIGITS = 16
# The scorers, hashed whole: a key of "scorers" in a run and the baseline, and
# the section of rows each one scores. A row whose numbers move under a changed
# scorer is a relabel too.
SCORERS = {"families": ("families",), "tagged": ("tagged-geometry", "tagged-auto")}
# The sections of tagged rows, and the order each one reads the files in.
TAGGED_SECTIONS = {"tagged-geometry": "geometry", "tagged-auto": "auto"}
TAGGED_METRICS = ("pages", "blocks", "bad_pages", "broken", "order_breaks", "repeated", "torn_cells", *LINE_SHAPE, "torn_rows", "furniture_out", "reversed_bad_pages", "reversed_order_breaks", "truth")
BLOCK_SCORE = BENCH / "block_score.py"
# The printed rows torn_rows is counted on, and the source of the binary that
# writes them (part of the tagged scorer).
ROWS_BIN = ROOT / "target" / "release" / "printed-rows"
ROWS_SRC = BENCH / "reading-order" / "rows" / "printed-rows.rs"
# The crates the measured binaries are built from. --relabel is refused when
# they differ from the baseline's: a relabel is measured on the library the
# baseline was, so a move under it is the benchmark's, not the layout's.
LIBRARY = ("crates/prasasti", "crates/prasasti-pdf", "crates/prasasti-txt", "crates/prasasti-cli")
TOLERANCE = 1e-9
# A cluster whose bad pages rose by more than this share of its pages is a
# WORSE-CLUSTER line. A report, not enforced: see cluster_report.
CLUSTER_RISE = 0.01
SECTIONS = ("families", "files", "tagged")
# Tagged files and the SHA-256 of their truth (tagged_truth.digest). A different
# digest stops the run: a new pdfminer must not move the score quietly. Each
# tagged row also keeps the digest ("truth"), so moving a pin here, whatever
# the new truth's order, is `LABELS tagged-geometry:<file> truth` and needs
# --relabel.
# --admit, content order (pdftotext -raw), errors per 100 blocks, with a
# table row scored as one block (truth schema 2):
# Each file maps to (digest, truth): "tags" or "drawn" (see the usage text).
TAGGED = {
    # 0.06 (5 of 8,145 blocks)
    "p17.pdf": ("475f6e9116ff8cf7f5f57597f7a3d9d7a90a6b158d7eea45eae4497ef1c005eb", "tags"),
    # 0.00
    "fw9--2024.pdf": ("44867443576bd50e1dd1952cf3810c60606bef04dffa014afc09d8d1fb5e8449", "tags"),
    # 0.00
    "f1040--2024.pdf": ("94086c54b85321f5bc65f6a2a7264e0d717b9a890d06afb0b2a1a029ffa595f1", "tags"),
    # 0.58 (2 of 344 blocks)
    "NIST.CSWP.29.pdf": ("014fd2263f3cebe2ea08e627558bf4d273a1a80d34f222880b0d5fbd05c8c416", "tags"),
    # Tags wrong inside a block (links hoisted), scored on the drawn truth.
    # --admit --inside drawn: 0.00 (on the tag truth with cells as blocks on
    # b208cb7 3.15, refused: 25 broken of 794)
    "NIST.SP.800-63-3.pdf": ("054cc2480495b8e941bc1090b8d00a32ea8bf9ebfe5bbdce05ff98f518d48ec3", "drawn"),
    # 0.00
    "NIST.SP.800-63b.pdf": ("34028ebab5fca1ef1efaf2eab7c49f062be885481183acd6d3106c9bafd882d2", "drawn"),
    # 0.92 (7 of 763 blocks; math: accents and scripts drawn apart from their letters)
    "NIST.FIPS.203.pdf": ("08e2227a97dd90985dd450d5898682c8d0750cd86ad5ae5f2238d5ca332ee316", "drawn"),
}
ADMIT_MAX = 1.0
# Tagged files with line-shape numbers only, no truth and no block scores (in
# both tagged sections). PDF 32000 is where tag order shredded the most lines
# (review-2-1 finding 2), and a truth of its 753 pages would cost CI a
# pdfminer run.
SHAPE_ONLY = ("PDF32000_2008.pdf",)
# Files compared with pdftotext, not scored.
INFORMATIONAL = {"1706.03762v7": DL / "1706.03762v7", "1512.03385v1": DL / "1512.03385v1", "p17.pdf": DL / "p17.pdf"}


class Stop(Exception):
    """A missing input: the run cannot give a full set of numbers."""


def prasasti_text(pdf: Path, order: str = "geometry") -> list[str]:
    """Pages of prasasti's text for one file, split on form feed.

    `order` is passed to `prasasti text --order` every time, "geometry"
    included: a row measures the path it names whatever the CLI's default is.
    """
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "out.txt"
        p = subprocess.run([str(CLI), "text", str(pdf), "--order", order, "-o", str(out)], capture_output=True, text=True)
        if p.returncode != 0:
            raise Stop(f"prasasti text {pdf} failed: {p.stderr.strip()[:300]}")
        return out.read_text(encoding="utf-8", errors="replace").split("\f")


def build(need: list[str]) -> None:
    cmd = ["cargo", "build", "--release"]
    for pkg in need:
        cmd += ["-p", pkg]
    print("$ " + " ".join(cmd), flush=True)
    subprocess.run(cmd, cwd=ROOT, check=True)


def run_families(pages: int, reader: str = "layout") -> dict:
    if not FAMILIES_BIN.exists():
        raise Stop(f"missing {FAMILIES_BIN.relative_to(ROOT)}: build it or drop --no-build")
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "families.json"
        p = subprocess.run([str(FAMILIES_BIN), "--pages", str(pages), "--reader", reader, "--json", str(out)], capture_output=True, text=True)
        if p.returncode != 0:
            raise Stop(f"reading-order-bench failed: {p.stderr.strip()[:300]}")
        data = json.loads(out.read_text())
    return data


def run_files() -> dict:
    if not CLI.exists():
        raise Stop(f"missing {CLI.relative_to(ROOT)}: build it or drop --no-build")
    rows = {}
    for name in ACCURACY:
        pdf = DOCS[name][0]
        truth = GEN / f"{name}.txt"
        for need in (pdf, truth):
            if not need.exists():
                raise Stop(f"missing {need.relative_to(ROOT)} (see the usage text for how to generate it)")
        got = tokens("\f".join(prasasti_text(pdf)))
        want = tokens(truth.read_text(encoding="utf-8"))
        rows[name] = {"order": round(order_score(got, want), 6), "content": round(content_f1(got, want), 6)}
    return rows


def run_informational() -> dict:
    """Mean per-page token similarity to pdftotext. Not a score."""
    if not shutil.which("pdftotext") or not CLI.exists():
        return {}
    version = subprocess.run(["pdftotext", "-v"], capture_output=True, text=True)
    out = {"pdftotext": (version.stderr or version.stdout).splitlines()[0].strip() if (version.stderr or version.stdout) else "", "files": {}}
    for name, pdf in INFORMATIONAL.items():
        if not pdf.exists():
            continue
        ref = subprocess.run(["pdftotext", "-enc", "UTF-8", str(pdf), "-"], capture_output=True, text=True).stdout.split("\f")
        got = prasasti_text(pdf)
        sims = []
        for i, r in enumerate(ref):
            want = r.split()
            if not want:
                continue
            sims.append(Levenshtein.normalized_similarity(got[i].split() if i < len(got) else [], want))
        if sims:
            out["files"][name] = {"pages": len(sims), "similarity": round(sum(sims) / len(sims), 4)}
    return out


def tree_hash(paths: list[Path]) -> str:
    """SHA-256 (16 hex digits) of the files under `paths`: relative path and
    bytes, carriage returns left out, hidden files skipped. The same on every
    platform for the same checkout."""
    import hashlib

    h = hashlib.sha256()
    files = []
    for top in paths:
        if top.is_file():
            files.append(top)
            continue
        for dirpath, dirnames, filenames in os.walk(top):
            dirnames[:] = [d for d in dirnames if not d.startswith(".")]
            files += [Path(dirpath) / f for f in filenames if not f.startswith(".")]
    # relative to the checkout (BENCH's parent, not ROOT, which tests point elsewhere)
    checkout = BENCH.parent
    for f in sorted(files, key=lambda f: f.relative_to(checkout).as_posix()):
        h.update(f.relative_to(checkout).as_posix().encode() + b"\0")
        h.update(f.read_bytes().replace(b"\r", b"") + b"\0")
    return h.hexdigest()[:16]


def library_hash() -> str:
    return tree_hash([BENCH.parent / p for p in LIBRARY])


def tagged_scorer_hash() -> str:
    return tree_hash([BLOCK_SCORE, ROWS_SRC])


def reversed_texts(pages: list[dict]) -> list[str]:
    """The truth's own blocks, last first, per page: a reader with no prasasti in it."""
    return ["\n".join(reversed(p["blocks"])) for p in pages]


def printed_rows(pdf: Path, *flags: str) -> list[str]:
    """The printed rows of each page (target/release/printed-rows), or with
    --pieces its printed pieces and which are artifacts."""
    if not ROWS_BIN.exists():
        raise Stop(f"missing {ROWS_BIN.relative_to(ROOT)}: build reading-order-bench or drop --no-build")
    p = subprocess.run([str(ROWS_BIN), *flags, str(pdf)], capture_output=True)
    if p.returncode != 0:
        raise Stop(f"printed-rows {pdf} failed: {p.stderr.decode(errors='replace').strip()[:300]}")
    return p.stdout.decode("utf-8", errors="replace").split("\f")


def shaped(pdf: Path, t: dict | None) -> tuple[dict, list[int]]:
    """The numbers of one file in every section of TAGGED_SECTIONS: line
    shape and torn rows, and with a truth `t` the block scores. Without a
    truth the tag reading torn rows are judged against is `--order tags`.
    Also the pages where auto is worse than geometry (block_score.worse_page)."""
    printed = printed_rows(pdf)
    pieces = printed_rows(pdf, "--pieces")
    tags = prasasti_text(pdf, order="tags") if t is None else None
    rows, per = {}, {}
    for section, order in TAGGED_SECTIONS.items():
        texts = prasasti_text(pdf, order=order)
        row = file_score(t["pages"], texts, t["artifacts"]) if t else {}
        row.update(line_shape(texts))
        per[section] = []
        for i, text in enumerate(texts):
            blocks = t["pages"][i]["blocks"] if t and i < len(t["pages"]) else None
            table_rows = t["pages"][i].get("rows") if t and i < len(t["pages"]) else None
            artifact = t["artifacts"][i] if t and i < len(t["artifacts"]) else ""
            reference = tags[i] if tags is not None and i < len(tags) else None
            per[section].append(page_measures(text, printed[i] if i < len(printed) else "", blocks, artifact, reference, table_rows))
            if blocks is not None:
                errors = per[section][-1][0] + torn_cells(blocks, text, artifact, table_rows)
                if errors:
                    row.setdefault("page_errors", {})[str(i + 1)] = errors
        row["torn_rows"] = sum(m[3] for m in per[section])
        row["furniture_out"] = sum(furniture_out(pieces[i] if i < len(pieces) else "", text) for i, text in enumerate(texts))
        rows[section] = row
    return rows, worse_pages(per["tagged-geometry"], per["tagged-auto"])


def run_tagged() -> tuple[dict, dict, dict]:
    """Rows of every section in TAGGED_SECTIONS, the informational rows of
    tag order on every page, and each file's pages where auto is worse than
    geometry."""
    if not CLI.exists():
        raise Stop(f"missing {CLI.relative_to(ROOT)}: build it or drop --no-build")
    out: dict = {section: {} for section in TAGGED_SECTIONS}
    tag_order, worse = {}, {}
    for name, (want, inside) in TAGGED.items():
        pdf = DL / name
        if not pdf.exists():
            raise Stop(f"missing {pdf.relative_to(ROOT)} (uv run --project bench bench/fetch.py --set reading-order)")
        try:
            t = truth(pdf, inside)
        except NotTagged as e:
            raise Stop(str(e)) from e
        got = digest(t["pages"])
        if got != want:
            raise Stop(f"truth changed for {name} ({inside}): digest {got}, pinned {want}")
        back = file_score(t["pages"], reversed_texts(t["pages"]), t["artifacts"])
        numbers, worse[name] = shaped(pdf, t)
        for section, row in numbers.items():
            row["reversed_bad_pages"] = back["bad_pages"]
            row["reversed_order_breaks"] = back["order_breaks"]
            row["truth"] = got[:TRUTH_DIGITS]
            out[section][name] = row
        tag_order[name] = file_score(t["pages"], prasasti_text(pdf, order="tags"), t["artifacts"])
    for name in SHAPE_ONLY:
        pdf = DL / name
        if not pdf.exists():
            raise Stop(f"missing {pdf.relative_to(ROOT)} (uv run --project bench bench/fetch.py --set reading-order)")
        numbers, worse[name] = shaped(pdf, None)
        for section, row in numbers.items():
            out[section][name] = row
    return out, tag_order, worse


def pdftotext_pages(pdf: Path, *flags: str) -> list[str]:
    p = subprocess.run(["pdftotext", *flags, "-enc", "UTF-8", str(pdf), "-"], capture_output=True, text=True)
    if p.returncode != 0:
        raise Stop(f"pdftotext failed on {pdf}: {p.stderr.strip()[:300]}")
    return p.stdout.split("\f")


def admit(pdf: Path, inside: str = "tags") -> int:
    if not shutil.which("pdftotext"):
        print("error: --admit needs pdftotext on PATH", file=sys.stderr)
        return 2
    try:
        t = read(pdf, inside)
    except NotTagged as e:
        print(f"refused: {e}", file=sys.stderr)
        return 1
    s = t["stats"]
    print(f"{pdf.name}: {s['pages']} pages, tagged {s['tagged_chars']}, untagged {s['untagged_chars']}, orphan {s['orphan_chars']}, artifact {s['artifact_chars']}")
    print(f"truth: {inside}, digest {digest(t['pages'])}")
    readers = {"prasasti": lambda: prasasti_text(pdf), "pdftotext": lambda: pdftotext_pages(pdf), "pdftotext -raw": lambda: pdftotext_pages(pdf, "-raw")}
    raw = None
    for name, get in readers.items():
        r = file_score(t["pages"], get(), t["artifacts"])
        per100 = 100 * (r["broken"] + r["order_breaks"] + r["repeated"]) / r["blocks"] if r["blocks"] else 0.0
        print(f"{name:15} pages {r['pages']:4} bad {r['bad_pages']:4} blocks {r['blocks']:6} broken {r['broken']:5} order breaks {r['order_breaks']:5} repeated {r['repeated']:5} errors per 100 blocks {per100:.2f}")
        if name == "pdftotext -raw":
            raw = per100
    unreached = s["untagged_chars"] + s["orphan_chars"]
    ok = raw is not None and raw <= ADMIT_MAX and unreached <= 0.01 * s["tagged_chars"]
    print(("admitted" if ok else "not admitted") + f" on the {inside} truth: content order has {raw:.2f} errors per 100 blocks (limit {ADMIT_MAX:.2f})")
    return 0 if ok else 1


def families_table(fam: dict) -> list[str]:
    lines = ["| Family | Pages | Bad pages | Bad % | Breaks | Missing |", "|---|---:|---:|---:|---:|---:|"]
    for fid, f in fam["families"].items():
        pct = 100 * f["bad_pages"] / f["pages"] if f["pages"] else 0.0
        lines.append(f"| {fid} | {f['pages']} | {f['bad_pages']} | {pct:.1f}% | {f['breaks']} | {f['missing']} |")
    return lines


def files_table(files: dict) -> list[str]:
    lines = ["| File | Order | Content |", "|---|---:|---:|"]
    for name, r in files.items():
        lines.append(f"| {name} | {r['order']:.4f} | {r['content']:.4f} |")
    return lines


def tagged_table(rows: dict) -> list[str]:
    head = "| File | Pages | Bad pages | Blocks | Broken | Order breaks | Repeated | Lines of 1-2 chars | Detached marks | Torn rows |"
    lines = [head, "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for name, r in rows.items():
        cells = [r.get(m, "") for m in ("pages", "bad_pages", "blocks", "broken", "order_breaks", "repeated", *LINE_SHAPE, "torn_rows")]
        lines.append(f"| {name} | " + " | ".join(str(c) for c in cells) + " |")
    return lines


def gap_table(geometry: dict, auto: dict, worse: dict | None = None) -> list[str]:
    """Auto minus geometry per file, for the numbers that need no truth: a
    positive number is where auto shreds or tears more than geometry does.
    With `worse`, the pages where auto is worse than geometry (not a score)."""
    worse = worse or {}
    lines = ["| File | Lines of 1-2 chars | Detached marks | Torn rows | Pages worse than geometry |", "|---|---:|---:|---:|---:|"]
    for name, a in auto.items():
        g = geometry.get(name, {})
        cells = [f"{a[m] - g[m]:+d}" if m in a and m in g else "" for m in (*LINE_SHAPE, "torn_rows")]
        cells.append(str(len(worse[name])) if name in worse else "")
        lines.append(f"| {name} | " + " | ".join(cells) + " |")
    return lines


def informational_table(info: dict) -> list[str]:
    if not info.get("files"):
        return []
    lines = [f"Not a score: mean per-page token similarity to {info['pdftotext'] or 'pdftotext'}", "", "| File | Pages | Similarity |", "|---|---:|---:|"]
    for name, r in info["files"].items():
        lines.append(f"| {name} | {r['pages']} | {r['similarity']:.4f} |")
    return lines


def report(result: dict) -> str:
    parts = []
    if "families" in result:
        parts += ["### Reading order: generated page families", "", *families_table(result), ""]
    if result.get("files"):
        parts += ["### Reading order: generated files", "", *files_table(result["files"]), ""]
    if result.get("tagged-geometry"):
        parts += ["### Reading order: tagged files (geometric order)", "", *tagged_table(result["tagged-geometry"]), ""]
    if result.get("tagged-auto"):
        parts += ["### Reading order: tagged files (tag order where the tags can be trusted)", "", *tagged_table(result["tagged-auto"]), ""]
        if result.get("tagged-geometry"):
            worse = result.get("informational", {}).get("worse-pages")
            parts += ["### Reading order: tagged files, auto minus geometry", "", *gap_table(result["tagged-geometry"], result["tagged-auto"], worse), ""]
    tag_order = result.get("informational", {}).get("tag-order")
    if tag_order:
        parts += ["### Reading order: tagged files, tag order on every page (not a score)", "", *tagged_table(tag_order), ""]
    info = informational_table(result.get("informational", {}))
    if info:
        parts += ["### Reading order: agreement with pdftotext", "", *info, ""]
    floor = result.get("informational", {}).get("top-to-bottom")
    if floor:
        parts += ["### Reading order: a plain top-to-bottom reader (not a score)", "", *families_table({"families": floor}), ""]
    return "\n".join(parts)


def local_platform() -> str:
    """`<os>-<arch>` the way the families binary names it (std::env::consts)."""
    import platform

    os_name = {"Darwin": "macos", "Linux": "linux", "Windows": "windows"}.get(platform.system(), platform.system().lower())
    arch = {"arm64": "aarch64", "AMD64": "x86_64"}.get(platform.machine(), platform.machine())
    return f"{os_name}-{arch}"


def family_row(name: str, f: dict, result: dict) -> dict:
    """A family's numbers, and what they were measured on when the run has it."""
    row = {m: f[m] for m in ("bad_pages", "breaks", "missing")}
    if "fingerprint" in f:
        row["fingerprint"] = f["fingerprint"]
    floor = result.get("informational", {}).get("top-to-bottom", {}).get(name)
    if floor:
        row["raster_bad_pages"] = floor["bad_pages"]
        row["raster_breaks"] = floor["breaks"]
    return row


def baseline_of(result: dict) -> dict:
    """The numbers of a run that the baseline keeps."""
    b = {
        "schema": 1,
        "pages": result["pages"],
        "platform": result["platform"],
    }
    if "library" in result:
        b["library"] = result["library"]
    if "scorers" in result:
        b["scorers"] = dict(result["scorers"])
    b.update(
        {
            "families": {k: family_row(k, f, result) for k, f in result.get("families", {}).items()},
            "files": {k: {m: f[m] for m in ("order", "content")} for k, f in result.get("files", {}).items()},
        }
    )
    for section in TAGGED_SECTIONS:
        if section in result or section == "tagged-geometry":
            b[section] = {k: {m: f[m] for m in TAGGED_METRICS if m in f} for k, f in result.get(section, {}).items()}
    clusters = {k: {c: [v["pages"], v["bad_pages"]] for c, v in f["clusters"].items()} for k, f in result.get("families", {}).items() if f.get("clusters")}
    if clusters:
        b["clusters"] = clusters
    pages = {f"{section}:{k}": f["page_errors"] for section in TAGGED_SECTIONS for k, f in result.get(section, {}).items() if "page_errors" in f}
    if pages:
        b["page-errors"] = pages
    return b


def rows(b: dict) -> dict[str, dict]:
    """Rows by name: a family id, files:<name>, tagged-geometry:<file>, tagged-auto:<file>."""
    out = dict(b.get("families", {}))
    for section in ("files", *TAGGED_SECTIONS):
        out.update(section_rows(b, section))
    return out


def section_rows(b: dict, section: str) -> dict[str, dict]:
    """The rows of one section, by their names in rows()."""
    prefix = "" if section == "families" else f"{section}:"
    return {f"{prefix}{k}": v for k, v in b.get(section, {}).items()}


def moved(b: dict, c: dict) -> bool:
    """Whether any number of a row other than what it is measured on differs."""
    for m in (b.keys() | c.keys()) - set(LABEL_METRICS):
        old, new = b.get(m), c.get(m)
        if old is None or new is None:
            if old != new:
                return True
        elif abs(new - old) > TOLERANCE:
            return True
    return False


class Diff:
    """What compare() found, one line each.

    worse, better: a number moved. shape: a row or a number missing or extra.
    warn: not enforced here. labels: what a row is measured on changed (needs
    --relabel). lost: a run without what a row is measured on (refused by
    --update, whatever the flags). notes: a scorer changed and no row moved.
    """

    def __init__(self) -> None:
        self.worse: list[str] = []
        self.better: list[str] = []
        self.shape: list[str] = []
        self.warn: list[str] = []
        self.labels: list[str] = []
        self.lost: list[str] = []
        self.notes: list[str] = []

    def failing(self) -> list[str]:
        return self.labels + self.lost + self.worse + self.better + self.shape + self.notes


def compare(base: dict, cur: dict) -> Diff:
    """Every difference between the baseline and `cur`, a baseline_of a run."""
    d = Diff()
    off_platform = base["platform"] != cur["platform"]
    # a changed scorer may add or drop a number of its rows: that is the
    # scorer's relabel below, not a row's shape
    rescored = set()
    for key, sections in SCORERS.items():
        if base.get("scorers", {}).get(key) not in (None, cur.get("scorers", {}).get(key)) and cur.get("scorers", {}).get(key) is not None:
            for section in sections:
                rescored |= section_rows(base, section).keys()
    b_rows, c_rows = rows(base), rows(cur)
    for name in b_rows.keys() - c_rows.keys():
        d.shape.append(f"MISSING {name}: in the baseline, not in this run")
    for name in c_rows.keys() - b_rows.keys():
        d.shape.append(f"EXTRA {name}: in this run, not in the baseline (run --update and commit)")
    for name in sorted(b_rows.keys() & c_rows.keys(), key=list(b_rows).index):
        b, c = b_rows[name], c_rows[name]
        for metric in sorted(b.keys() | c.keys()):
            if metric in LABEL_METRICS:
                old, new = b.get(metric), c.get(metric)
                if new is None and old is not None:
                    d.lost.append(f"LOST {name} {metric}: in the baseline, not in this run; a run that doesn't say what the row is measured on can't update it")
                elif new != old:
                    d.labels.append(f"LABELS {name} {metric} {old} -> {new}: the benchmark changed, not the layout (--update --relabel {name}, and say why)")
                continue
            if metric not in c:
                if name not in rescored:
                    d.shape.append(f"MISSING {name} {metric}: in the baseline, not in this run")
                continue
            if metric not in b:
                if name not in rescored:
                    d.shape.append(f"EXTRA {name} {metric}: in this run, not in the baseline (run --update and commit)")
                continue
            old, new = b[metric], c[metric]
            if metric in EXACT:
                if new != old:
                    d.worse.append(f"WORSE {name} {metric} {old} -> {new} (the scored set changed)")
                continue
            if metric in HIGHER_IS_BETTER:
                diff = new - old
                if abs(diff) <= TOLERANCE:
                    continue
                got_worse = diff < 0
            else:
                if new == old:
                    continue
                got_worse = new > old
            line = f"{name} {metric} {old} -> {new}"
            if name == PLATFORM_ROW and off_platform:
                d.warn.append(f"warning: {line} (baseline is {base['platform']}, this run is {cur['platform']}; not enforced here)")
            elif got_worse:
                d.worse.append(f"WORSE {line}")
            else:
                d.better.append(f"BETTER {line}: run --update and commit")
    # a changed scorer: every row of its section whose numbers moved is a relabel
    for key, sections in SCORERS.items():
        old, new = base.get("scorers", {}).get(key), cur.get("scorers", {}).get(key)
        if old == new:
            continue
        if new is None:
            d.lost.append(f"LOST scorer {key}: in the baseline, not in this run")
            continue
        hit = []
        for section in sections:
            b_sec, c_sec = section_rows(base, section), section_rows(cur, section)
            hit += [n for n in b_sec if n in c_sec and moved(b_sec[n], c_sec[n])]
        if off_platform:
            hit = [n for n in hit if n != PLATFORM_ROW]
        for name in hit:
            d.labels.append(f"LABELS {name} scorer {old} -> {new}: the {key} scorer changed and this row moved (--update --relabel {name}, and say why)")
        if not hit:
            d.notes.append(f"SCORER {key} {old} -> {new}: no row moved (run --update and commit)")
    return d


def cluster_report(base: dict, cur: dict) -> list[str]:
    """WORSE-CLUSTER lines: a cluster of a family whose bad pages rose by more
    than CLUSTER_RISE of its pages, in a family measured on the same pages
    (same fingerprint). A family's total can hide one look-alike layout newly
    broken behind another fixed. Reported by --check, --update and
    --diff-baseline, never enforced: a step that trades clusters says why in
    its PR."""
    lines = []
    b_cl, c_cl = base.get("clusters", {}), cur.get("clusters", {})
    off_platform = base.get("platform") != cur.get("platform")
    for fam in b_cl.keys() & c_cl.keys():
        if off_platform and fam == PLATFORM_ROW:
            continue
        b_fp = base.get("families", {}).get(fam, {}).get("fingerprint")
        if b_fp is None or b_fp != cur.get("families", {}).get(fam, {}).get("fingerprint"):
            continue
        for name in sorted(b_cl[fam].keys() & c_cl[fam].keys()):
            (_, old), (pages, new) = b_cl[fam][name], c_cl[fam][name]
            if new - old > CLUSTER_RISE * pages:
                lines.append(f"WORSE-CLUSTER {fam} [{name}] bad_pages {old} -> {new} (of {pages} pages; a report, not enforced)")
    return sorted(lines)


def page_report(base: dict, cur: dict) -> list[str]:
    """WORSE-PAGES lines: the pages of a tagged row whose block errors (broken,
    order breaks, repeated and torn cells) rose, on the same truth and the same
    scorer. A file's total can hide one page newly broken behind another
    fixed (fw9 page 1 behind page 5, review-3-1 finding 4). Reported by
    --check, --update and --diff-baseline, never enforced, like clusters."""
    if base.get("scorers", {}).get("tagged") != cur.get("scorers", {}).get("tagged"):
        return []
    lines = []
    b_pe, c_pe = base.get("page-errors", {}), cur.get("page-errors", {})
    b_rows, c_rows = rows(base), rows(cur)
    for name in sorted(b_rows.keys() & c_rows.keys()):
        if ":" not in name or name.startswith("files:") or b_rows[name].get("truth") is None or b_rows[name].get("truth") != c_rows[name].get("truth"):
            continue
        old, new = b_pe.get(name, {}), c_pe.get(name, {})
        up = [(int(p), old.get(p, 0), n) for p, n in new.items() if n > old.get(p, 0)]
        if up:
            pages = ", ".join(f"{p} ({a} -> {b})" for p, a, b in sorted(up))
            lines.append(f"WORSE-PAGES {name} {len(up)} pages: {pages} (block errors; a report, not enforced)")
    return lines


def in_ci() -> bool:
    return bool(os.environ.get("GITHUB_ACTIONS"))


def sections_of(result: dict) -> set[str]:
    """The sections a run measured (older results files: the ones with numbers)."""
    if "sections" in result:
        return set(result["sections"])
    names = {"families": "families", "files": "files", "tagged-geometry": "tagged", "tagged-auto": "tagged"}
    return {sec for key, sec in names.items() if result.get(key)}


def check(base: dict, result: dict) -> int:
    if in_ci() and base["platform"] != result["platform"]:
        print(f"error: the baseline is from {base['platform']}, this CI run is {result['platform']}; take the baseline from CI (--update --from the reading-order artifact)", file=sys.stderr)
        return 1
    if base["pages"] != result["pages"]:
        print(f"error: the baseline has {base['pages']} pages per family, this run {result['pages']}", file=sys.stderr)
        return 2
    cur = baseline_of(result)
    d = compare(base, cur)
    panics = {k: f["panics"] for k, f in result.get("families", {}).items() if f.get("panics", 0) > 0}
    clusters = cluster_report(base, cur) + page_report(base, cur)
    for line in d.warn + clusters + d.failing():
        print(line)
    step_summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if clusters and step_summary:
        with open(step_summary, "a") as f:
            f.write("### Reading order: clusters and pages that got worse (not enforced)\n\n" + "\n".join(f"- `{line}`" for line in clusters) + "\n\n")
    for k, n in panics.items():
        print(f"PANIC {k}: layout panicked on {n} pages")
    if d.failing() or panics:
        print(f"check failed against {BASELINE.relative_to(ROOT)}")
        return 1
    print(f"check passed: every number matches {BASELINE.relative_to(ROOT)}")
    return 0


def dump_baseline(b: dict) -> str:
    """One row per line, so a diff of the baseline shows which rows moved."""
    head = f'{{"schema": {b["schema"]}, "pages": {b["pages"]}, "platform": {json.dumps(b["platform"])}'
    for key in ("library", "scorers"):
        if key in b:
            head += f", {json.dumps(key)}: {json.dumps(b[key])}"
    parts = [head]
    for section in ("families", "files", *TAGGED_SECTIONS, "clusters", "page-errors"):
        if section not in b:
            continue
        body = ",\n".join(f"  {json.dumps(k)}: {json.dumps(v)}" for k, v in b[section].items())
        parts.append(f' {json.dumps(section)}: {{\n{body}\n }}' if body else f" {json.dumps(section)}: {{}}")
    return ",\n".join(parts) + "}\n"


def row_of(line: str) -> str:
    """The row a WORSE, BETTER, LABELS, LOST, MISSING or EXTRA line is about."""
    return line.split()[1].rstrip(":")


def update(base: dict | None, result: dict, accept: set[str], relabel: set[str] | None = None, library_changed: bool = False) -> int:
    relabel = relabel or set()
    cur = baseline_of(result)
    panics = {k: f["panics"] for k, f in result.get("families", {}).items() if f.get("panics", 0) > 0}
    if panics:
        print(f"refusing to update: layout panicked ({panics})", file=sys.stderr)
        return 1
    missing_sections = set(SECTIONS) - sections_of(result)
    if missing_sections:
        print(f"refusing to update: the run has no {','.join(sorted(missing_sections))} section; run all of them", file=sys.stderr)
        return 1
    said = {"library": cur.get("library"), **{f"scorers.{k}": cur.get("scorers", {}).get(k) for k in SCORERS}}
    unknown = [k for k, v in said.items() if v is None]
    if unknown:
        print(f"refusing to update: the run doesn't say {', '.join(unknown)} (a results file from an older reading_order.py; run it again)", file=sys.stderr)
        return 1
    if base is not None:
        if base["pages"] != cur["pages"]:
            print(f"error: the baseline has {base['pages']} pages per family, this run {cur['pages']}", file=sys.stderr)
            return 2
        # strict here: compared as if on one platform, so a worse row still needs --accept-worse
        d = compare({**base, "platform": cur["platform"]}, cur)
        for line in cluster_report(base, cur) + page_report(base, cur) + d.failing():
            print(line)
        if d.lost:
            print("refusing to update: the run lost what the rows above are measured on; no flag takes that", file=sys.stderr)
            return 1
        relabeled = {row_of(x) for x in d.labels}
        unused = relabel - relabeled
        if unused:
            print(f"refusing to update: --relabel {','.join(sorted(unused))}, but nothing those rows are measured on changed", file=sys.stderr)
            return 1
        new_library = "library" in base and base["library"] != cur["library"]
        if library_changed and not (relabel and new_library):
            print("refusing to update: --library-changed goes with --relabel, for a library change that moves what the relabeled rows are measured on; the library here is the baseline's or nothing is relabeled", file=sys.stderr)
            return 1
        if relabel:
            if "library" not in base:
                print("warning: the baseline names no library yet; this update writes it, and the next --relabel is measured against it")
            elif new_library and not library_changed:
                print(f"refusing to update: --relabel needs the library the baseline was measured on ({base['library']}), this run is {cur['library']}; update the layout change first (no --relabel), then relabel on top of it, or, when the library change itself moves what the rows are measured on (a new input written into every page) and no count of theirs moved, add --library-changed", file=sys.stderr)
                return 1
            elif new_library:
                b_rows, c_rows = rows(base), rows(cur)
                counted = sorted(n for n in relabel if moved(b_rows[n], c_rows[n]))
                if counted:
                    print(f"refusing to update: --library-changed takes a relabel only when no count of the relabeled rows moved, and {','.join(counted)} did; split the change (see the usage text)", file=sys.stderr)
                    return 1
                print(f"LIBRARY {base['library']} -> {cur['library']}: relabeled with the library, no count of those rows moved")
        # a relabeled row is measured on something else, and it still may not get worse unnamed
        refused = [w for w in d.worse if row_of(w) not in accept]
        refused += [m for m in d.shape if m.startswith("MISSING") and row_of(m) not in accept]
        if refused:
            print("refusing to update: the rows above got worse or are gone; name them in --accept-worse and say why in the PR", file=sys.stderr)
            return 1
        refused = [x for x in d.labels if row_of(x) not in relabel]
        if refused:
            print("refusing to update: the benchmark changed under the rows above; name them in --relabel and say why in the PR", file=sys.stderr)
            return 1
        for name in sorted(relabel):
            print(f"RELABELED {name}: its numbers are now measured on a changed benchmark")
        if cur["platform"] != base["platform"]:
            b_row, c_row = rows(base).get(PLATFORM_ROW, {}), rows(cur).get(PLATFORM_ROW, {})
            # the counts come from the layout and may differ; what the row is measured on doesn't
            if any(b_row[m] != c_row.get(m) for m in b_row if m not in LABEL_METRICS):
                print(f"refusing to update: {PLATFORM_ROW} differs and this run is {cur['platform']}, the baseline {base['platform']}; take that row from a {base['platform']} run (--from its results file)", file=sys.stderr)
                return 1
            # every other row is the same on both platforms: keep the baseline's
            cur["platform"] = base["platform"]
    BASELINE.write_text(dump_baseline(cur))
    print(f"wrote {BASELINE.relative_to(ROOT)} ({cur['platform']}, {cur['pages']} pages per family)")
    return 0


def baseline_in_git() -> bool:
    """Whether git has the baseline at HEAD: --init then refuses, so the file is
    only ever rewritten by --update and its flags."""
    checkout = BENCH.parent
    try:
        rel = BASELINE.resolve().relative_to(checkout.resolve()).as_posix()
    except ValueError:
        return False
    p = subprocess.run(["git", "-C", str(checkout), "cat-file", "-e", f"HEAD:{rel}"], capture_output=True)
    return p.returncode == 0


def init(result: dict) -> int:
    if baseline_in_git():
        print(f"refusing to init: git has {BASELINE.relative_to(ROOT)} at HEAD; restore it and --update (worse rows need --accept-worse, changed ones --relabel)", file=sys.stderr)
        return 1
    return update(None, result, set())


def baseline_diff(old: dict, new: dict) -> list[str]:
    """Every row of baseline `new` that differs from baseline `old`: worse
    (accepted with --accept-worse), relabeled (LABELS), gone (MISSING), new
    (EXTRA) or better, and a changed library or scorer. However `new` was
    written (--update and its flags, --init, a hand edit), this is the list."""
    lines = []
    if old.get("library") != new.get("library"):
        lines.append(f"LIBRARY {old.get('library')} -> {new.get('library')}")
    for key in sorted(old.get("scorers", {}).keys() | new.get("scorers", {}).keys()):
        a, b = old.get("scorers", {}).get(key), new.get("scorers", {}).get(key)
        if a != b:
            lines.append(f"SCORER {key} {a} -> {b}")
    if old.get("platform") != new.get("platform"):
        lines.append(f"PLATFORM {old.get('platform')} -> {new.get('platform')}")
    if old.get("pages") != new.get("pages"):
        lines.append(f"PAGES {old.get('pages')} -> {new.get('pages')}")
        return lines
    d = compare({**old, "platform": new["platform"]}, new)
    # the advice after ": " is for a run, not for a committed baseline
    for line in d.worse + d.labels + d.lost + d.shape + d.better:
        lines.append(line.split(": ")[0])
    lines += [line.split(" (")[0] for line in cluster_report({**old, "platform": new["platform"]}, new)]
    return lines + [line.split(" (block errors")[0] for line in page_report(old, new)]


def diff_against(ref: str) -> int:
    """Print baseline_diff of the baseline at git `ref` and the one here, and
    add it to the CI step summary. A report for review: it never fails."""
    rel = BASELINE.relative_to(BENCH.parent).as_posix()
    p = subprocess.run(["git", "-C", str(BENCH.parent), "show", f"{ref}:{rel}"], capture_output=True, text=True)
    if p.returncode != 0:
        lines = [f"no baseline at {ref}: every row is new"]
    else:
        lines = baseline_diff(json.loads(p.stdout), json.loads(BASELINE.read_text())) or ["no row changed"]
    title = f"Reading-order baseline against {ref}"
    print(title)
    for line in lines:
        print(f"  {line}")
    step_summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if step_summary:
        with open(step_summary, "a") as f:
            f.write(f"### {title}\n\nWORSE: accepted worse. LABELS: relabeled. MISSING: gone. EXTRA: new.\n\n")
            f.write("\n".join(f"- `{line}`" for line in lines) + "\n\n")
    return 0


def run(args, only: list[str]) -> dict:
    if not args.no_build:
        need = (["reading-order-bench"] if {"families", "tagged"} & set(only) else []) + (["prasasti-cli"] if {"files", "tagged"} & set(only) else [])
        if need:
            build(need)
    result: dict = {"schema": 1, "pages": args.pages, "platform": local_platform(), "sections": only, "library": library_hash(), "scorers": {"tagged": tagged_scorer_hash()}}
    if "families" in only:
        fam = run_families(args.pages)
        result["platform"] = fam["platform"]
        result["scorers"]["families"] = fam["scorer"]
        result["families"] = fam["families"]
    if "files" in only:
        result["files"] = run_files()
    tag_order, worse = {}, {}
    if "tagged" in only:
        tagged, tag_order, worse = run_tagged()
        result.update(tagged)
    else:
        result["tagged-geometry"] = {}
    info = run_informational() if {"files", "tagged"} & set(only) else {}
    if tag_order:
        info["tag-order"] = tag_order
    if worse:
        info["worse-pages"] = worse
    if "families" in only:
        floor = run_families(args.pages, reader="raster")["families"]
        info["top-to-bottom"] = {k: {m: f[m] for m in ("pages", "bad_pages", "breaks", "missing")} for k, f in floor.items()}
    result["informational"] = info
    return result


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--pages", type=int, default=20000, help="pages per family (default 20000)")
    ap.add_argument("--only", default=",".join(SECTIONS), help="comma-separated sections: " + ",".join(SECTIONS))
    ap.add_argument("--json", default=str(DEFAULT_JSON), help="results file (default bench/results/reading-order.json)")
    ap.add_argument("--no-build", action="store_true", help="use the binaries in target/release as they are")
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="compare with the committed baseline")
    mode.add_argument("--update", action="store_true", help="rewrite the baseline from this run")
    mode.add_argument("--init", action="store_true", help="write the baseline from nothing")
    mode.add_argument("--diff-baseline", metavar="REF", help="list every baseline row that differs from the baseline at git REF, then exit")
    mode.add_argument("--admit", metavar="PDF", help="score one tagged file with prasasti and pdftotext, then exit")
    ap.add_argument("--inside", default="tags", choices=INSIDE, help="with --admit: the truth to score against (default tags)")
    ap.add_argument("--accept-worse", default="", metavar="ROWS", help="with --update: rows allowed to get worse")
    ap.add_argument("--relabel", default="", metavar="ROWS", help="with --update: rows whose pages, labels, probe numbers or scorer changed")
    ap.add_argument("--library-changed", action="store_true", help="with --update --relabel: the library change itself moved what the relabeled rows are measured on, and none of their counts moved")
    ap.add_argument("--from", dest="source", metavar="JSON", help="with --update or --init: take the numbers from a results file")
    args = ap.parse_args()
    if args.admit:
        if not args.no_build:
            build(["prasasti-cli"])
        try:
            return admit(Path(args.admit), args.inside)
        except Stop as e:
            print(f"error: {e}", file=sys.stderr)
            return 2
    if args.diff_baseline:
        return diff_against(args.diff_baseline)
    if args.library_changed and not args.update:
        print("error: --library-changed needs --update", file=sys.stderr)
        return 2
    if args.inside != "tags" and not args.admit:
        print("error: --inside needs --admit", file=sys.stderr)
        return 2
    if args.source and not (args.update or args.init):
        print("error: --from needs --update or --init", file=sys.stderr)
        return 2
    only = [s for s in args.only.split(",") if s]
    unknown = [s for s in only if s not in SECTIONS]
    if unknown:
        print(f"unknown section {','.join(unknown)}; known: {','.join(SECTIONS)}", file=sys.stderr)
        return 2
    base = json.loads(BASELINE.read_text()) if BASELINE.exists() else None
    if (args.check or args.update) and base is None:
        print(f"error: no baseline at {BASELINE.relative_to(ROOT)} (run --init)", file=sys.stderr)
        return 2
    if args.init and base is not None:
        print(f"error: {BASELINE.relative_to(ROOT)} exists; --update it (worse rows need --accept-worse)", file=sys.stderr)
        return 2

    if args.source:
        result = json.loads(Path(args.source).read_text())
    else:
        try:
            result = run(args, only)
        except Stop as e:
            print(f"error: {e}", file=sys.stderr)
            return 2
        md = report(result)
        print(md)
        out = Path(args.json)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(result, indent=1) + "\n")
        print(f"wrote {out}")
        step_summary = os.environ.get("GITHUB_STEP_SUMMARY")
        if step_summary:
            with open(step_summary, "a") as f:
                f.write(md + "\n")

    if args.check:
        return check(base, result)
    if args.update:
        return update(base, result, {r for r in args.accept_worse.split(",") if r}, {r for r in args.relabel.split(",") if r}, args.library_changed)
    if args.init:
        return init(result)
    return 0


if __name__ == "__main__":
    sys.exit(main())
