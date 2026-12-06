//! CMaps: code space ranges, ToUnicode maps and CID maps.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use crate::lex::{is_regular, skip_ws};
use crate::object::Object;
use crate::parser::Parser;

/// A tiny, fast hasher for integer keys (FxHash).
#[derive(Default, Clone, Copy)]
pub struct FxHasher(u64);

impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ b as u64).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        }
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.0 = (self.0.rotate_left(5) ^ i as u64).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

pub type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

/// Unicode text for one character code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Uni {
    Char(char),
    Str(Box<str>),
}

impl Uni {
    pub fn from_utf16be(b: &[u8]) -> Option<Uni> {
        let units: Vec<u16> = b.chunks(2).map(|c| if c.len() == 2 { u16::from_be_bytes([c[0], c[1]]) } else { c[0] as u16 }).collect();
        Uni::from_utf16(&units)
    }

    pub fn from_utf16(units: &[u16]) -> Option<Uni> {
        let s: String = char::decode_utf16(units.iter().copied()).map(|r| r.unwrap_or('\u{FFFD}')).collect();
        Uni::from_string(s)
    }

    pub fn from_string(s: String) -> Option<Uni> {
        let mut it = s.chars();
        match (it.next(), it.next()) {
            (None, _) => None,
            (Some(c), None) => Some(Uni::Char(c)),
            _ => Some(Uni::Str(s.into_boxed_str())),
        }
    }

    #[inline]
    pub fn push_to(&self, out: &mut String) {
        match self {
            Uni::Char(c) => out.push(*c),
            Uni::Str(s) => out.push_str(s),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CodeRange {
    pub len: u8,
    pub lo: u32,
    pub hi: u32,
}

#[derive(Clone, Debug)]
enum RangeDst {
    /// UTF-16 units; the last unit is incremented by (code - lo).
    Base(Vec<u16>),
    Array(Vec<Option<Uni>>),
}

#[derive(Clone, Debug, Default)]
pub struct CMap {
    pub codespace: Vec<CodeRange>,
    singles: FxMap<u32, Uni>,
    ranges: Vec<(u32, u32, RangeDst)>,
    cid_singles: FxMap<u32, u32>,
    cid_ranges: Vec<(u32, u32, u32)>,
    pub use_cmap: Option<Vec<u8>>,
}

impl CMap {
    pub fn identity_2byte() -> CMap {
        CMap { codespace: vec![CodeRange { len: 2, lo: 0, hi: 0xFFFF }], ..Default::default() }
    }

    pub fn is_empty_unicode(&self) -> bool {
        self.singles.is_empty() && self.ranges.is_empty()
    }

    pub fn has_cid_map(&self) -> bool {
        !self.cid_singles.is_empty() || !self.cid_ranges.is_empty()
    }

    /// Read the next character code from `bytes`; returns (code, length).
    #[inline]
    pub fn next_code(&self, bytes: &[u8]) -> (u32, usize) {
        if self.codespace.is_empty() {
            return (bytes[0] as u32, 1);
        }
        let mut code: u32 = 0;
        for n in 1..=4usize.min(bytes.len()) {
            code = (code << 8) | bytes[n - 1] as u32;
            for r in &self.codespace {
                if r.len as usize == n && in_range(code, r, n) {
                    return (code, n);
                }
            }
        }
        // No match: use the shortest code length in the code space.
        let n = self.codespace.iter().map(|r| r.len as usize).min().unwrap_or(1).clamp(1, bytes.len().max(1));
        let n = n.min(bytes.len());
        let mut code = 0u32;
        for &b in &bytes[..n] {
            code = (code << 8) | b as u32;
        }
        (code, n.max(1))
    }

    pub fn lookup(&self, code: u32) -> Option<Uni> {
        if let Some(u) = self.singles.get(&code) {
            return Some(u.clone());
        }
        for (lo, hi, dst) in self.ranges.iter().rev() {
            if code >= *lo && code <= *hi {
                let off = code - lo;
                return match dst {
                    RangeDst::Base(units) => {
                        let mut u = units.clone();
                        if let Some(last) = u.last_mut() {
                            *last = last.wrapping_add(off as u16);
                        }
                        Uni::from_utf16(&u)
                    }
                    RangeDst::Array(items) => items.get(off as usize).cloned().flatten(),
                };
            }
        }
        None
    }

    pub fn cid(&self, code: u32) -> Option<u32> {
        if let Some(c) = self.cid_singles.get(&code) {
            return Some(*c);
        }
        for (lo, hi, base) in self.cid_ranges.iter().rev() {
            if code >= *lo && code <= *hi {
                return Some(base + (code - lo));
            }
        }
        None
    }

    /// Parse a CMap program (ToUnicode or an embedded encoding CMap).
    pub fn parse(data: &[u8]) -> CMap {
        let mut cm = CMap::default();
        let mut operands: Vec<Object> = Vec::new();
        let mut p = Parser::new(data, 0);
        loop {
            skip_ws(data, &mut p.pos);
            let Some(b) = p.peek() else { break };
            if b.is_ascii_alphabetic() {
                let kw = p.keyword();
                match kw {
                    b"endcodespacerange" => {
                        for pair in operands.chunks(2) {
                            if let [Object::String(lo), Object::String(hi)] = pair {
                                let len = lo.len().clamp(1, 4) as u8;
                                cm.codespace.push(CodeRange { len, lo: be(lo), hi: be(hi) });
                            }
                        }
                    }
                    b"endbfchar" => {
                        for pair in operands.chunks(2) {
                            if let [Object::String(src), dst] = pair {
                                if let Some(u) = dst_uni(dst) {
                                    cm.singles.insert(be(src), u);
                                }
                            }
                        }
                    }
                    b"endbfrange" => {
                        for tri in operands.chunks(3) {
                            if let [Object::String(lo), Object::String(hi), dst] = tri {
                                let (lo, hi) = (be(lo), be(hi));
                                if hi < lo || hi - lo > 0x10000 {
                                    continue;
                                }
                                match dst {
                                    Object::String(s) => {
                                        let units: Vec<u16> = s
                                            .chunks(2)
                                            .map(|c| if c.len() == 2 { u16::from_be_bytes([c[0], c[1]]) } else { c[0] as u16 })
                                            .collect();
                                        cm.ranges.push((lo, hi, RangeDst::Base(units)));
                                    }
                                    Object::Array(items) => {
                                        let v = items.iter().map(dst_uni).collect();
                                        cm.ranges.push((lo, hi, RangeDst::Array(v)));
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    b"endcidchar" => {
                        for pair in operands.chunks(2) {
                            if let [Object::String(src), Object::Int(cid)] = pair {
                                cm.cid_singles.insert(be(src), (*cid).max(0) as u32);
                            }
                        }
                    }
                    b"endcidrange" => {
                        for tri in operands.chunks(3) {
                            if let [Object::String(lo), Object::String(hi), Object::Int(cid)] = tri {
                                cm.cid_ranges.push((be(lo), be(hi), (*cid).max(0) as u32));
                            }
                        }
                    }
                    b"usecmap" => {
                        if let Some(Object::Name(n)) = operands.last() {
                            cm.use_cmap = Some(n.clone());
                        }
                    }
                    _ => {}
                }
                operands.clear();
                continue;
            }
            let save = p.pos;
            match p.parse() {
                Ok(o) => {
                    if operands.len() < 100_000 {
                        operands.push(o);
                    }
                }
                Err(_) => {
                    p.pos = save + 1;
                    while p.pos < data.len() && is_regular(data[p.pos]) {
                        p.pos += 1;
                    }
                }
            }
        }
        cm
    }
}

#[inline]
fn in_range(code: u32, r: &CodeRange, n: usize) -> bool {
    for i in 0..n {
        let shift = 8 * (n - 1 - i);
        let b = (code >> shift) & 0xFF;
        if b < (r.lo >> shift) & 0xFF || b > (r.hi >> shift) & 0xFF {
            return false;
        }
    }
    true
}

fn be(b: &[u8]) -> u32 {
    b.iter().take(4).fold(0u32, |acc, &x| (acc << 8) | x as u32)
}

fn dst_uni(o: &Object) -> Option<Uni> {
    match o {
        Object::String(s) => Uni::from_utf16be(s),
        Object::Name(n) => crate::font::glyph_name_to_unicode(std::str::from_utf8(n).ok()?),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_unicode_map() {
        let src = b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap
            1 begincodespacerange <0000> <FFFF> endcodespacerange
            2 beginbfchar <0003> <0020> <0011> <00660069> endbfchar
            2 beginbfrange <0024> <0026> <0041> <0030> <0031> [<0078> <0079>] endbfrange
            endcmap CMapName currentdict /CMap defineresource pop end end";
        let cm = CMap::parse(src);
        assert_eq!(cm.lookup(3), Some(Uni::Char(' ')));
        assert_eq!(cm.lookup(0x11), Some(Uni::Str("fi".into())));
        assert_eq!(cm.lookup(0x25), Some(Uni::Char('B')));
        assert_eq!(cm.lookup(0x31), Some(Uni::Char('y')));
        assert_eq!(cm.next_code(&[0x00, 0x24, 0x00]), (0x24, 2));
    }

    #[test]
    fn mixed_codespace() {
        let src = b"begincodespacerange <00> <80> <8140> <9FFC> endcodespacerange";
        let cm = CMap::parse(src);
        assert_eq!(cm.next_code(&[0x41, 0x81]), (0x41, 1));
        assert_eq!(cm.next_code(&[0x81, 0x40]), (0x8140, 2));
    }
}
