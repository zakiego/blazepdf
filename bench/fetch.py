"""Download the real-world PDFs and check their SHA-256.

Usage: uv run --project bench bench/fetch.py [--set all|reading-order]

Exits 1 when any file's hash differs from its pin, after printing every row.
"""

from __future__ import annotations

import argparse
import hashlib
import sys
import urllib.request
from pathlib import Path

DOWNLOAD = Path(__file__).resolve().parent / "corpus" / "download"

FILES = {
    "PDF32000_2008.pdf": (
        "https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf",
        "9de0ca9e8570d6209e8bd48a355be8eb6ec376acfc3fc3ae97cd8730351417ff",
    ),
    "1706.03762v7": (
        "https://arxiv.org/pdf/1706.03762v7",
        "bdfaa68d8984f0dc02beaca527b76f207d99b666d31d1da728ee0728182df697",
    ),
    # The 2025 edition from the IRS archive of prior years, which doesn't change each tax year.
    "p17.pdf": (
        "https://www.irs.gov/pub/irs-prior/p17--2025.pdf",
        "2d2381d62c7c77ed4b64b83ac23c28ed85b7c8304eb580c09bd9fd660be0840b",
    ),
    # Tagged files with a known reading order: works of the US government (IRS, NIST).
    "fw9--2024.pdf": (
        "https://www.irs.gov/pub/irs-prior/fw9--2024.pdf",
        "2d420cbb4123dcf1fb82595b2359cfbb5d81f00b9df9d359fcc7af361d093f53",
    ),
    "f1040--2024.pdf": (
        "https://www.irs.gov/pub/irs-prior/f1040--2024.pdf",
        "0a7a54354283044cb41373c6faabfa50955d44bdf91b4b76fa1ca2bf13f6d718",
    ),
    "NIST.CSWP.29.pdf": (
        "https://nvlpubs.nist.gov/nistpubs/CSWP/NIST.CSWP.29.pdf",
        "3c31f46fee98cac0c4323453e5109291a213b4de7fef8c058af9bf67f717433c",
    ),
    "1512.03385v1": (
        "https://arxiv.org/pdf/1512.03385v1",
        "1e0651b6810ecba34a3dbc5b5b0209226f889004607c1f203540a48d64e5a93a",
    ),
}

SETS = {
    "all": list(FILES),
    # four tagged files scored by bench/reading_order.py, and two untagged papers it compares with pdftotext
    "reading-order": ["p17.pdf", "fw9--2024.pdf", "f1040--2024.pdf", "NIST.CSWP.29.pdf", "1706.03762v7", "1512.03385v1"],
}


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--set", default="all", choices=sorted(SETS))
    args = ap.parse_args()
    DOWNLOAD.mkdir(parents=True, exist_ok=True)
    bad = 0
    for name in SETS[args.set]:
        url, sha = FILES[name]
        path = DOWNLOAD / name
        if not path.exists():
            print(f"downloading {url}")
            req = urllib.request.Request(url, headers={"User-Agent": "prasasti-bench/0.1"})
            with urllib.request.urlopen(req) as r:
                path.write_bytes(r.read())
        got = hashlib.sha256(path.read_bytes()).hexdigest()
        ok = got == sha
        bad += not ok
        print(f"{name:20} {'ok' if ok else f'MISMATCH (got {got})'}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
