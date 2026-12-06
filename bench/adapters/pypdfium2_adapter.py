from importlib.metadata import version

import pypdfium2 as pdfium

from common import run


def count(inputs, output):
    pdf = pdfium.PdfDocument(inputs[0])
    n = len(pdf)
    pdf.close()
    return {"pages": n}


def extract(inputs, output):
    pdf = pdfium.PdfDocument(inputs[0])
    parts = []
    for page in pdf:
        tp = page.get_textpage()
        parts.append(tp.get_text_range())
        tp.close()
        page.close()
    pdf.close()
    return {"pages": len(parts), "text": "\f".join(parts)}


def render(inputs, output):
    pdf = pdfium.PdfDocument(inputs[0])
    n = min(10, len(pdf))
    for i in range(n):
        page = pdf[i]
        bitmap = page.render(scale=150 / 72)
        assert bitmap.width > 0
        bitmap.close()
        page.close()
    pdf.close()
    return {"pages": n}


def merge(inputs, output):
    out = pdfium.PdfDocument.new()
    srcs = []
    for path in inputs:
        src = pdfium.PdfDocument(path)
        out.import_pages(src)
        srcs.append(src)
    out.save(output)
    n = len(out)
    out.close()
    for s in srcs:
        s.close()
    return {"pages": n}


run({"count": count, "extract": extract, "render": render, "merge": merge}, version("pypdfium2"))
