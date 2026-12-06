//! Content stream lexer. Produces operands into a reusable buffer without
//! allocating per token.

use crate::lex::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operand {
    Num(f64),
    /// Name bytes: range into the lexer's scratch buffer.
    Name(u32, u32),
    /// String bytes: range into the lexer's scratch buffer.
    Str(u32, u32),
    ArrayStart,
    ArrayEnd,
    DictStart,
    DictEnd,
    Bool(bool),
    Null,
}

pub struct ContentLexer<'a> {
    d: &'a [u8],
    pub pos: usize,
    pub scratch: Vec<u8>,
    pub operands: Vec<Operand>,
}

pub enum Token<'a> {
    Op(&'a [u8]),
    Eof,
}

impl<'a> ContentLexer<'a> {
    pub fn new(d: &'a [u8]) -> Self {
        ContentLexer { d, pos: 0, scratch: Vec::with_capacity(256), operands: Vec::with_capacity(16) }
    }

    pub fn data(&self) -> &'a [u8] {
        self.d
    }

    #[inline]
    pub fn bytes(&self, start: u32, end: u32) -> &[u8] {
        &self.scratch[start as usize..end as usize]
    }

    /// Clear operands before reading the next operator's operands.
    #[inline]
    pub fn reset(&mut self) {
        self.operands.clear();
        self.scratch.clear();
    }

    /// Read operands until the next operator; returns the operator.
    pub fn next_op(&mut self) -> Token<'a> {
        let d = self.d;
        let n = d.len();
        loop {
            // skip whitespace and comments
            let mut i = self.pos;
            while i < n {
                let b = d[i];
                if is_ws(b) {
                    i += 1;
                } else if b == b'%' {
                    while i < n && d[i] != b'\n' && d[i] != b'\r' {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            self.pos = i;
            if i >= n {
                return Token::Eof;
            }
            let b = d[i];
            match b {
                b'0'..=b'9' | b'-' | b'+' | b'.' => {
                    let v = lex_number(d, &mut self.pos).as_f64();
                    if self.operands.len() < 4096 {
                        self.operands.push(Operand::Num(v));
                    }
                }
                b'/' => {
                    let start = self.scratch.len() as u32;
                    lex_name(d, &mut self.pos, &mut self.scratch);
                    let end = self.scratch.len() as u32;
                    self.operands.push(Operand::Name(start, end));
                }
                b'(' => {
                    let start = self.scratch.len() as u32;
                    lex_literal_string(d, &mut self.pos, &mut self.scratch);
                    let end = self.scratch.len() as u32;
                    self.operands.push(Operand::Str(start, end));
                }
                b'<' => {
                    if d.get(i + 1) == Some(&b'<') {
                        self.pos += 2;
                        self.operands.push(Operand::DictStart);
                    } else {
                        let start = self.scratch.len() as u32;
                        lex_hex_string(d, &mut self.pos, &mut self.scratch);
                        let end = self.scratch.len() as u32;
                        self.operands.push(Operand::Str(start, end));
                    }
                }
                b'>' => {
                    self.pos += if d.get(i + 1) == Some(&b'>') { 2 } else { 1 };
                    self.operands.push(Operand::DictEnd);
                }
                b'[' => {
                    self.pos += 1;
                    self.operands.push(Operand::ArrayStart);
                }
                b']' => {
                    self.pos += 1;
                    self.operands.push(Operand::ArrayEnd);
                }
                b'{' | b'}' | b')' => {
                    self.pos += 1;
                }
                _ => {
                    let kw = lex_keyword(d, &mut self.pos);
                    if kw.is_empty() {
                        self.pos += 1;
                        continue;
                    }
                    match kw {
                        b"true" => self.operands.push(Operand::Bool(true)),
                        b"false" => self.operands.push(Operand::Bool(false)),
                        b"null" => self.operands.push(Operand::Null),
                        _ => return Token::Op(kw),
                    }
                }
            }
        }
    }

    /// After `ID`, skip inline image data up to and including `EI`.
    pub fn skip_inline_image(&mut self) {
        let d = self.d;
        let mut i = self.pos;
        // one whitespace byte after ID
        if i < d.len() && is_ws(d[i]) {
            i += 1;
        }
        while i + 1 < d.len() {
            match memchr::memchr(b'E', &d[i..]) {
                None => {
                    i = d.len();
                    break;
                }
                Some(off) => {
                    let p = i + off;
                    let before_ok = p == 0 || is_ws(d[p - 1]);
                    let after_ok = p + 2 >= d.len() || is_ws(d[p + 2]) || is_delim(d[p + 2]);
                    if p + 1 < d.len() && d[p + 1] == b'I' && before_ok && after_ok {
                        i = p + 2;
                        break;
                    }
                    i = p + 1;
                }
            }
        }
        self.pos = i.min(d.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lex_ops() {
        let mut lx = ContentLexer::new(b"BT /F1 12 Tf 1 0 0 1 72 700 Tm (Hi) Tj [(A) -250 (B)] TJ ET");
        let mut ops = Vec::new();
        loop {
            lx.reset();
            match lx.next_op() {
                Token::Op(op) => ops.push((String::from_utf8_lossy(op).into_owned(), lx.operands.len())),
                Token::Eof => break,
            }
        }
        let names: Vec<&str> = ops.iter().map(|(o, _)| o.as_str()).collect();
        assert_eq!(names, ["BT", "Tf", "Tm", "Tj", "TJ", "ET"]);
        assert_eq!(ops[1].1, 2);
        assert_eq!(ops[2].1, 6);
        assert_eq!(ops[4].1, 5);
    }

    #[test]
    fn inline_image() {
        let mut lx = ContentLexer::new(b"BI /W 2 /H 1 ID \x00EI\xffE EI Q");
        lx.reset();
        assert!(matches!(lx.next_op(), Token::Op(b"BI")));
        lx.reset();
        assert!(matches!(lx.next_op(), Token::Op(b"ID")));
        lx.skip_inline_image();
        lx.reset();
        assert!(matches!(lx.next_op(), Token::Op(b"Q")));
    }
}
