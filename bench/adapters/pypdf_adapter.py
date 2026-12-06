from importlib.metadata import version

from pypdf import PdfReader, PdfWriter

from common import run


def count(inputs, output):
    return {"pages": len(PdfReader(inputs[0]).pages)}


def extract(inputs, output):
    reader = PdfReader(inputs[0])
    parts = [page.extract_text() or "" for page in reader.pages]
    return {"pages": len(parts), "text": "\f".join(parts)}


def merge(inputs, output):
    writer = PdfWriter()
    for path in inputs:
        writer.append(path)
    with open(output, "wb") as f:
        writer.write(f)
    return {"pages": len(writer.pages)}


run({"count": count, "extract": extract, "merge": merge}, version("pypdf"))
