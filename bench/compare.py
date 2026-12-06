"""Run prasasti and other libraries on the corpus; score accuracy and speed.

Usage:
  uv run --project bench bench/compare.py [--budget 2000] [--engines a,b] [--docs x,y] [--machine NAME]

Every engine follows the pdf-bench adapter protocol
(github.com/zakiego/pdf-bench, bench/PROTOCOL.md): it times itself (one
warm-up, then 3 to 20 runs within the budget) and prints one JSON line.
Scoring matches pdf-bench: content = bag-of-tokens F1, order = normalized
token edit similarity, both against ground truth.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import time
import unicodedata
from collections import Counter
from pathlib import Path

from rapidfuzz.distance import Levenshtein

ROOT = Path(__file__).resolve().parent.parent
BENCH = ROOT / "bench"
GEN = BENCH / "corpus" / "generated"
DL = BENCH / "corpus" / "download"
ADAPTERS = BENCH / "adapters"
PY = sys.executable

DOCS = {
    # name: (path, kind)
    "prose": (GEN / "prose.pdf", "accuracy"),
    "unicode": (GEN / "unicode.pdf", "accuracy"),
    "columns": (GEN / "columns.pdf", "accuracy"),
    "tables": (GEN / "tables.pdf", "accuracy"),
    "nospaces": (GEN / "nospaces.pdf", "accuracy"),
    "shuffled": (GEN / "shuffled.pdf", "accuracy"),
    "huge": (GEN / "huge.pdf", "stress"),
    "arxiv": (DL / "1706.03762v7", "real"),
    "irs": (DL / "p17.pdf", "real"),
    "iso": (DL / "PDF32000_2008.pdf", "real"),
    "truncated": (GEN / "truncated.pdf", "robustness"),
    "aes256": (GEN / "aes256.pdf", "robustness"),
    "bigtext": (GEN / "bigtext.pdf", "stress"),
    "bigscan": (GEN / "bigscan.pdf", "stress"),
}
ACCURACY = ["prose", "unicode", "columns", "tables", "nospaces", "shuffled"]
COUNT_DOCS = ["huge", "irs", "iso", "bigtext"]
STRESS_TRUTH = ["huge", "bigtext", "bigscan"]
DOC_PAGES = {"huge": 2000, "bigtext": 60000, "bigscan": 72}

RUST_BIN = ROOT / "target" / "release" / "prasasti"
COMPETITOR_BIN = BENCH / "rust" / "target" / "release"


def engines() -> list[dict]:
    e = [
        {"id": "prasasti", "name": "prasasti (Rust)", "lang": "Rust", "cmd": [str(RUST_BIN), "bench"], "need": RUST_BIN},
        {"id": "prasasti-mt", "name": "prasasti (Rust, all cores)", "lang": "Rust", "cmd": [str(RUST_BIN), "bench"],
         "need": RUST_BIN, "env": {"PRASASTI_THREADS": "0"}, "tasks": ["extract"]},
        {"id": "prasasti-py", "name": "prasasti (Python)", "lang": "Python",
         "cmd": [PY, str(ADAPTERS / "prasasti_adapter.py")], "module": "prasasti"},
        {"id": "oxidize-pdf", "name": "oxidize-pdf", "lang": "Rust", "cmd": [str(COMPETITOR_BIN / "oxidize_pdf")],
         "need": COMPETITOR_BIN / "oxidize_pdf"},
        {"id": "pdf_oxide", "name": "pdf_oxide", "lang": "Rust", "cmd": [str(COMPETITOR_BIN / "pdf_oxide")],
         "need": COMPETITOR_BIN / "pdf_oxide"},
        {"id": "lopdf", "name": "lopdf", "lang": "Rust", "cmd": [str(COMPETITOR_BIN / "lopdf")],
         "need": COMPETITOR_BIN / "lopdf"},
        {"id": "pymupdf", "name": "PyMuPDF (MuPDF)", "lang": "Python",
         "cmd": [PY, str(ADAPTERS / "pymupdf_adapter.py")], "module": "pymupdf"},
        {"id": "pypdfium2", "name": "pypdfium2 (PDFium)", "lang": "Python",
         "cmd": [PY, str(ADAPTERS / "pypdfium2_adapter.py")], "module": "pypdfium2"},
        {"id": "pypdf", "name": "pypdf", "lang": "Python", "cmd": [PY, str(ADAPTERS / "pypdf_adapter.py")],
         "module": "pypdf"},
        {"id": "pdfminer", "name": "pdfminer.six", "lang": "Python",
         "cmd": [PY, str(ADAPTERS / "pdfminer_adapter.py")], "module": "pdfminer"},
        {"id": "poppler", "name": "Poppler pdftotext", "lang": "C++",
         "cmd": [PY, str(ADAPTERS / "cli.py"), "poppler"], "which": "pdftotext"},
    ]
    out = []
    for x in e:
        if "need" in x and not Path(x["need"]).exists():
            continue
        if "which" in x and not shutil.which(x["which"]):
            continue
        if "module" in x:
            r = subprocess.run([PY, "-c", f"import {x['module']}"], capture_output=True)
            if r.returncode != 0:
                continue
        out.append(x)
    return out


# --- scoring (same as pdf-bench bench/score.py) -----------------------------
CJK = "぀-ヿ㐀-䶿一-鿿가-힯＀-￯"
TOKEN = re.compile(f"[{CJK}]|[^\\s{CJK}]+")


def tokens(text: str) -> list[str]:
    text = unicodedata.normalize("NFKC", text).replace("­", "")
    return TOKEN.findall(text)


def content_f1(got: list[str], want: list[str]) -> float:
    if not got or not want:
        return 0.0
    overlap = sum((Counter(got) & Counter(want)).values())
    if overlap == 0:
        return 0.0
    p, r = overlap / len(got), overlap / len(want)
    return 2 * p * r / (p + r)


def order_score(got: list[str], want: list[str]) -> float:
    if not got or not want:
        return 0.0
    return Levenshtein.normalized_similarity(got, want)


# --- running -----------------------------------------------------------------
TIME_FLAG = "-l" if platform.system() == "Darwin" else "-v"


def run_job(engine: dict, task: str, doc: str, budget: int, out_dir: Path, timeout: int) -> dict:
    path = DOCS[doc][0]
    out_file = out_dir / engine["id"] / f"{doc}.txt"
    out_file.parent.mkdir(parents=True, exist_ok=True)
    cmd = [*engine["cmd"], task, str(budget), str(out_file), str(path)]
    use_time = Path("/usr/bin/time").exists()
    full = ["/usr/bin/time", TIME_FLAG, *cmd] if use_time else cmd
    env = dict(os.environ)
    env.update(engine.get("env", {}))
    env["PYTHONPATH"] = str(ADAPTERS)
    t0 = time.perf_counter()
    try:
        p = subprocess.run(full, capture_output=True, text=True, timeout=timeout, env=env, errors="replace")
    except subprocess.TimeoutExpired:
        return {"ok": False, "error": f"timeout after {timeout}s"}
    wall = time.perf_counter() - t0
    rss = None
    if use_time:
        m = re.search(r"(\d+)\s+maximum resident set size", p.stderr)  # macOS, bytes
        if m:
            rss = int(m.group(1))
        m = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", p.stderr)  # GNU, KiB
        if m:
            rss = int(m.group(1)) * 1024
    line = next((l for l in reversed(p.stdout.strip().splitlines()) if l.startswith("{")), None)
    if line is None:
        tail = (p.stderr.strip().splitlines() or ["no output"])[-1][:300]
        return {"ok": False, "error": tail, "wall_s": wall}
    r = json.loads(line)
    if "error" in r:
        return {"ok": False, "error": r["error"][:300], "version": r.get("version"), "wall_s": wall}
    times = r.get("times_ms") or [r["first_ms"]]
    return {
        "ok": True,
        "median_ms": statistics.median(times),
        "first_ms": r["first_ms"],
        "n": len(times),
        "pages": r.get("pages"),
        "chars": r.get("chars"),
        "version": r.get("version"),
        "peak_rss_mb": round(rss / 2**20, 1) if rss else None,
        "wall_s": round(wall, 2),
        "text_file": str(out_file) if task == "extract" else None,
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--budget", type=int, default=2000)
    ap.add_argument("--timeout", type=int, default=900)
    ap.add_argument("--engines", default="")
    ap.add_argument("--docs", default="")
    ap.add_argument("--machine", default=platform.node().split(".")[0] or "local")
    ap.add_argument("--out", default=str(ROOT / "bench" / "results"))
    args = ap.parse_args()

    es = engines()
    if args.engines:
        want = set(args.engines.split(","))
        es = [e for e in es if e["id"] in want]
    docs = [d for d in DOCS if DOCS[d][0].exists()]
    if args.docs:
        want = set(args.docs.split(","))
        docs = [d for d in docs if d in want]
    out_root = Path(args.out) / args.machine
    text_dir = out_root / "text"
    print(f"engines: {[e['id'] for e in es]}\ndocs: {docs}", flush=True)

    rows = []
    for e in es:
        for task in e.get("tasks", ["extract", "count"]):
            for d in docs:
                if task == "count" and d not in COUNT_DOCS:
                    continue
                r = run_job(e, task, d, args.budget, text_dir, args.timeout)
                r.update({"engine": e["id"], "task": task, "doc": d})
                rows.append(r)
                status = f"{r['median_ms']:.1f} ms" if r["ok"] else f"FAIL {r['error'][:80]}"
                print(f"{e['id']:14} {task:8} {d:10} {status}", flush=True)

    def find(eid, task, doc):
        return next((x for x in rows if x["engine"] == eid and x["task"] == task and x["doc"] == doc), None)

    def text_tokens(r):
        return tokens(Path(r["text_file"]).read_text(encoding="utf-8", errors="replace"))

    acc = {}
    for e in es:
        for d in ACCURACY:
            r = find(e["id"], "extract", d)
            truth = GEN / f"{d}.txt"
            if r is None or not truth.exists():
                continue
            if not r["ok"]:
                acc[(e["id"], d)] = (0.0, 0.0)
                continue
            got, want = text_tokens(r), tokens(truth.read_text(encoding="utf-8"))
            acc[(e["id"], d)] = (content_f1(got, want), order_score(got, want))

    iso_chars = [x["chars"] for x in rows if x["doc"] == "iso" and x["task"] == "extract" and x["ok"] and x.get("chars")]
    iso_median = statistics.median(iso_chars) if iso_chars else 0
    robust = {}
    for e in es:
        r = find(e["id"], "extract", "iso")
        if r is not None:
            robust[(e["id"], "iso")] = bool(r["ok"] and (r.get("chars") or 0) >= 0.5 * iso_median)
        r = find(e["id"], "extract", "truncated")
        if r is not None:
            robust[(e["id"], "truncated")] = bool(r["ok"] and (r.get("pages") or 0) >= 1 and (r.get("chars") or 0) > 1000)
        r, base = find(e["id"], "extract", "aes256"), find(e["id"], "extract", "irs")
        if r is not None and base is not None:
            ok = r["ok"] and base["ok"] and content_f1(text_tokens(r), text_tokens(base)) >= 0.95
            robust[(e["id"], "aes256")] = bool(ok)

    # Stress files have ground truth too: check the words came out (bag-of-tokens F1;
    # edit distance is too slow on 60,000 pages).
    stress = {}
    for e in es:
        for d in STRESS_TRUTH:
            r = find(e["id"], "extract", d)
            truth = GEN / f"{d}.txt"
            if r is None or not truth.exists():
                continue
            stress[(e["id"], d)] = content_f1(text_tokens(r), tokens(truth.read_text(encoding="utf-8"))) if r["ok"] else 0.0

    out_root.mkdir(parents=True, exist_ok=True)
    result = {
        "machine": args.machine,
        "platform": f"{platform.system()} {platform.machine()}",
        "python": platform.python_version(),
        "cpus": os.cpu_count(),
        "budget_ms": args.budget,
        "engines": [{k: v for k, v in e.items() if k in ("id", "name", "lang")} for e in es],
        "runs": [{k: v for k, v in r.items() if k != "text_file"} for r in rows],
        "accuracy": [{"engine": k[0], "doc": k[1], "content": round(v[0], 4), "order": round(v[1], 4)}
                     for k, v in acc.items()],
        "robustness": [{"engine": k[0], "doc": k[1], "pass": v} for k, v in robust.items()],
        "stress_content": [{"engine": k[0], "doc": k[1], "content": round(v, 4)} for k, v in stress.items()],
    }
    (out_root / "results.json").write_text(json.dumps(result, indent=1))
    md = summary(result, es, rows, acc, robust, stress)
    (out_root / "summary.md").write_text(md)
    print(md)
    step_summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if step_summary:
        with open(step_summary, "a") as f:
            f.write(md + "\n")


def summary(result, es, rows, acc, robust, stress) -> str:
    def ms(e, task, doc):
        r = next((x for x in rows if x["engine"] == e and x["task"] == task and x["doc"] == doc), None)
        if r is None:
            return "", None
        if not r["ok"]:
            return "fail", None
        return f"{r['median_ms']:.1f}", r["median_ms"]

    lines = [f"## prasasti comparison ({result['platform']}, {result['cpus']} CPUs)", ""]
    docs = [d for d in ["huge", "irs", "iso", "arxiv", "bigtext", "bigscan"] if any(x["doc"] == d for x in rows)]
    hdr = "| Engine | Accuracy (order) | Content | " + " | ".join(f"{d} ms" for d in docs) + " | pages/s (huge) | Robust |"
    lines += [hdr, "|" + "---|" * (hdr.count("|") - 1)]
    for e in es:
        o = [acc[(e["id"], d)][1] for d in ACCURACY if (e["id"], d) in acc]
        c = [acc[(e["id"], d)][0] for d in ACCURACY if (e["id"], d) in acc]
        cells = [e["name"], f"{100 * sum(o) / len(o):.1f}%" if o else "", f"{100 * sum(c) / len(c):.1f}%" if c else ""]
        cells += [ms(e["id"], "extract", d)[0] for d in docs]
        _, huge = ms(e["id"], "extract", "huge")
        cells.append(f"{2000 / (huge / 1000):,.0f}" if huge else "")
        passed = [k for k, v in robust.items() if k[0] == e["id"] and v]
        total = [k for k in robust if k[0] == e["id"]]
        cells.append(f"{len(passed)}/{len(total)}" if total else "")
        lines.append("| " + " | ".join(cells) + " |")
    if acc:
        lines += ["", "Per-document order accuracy (%):", "", "| Engine | " + " | ".join(ACCURACY) + " |",
                  "|---|" + "---|" * len(ACCURACY)]
        for e in es:
            cells = [e["name"]] + [f"{100 * acc[(e['id'], d)][1]:.0f}" if (e["id"], d) in acc else "" for d in ACCURACY]
            lines.append("| " + " | ".join(cells) + " |")
    sdocs = [d for d in STRESS_TRUTH if any(k[1] == d for k in stress)]
    if sdocs:
        lines += ["", "Stress files: words recovered vs ground truth (content F1 %) and pages/s:", "",
                  "| Engine | " + " | ".join(f"{d} F1 | {d} pages/s" for d in sdocs) + " |",
                  "|---|" + "---|---|" * len(sdocs)]
        for e in es:
            cells = [e["name"]]
            for d in sdocs:
                f = stress.get((e["id"], d))
                _, t = ms(e["id"], "extract", d)
                cells.append(f"{100 * f:.1f}" if f is not None else "")
                cells.append(f"{DOC_PAGES[d] / (t / 1000):,.0f}" if t else "")
            lines.append("| " + " | ".join(cells) + " |")
    counts = [d for d in COUNT_DOCS if any(x["doc"] == d and x["task"] == "count" for x in rows)]
    if counts:
        lines += ["", "Open + page count (ms):", "", "| Engine | " + " | ".join(counts) + " |",
                  "|---|" + "---|" * len(counts)]
        for e in es:
            if any(x["engine"] == e["id"] and x["task"] == "count" for x in rows):
                lines.append("| " + " | ".join([e["name"]] + [ms(e["id"], "count", d)[0] for d in counts]) + " |")
    fails = [x for x in rows if not x["ok"]]
    if fails:
        lines += ["", "Failures:", ""] + [f"- {x['engine']} {x['task']} {x['doc']}: {x['error'][:160]}" for x in fails]
    return "\n".join(lines)


if __name__ == "__main__":
    main()
