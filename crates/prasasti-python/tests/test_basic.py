from pathlib import Path

import prasasti
import pytest

FIXTURES = Path(__file__).resolve().parents[3] / "tests" / "fixtures"


def test_open_path_and_bytes():
    path = FIXTURES / "hello.pdf"
    doc = prasasti.Document(path)
    assert doc.page_count == 2
    assert len(doc) == 2
    pages = doc.extract_text()
    assert pages[0] == "Hello world\nSecond line"
    assert pages[1] == "Kerning works"
    doc2 = prasasti.Document(path.read_bytes())
    assert doc2.extract_text() == pages
    assert doc.extract_text(threads=0) == pages


def test_module_functions():
    path = str(FIXTURES / "hello.pdf")
    assert prasasti.page_count(path) == 2
    assert prasasti.extract_text(path) == "Hello world\nSecond line\x0cKerning works"
    assert isinstance(prasasti.__version__, str)


def test_text_files():
    doc = prasasti.Document(b"first page\x0csecond page")
    assert doc.format == "txt"
    assert doc.extract_text() == ["first page", "second page"]
    assert prasasti.Document(FIXTURES / "hello.pdf").format == "pdf"


def test_errors():
    with pytest.raises(OSError):
        prasasti.Document("/nonexistent/file.pdf")
    with pytest.raises(ValueError):
        prasasti.Document(b"\x00\x01\x02\x03 binary")
    with pytest.raises(IndexError):
        prasasti.Document(FIXTURES / "hello.pdf").page_text(5)


def tagged_columns() -> bytes:
    """Two columns drawn row by row and tagged column by column."""
    rows = [(0, 72, 700, "Left one"), (2, 320, 700, "Right one"), (1, 72, 686, "Left two"), (3, 320, 686, "Right two")]
    content = "BT /F1 12 Tf\n" + "".join(f"/P <</MCID {m}>> BDC 1 0 0 1 {x} {y} Tm ({t}) Tj EMC\n" for m, x, y, t in rows) + "ET"
    objs = [
        "<< /Type /Catalog /Pages 2 0 R /MarkInfo << /Marked true >> /StructTreeRoot 5 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 8 0 R /StructParents 0 >>",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        "<< /Type /StructTreeRoot /K 9 0 R >>",
        "<< /Type /StructElem /S /P /P 9 0 R /Pg 3 0 R /K [0 1] >>",
        "<< /Type /StructElem /S /P /P 9 0 R /Pg 3 0 R /K [2 3] >>",
        f"<< /Length {len(content)} >>\nstream\n{content}\nendstream",
        "<< /Type /StructElem /S /Document /P 5 0 R /K [6 0 R 7 0 R] >>",
    ]
    out = b"%PDF-1.7\n"
    offsets = []
    for i, body in enumerate(objs, 1):
        offsets.append(len(out))
        out += f"{i} 0 obj\n{body}\nendobj\n".encode()
    xref = len(out)
    out += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode()
    out += "".join(f"{o:010d} 00000 n \n" for o in offsets).encode()
    out += f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    return out


def test_order(tmp_path):
    columns = "Left one\nLeft two\nRight one\nRight two"
    rows = "Left one Right one\nLeft two Right two"
    doc = prasasti.Document(tagged_columns())
    assert doc.is_tagged
    assert not prasasti.Document(FIXTURES / "hello.pdf").is_tagged
    assert doc.extract_text() == [columns]
    assert doc.extract_text(order="auto") == [columns]
    assert doc.extract_text(order="tags") == [columns]
    assert doc.extract_text(order="geometry") == [rows]
    assert doc.extract_text(threads=0, order="geometry") == [rows]
    assert doc.text(order="geometry") == rows
    assert doc.page_text(0) == columns
    assert doc.page_text(0, order="geometry") == rows
    path = tmp_path / "tagged.pdf"
    path.write_bytes(tagged_columns())
    assert prasasti.extract_text(path) == columns
    assert prasasti.extract_text(path, order="geometry") == rows
    for call in (lambda: doc.extract_text(order="sideways"), lambda: doc.text(order=""), lambda: doc.page_text(0, order="Auto"), lambda: prasasti.extract_text(path, order="x")):
        with pytest.raises(ValueError):
            call()
