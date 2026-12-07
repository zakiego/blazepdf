# /// script
# requires-python = ">=3.10"
# dependencies = ["rapidfuzz==3.14.7", "pdfminer.six==20260107"]
# ///
"""Reading-order numbers for prasasti in one command.

Usage:
  uv run bench/reading_order.py [--pages N] [--only families,files,tagged] [--json PATH] [--no-build]
  uv run bench/reading_order.py --check
  uv run bench/reading_order.py --update [--accept-worse row,row] [--relabel row,row] [--from results.json]
  uv run bench/reading_order.py --init [--from results.json]
  uv run bench/reading_order.py --admit <pdf>

Sections:
  families  generated pages per layout family (bench/reading-order), errors per family
  files     the six generated PDFs with a known text, order and content scores
  tagged    real tagged PDFs, scored by blocks against the order of their tags

--check compares every number with bench/reading-order-baseline.json and exits
1 when any is worse, or better without the baseline updated (the baseline only
ratchets down, and every improvement shows in a diff). --update rewrites the
baseline from a run of all three sections, refusing a worse number, or a row
the run doesn't have, unless --accept-worse names its row (a family id,
files:<name> or tagged-geometry:<file>). --from takes the numbers from a
results file instead of running, for copying the Linux numbers from the CI
artifact. --init writes the baseline when there is none.

The baseline also keeps what each family row was measured on: a fingerprint
of its generated pages and their truths, and the plain top-to-bottom reader's
bad pages and breaks (they move when the scorer or a label moves, never when
the layout does). A difference there is `LABELS <family>`: the benchmark
changed, not the library. --check fails on it, and --update takes it only when
--relabel names the family, which also lets that row's numbers move either
way. So every change to bench/ that moves a number is named in the command,
the commit and the PR.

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
import unicodedata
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
BASELINE = BENCH / "reading-order-baseline.json"
# The one family whose counts depend on the platform's math library (atan2 and
# sin_cos in the layout; its generator uses bench/reading-order/src/trig.rs,
# the same bits everywhere). In a local run off the baseline's platform a
# count difference there is a warning; in CI, and everywhere else, it fails.
PLATFORM_ROW = "scan-skew"
LOWER_IS_BETTER = {"bad_pages", "breaks", "missing", "broken", "order_breaks", "repeated"}
HIGHER_IS_BETTER = {"order", "content"}
# What a tagged row is measured on. It depends on the truth alone, so it moves
# only when the truth or the scorer changes, and a move counts as worse.
EXACT = {"pages", "blocks"}
# What a family row is measured on: the hash of its pages and truths, and the
# top-to-bottom reader's numbers (generator and scorer, no layout). A move is a
# relabel and needs --relabel <family>.
LABEL_METRICS = ("fingerprint", "raster_bad_pages", "raster_breaks")
TOLERANCE = 1e-9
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

    `order` names the reading-order path. Today `prasasti text` has only the
    geometric one, so any other value is an error. Once the CLI gets a flag to
    choose (step 2: tags), pass it here explicitly for every order, "geometry"
    included: the tagged-geometry rows must measure the geometric path even
    when tags become the default.
    """
    if order != "geometry":
        raise ValueError(f"prasasti_text: order {order!r} is not available yet; only 'geometry' is")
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
        rows[name] = file_score(t["pages"], prasasti_text(pdf, order="geometry"), t["artifacts"])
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
        r = file_score(t["pages"], get(), t["artifacts"])
        per100 = 100 * (r["broken"] + r["order_breaks"] + r["repeated"]) / r["blocks"] if r["blocks"] else 0.0
        print(f"{name:15} pages {r['pages']:4} bad {r['bad_pages']:4} blocks {r['blocks']:6} broken {r['broken']:5} order breaks {r['order_breaks']:5} repeated {r['repeated']:5} errors per 100 blocks {per100:.2f}")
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
    lines = ["| File | Pages | Bad pages | Blocks | Broken | Order breaks | Repeated |", "|---|---:|---:|---:|---:|---:|---:|"]
    for name, r in rows.items():
        lines.append(f"| {name} | {r['pages']} | {r['bad_pages']} | {r['blocks']} | {r['broken']} | {r['order_breaks']} | {r['repeated']} |")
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
    return {
        "schema": 1,
        "pages": result["pages"],
        "platform": result["platform"],
        "families": {k: family_row(k, f, result) for k, f in result.get("families", {}).items()},
        "files": {k: {m: f[m] for m in ("order", "content")} for k, f in result.get("files", {}).items()},
        "tagged-geometry": {k: {m: f[m] for m in ("pages", "blocks", "bad_pages", "broken", "order_breaks", "repeated")} for k, f in result.get("tagged-geometry", {}).items()},
    }


def rows(b: dict) -> dict[str, dict]:
    """Rows by name: a family id, files:<name>, tagged-geometry:<file>."""
    out = dict(b.get("families", {}))
    out.update({f"files:{k}": v for k, v in b.get("files", {}).items()})
    out.update({f"tagged-geometry:{k}": v for k, v in b.get("tagged-geometry", {}).items()})
    return out


def compare(base: dict, cur: dict) -> tuple[list[str], list[str], list[str], list[str], list[str]]:
    """(worse, better, missing or extra rows, warnings, relabels), one line each. `cur` is a baseline_of a run."""
    worse, better, shape, warn, labels = [], [], [], [], []
    off_platform = base["platform"] != cur["platform"]
    b_rows, c_rows = rows(base), rows(cur)
    for name in b_rows.keys() - c_rows.keys():
        shape.append(f"MISSING {name}: in the baseline, not in this run")
    for name in c_rows.keys() - b_rows.keys():
        shape.append(f"EXTRA {name}: in this run, not in the baseline (run --update and commit)")
    for name in sorted(b_rows.keys() & c_rows.keys(), key=list(b_rows).index):
        b, c = b_rows[name], c_rows[name]
        for metric in sorted(b.keys() | c.keys()):
            if metric not in c:
                shape.append(f"MISSING {name} {metric}: in the baseline, not in this run")
                continue
            if metric not in b:
                shape.append(f"EXTRA {name} {metric}: in this run, not in the baseline (run --update and commit)")
                continue
            old, new = b[metric], c[metric]
            if metric in LABEL_METRICS:
                if new == old:
                    continue
                labels.append(f"LABELS {name} {metric} {old} -> {new}: the benchmark changed, not the layout (--update --relabel {name}, and say why)")
                continue
            if metric in EXACT:
                if new != old:
                    worse.append(f"WORSE {name} {metric} {old} -> {new} (the scored set changed)")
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
                warn.append(f"warning: {line} (baseline is {base['platform']}, this run is {cur['platform']}; not enforced here)")
            elif got_worse:
                worse.append(f"WORSE {line}")
            else:
                better.append(f"BETTER {line}: run --update and commit")
    return worse, better, shape, warn, labels


def in_ci() -> bool:
    return bool(os.environ.get("GITHUB_ACTIONS"))


def sections_of(result: dict) -> set[str]:
    """The sections a run measured (older results files: the ones with numbers)."""
    if "sections" in result:
        return set(result["sections"])
    names = {"families": "families", "files": "files", "tagged-geometry": "tagged"}
    return {sec for key, sec in names.items() if result.get(key)}


def check(base: dict, result: dict) -> int:
    if in_ci() and base["platform"] != result["platform"]:
        print(f"error: the baseline is from {base['platform']}, this CI run is {result['platform']}; take the baseline from CI (--update --from the reading-order artifact)", file=sys.stderr)
        return 1
    if base["pages"] != result["pages"]:
        print(f"error: the baseline has {base['pages']} pages per family, this run {result['pages']}", file=sys.stderr)
        return 2
    cur = baseline_of(result)
    worse, better, shape, warn, labels = compare(base, cur)
    panics = {k: f["panics"] for k, f in result.get("families", {}).items() if f.get("panics", 0) > 0}
    for line in warn + labels + worse + better + shape:
        print(line)
    for k, n in panics.items():
        print(f"PANIC {k}: layout panicked on {n} pages")
    if worse or better or shape or labels or panics:
        print(f"check failed against {BASELINE.relative_to(ROOT)}")
        return 1
    print(f"check passed: every number matches {BASELINE.relative_to(ROOT)}")
    return 0


def dump_baseline(b: dict) -> str:
    """One row per line, so a diff of the baseline shows which rows moved."""
    head = f'{{"schema": {b["schema"]}, "pages": {b["pages"]}, "platform": {json.dumps(b["platform"])}'
    parts = [head]
    for section in ("families", "files", "tagged-geometry"):
        body = ",\n".join(f"  {json.dumps(k)}: {json.dumps(v)}" for k, v in b[section].items())
        parts.append(f' {json.dumps(section)}: {{\n{body}\n }}' if body else f" {json.dumps(section)}: {{}}")
    return ",\n".join(parts) + "}\n"


def row_of(line: str) -> str:
    """The row a WORSE, BETTER, LABELS, MISSING or EXTRA line is about."""
    return line.split()[1].rstrip(":")


def update(base: dict | None, result: dict, accept: set[str], relabel: set[str] | None = None) -> int:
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
    if base is not None:
        if base["pages"] != cur["pages"]:
            print(f"error: the baseline has {base['pages']} pages per family, this run {cur['pages']}", file=sys.stderr)
            return 2
        # strict here: compared as if on one platform, so a worse row still needs --accept-worse
        worse, better, shape, _, labels = compare({**base, "platform": cur["platform"]}, cur)
        for line in labels + worse + better + shape:
            print(line)
        relabeled = {row_of(x) for x in labels}
        unused = relabel - relabeled
        if unused:
            print(f"refusing to update: --relabel {','.join(sorted(unused))}, but nothing those rows are measured on changed", file=sys.stderr)
            return 1
        # a relabeled row is measured on something else: its numbers may move either way
        refused = [w for w in worse if row_of(w) not in accept | relabel]
        refused += [m for m in shape if m.startswith("MISSING") and row_of(m) not in accept]
        if refused:
            print("refusing to update: the rows above got worse or are gone; name them in --accept-worse and say why in the PR", file=sys.stderr)
            return 1
        refused = [x for x in labels if row_of(x) not in relabel]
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
            added = sorted(c_row.keys() - b_row.keys())
            if added:
                print(f"warning: {PLATFORM_ROW} {','.join(added)} taken from {cur['platform']}; the {base['platform']} check in CI confirms them")
            # every other row is the same on both platforms: keep the baseline's
            cur["platform"] = base["platform"]
    BASELINE.write_text(dump_baseline(cur))
    print(f"wrote {BASELINE.relative_to(ROOT)} ({cur['platform']}, {cur['pages']} pages per family)")
    return 0


def run(args, only: list[str]) -> dict:
    if not args.no_build:
        need = (["reading-order-bench"] if "families" in only else []) + (["prasasti-cli"] if {"files", "tagged"} & set(only) else [])
        if need:
            build(need)
    result: dict = {"schema": 1, "pages": args.pages, "platform": local_platform(), "sections": only}
    if "families" in only:
        fam = run_families(args.pages)
        result["platform"] = fam["platform"]
        result["families"] = fam["families"]
    if "files" in only:
        result["files"] = run_files()
    result["tagged-geometry"] = run_tagged() if "tagged" in only else {}
    info = run_informational() if {"files", "tagged"} & set(only) else {}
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
    mode.add_argument("--admit", metavar="PDF", help="score one tagged file with prasasti and pdftotext, then exit")
    ap.add_argument("--accept-worse", default="", metavar="ROWS", help="with --update: rows allowed to get worse")
    ap.add_argument("--relabel", default="", metavar="FAMILIES", help="with --update: families whose pages, labels or scorer changed")
    ap.add_argument("--from", dest="source", metavar="JSON", help="with --update or --init: take the numbers from a results file")
    args = ap.parse_args()
    if args.admit:
        if not args.no_build:
            build(["prasasti-cli"])
        try:
            return admit(Path(args.admit))
        except Stop as e:
            print(f"error: {e}", file=sys.stderr)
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
        return update(base, result, {r for r in args.accept_worse.split(",") if r}, {r for r in args.relabel.split(",") if r})
    if args.init:
        return update(None, result, set())
    return 0


if __name__ == "__main__":
    sys.exit(main())
