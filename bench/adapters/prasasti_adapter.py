"""prasasti through its Python binding (the wheel), same protocol as the others."""

import os

import prasasti

from common import run

THREADS = int(os.environ.get("PRASASTI_THREADS", "1"))


def count(inputs, output):
    return {"pages": prasasti.page_count(inputs[0])}


def extract(inputs, output):
    pages = prasasti.Document(inputs[0]).extract_text(threads=THREADS)
    return {"pages": len(pages), "text": "\f".join(pages)}


run({"count": count, "extract": extract}, prasasti.__version__)
