from pathlib import Path

import blazepdf
import pytest

FIXTURES = Path(__file__).resolve().parents[3] / "tests" / "fixtures"


def test_open_path_and_bytes():
    path = FIXTURES / "hello.pdf"
    doc = blazepdf.Document(path)
    assert doc.page_count == 2
    assert len(doc) == 2
    pages = doc.extract_text()
    assert pages[0] == "Hello world\nSecond line"
    assert pages[1] == "Kerning works"
    doc2 = blazepdf.Document(path.read_bytes())
    assert doc2.extract_text() == pages
    assert doc.extract_text(threads=0) == pages


def test_module_functions():
    path = str(FIXTURES / "hello.pdf")
    assert blazepdf.page_count(path) == 2
    assert blazepdf.extract_text(path) == "Hello world\nSecond line\x0cKerning works"
    assert isinstance(blazepdf.__version__, str)


def test_errors():
    with pytest.raises(OSError):
        blazepdf.Document("/nonexistent/file.pdf")
    with pytest.raises(ValueError):
        blazepdf.Document(b"not a pdf at all")
    with pytest.raises(IndexError):
        blazepdf.Document(FIXTURES / "hello.pdf").page_text(5)
