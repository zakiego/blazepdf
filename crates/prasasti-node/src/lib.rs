//! Node.js bindings for prasasti (also loads in Bun).

use std::collections::HashMap;

use napi::bindgen_prelude::*;
use napi_derive::napi;

fn to_err(e: prasasti::Error) -> Error {
    Error::from_reason(e.to_string())
}

fn extract_all(doc: &prasasti::Document, threads: u32) -> Vec<String> {
    if threads == 1 { doc.extract_text() } else { doc.extract_text_parallel(threads as usize) }
}

/// An open document (PDF or plain text, detected from the content).
#[napi]
pub struct Document {
    inner: prasasti::Document,
}

#[napi]
impl Document {
    /// Open a file (PDF or plain text).
    #[napi(factory)]
    pub fn open(path: String, password: Option<String>) -> Result<Document> {
        let pw = password.unwrap_or_default();
        prasasti::Document::open_with_password(&path, pw.as_bytes()).map(|inner| Document { inner }).map_err(to_err)
    }

    /// Load a document from a Buffer or Uint8Array.
    #[napi(factory)]
    pub fn from_buffer(data: Buffer, password: Option<String>) -> Result<Document> {
        let pw = password.unwrap_or_default();
        prasasti::Document::from_bytes_with_password(data.to_vec(), pw.as_bytes())
            .map(|inner| Document { inner })
            .map_err(to_err)
    }

    /// The detected format: "pdf" or "txt".
    #[napi(getter)]
    pub fn format(&self) -> String {
        self.inner.format().name().to_string()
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
    let doc = prasasti::Document::open_with_password(&path, pw.as_bytes()).map_err(to_err)?;
    Ok(extract_all(&doc, threads.unwrap_or(1)).join("\x0c"))
}

/// Count pages without extracting anything.
#[napi]
pub fn page_count(path: String, password: Option<String>) -> Result<u32> {
    let pw = password.unwrap_or_default();
    let doc = prasasti::Document::open_with_password(&path, pw.as_bytes()).map_err(to_err)?;
    Ok(doc.page_count() as u32)
}

/// Library version.
#[napi]
pub fn version() -> String {
    prasasti::VERSION.to_string()
}
