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
