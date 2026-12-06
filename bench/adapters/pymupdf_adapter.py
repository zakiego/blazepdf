from importlib.metadata import version

import pymupdf

from common import run


def count(inputs, output):
    with pymupdf.open(inputs[0]) as doc:
        return {"pages": doc.page_count}


def extract(inputs, output):
    with pymupdf.open(inputs[0]) as doc:
        parts = [page.get_text() for page in doc]
        return {"pages": len(parts), "text": "\f".join(parts)}


def render(inputs, output):
    with pymupdf.open(inputs[0]) as doc:
        n = min(10, doc.page_count)
        for i in range(n):
            pix = doc[i].get_pixmap(dpi=150)
            assert pix.width > 0
        return {"pages": n}


def merge(inputs, output):
    out = pymupdf.open()
    for path in inputs:
        with pymupdf.open(path) as src:
            out.insert_pdf(src)
    out.save(output)
    n = out.page_count
    out.close()
    return {"pages": n}


run({"count": count, "extract": extract, "render": render, "merge": merge}, version("pymupdf"))
