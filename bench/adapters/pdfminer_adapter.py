from importlib.metadata import version

from pdfminer.high_level import extract_text
from pdfminer.pdfpage import PDFPage

from common import run


def count(inputs, output):
    with open(inputs[0], "rb") as f:
        return {"pages": sum(1 for _ in PDFPage.get_pages(f))}


def extract(inputs, output):
    text = extract_text(inputs[0])
    return {"pages": text.count("\f"), "text": text}


run({"count": count, "extract": extract}, version("pdfminer.six"))
