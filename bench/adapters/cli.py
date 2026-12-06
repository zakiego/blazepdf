"""Adapter for command-line tools (poppler, mutool, qpdf, Ghostscript).

Each iteration spawns the tool as a new process, so timings include process
startup (a few ms). Peak memory is the largest child, read from
RUSAGE_CHILDREN. See bench/PROTOCOL.md.

Usage: cli.py <tool> <task> <budget_ms> <output> <input>...
"""

from __future__ import annotations

import json
import os
import re
import resource
import shutil
import subprocess
import sys
import tempfile
import time

MAX_ITER = 20


def sh(cmd: list[str]) -> str:
    p = subprocess.run(cmd, capture_output=True, text=True, errors="replace")
    # qpdf exits 3 when it succeeded but printed warnings (for example after repairing a file).
    ok = {0, 3} if cmd[0] == "qpdf" else {0}
    if p.returncode not in ok:
        raise RuntimeError(f"{cmd[0]} exited {p.returncode}: {p.stderr.strip()[:400]}")
    return p.stdout


def gs_count(path: str) -> list[str]:
    ps = path.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")
    return ["gs", "-q", "-dNODISPLAY", "-dNOSAFER", "-dBATCH", "-dNOPAUSE",
            "-c", f"({ps}) (r) file runpdfbegin pdfpagecount = quit"]


def tools(tmp: str) -> dict[str, dict]:
    return {
        "poppler": {
            "version": lambda: sh(["pdftotext", "-v"]) or "",
            "count": lambda i, o: (["pdfinfo", i[0]], lambda out: int(re.search(r"^Pages:\s+(\d+)", out, re.M).group(1))),
            "extract": lambda i, o: (["pdftotext", "-enc", "UTF-8", i[0], o], None),
            "render": lambda i, o: (["pdftoppm", "-r", "150", "-f", "1", "-l", "10", i[0], os.path.join(tmp, "p")], None),
            "merge": lambda i, o: (["pdfunite", *i, o], None),
        },
        "mutool": {
            "count": lambda i, o: (["mutool", "show", i[0], "trailer/Root/Pages/Count"], lambda out: int(out.strip())),
            "extract": lambda i, o: (["mutool", "draw", "-q", "-F", "txt", "-o", o, i[0]], None),
            "render": lambda i, o: (["mutool", "draw", "-q", "-r", "150", "-F", "pnm", "-o", "/dev/null", i[0], "1-10"], None),
            "merge": lambda i, o: (["mutool", "merge", "-o", o, *i], None),
        },
        "qpdf": {
            "count": lambda i, o: (["qpdf", "--show-npages", i[0]], lambda out: int(out.strip())),
            "merge": lambda i, o: (["qpdf", "--empty", "--pages", *i, "--", o], None),
        },
        "ghostscript": {
            "count": lambda i, o: (gs_count(i[0]), lambda out: int(out.strip().split()[-1])),
            "extract": lambda i, o: (["gs", "-q", "-dNOPAUSE", "-dBATCH", "-sDEVICE=txtwrite", "-o", o, i[0]], None),
            "render": lambda i, o: (["gs", "-q", "-dNOPAUSE", "-dBATCH", "-sDEVICE=ppmraw", "-r150",
                                     "-dFirstPage=1", "-dLastPage=10", "-o", "/dev/null", i[0]], None),
            "merge": lambda i, o: (["gs", "-q", "-dNOPAUSE", "-dBATCH", "-sDEVICE=pdfwrite", "-o", o, *i], None),
        },
    }


VERSIONS = {
    "poppler": (["pdftotext", "-v"], r"version ([\d.]+)"),
    "mutool": (["mutool", "-v"], r"version ([\d.]+)"),
    "qpdf": (["qpdf", "--version"], r"version ([\d.]+)"),
    "ghostscript": (["gs", "--version"], r"([\d.]+)"),
}


def version_of(tool: str) -> str:
    cmd, pat = VERSIONS[tool]
    p = subprocess.run(cmd, capture_output=True, text=True)
    m = re.search(pat, p.stdout + p.stderr)
    return m.group(1) if m else "?"


def main() -> None:
    tool, task, budget_ms, output, *inputs = sys.argv[1:]
    budget = float(budget_ms)
    version = version_of(tool)
    tmp = tempfile.mkdtemp(prefix="pdfbench-cli-")
    spec = tools(tmp)[tool].get(task)
    if spec is None:
        print(json.dumps({"error": f"unsupported task {task}"}))
        sys.exit(3)
    cmd, parse = spec(inputs, output)

    def once():
        t0 = time.perf_counter()
        out = sh(cmd)
        ms = (time.perf_counter() - t0) * 1000
        return ms, (parse(out) if parse else None)

    try:
        first, pages = once()
        times: list[float] = []
        min_iter = 1 if first * 3 > budget else 3
        while len(times) < MAX_ITER and (len(times) < min_iter or sum(times) < budget):
            ms, pages = once()
            times.append(ms)
    except Exception as e:  # noqa: BLE001
        print(json.dumps({"error": str(e)[:500], "version": version}))
        sys.exit(1)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    chars = None
    if task in ("extract", "merge") and not os.path.exists(output):
        print(json.dumps({"error": f"{tool} exited 0 but wrote no output", "version": version}))
        sys.exit(1)
    if task == "extract":
        with open(output, encoding="utf-8", errors="replace") as f:
            text = f.read()
        chars = len(text)
        # Ghostscript's txtwrite device writes no page breaks, so it can't report pages.
        pages = None if tool == "ghostscript" else text.count("\f")
    peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    if sys.platform != "darwin":
        peak *= 1024  # Linux reports KB, macOS bytes
    print(json.dumps({"first_ms": first, "times_ms": times, "pages": pages, "chars": chars,
                      "version": version, "peak_rss_bytes": peak}))


if __name__ == "__main__":
    main()
