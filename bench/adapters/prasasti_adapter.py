"""blazepdf through its Python binding (the wheel), same protocol as the others."""

import os

import blazepdf

from common import run

THREADS = int(os.environ.get("BLAZEPDF_THREADS", "1"))


def count(inputs, output):
    return {"pages": blazepdf.page_count(inputs[0])}


def extract(inputs, output):
    pages = blazepdf.Document(inputs[0]).extract_text(threads=THREADS)
    return {"pages": len(pages), "text": "\f".join(pages)}


run({"count": count, "extract": extract}, blazepdf.__version__)
