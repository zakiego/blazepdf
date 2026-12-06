//! Object parser for the document body, object streams and CMaps.

use crate::error::{Result, parse_err};
use crate::lex::*;
use crate::object::*;

const MAX_DEPTH: u32 = 64;

pub struct Parser<'a> {
    pub d: &'a [u8],
    pub pos: usize,
}

impl<'a> Parser<'a> {
    pub fn new(d: &'a [u8], pos: usize) -> Self {
        Parser { d, pos }
    }

    #[inline]
    pub fn skip_ws(&mut self) {
        skip_ws(self.d, &mut self.pos);
    }

    #[inline]
    pub fn peek(&self) -> Option<u8> {
        self.d.get(self.pos).copied()
    }

    pub fn at_end(&self) -> bool {
        self.pos >= self.d.len()
    }

    pub fn starts_with(&self, s: &[u8]) -> bool {
        self.d.len() >= self.pos + s.len() && &self.d[self.pos..self.pos + s.len()] == s
    }

    pub fn keyword(&mut self) -> &'a [u8] {
        lex_keyword(self.d, &mut self.pos)
    }

    /// Read a non-negative integer, or None (position unchanged).
    pub fn uint(&mut self) -> Option<u64> {
        let d = self.d;
        let mut i = self.pos;
        let mut v: u64 = 0;
        let start = i;
        while i < d.len() && d[i].is_ascii_digit() {
            v = v.wrapping_mul(10).wrapping_add((d[i] - b'0') as u64);
            i += 1;
        }
        if i == start {
            return None;
        }
        self.pos = i;
        Some(v)
    }

    pub fn parse(&mut self) -> Result<Object> {
        self.parse_depth(0)
    }

    fn parse_depth(&mut self, depth: u32) -> Result<Object> {
        if depth > MAX_DEPTH {
            return parse_err("objects nested too deeply");
        }
        self.skip_ws();
        let Some(b) = self.peek() else {
            return parse_err("unexpected end of data");
        };
        match b {
            b'/' => {
                let mut name = Vec::new();
                lex_name(self.d, &mut self.pos, &mut name);
                Ok(Object::Name(name))
            }
            b'(' => {
                let mut s = Vec::new();
                lex_literal_string(self.d, &mut self.pos, &mut s);
                Ok(Object::String(s))
            }
            b'<' => {
                if self.d.get(self.pos + 1) == Some(&b'<') {
                    self.parse_dict(depth).map(Object::Dict)
                } else {
                    let mut s = Vec::new();
                    lex_hex_string(self.d, &mut self.pos, &mut s);
                    Ok(Object::String(s))
                }
            }
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_ws();
                    match self.peek() {
                        None => break,
                        Some(b']') => {
                            self.pos += 1;
                            break;
                        }
                        Some(b'>') | Some(b')') | Some(b'}') => {
                            // Stray delimiter: skip it.
                            self.pos += 1;
                        }
                        Some(_) => {
                            let save = self.pos;
                            match self.parse_depth(depth + 1) {
                                Ok(o) => items.push(o),
                                Err(_) => {
                                    // An unknown keyword inside an array ends it
                                    // (e.g. a missing `]` before `endobj`).
                                    self.pos = save;
                                    break;
                                }
                            }
                        }
                    }
                }
                Ok(Object::Array(items))
            }
            b'0'..=b'9' | b'+' | b'-' | b'.' => Ok(self.number_or_ref()),
            _ => {
                let save = self.pos;
                let kw = self.keyword();
                match kw {
                    b"true" => Ok(Object::Bool(true)),
                    b"false" => Ok(Object::Bool(false)),
                    b"null" => Ok(Object::Null),
                    _ => {
                        self.pos = save;
                        parse_err(format!(
                            "unexpected token {:?} at {}",
                            String::from_utf8_lossy(&kw[..kw.len().min(20)]),
                            save
                        ))
                    }
                }
            }
        }
    }

    fn number_or_ref(&mut self) -> Object {
        let start = self.pos;
        let first = lex_number(self.d, &mut self.pos);
        if let Number::Int(num) = first {
            if num >= 0 && self.d[start].is_ascii_digit() {
                let save = self.pos;
                self.skip_ws();
                if let Some(gen) = self.uint() {
                    // the generation must be followed by whitespace then R
                    self.skip_ws();
                    if self.peek() == Some(b'R') && self.d.get(self.pos + 1).is_none_or(|&c| !is_regular(c)) {
                        self.pos += 1;
                        return Object::Ref(ObjRef::new(num as u32, gen.min(u16::MAX as u64) as u16));
                    }
                }
                self.pos = save;
            }
            return Object::Int(num);
        }
        Object::Real(first.as_f64())
    }

    pub fn parse_dict(&mut self, depth: u32) -> Result<Dict> {
        self.pos += 2; // <<
        let mut dict = Dict(Vec::with_capacity(8));
        loop {
            self.skip_ws();
            match self.peek() {
                None => break,
                Some(b'>') => {
                    self.pos += if self.d.get(self.pos + 1) == Some(&b'>') { 2 } else { 1 };
                    break;
                }
                Some(b'/') => {
                    let mut key = Vec::new();
                    lex_name(self.d, &mut self.pos, &mut key);
                    self.skip_ws();
                    if matches!(self.peek(), Some(b'>') | None) {
                        // key without a value
                        dict.0.push((key, Object::Null));
                        continue;
                    }
                    let save = self.pos;
                    match self.parse_depth(depth + 1) {
                        Ok(v) => {
                            if !dict.contains(&key) {
                                dict.0.push((key, v));
                            }
                        }
                        Err(_) => {
                            // Unknown keyword as a value: stop here if it ends
                            // the object, otherwise skip it.
                            self.pos = save;
                            let kw = self.keyword();
                            if kw.is_empty() {
                                self.pos += 1;
                            }
                            if matches!(kw, b"endobj" | b"stream" | b"endstream" | b"obj") {
                                self.pos = save;
                                break;
                            }
                            dict.0.push((key, Object::Null));
                        }
                    }
                }
                Some(_) => {
                    // Junk where a key should be: skip one token.
                    let save = self.pos;
                    if self.parse_depth(depth + 1).is_err() {
                        self.pos = save;
                        let kw = self.keyword();
                        if matches!(kw, b"endobj" | b"stream" | b"endstream" | b"obj") {
                            self.pos = save;
                            break;
                        }
                        if kw.is_empty() {
                            self.pos += 1;
                        }
                    }
                }
            }
        }
        Ok(dict)
    }

    /// Parse `num gen obj <object> [stream ... endstream] endobj`.
    /// `length_of` resolves an indirect `/Length`.
    pub fn parse_indirect(&mut self, length_of: &dyn Fn(ObjRef) -> Option<i64>) -> Result<(ObjRef, Object)> {
        self.skip_ws();
        let Some(num) = self.uint() else {
            return parse_err("expected object number");
        };
        self.skip_ws();
        let Some(gen) = self.uint() else {
            return parse_err("expected generation number");
        };
        self.skip_ws();
        if self.keyword() != b"obj" {
            return parse_err("expected 'obj'");
        }
        let r = ObjRef::new(num as u32, gen.min(u16::MAX as u64) as u16);
        let obj = match self.parse() {
            Ok(o) => o,
            Err(_) => Object::Null, // e.g. "1 0 obj endobj"
        };
        if let Object::Dict(dict) = obj {
            self.skip_ws();
            if self.starts_with(b"stream") {
                self.pos += 6;
                while self.peek() == Some(b' ') {
                    self.pos += 1;
                }
                if self.peek() == Some(b'\r') {
                    self.pos += 1;
                }
                if self.peek() == Some(b'\n') {
                    self.pos += 1;
                }
                let start = self.pos;
                let declared = match dict.get(b"Length") {
                    Some(Object::Int(n)) => Some(*n),
                    Some(Object::Ref(lr)) if *lr != r => length_of(*lr),
                    _ => None,
                };
                let end = stream_end(self.d, start, declared);
                self.pos = end;
                return Ok((r, Object::Stream(Stream { dict, data: StreamData::Range(start, end), owner: Some(r) })));
            }
            return Ok((r, Object::Dict(dict)));
        }
        Ok((r, obj))
    }
}

/// Find where stream data ends: trust `/Length` when `endstream` follows it,
/// otherwise search for `endstream`.
pub fn stream_end(d: &[u8], start: usize, declared: Option<i64>) -> usize {
    if let Some(len) = declared {
        if len >= 0 {
            let end = start.saturating_add(len as usize);
            if end <= d.len() {
                let mut p = end;
                skip_ws(d, &mut p);
                if d[p..].starts_with(b"endstream") {
                    return end;
                }
            }
        }
    }
    let hay = &d[start.min(d.len())..];
    match memchr::memmem::find(hay, b"endstream") {
        Some(off) => {
            let mut end = start + off;
            if end > start && d[end - 1] == b'\n' {
                end -= 1;
            }
            if end > start && d[end - 1] == b'\r' {
                end -= 1;
            }
            end
        }
        None => {
            // Truncated file: take up to the next "endobj" or the end.
            match memchr::memmem::find(hay, b"endobj") {
                Some(off) => start + off,
                None => d.len(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Object {
        Parser::new(s.as_bytes(), 0).parse().unwrap()
    }

    #[test]
    fn scalars() {
        assert_eq!(p("42"), Object::Int(42));
        assert_eq!(p("-1.5"), Object::Real(-1.5));
        assert_eq!(p("true"), Object::Bool(true));
        assert_eq!(p("null"), Object::Null);
        assert_eq!(p("/Name"), Object::Name(b"Name".to_vec()));
        assert_eq!(p("12 0 R"), Object::Ref(ObjRef::new(12, 0)));
    }

    #[test]
    fn containers() {
        let o = p("<< /Type /Page /Kids [1 0 R 2 0 R 3] /Count 3 /Sub << /A (x) >> >>");
        let d = o.as_dict().unwrap();
        assert_eq!(d.get_name(b"Type"), Some(&b"Page"[..]));
        assert_eq!(
            d.get(b"Kids").unwrap().as_array().unwrap(),
            &[Object::Ref(ObjRef::new(1, 0)), Object::Ref(ObjRef::new(2, 0)), Object::Int(3)]
        );
        assert_eq!(d.get_i64(b"Count"), Some(3));
        assert_eq!(d.get(b"Sub").unwrap().as_dict().unwrap().get(b"A"), Some(&Object::String(b"x".to_vec())));
    }

    #[test]
    fn indirect_stream() {
        let src = b"7 0 obj\n<< /Length 5 >>\nstream\nhello\nendstream\nendobj";
        let (r, o) = Parser::new(src, 0).parse_indirect(&|_| None).unwrap();
        assert_eq!(r, ObjRef::new(7, 0));
        let s = o.as_stream().unwrap();
        let StreamData::Range(a, b) = s.data else { panic!() };
        assert_eq!(&src[a..b], b"hello");
    }

    #[test]
    fn stream_with_wrong_length() {
        let src = b"7 0 obj\n<< /Length 99 >>\nstream\r\nhello world\r\nendstream\nendobj";
        let (_, o) = Parser::new(src, 0).parse_indirect(&|_| None).unwrap();
        let StreamData::Range(a, b) = o.as_stream().unwrap().data else { panic!() };
        assert_eq!(&src[a..b], b"hello world");
    }
}
