"""Download the real-world PDFs and check their SHA-256.

Usage: uv run --project bench bench/fetch.py
"""

from __future__ import annotations

import hashlib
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
    # The IRS updates this file each tax year, so the hash pins the 2025 edition.
    "p17.pdf": (
        "https://www.irs.gov/pub/irs-pdf/p17.pdf",
        "2d2381d62c7c77ed4b64b83ac23c28ed85b7c8304eb580c09bd9fd660be0840b",
    ),
}


def main() -> None:
    DOWNLOAD.mkdir(parents=True, exist_ok=True)
    for name, (url, sha) in FILES.items():
        path = DOWNLOAD / name
        if not path.exists():
            print(f"downloading {url}")
            req = urllib.request.Request(url, headers={"User-Agent": "blazepdf-bench/0.1"})
            with urllib.request.urlopen(req) as r:
                path.write_bytes(r.read())
        got = hashlib.sha256(path.read_bytes()).hexdigest()
        status = "ok" if got == sha else f"MISMATCH (got {got})"
        print(f"{name:20} {status}")


if __name__ == "__main__":
    main()
