//! Node.js bindings for prasasti (also loads in Bun).

use std::collections::HashMap;

use napi::bindgen_prelude::*;
use napi_derive::napi;

fn to_err(e: prasasti::Error) -> Error {
    Error::from_reason(e.to_string())
}

/// "auto" (the default), "geometry" or "tags"; anything else is an error.
fn options(order: Option<String>) -> Result<prasasti::TextOptions> {
    let order = match order {
        Some(o) => o.parse::<prasasti::Order>().map_err(|e| Error::from_reason(e.to_string()))?,
        None => prasasti::Order::Auto,
    };
    Ok(prasasti::TextOptions::with_order(order))
}

fn extract_all(doc: &prasasti::Document, threads: u32, opts: &prasasti::TextOptions) -> Vec<String> {
    if threads == 1 { doc.extract_text_with(opts) } else { doc.extract_text_parallel_with(threads as usize, opts) }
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

    /// True if the file is a tagged PDF whose structure tree can be used.
    #[napi(getter)]
    pub fn is_tagged(&self) -> bool {
        self.inner.is_tagged()
    }

    /// Document information (Title, Author, ...).
    #[napi]
    pub fn metadata(&self) -> HashMap<String, String> {
        self.inner.metadata().into_iter().collect()
    }

    /// Text of every page, in reading order. `threads = 0` uses every core.
    /// `order`: "auto" (tag order on pages whose tags can be trusted,
    /// positions elsewhere), "geometry" (positions only) or "tags" (tag order
    /// wherever there are tags).
    #[napi]
    pub fn extract_text(&self, threads: Option<u32>, order: Option<String>) -> Result<Vec<String>> {
        let opts = options(order)?;
        Ok(extract_all(&self.inner, threads.unwrap_or(1), &opts))
    }

    /// Text of all pages joined by form feeds.
    #[napi]
    pub fn text(&self, threads: Option<u32>, order: Option<String>) -> Result<String> {
        let opts = options(order)?;
        Ok(extract_all(&self.inner, threads.unwrap_or(1), &opts).join("\x0c"))
    }

    /// Text of one page (0-based).
    #[napi]
    pub fn page_text(&self, index: u32, order: Option<String>) -> Result<String> {
        let opts = options(order)?;
        self.inner.page_text_with(index as usize, &opts).map_err(to_err)
    }
}

/// Extract all text from a file, pages joined by form feeds.
#[napi]
pub fn extract_text(path: String, password: Option<String>, threads: Option<u32>, order: Option<String>) -> Result<String> {
    let opts = options(order)?;
    let pw = password.unwrap_or_default();
    let doc = prasasti::Document::open_with_password(&path, pw.as_bytes()).map_err(to_err)?;
    Ok(extract_all(&doc, threads.unwrap_or(1), &opts).join("\x0c"))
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
