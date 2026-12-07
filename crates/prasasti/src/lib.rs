//! # prasasti
//!
//! Fast text extraction from documents, one API for every format.
//!
//! | Format | Crate | Feature |
//! |---|---|---|
//! | PDF | [`prasasti-pdf`](https://crates.io/crates/prasasti-pdf) | `pdf` |
//! | Plain text | [`prasasti-txt`](https://crates.io/crates/prasasti-txt) | `txt` |
//!
//! ```no_run
//! let doc = prasasti::Document::open("report.pdf")?;   // or notes.txt
//! println!("{} pages, format {}", doc.page_count(), doc.format());
//! for text in doc.extract_text() {
//!     println!("{text}");
//! }
//! # Ok::<(), prasasti::Error>(())
//! ```
//!
//! Use a format crate directly (`prasasti-pdf`) when you only need that
//! format or want its full API.

use std::fmt;
use std::path::Path;

#[cfg(feature = "pdf")]
pub use prasasti_pdf as pdf;
#[cfg(feature = "txt")]
pub use prasasti_txt as txt;

/// Library version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(feature = "pdf")]
pub use prasasti_pdf::{Order, TextOptions, UnknownOrder};

#[cfg(not(feature = "pdf"))]
pub use order::{Order, TextOptions, UnknownOrder};

/// The same types as `prasasti_pdf`'s, for a build without PDF support.
#[cfg(not(feature = "pdf"))]
mod order {
    /// How the text of a page is put in reading order (PDF only).
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub enum Order {
        #[default]
        Auto,
        Geometry,
        Tags,
    }

    impl Order {
        /// `"auto"`, `"geometry"` or `"tags"`.
        pub fn name(self) -> &'static str {
            match self {
                Order::Auto => "auto",
                Order::Geometry => "geometry",
                Order::Tags => "tags",
            }
        }
    }

    impl std::fmt::Display for Order {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.name())
        }
    }

    /// An order name that is not `auto`, `geometry` or `tags`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct UnknownOrder(pub String);

    impl std::fmt::Display for UnknownOrder {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "unknown order {:?} (expected auto, geometry or tags)", self.0)
        }
    }

    impl std::error::Error for UnknownOrder {}

    impl std::str::FromStr for Order {
        type Err = UnknownOrder;

        fn from_str(s: &str) -> Result<Order, UnknownOrder> {
            match s {
                "auto" => Ok(Order::Auto),
                "geometry" => Ok(Order::Geometry),
                "tags" => Ok(Order::Tags),
                other => Err(UnknownOrder(other.to_string())),
            }
        }
    }

    /// Options for text extraction.
    #[non_exhaustive]
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct TextOptions {
        pub order: Order,
    }

    impl TextOptions {
        /// The default options with `order`.
        pub fn with_order(order: Order) -> TextOptions {
            TextOptions { order }
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The file could not be parsed.
    Parse(String),
    /// The document is encrypted and the password is wrong or unsupported.
    Encrypted(String),
    /// A page index outside the document.
    PageOutOfRange(usize),
    /// The format was not recognized, or its feature is turned off.
    Unsupported(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "io error: {e}"),
            Error::Parse(m) => write!(f, "parse error: {m}"),
            Error::Encrypted(m) => write!(f, "encrypted: {m}"),
            Error::PageOutOfRange(i) => write!(f, "page {i} out of range"),
            Error::Unsupported(m) => write!(f, "unsupported: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

#[cfg(feature = "pdf")]
impl From<prasasti_pdf::Error> for Error {
    fn from(e: prasasti_pdf::Error) -> Self {
        match e {
            prasasti_pdf::Error::Io(e) => Error::Io(e),
            prasasti_pdf::Error::Parse(m) => Error::Parse(m),
            prasasti_pdf::Error::Encrypted(m) => Error::Encrypted(m),
            prasasti_pdf::Error::PageOutOfRange(i) => Error::PageOutOfRange(i),
        }
    }
}

/// A document format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Txt,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Pdf => "pdf",
            Format::Txt => "txt",
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Detect the format from the first bytes of a file.
pub fn detect(head: &[u8]) -> Option<Format> {
    if memfind(&head[..head.len().min(1024)], b"%PDF-") {
        return Some(Format::Pdf);
    }
    #[cfg(feature = "txt")]
    if prasasti_txt::looks_like_text(head) {
        return Some(Format::Txt);
    }
    None
}

fn memfind(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

enum Inner {
    #[cfg(feature = "pdf")]
    Pdf(prasasti_pdf::Document),
    #[cfg(feature = "txt")]
    Txt(prasasti_txt::TextDocument),
}

/// An open document of any supported format.
pub struct Document {
    inner: Inner,
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document").field("format", &self.format()).field("pages", &self.page_count()).finish()
    }
}

fn unsupported(format: Option<Format>) -> Error {
    match format {
        Some(f) => Error::Unsupported(format!("{f} support is not compiled in")),
        None => Error::Unsupported("unknown file format".into()),
    }
}

impl Document {
    pub fn open(path: impl AsRef<Path>) -> Result<Document> {
        Self::open_with_password(path, b"")
    }

    #[allow(unused_variables)]
    pub fn open_with_password(path: impl AsRef<Path>, password: &[u8]) -> Result<Document> {
        let path = path.as_ref();
        let mut head = [0u8; 8192];
        let n = {
            use std::io::Read;
            let mut f = std::fs::File::open(path)?;
            let mut n = 0;
            while n < head.len() {
                let k = f.read(&mut head[n..])?;
                if k == 0 {
                    break;
                }
                n += k;
            }
            n
        };
        match detect(&head[..n]) {
            #[cfg(feature = "pdf")]
            Some(Format::Pdf) => Ok(Document { inner: Inner::Pdf(prasasti_pdf::Document::open_with_password(path, password)?) }),
            #[cfg(feature = "txt")]
            Some(Format::Txt) => Ok(Document { inner: Inner::Txt(prasasti_txt::TextDocument::open(path)?) }),
            other => Err(unsupported(other)),
        }
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Document> {
        Self::from_bytes_with_password(bytes, b"")
    }

    #[allow(unused_variables)]
    pub fn from_bytes_with_password(bytes: Vec<u8>, password: &[u8]) -> Result<Document> {
        match detect(&bytes[..bytes.len().min(8192)]) {
            #[cfg(feature = "pdf")]
            Some(Format::Pdf) => {
                Ok(Document { inner: Inner::Pdf(prasasti_pdf::Document::from_bytes_with_password(bytes, password)?) })
            }
            #[cfg(feature = "txt")]
            Some(Format::Txt) => Ok(Document { inner: Inner::Txt(prasasti_txt::TextDocument::from_bytes(&bytes)) }),
            other => Err(unsupported(other)),
        }
    }

    pub fn format(&self) -> Format {
        match &self.inner {
            #[cfg(feature = "pdf")]
            Inner::Pdf(_) => Format::Pdf,
            #[cfg(feature = "txt")]
            Inner::Txt(_) => Format::Txt,
        }
    }

    pub fn page_count(&self) -> usize {
        match &self.inner {
            #[cfg(feature = "pdf")]
            Inner::Pdf(d) => d.page_count(),
            #[cfg(feature = "txt")]
            Inner::Txt(d) => d.page_count(),
        }
    }

    /// True when the file was encrypted (and opened with the password).
    pub fn is_encrypted(&self) -> bool {
        match &self.inner {
            #[cfg(feature = "pdf")]
            Inner::Pdf(d) => d.is_encrypted(),
            #[cfg(feature = "txt")]
            Inner::Txt(_) => false,
        }
    }

    /// True when the file was damaged and its structure had to be rebuilt.
    pub fn was_recovered(&self) -> bool {
        match &self.inner {
            #[cfg(feature = "pdf")]
            Inner::Pdf(d) => d.was_recovered(),
            #[cfg(feature = "txt")]
            Inner::Txt(_) => false,
        }
    }

    /// True when the file is a tagged PDF whose structure tree can be used
    /// (`/MarkInfo` says it is marked and not suspect). Reads the tree on
    /// first use. Always false for text files.
    pub fn is_tagged(&self) -> bool {
        match &self.inner {
            #[cfg(feature = "pdf")]
            Inner::Pdf(d) => d.is_tagged(),
            #[cfg(feature = "txt")]
            Inner::Txt(_) => false,
        }
    }

    /// Document metadata (Title, Author, ...). For text files: the encoding.
    pub fn metadata(&self) -> Vec<(String, String)> {
        match &self.inner {
            #[cfg(feature = "pdf")]
            Inner::Pdf(d) => d.metadata(),
            #[cfg(feature = "txt")]
            Inner::Txt(d) => vec![("Encoding".into(), format!("{:?}", d.encoding()))],
        }
    }

    /// Text of every page, in reading order.
    pub fn extract_text(&self) -> Vec<String> {
        match &self.inner {
            #[cfg(feature = "pdf")]
            Inner::Pdf(d) => d.extract_text(),
            #[cfg(feature = "txt")]
            Inner::Txt(d) => d.pages().into_iter().map(String::from).collect(),
        }
    }

    /// Text of every page, with options. Text files ignore them.
    #[allow(unused_variables)]
    pub fn extract_text_with(&self, opts: &TextOptions) -> Vec<String> {
        match &self.inner {
            #[cfg(feature = "pdf")]
            Inner::Pdf(d) => d.extract_text_with(opts),
            #[cfg(feature = "txt")]
            Inner::Txt(_) => self.extract_text(),
        }
    }

    /// Like [`Document::extract_text_with`], on several threads (`0` = every core).
    #[allow(unused_variables)]
    pub fn extract_text_parallel_with(&self, threads: usize, opts: &TextOptions) -> Vec<String> {
        match &self.inner {
            #[cfg(all(feature = "pdf", feature = "parallel"))]
            Inner::Pdf(d) => d.extract_text_parallel_with(threads, opts),
            #[cfg(all(feature = "pdf", not(feature = "parallel")))]
            Inner::Pdf(d) => d.extract_text_with(opts),
            #[cfg(feature = "txt")]
            Inner::Txt(_) => self.extract_text(),
        }
    }

    /// Like [`Document::extract_text`], on several threads (`0` = every core).
    #[allow(unused_variables)]
    pub fn extract_text_parallel(&self, threads: usize) -> Vec<String> {
        match &self.inner {
            #[cfg(all(feature = "pdf", feature = "parallel"))]
            Inner::Pdf(d) => d.extract_text_parallel(threads),
            #[cfg(all(feature = "pdf", not(feature = "parallel")))]
            Inner::Pdf(d) => d.extract_text(),
            #[cfg(feature = "txt")]
            Inner::Txt(_) => self.extract_text(),
        }
    }

    /// Text of one page (0-based).
    pub fn page_text(&self, index: usize) -> Result<String> {
        match &self.inner {
            #[cfg(feature = "pdf")]
            Inner::Pdf(d) => Ok(d.page_text(index)?),
            #[cfg(feature = "txt")]
            Inner::Txt(d) => d.pages().get(index).map(|s| s.to_string()).ok_or(Error::PageOutOfRange(index)),
        }
    }

    /// Text of one page (0-based), with options. Text files ignore them.
    #[allow(unused_variables)]
    pub fn page_text_with(&self, index: usize, opts: &TextOptions) -> Result<String> {
        match &self.inner {
            #[cfg(feature = "pdf")]
            Inner::Pdf(d) => Ok(d.page_text_with(index, opts)?),
            #[cfg(feature = "txt")]
            Inner::Txt(_) => self.page_text(index),
        }
    }

    /// The PDF document, when this is a PDF.
    #[cfg(feature = "pdf")]
    pub fn as_pdf(&self) -> Option<&prasasti_pdf::Document> {
        match &self.inner {
            Inner::Pdf(d) => Some(d),
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }
}

/// Open a file and return the text of all pages joined by form feeds.
pub fn extract_text(path: impl AsRef<Path>) -> Result<String> {
    Ok(Document::open(path)?.extract_text().join("\x0c"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_formats() {
        assert_eq!(detect(b"%PDF-1.7\n..."), Some(Format::Pdf));
        assert_eq!(detect(b"\n\n%PDF-1.4"), Some(Format::Pdf));
        assert_eq!(detect(b"just some notes\n"), Some(Format::Txt));
        assert_eq!(detect(b"\x00\x01\x02\x03binary"), None);
    }

    #[test]
    fn opens_text_and_pdf() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        let pdf = Document::open(fixtures.join("hello.pdf")).unwrap();
        assert_eq!(pdf.format(), Format::Pdf);
        assert_eq!(pdf.extract_text(), vec!["Hello world\nSecond line", "Kerning works"]);
        let txt = Document::from_bytes(b"page one\x0cpage two".to_vec()).unwrap();
        assert_eq!(txt.format(), Format::Txt);
        assert_eq!(txt.page_count(), 2);
        assert_eq!(txt.page_text(1).unwrap(), "page two");
        assert!(matches!(Document::from_bytes(vec![0, 1, 2, 3]), Err(Error::Unsupported(_))));
    }
}
