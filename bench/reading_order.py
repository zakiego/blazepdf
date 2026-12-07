# /// script
# requires-python = ">=3.10"
# dependencies = ["rapidfuzz==3.14.7", "pdfminer.six==20260107"]
# ///
"""Reading-order numbers for prasasti in one command.

Usage:
  uv run bench/reading_order.py [--pages N] [--only families,files,tagged] [--json PATH] [--no-build]
  uv run bench/reading_order.py --admit <pdf>

Sections:
  families  generated pages per layout family (bench/reading-order), errors per family
  files     the six generated PDFs with a known text, order and content scores
  tagged    real tagged PDFs, scored by blocks against the order of their tags

--admit scores one tagged file with prasasti, pdftotext and pdftotext -raw
(content order). A file is admitted when content order has at most 1 error per
100 blocks: two independent records of the author's order agree. Run by hand.

Not a score: when pdftotext is on PATH, the mean per-page token similarity to
its output on three real files is printed and written under "informational".
It never enters the baseline (its default mode is wrong on the same layouts).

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
import unicodedata
from collections import Counter
from pathlib import Path

from rapidfuzz.distance import Levenshtein

sys.path.insert(0, str(Path(__file__).resolve().parent))
from compare import ACCURACY, DOCS, content_f1, order_score, tokens  # noqa: E402
from tagged_truth import NotTagged, digest, read, truth  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BENCH = ROOT / "bench"
GEN = BENCH / "corpus" / "generated"
DL = BENCH / "corpus" / "download"
CLI = ROOT / "target" / "release" / "prasasti"
FAMILIES_BIN = ROOT / "target" / "release" / "reading-order-bench"
DEFAULT_JSON = BENCH / "results" / "reading-order.json"
SECTIONS = ("families", "files", "tagged")
# Tagged files and the SHA-256 of their truth (tagged_truth.digest). A different
# digest stops the run: a new pdfminer must not move the score quietly.
# --admit, content order (pdftotext -raw), errors per 100 blocks on b208cb7:
TAGGED = {
    # 0.08 (5 of 6,093 blocks)
    "p17.pdf": "2b229476e26a746e2377965f819b32e7256a68d07128763a0f1509939e4d647f",
    # 0.00
    "fw9--2024.pdf": "2266f435955fbb5702041035e273f0ed3d0bc38632b588afc39a28027466a433",
    # 0.00
    "f1040--2024.pdf": "436faa7fd6455827436f2e9afbb7829d1518a650382e53ba779bf4b81553377a",
    # 0.55 (2 of 364 blocks)
    "NIST.CSWP.29.pdf": "355598d6c6db6a8b27df1f88a6078ea881cd5e6a5301ddd0843daaee35a7001f",
}
MIN_LETTERS = 12
ADMIT_MAX = 1.0
# Files compared with pdftotext, not scored.
INFORMATIONAL = {"1706.03762v7": DL / "1706.03762v7", "1512.03385v1": DL / "1512.03385v1", "p17.pdf": DL / "p17.pdf"}


class Stop(Exception):
    """A missing input: the run cannot give a full set of numbers."""


def prasasti_text(pdf: Path, order: str = "geometry") -> list[str]:
    """Pages of prasasti's text for one file, split on form feed.

    `order` names the reading-order path. Today there is only the geometric
    one and the argument is ignored.
    """
    del order
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "out.txt"
        p = subprocess.run([str(CLI), "text", str(pdf), "-o", str(out)], capture_output=True, text=True)
        if p.returncode != 0:
            raise Stop(f"prasasti text {pdf} failed: {p.stderr.strip()[:300]}")
        return out.read_text(encoding="utf-8", errors="replace").split("\f")


def build(need: list[str]) -> None:
    cmd = ["cargo", "build", "--release"]
    for pkg in need:
        cmd += ["-p", pkg]
    print("$ " + " ".join(cmd), flush=True)
    subprocess.run(cmd, cwd=ROOT, check=True)


def run_families(pages: int) -> dict:
    if not FAMILIES_BIN.exists():
        raise Stop(f"missing {FAMILIES_BIN.relative_to(ROOT)}: build it or drop --no-build")
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "families.json"
        p = subprocess.run([str(FAMILIES_BIN), "--pages", str(pages), "--json", str(out)], capture_output=True, text=True)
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


def squash(text: str) -> str:
    """Letters and digits only, NFKC, lower case: hides spacing, hyphens and ligatures."""
    text = unicodedata.normalize("NFKC", text)
    return "".join(c for c in text if c.isalnum()).lower()


def page_score(blocks: list[str], out_text: str) -> tuple[int, int, int]:
    """(scored blocks, broken, order breaks) for one page.

    A block is scored when it has 12 letters or more, no other block on the
    page has the same text, and its text is not twice in the output. Broken:
    its letters are not one run in the output. Order break: among the blocks
    found, the next one in the output is not the next one in the truth.
    """
    out = squash(out_text)
    sq = [squash(b) for b in blocks]
    count = Counter(sq)
    scored: list[tuple[int, int | None]] = []
    for i, s in enumerate(sq):
        if len(s) < MIN_LETTERS or count[s] > 1:
            continue
        pos = out.find(s)
        if pos >= 0 and out.find(s, pos + 1) >= 0:
            continue
        scored.append((i, pos if pos >= 0 else None))
    broken = sum(1 for _, p in scored if p is None)
    found = sorted((p, i) for i, p in scored if p is not None)
    nxt = {found[k][1]: found[k + 1][1] for k in range(len(found) - 1)}
    placed = [i for i, p in scored if p is not None]
    breaks = sum(1 for a, b in zip(placed, placed[1:]) if nxt.get(a) != b)
    return len(scored), broken, breaks


def file_score(pages: list[dict], texts: list[str]) -> dict:
    tot = {"pages": 0, "bad_pages": 0, "blocks": 0, "broken": 0, "order_breaks": 0}
    for i, t in enumerate(pages):
        n, broken, breaks = page_score(t["blocks"], texts[i] if i < len(texts) else "")
        if n == 0:
            continue
        tot["pages"] += 1
        tot["bad_pages"] += broken + breaks > 0
        tot["blocks"] += n
        tot["broken"] += broken
        tot["order_breaks"] += breaks
    return tot


def run_tagged() -> dict:
    if not CLI.exists():
        raise Stop(f"missing {CLI.relative_to(ROOT)}: build it or drop --no-build")
    rows = {}
    for name, want in TAGGED.items():
        pdf = DL / name
        if not pdf.exists():
            raise Stop(f"missing {pdf.relative_to(ROOT)} (uv run --project bench bench/fetch.py --set reading-order)")
        try:
            t = truth(pdf)
        except NotTagged as e:
            raise Stop(str(e)) from e
        got = digest(t["pages"])
        if got != want:
            raise Stop(f"truth changed for {name}: digest {got}, pinned {want}")
        rows[name] = file_score(t["pages"], prasasti_text(pdf, order="geometry"))
    return rows


def pdftotext_pages(pdf: Path, *flags: str) -> list[str]:
    p = subprocess.run(["pdftotext", *flags, "-enc", "UTF-8", str(pdf), "-"], capture_output=True, text=True)
    if p.returncode != 0:
        raise Stop(f"pdftotext failed on {pdf}: {p.stderr.strip()[:300]}")
    return p.stdout.split("\f")


def admit(pdf: Path) -> int:
    if not shutil.which("pdftotext"):
        print("error: --admit needs pdftotext on PATH", file=sys.stderr)
        return 2
    try:
        t = read(pdf)
    except NotTagged as e:
        print(f"refused: {e}", file=sys.stderr)
        return 1
    s = t["stats"]
    print(f"{pdf.name}: {s['pages']} pages, tagged {s['tagged_chars']}, untagged {s['untagged_chars']}, orphan {s['orphan_chars']}, artifact {s['artifact_chars']}")
    print(f"truth digest {digest(t['pages'])}")
    readers = {"prasasti": lambda: prasasti_text(pdf), "pdftotext": lambda: pdftotext_pages(pdf), "pdftotext -raw": lambda: pdftotext_pages(pdf, "-raw")}
    raw = None
    for name, get in readers.items():
        r = file_score(t["pages"], get())
        per100 = 100 * (r["broken"] + r["order_breaks"]) / r["blocks"] if r["blocks"] else 0.0
        print(f"{name:15} pages {r['pages']:4} bad {r['bad_pages']:4} blocks {r['blocks']:6} broken {r['broken']:5} order breaks {r['order_breaks']:5} errors per 100 blocks {per100:.2f}")
        if name == "pdftotext -raw":
            raw = per100
    unreached = s["untagged_chars"] + s["orphan_chars"]
    ok = raw is not None and raw <= ADMIT_MAX and unreached <= 0.01 * s["tagged_chars"]
    print(("admitted" if ok else "not admitted") + f": content order has {raw:.2f} errors per 100 blocks (limit {ADMIT_MAX:.2f})")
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
    lines = ["| File | Pages | Bad pages | Blocks | Broken | Order breaks |", "|---|---:|---:|---:|---:|---:|"]
    for name, r in rows.items():
        lines.append(f"| {name} | {r['pages']} | {r['bad_pages']} | {r['blocks']} | {r['broken']} | {r['order_breaks']} |")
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
    info = informational_table(result.get("informational", {}))
    if info:
        parts += ["### Reading order: agreement with pdftotext", "", *info, ""]
    return "\n".join(parts)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--pages", type=int, default=20000, help="pages per family (default 20000)")
    ap.add_argument("--only", default=",".join(SECTIONS), help="comma-separated sections: " + ",".join(SECTIONS))
    ap.add_argument("--json", default=str(DEFAULT_JSON), help="results file (default bench/results/reading-order.json)")
    ap.add_argument("--no-build", action="store_true", help="use the binaries in target/release as they are")
    ap.add_argument("--admit", metavar="PDF", help="score one tagged file with prasasti and pdftotext, then exit")
    args = ap.parse_args()
    if args.admit:
        if not args.no_build:
            build(["prasasti-cli"])
        try:
            return admit(Path(args.admit))
        except Stop as e:
            print(f"error: {e}", file=sys.stderr)
            return 2
    only = [s for s in args.only.split(",") if s]
    unknown = [s for s in only if s not in SECTIONS]
    if unknown:
        print(f"unknown section {','.join(unknown)}; known: {','.join(SECTIONS)}", file=sys.stderr)
        return 2

    if not args.no_build:
        need = (["reading-order-bench"] if "families" in only else []) + (["prasasti-cli"] if {"files", "tagged"} & set(only) else [])
        if need:
            build(need)

    result: dict = {"schema": 1, "pages": args.pages}
    try:
        if "families" in only:
            fam = run_families(args.pages)
            result["platform"] = fam["platform"]
            result["families"] = fam["families"]
        if "files" in only:
            result["files"] = run_files()
        result["tagged-geometry"] = run_tagged() if "tagged" in only else {}
        result["informational"] = run_informational() if {"files", "tagged"} & set(only) else {}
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
    return 0


if __name__ == "__main__":
    sys.exit(main())
