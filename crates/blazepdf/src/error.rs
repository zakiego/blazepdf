use std::fmt;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The file could not be parsed as a PDF at all.
    Parse(String),
    /// The document is encrypted and the password is wrong or unsupported.
    Encrypted(String),
    /// A page index outside the document.
    PageOutOfRange(usize),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "io error: {e}"),
            Error::Parse(m) => write!(f, "parse error: {m}"),
            Error::Encrypted(m) => write!(f, "encrypted: {m}"),
            Error::PageOutOfRange(i) => write!(f, "page {i} out of range"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub(crate) fn parse_err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Parse(msg.into()))
}
