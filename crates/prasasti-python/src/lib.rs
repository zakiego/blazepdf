//! Python bindings for prasasti.

use std::collections::HashMap;
use std::path::PathBuf;

use pyo3::exceptions::{PyIOError, PyIndexError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes};

fn to_py_err(e: prasasti::Error) -> PyErr {
    match e {
        prasasti::Error::Io(e) => PyIOError::new_err(e.to_string()),
        prasasti::Error::PageOutOfRange(i) => PyIndexError::new_err(format!("page {i} out of range")),
        other => PyValueError::new_err(other.to_string()),
    }
}

fn open_source(py: Python<'_>, source: &Bound<'_, PyAny>, password: Option<&str>) -> PyResult<prasasti::Document> {
    let pw = password.unwrap_or("").as_bytes().to_vec();
    if source.is_instance_of::<PyBytes>() || source.is_instance_of::<PyByteArray>() {
        let bytes: Vec<u8> = source.extract()?;
        return py.detach(move || prasasti::Document::from_bytes_with_password(bytes, &pw)).map_err(to_py_err);
    }
    if let Ok(path) = source.extract::<PathBuf>() {
        return py.detach(move || prasasti::Document::open_with_password(&path, &pw)).map_err(to_py_err);
    }
    Err(PyTypeError::new_err("expected a file path or bytes"))
}

/// "auto", "geometry" or "tags"; anything else is a ValueError.
fn options(order: &str) -> PyResult<prasasti::TextOptions> {
    let order: prasasti::Order = order.parse().map_err(|e: prasasti::UnknownOrder| PyValueError::new_err(e.to_string()))?;
    Ok(prasasti::TextOptions::with_order(order))
}

fn extract_all(doc: &prasasti::Document, threads: usize, opts: &prasasti::TextOptions) -> Vec<String> {
    if threads == 1 { doc.extract_text_with(opts) } else { doc.extract_text_parallel_with(threads, opts) }
}

/// An open document (PDF or plain text, detected from the content).
///
/// >>> doc = prasasti.Document("paper.pdf")
/// >>> doc.page_count
/// >>> pages = doc.extract_text()
#[pyclass(frozen, module = "prasasti")]
pub struct Document {
    inner: prasasti::Document,
}

#[pymethods]
impl Document {
    #[new]
    #[pyo3(signature = (source, password = None))]
    fn new(py: Python<'_>, source: &Bound<'_, PyAny>, password: Option<&str>) -> PyResult<Self> {
        Ok(Document { inner: open_source(py, source, password)? })
    }

    /// The detected format: "pdf" or "txt".
    #[getter]
    fn format(&self) -> &'static str {
        self.inner.format().name()
    }

    /// Number of pages.
    #[getter]
    fn page_count(&self) -> usize {
        self.inner.page_count()
    }

    fn __len__(&self) -> usize {
        self.inner.page_count()
    }

    /// True if the file is encrypted (it was opened with the given password).
    #[getter]
    fn is_encrypted(&self) -> bool {
        self.inner.is_encrypted()
    }

    /// True if the file was damaged and its structure had to be rebuilt.
    #[getter]
    fn was_recovered(&self) -> bool {
        self.inner.was_recovered()
    }

    /// True if the file is a tagged PDF whose structure tree can be used.
    #[getter]
    fn is_tagged(&self, py: Python<'_>) -> bool {
        let doc = &self.inner;
        py.detach(move || doc.is_tagged())
    }

    /// Document information (Title, Author, ...).
    #[getter]
    fn metadata(&self) -> HashMap<String, String> {
        self.inner.metadata().into_iter().collect()
    }

    /// Text of every page as a list of strings, in reading order.
    /// `threads=0` uses every core; the default is one thread. `order`:
    /// "auto" (tag order on pages whose tags can be trusted, positions
    /// elsewhere), "geometry" (positions only) or "tags" (tag order wherever
    /// there are tags).
    #[pyo3(signature = (threads = 1, order = "auto"))]
    fn extract_text(&self, py: Python<'_>, threads: usize, order: &str) -> PyResult<Vec<String>> {
        let opts = options(order)?;
        let doc = &self.inner;
        Ok(py.detach(move || extract_all(doc, threads, &opts)))
    }

    /// Text of all pages joined by form feeds.
    #[pyo3(signature = (threads = 1, order = "auto"))]
    fn text(&self, py: Python<'_>, threads: usize, order: &str) -> PyResult<String> {
        let opts = options(order)?;
        let doc = &self.inner;
        Ok(py.detach(move || extract_all(doc, threads, &opts).join("\x0c")))
    }

    /// Text of one page (0-based).
    #[pyo3(signature = (index, order = "auto"))]
    fn page_text(&self, py: Python<'_>, index: usize, order: &str) -> PyResult<String> {
        let opts = options(order)?;
        let doc = &self.inner;
        py.detach(move || doc.page_text_with(index, &opts)).map_err(to_py_err)
    }

    fn __repr__(&self) -> String {
        format!("<prasasti.Document format={} pages={}>", self.inner.format(), self.inner.page_count())
    }
}

/// Extract all text from a path or bytes, pages joined by form feeds.
#[pyfunction]
#[pyo3(signature = (source, password = None, threads = 1, order = "auto"))]
fn extract_text(py: Python<'_>, source: &Bound<'_, PyAny>, password: Option<&str>, threads: usize, order: &str) -> PyResult<String> {
    let opts = options(order)?;
    let doc = open_source(py, source, password)?;
    Ok(py.detach(move || extract_all(&doc, threads, &opts).join("\x0c")))
}

/// Count pages without extracting anything.
#[pyfunction]
#[pyo3(signature = (source, password = None))]
fn page_count(py: Python<'_>, source: &Bound<'_, PyAny>, password: Option<&str>) -> PyResult<usize> {
    let doc = open_source(py, source, password)?;
    Ok(doc.page_count())
}

#[pymodule]
mod _prasasti {
    #[pymodule_export]
    use super::{Document, extract_text, page_count};

    #[pymodule_export]
    const __version__: &str = prasasti::VERSION;
}
