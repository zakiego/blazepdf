//! Byte-level lexing shared by the object parser, the content stream lexer and
//! the CMap parser.

#[inline(always)]
pub fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\n' | b'\r' | b'\t' | b'\x0c' | b'\0')
}

#[inline(always)]
pub fn is_delim(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

#[inline(always)]
pub fn is_regular(b: u8) -> bool {
    !is_ws(b) && !is_delim(b)
}

#[inline(always)]
pub fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Skip whitespace and comments.
#[inline]
pub fn skip_ws(d: &[u8], pos: &mut usize) {
    let mut i = *pos;
    while i < d.len() {
        let b = d[i];
        if is_ws(b) {
            i += 1;
        } else if b == b'%' {
            while i < d.len() && d[i] != b'\n' && d[i] != b'\r' {
                i += 1;
            }
        } else {
            break;
        }
    }
    *pos = i;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Int(i64),
    Real(f64),
}

impl Number {
    #[inline]
    pub fn as_f64(self) -> f64 {
        match self {
            Number::Int(i) => i as f64,
            Number::Real(r) => r,
        }
    }
}

const POW10: [f64; 19] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18,
];

/// Lex a number starting at `pos`. Tolerates repeated signs ("--1") and a
/// missing integer part (".5"). Always consumes at least one byte.
#[inline]
pub fn lex_number(d: &[u8], pos: &mut usize) -> Number {
    let n = d.len();
    let mut i = *pos;
    let mut neg = false;
    while i < n && (d[i] == b'+' || d[i] == b'-') {
        if d[i] == b'-' {
            neg = !neg;
        }
        i += 1;
    }
    let mut int: i64 = 0;
    let mut digits = 0usize;
    let mut big = 0f64;
    while i < n && d[i].is_ascii_digit() {
        if digits < 18 {
            int = int * 10 + (d[i] - b'0') as i64;
        } else {
            if digits == 18 {
                big = int as f64;
            }
            big = big * 10.0 + (d[i] - b'0') as f64;
        }
        digits += 1;
        i += 1;
    }
    let real_int = digits > 18;
    if i < n && d[i] == b'.' {
        i += 1;
        let mut frac: i64 = 0;
        let mut fd = 0usize;
        while i < n && d[i].is_ascii_digit() {
            if fd < 18 {
                frac = frac * 10 + (d[i] - b'0') as i64;
                fd += 1;
            }
            i += 1;
        }
        let whole = if real_int { big } else { int as f64 };
        let v = whole + frac as f64 / POW10[fd];
        *pos = if i == *pos { i + 1 } else { i };
        return Number::Real(if neg { -v } else { v });
    }
    *pos = if i == *pos { i + 1 } else { i };
    if real_int {
        Number::Real(if neg { -big } else { big })
    } else {
        Number::Int(if neg { -int } else { int })
    }
}

/// Parse a literal string body starting at the opening `(`; appends the
/// unescaped bytes to `out` and leaves `pos` after the closing `)`.
pub fn lex_literal_string(d: &[u8], pos: &mut usize, out: &mut Vec<u8>) {
    let n = d.len();
    let mut i = *pos + 1;
    let mut depth = 1u32;
    while i < n {
        // Fast path: copy a run of ordinary bytes.
        let run_start = i;
        while i < n && !matches!(d[i], b'\\' | b'(' | b')' | b'\r') {
            i += 1;
        }
        if i > run_start {
            out.extend_from_slice(&d[run_start..i]);
        }
        if i >= n {
            break;
        }
        let b = d[i];
        match b {
            b'\\' => {
                i += 1;
                if i >= n {
                    break;
                }
                let c = d[i];
                match c {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'\r' => {
                        if i + 1 < n && d[i + 1] == b'\n' {
                            i += 1;
                        }
                    }
                    b'\n' => {}
                    b'0'..=b'7' => {
                        let mut v = (c - b'0') as u32;
                        for _ in 0..2 {
                            if i + 1 < n && (b'0'..=b'7').contains(&d[i + 1]) {
                                i += 1;
                                v = v * 8 + (d[i] - b'0') as u32;
                            } else {
                                break;
                            }
                        }
                        out.push(v as u8);
                    }
                    _ => out.push(c),
                }
                i += 1;
            }
            b'(' => {
                depth += 1;
                out.push(b);
                i += 1;
            }
            b')' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    break;
                }
                out.push(b);
            }
            _ => {
                // b'\r': end-of-line normalisation
                out.push(b'\n');
                if i + 1 < n && d[i + 1] == b'\n' {
                    i += 1;
                }
                i += 1;
            }
        }
    }
    *pos = i;
}

/// Parse a hex string starting at `<`; leaves `pos` after `>`.
pub fn lex_hex_string(d: &[u8], pos: &mut usize, out: &mut Vec<u8>) {
    let n = d.len();
    let mut i = *pos + 1;
    let mut hi: Option<u8> = None;
    while i < n {
        let b = d[i];
        i += 1;
        if b == b'>' {
            break;
        }
        if let Some(v) = hex_val(b) {
            match hi.take() {
                Some(h) => out.push(h << 4 | v),
                None => hi = Some(v),
            }
        }
    }
    if let Some(h) = hi {
        out.push(h << 4);
    }
    *pos = i;
}

/// Parse a name starting at `/`; decodes `#xx` escapes.
pub fn lex_name(d: &[u8], pos: &mut usize, out: &mut Vec<u8>) {
    let n = d.len();
    let mut i = *pos + 1;
    while i < n && is_regular(d[i]) {
        let b = d[i];
        if b == b'#' && i + 2 < n {
            if let (Some(h), Some(l)) = (hex_val(d[i + 1]), hex_val(d[i + 2])) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(b);
        i += 1;
    }
    *pos = i;
}

/// Read a run of regular characters (a keyword or operator).
#[inline]
pub fn lex_keyword<'a>(d: &'a [u8], pos: &mut usize) -> &'a [u8] {
    let start = *pos;
    let mut i = start;
    while i < d.len() && is_regular(d[i]) {
        i += 1;
    }
    *pos = i;
    &d[start..i]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(s: &str) -> Number {
        let mut p = 0;
        lex_number(s.as_bytes(), &mut p)
    }

    #[test]
    fn numbers() {
        assert_eq!(num("123"), Number::Int(123));
        assert_eq!(num("-17"), Number::Int(-17));
        assert_eq!(num("+4"), Number::Int(4));
        assert_eq!(num("3.25"), Number::Real(3.25));
        assert_eq!(num("-.5"), Number::Real(-0.5));
        assert_eq!(num("4."), Number::Real(4.0));
        assert_eq!(num("--2"), Number::Int(2));
    }

    #[test]
    fn literal_strings() {
        let mut out = Vec::new();
        let mut p = 0;
        lex_literal_string(b"(a\\(b\\) (nested) \\101\\n\\\ncont)x", &mut p, &mut out);
        assert_eq!(out, b"a(b) (nested) A\ncont");
        assert_eq!(p, 30);
    }

    #[test]
    fn hex_strings() {
        let mut out = Vec::new();
        let mut p = 0;
        lex_hex_string(b"<48 65 6c6C 6>", &mut p, &mut out);
        assert_eq!(out, b"Hell`");
    }

    #[test]
    fn names() {
        let mut out = Vec::new();
        let mut p = 0;
        lex_name(b"/A#20B/C", &mut p, &mut out);
        assert_eq!(out, b"A B");
        assert_eq!(p, 6);
    }
}
