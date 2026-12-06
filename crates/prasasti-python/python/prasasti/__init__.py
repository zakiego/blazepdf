"""blazepdf: a very fast PDF text extractor with a Rust core."""

from ._blazepdf import Document, __version__, extract_text, page_count

__all__ = ["Document", "extract_text", "page_count", "__version__"]
