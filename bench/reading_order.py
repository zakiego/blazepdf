# /// script
# requires-python = ">=3.10"
# dependencies = ["rapidfuzz==3.14.7", "pdfminer.six==20260107"]
# ///
"""Reading-order numbers for prasasti in one command.

Usage:
  uv run bench/reading_order.py [--pages N] [--only families,files] [--json PATH] [--no-build]

Sections:
  families  generated pages per layout family (bench/reading-order), errors per family
  files     the six generated PDFs with a known text, order and content scores

Not a score: when pdftotext is on PATH, the mean per-page token similarity to
its output on three real files is printed and written under "informational".
It never enters the baseline (its default mode is wrong on the same layouts).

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
from compare import ACCURACY, DOCS, content_f1, order_score, tokens  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BENCH = ROOT / "bench"
GEN = BENCH / "corpus" / "generated"
DL = BENCH / "corpus" / "download"
CLI = ROOT / "target" / "release" / "prasasti"
FAMILIES_BIN = ROOT / "target" / "release" / "reading-order-bench"
DEFAULT_JSON = BENCH / "results" / "reading-order.json"
SECTIONS = ("families", "files")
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
    args = ap.parse_args()
    only = [s for s in args.only.split(",") if s]
    unknown = [s for s in only if s not in SECTIONS]
    if unknown:
        print(f"unknown section {','.join(unknown)}; known: {','.join(SECTIONS)}", file=sys.stderr)
        return 2

    if not args.no_build:
        need = (["reading-order-bench"] if "families" in only else []) + (["prasasti-cli"] if "files" in only else [])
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
        result["informational"] = run_informational() if "files" in only else {}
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
