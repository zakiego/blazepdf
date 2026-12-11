"""Download the real-world PDFs and check their SHA-256.

Usage: uv run --project bench bench/fetch.py [--set all|reading-order]

Exits 1 when any file's hash differs from its pin, after printing every row.
A download lands under a temporary name and is kept only when its hash
matches, so a wrong answer (an HTML error page with status 200) is never
mistaken for the file on the next run.
"""

from __future__ import annotations

import argparse
import hashlib
import sys
import urllib.request
from pathlib import Path

DOWNLOAD = Path(__file__).resolve().parent / "corpus" / "download"
TIMEOUT = 60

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
    # Tagged files whose tags are wrong inside a block, scored on the drawn truth.
    "NIST.SP.800-63-3.pdf": (
        "https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-63-3.pdf",
        "915bb812cb705918461e642e84141c6ca2adc2ca0106e1d88f3884c61f07110a",
    ),
    "NIST.SP.800-63b.pdf": (
        "https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-63b.pdf",
        "ccfce7510a1267933f912d023306c6e7d485f21be63d271108b61aad6139127e",
    ),
    "NIST.FIPS.203.pdf": (
        "https://nvlpubs.nist.gov/nistpubs/FIPS/NIST.FIPS.203.pdf",
        "fe1f12f32a7e44ec9fdebbf400cda843a40b506dee676725234dc6f7923b6cac",
    ),
}

SETS = {
    "all": list(FILES),
    # seven tagged files scored by bench/reading_order.py, one it counts line shapes on (PDF 32000),
    # and two untagged papers it compares with pdftotext
    "reading-order": [
        "p17.pdf",
        "fw9--2024.pdf",
        "f1040--2024.pdf",
        "NIST.CSWP.29.pdf",
        "NIST.SP.800-63-3.pdf",
        "NIST.SP.800-63b.pdf",
        "NIST.FIPS.203.pdf",
        "PDF32000_2008.pdf",
        "1706.03762v7",
        "1512.03385v1",
    ],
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
        if path.exists():
            got = hashlib.sha256(path.read_bytes()).hexdigest()
        else:
            print(f"downloading {url}")
            req = urllib.request.Request(url, headers={"User-Agent": "prasasti-bench/0.1"})
            try:
                with urllib.request.urlopen(req, timeout=TIMEOUT) as r:
                    data = r.read()
            except OSError as e:
                bad += 1
                print(f"{name:20} FAILED ({e})")
                continue
            got = hashlib.sha256(data).hexdigest()
            if got == sha:
                tmp = path.with_name(path.name + ".part")
                tmp.write_bytes(data)
                tmp.replace(path)
        ok = got == sha
        bad += not ok
        if ok:
            status = "ok"
        elif path.exists():
            status = f"MISMATCH (got {got}; delete the file to fetch it again)"
        else:
            status = f"MISMATCH (got {got}; not kept)"
        print(f"{name:20} {status}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
