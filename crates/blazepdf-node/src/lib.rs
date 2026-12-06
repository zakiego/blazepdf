//! Node.js bindings for blazepdf (also loads in Bun).

use std::collections::HashMap;

use napi::bindgen_prelude::*;
use napi_derive::napi;

fn to_err(e: blazepdf::Error) -> Error {
    Error::from_reason(e.to_string())
}

fn extract_all(doc: &blazepdf::Document, threads: u32) -> Vec<String> {
    if threads == 1 { doc.extract_text() } else { doc.extract_text_parallel(threads as usize) }
}

/// An open PDF document.
#[napi]
pub struct Document {
    inner: blazepdf::Document,
}

#[napi]
impl Document {
    /// Open a PDF file.
    #[napi(factory)]
    pub fn open(path: String, password: Option<String>) -> Result<Document> {
        let pw = password.unwrap_or_default();
        blazepdf::Document::open_with_password(&path, pw.as_bytes()).map(|inner| Document { inner }).map_err(to_err)
    }

    /// Load a PDF from a Buffer or Uint8Array.
    #[napi(factory)]
    pub fn from_buffer(data: Buffer, password: Option<String>) -> Result<Document> {
        let pw = password.unwrap_or_default();
        blazepdf::Document::from_bytes_with_password(data.to_vec(), pw.as_bytes())
            .map(|inner| Document { inner })
            .map_err(to_err)
    }

    #[napi(getter)]
    pub fn page_count(&self) -> u32 {
        self.inner.page_count() as u32
    }

    #[napi(getter)]
    pub fn is_encrypted(&self) -> bool {
        self.inner.is_encrypted()
    }

    #[napi(getter)]
    pub fn was_recovered(&self) -> bool {
        self.inner.was_recovered()
    }

    /// Document information (Title, Author, ...).
    #[napi]
    pub fn metadata(&self) -> HashMap<String, String> {
        self.inner.metadata().into_iter().collect()
    }

    /// Text of every page, in reading order. `threads = 0` uses every core.
    #[napi]
    pub fn extract_text(&self, threads: Option<u32>) -> Vec<String> {
        extract_all(&self.inner, threads.unwrap_or(1))
    }

    /// Text of all pages joined by form feeds.
    #[napi]
    pub fn text(&self, threads: Option<u32>) -> String {
        extract_all(&self.inner, threads.unwrap_or(1)).join("\x0c")
    }

    /// Text of one page (0-based).
    #[napi]
    pub fn page_text(&self, index: u32) -> Result<String> {
        self.inner.page_text(index as usize).map_err(to_err)
    }
}

/// Extract all text from a file, pages joined by form feeds.
#[napi]
pub fn extract_text(path: String, password: Option<String>, threads: Option<u32>) -> Result<String> {
    let pw = password.unwrap_or_default();
    let doc = blazepdf::Document::open_with_password(&path, pw.as_bytes()).map_err(to_err)?;
    Ok(extract_all(&doc, threads.unwrap_or(1)).join("\x0c"))
}

/// Count pages without extracting anything.
#[napi]
pub fn page_count(path: String, password: Option<String>) -> Result<u32> {
    let pw = password.unwrap_or_default();
    let doc = blazepdf::Document::open_with_password(&path, pw.as_bytes()).map_err(to_err)?;
    Ok(doc.page_count() as u32)
}

/// Library version.
#[napi]
pub fn version() -> String {
    blazepdf::VERSION.to_string()
}
