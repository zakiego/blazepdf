//! Plain text files for prasasti: encoding detection and decoding.
//!
//! Handles UTF-8 (with or without BOM), UTF-16 LE/BE (with BOM, or detected
//! from the byte pattern), and falls back to Windows-1252 for legacy 8-bit
//! files. Form feeds split a file into pages, like `pdftotext` output.

use std::path::Path;

/// The encoding a file was decoded from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    Windows1252,
}

/// A decoded text file.
#[derive(Clone, Debug)]
pub struct TextDocument {
    text: String,
    encoding: Encoding,
}

impl TextDocument {
    pub fn open(path: impl AsRef<Path>) -> std::io::Result<TextDocument> {
        Ok(Self::from_bytes(&std::fs::read(path)?))
    }

    pub fn from_bytes(bytes: &[u8]) -> TextDocument {
        let (text, encoding) = decode(bytes);
        TextDocument { text, encoding }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// Pages split on form feeds. A file without form feeds is one page.
    pub fn pages(&self) -> Vec<&str> {
        self.text.split('\x0c').collect()
    }

    pub fn page_count(&self) -> usize {
        self.text.matches('\x0c').count() + 1
    }
}

/// True when the bytes look like text rather than a binary format.
pub fn looks_like_text(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(8192)];
    if head.starts_with(&[0xEF, 0xBB, 0xBF]) || head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    if utf16_guess(head).is_some() {
        return true;
    }
    let control = head.iter().filter(|&&b| b < 0x09 || (0x0E..0x20).contains(&b) && b != 0x1B).count();
    control * 100 <= head.len().max(1) // at most 1% control bytes, and no NULs in practice
        && !head.contains(&0)
}

fn utf16_guess(head: &[u8]) -> Option<Encoding> {
    if head.len() < 4 {
        return None;
    }
    let pairs = head.len() / 2;
    let zero_even = head.iter().step_by(2).filter(|&&b| b == 0).count();
    let zero_odd = head.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
    if zero_odd * 10 >= pairs * 6 && zero_even * 10 <= pairs {
        Some(Encoding::Utf16Le)
    } else if zero_even * 10 >= pairs * 6 && zero_odd * 10 <= pairs {
        Some(Encoding::Utf16Be)
    } else {
        None
    }
}

fn decode_utf16(bytes: &[u8], le: bool) -> String {
    let units = bytes.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) });
    char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect()
}

const CP1252_80: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
];

/// Decode bytes to text, normalizing CRLF and CR line endings to LF.
pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    let (text, enc) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (decode_utf16(rest, true), Encoding::Utf16Le)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (decode_utf16(rest, false), Encoding::Utf16Be)
    } else if let Some(enc) = utf16_guess(&bytes[..bytes.len().min(8192)]) {
        // checked before UTF-8: UTF-16 ASCII text is also valid UTF-8 (with NULs)
        (decode_utf16(bytes, enc == Encoding::Utf16Le), enc)
    } else if let Ok(s) = std::str::from_utf8(bytes) {
        (s.to_owned(), Encoding::Utf8)
    } else {
        let s = bytes
            .iter()
            .map(|&b| if (0x80..0xA0).contains(&b) { CP1252_80[(b - 0x80) as usize] } else { b as char })
            .collect();
        (s, Encoding::Windows1252)
    };
    let text = if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text };
    (text, enc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_and_bom() {
        assert_eq!(decode("héllo\r\nworld".as_bytes()), ("héllo\nworld".into(), Encoding::Utf8));
        assert_eq!(decode(b"\xEF\xBB\xBFabc").0, "abc");
    }

    #[test]
    fn utf16() {
        let le: Vec<u8> = [0xFF, 0xFE].into_iter().chain("Grüße".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode(&le), ("Grüße".into(), Encoding::Utf16Le));
        let be_no_bom: Vec<u8> = "plain ascii text".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        assert_eq!(decode(&be_no_bom), ("plain ascii text".into(), Encoding::Utf16Be));
    }

    #[test]
    fn windows_1252() {
        assert_eq!(decode(b"caf\xE9 \x93ok\x94"), ("café “ok”".into(), Encoding::Windows1252));
    }

    #[test]
    fn pages_and_detection() {
        let d = TextDocument::from_bytes(b"one\x0ctwo");
        assert_eq!(d.page_count(), 2);
        assert_eq!(d.pages(), vec!["one", "two"]);
        assert!(looks_like_text(b"hello world\n"));
        assert!(!looks_like_text(b"\x00\x01\x02binary\x00"));
    }
}
