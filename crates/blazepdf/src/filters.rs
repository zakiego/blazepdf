//! Stream filters. Decoders are lenient: on corrupt input they return what
//! they decoded so far instead of failing, which is what lets damaged files
//! still yield text.

use crate::object::{Dict, Object};

/// Apply one filter. Unknown or image-only filters (DCT, JPX, CCITT, JBIG2)
/// return the input unchanged.
pub fn decode(name: &[u8], data: &[u8], parms: Option<&Dict>) -> Vec<u8> {
    let out = match name {
        b"FlateDecode" | b"Fl" => flate(data),
        b"LZWDecode" | b"LZW" => {
            let early = parms.and_then(|p| p.get_i64(b"EarlyChange")).unwrap_or(1);
            lzw(data, early != 0)
        }
        b"ASCIIHexDecode" | b"AHx" => ascii_hex(data),
        b"ASCII85Decode" | b"A85" => ascii85(data),
        b"RunLengthDecode" | b"RL" => run_length(data),
        _ => return data.to_vec(),
    };
    match parms {
        Some(p) if matches!(name, b"FlateDecode" | b"Fl" | b"LZWDecode" | b"LZW") => predict(out, p),
        _ => out,
    }
}

/// Inflate zlib data, falling back to raw deflate. Keeps partial output.
pub fn flate(data: &[u8]) -> Vec<u8> {
    let zlib = inflate(data, true);
    match zlib {
        Ok(v) => v,
        Err(partial) => {
            if partial.is_empty() {
                // Maybe a raw deflate stream without the zlib header, or a
                // header we cannot read: try skipping it.
                match inflate(data, false) {
                    Ok(v) => v,
                    Err(p2) if !p2.is_empty() => p2,
                    Err(_) => {
                        if data.len() > 2 {
                            inflate(&data[2..], false).unwrap_or_else(|p| p)
                        } else {
                            Vec::new()
                        }
                    }
                }
            } else {
                partial
            }
        }
    }
}

fn inflate(data: &[u8], zlib_header: bool) -> Result<Vec<u8>, Vec<u8>> {
    use flate2::{Decompress, FlushDecompress, Status};
    let mut d = Decompress::new(zlib_header);
    let mut out: Vec<u8> = Vec::with_capacity((data.len() * 4).clamp(64, 1 << 26));
    loop {
        if out.capacity() - out.len() < 4096 {
            out.reserve(out.capacity().max(8192));
        }
        let before_in = d.total_in();
        let before_out = d.total_out();
        let input = &data[(before_in as usize).min(data.len())..];
        match d.decompress_vec(input, &mut out, FlushDecompress::None) {
            Ok(Status::StreamEnd) => return Ok(out),
            Ok(_) => {
                if d.total_in() as usize >= data.len() {
                    // All input consumed; finish what is buffered.
                    if out.capacity() - out.len() < 4096 {
                        out.reserve(8192);
                    }
                    let res = d.decompress_vec(&[], &mut out, FlushDecompress::Finish);
                    return match res {
                        Ok(_) => Ok(out),
                        Err(_) => Ok(out), // truncated stream: keep what we have
                    };
                }
                if d.total_in() == before_in && d.total_out() == before_out {
                    // no progress
                    return Err(out);
                }
            }
            Err(_) => return Err(out),
        }
    }
}

pub fn lzw(data: &[u8], early_change: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 3);
    let mut table: Vec<(u16, u8, u16)> = Vec::with_capacity(4096); // (prefix, last byte, length)
    let reset = |t: &mut Vec<(u16, u8, u16)>| {
        t.clear();
        for i in 0..256u16 {
            t.push((u16::MAX, i as u8, 1));
        }
        t.push((u16::MAX, 0, 0)); // 256 clear
        t.push((u16::MAX, 0, 0)); // 257 eod
    };
    reset(&mut table);
    let early = if early_change { 1 } else { 0 };
    let mut code_len = 9u32;
    let mut bitbuf: u32 = 0;
    let mut bits = 0u32;
    let mut prev: Option<u16> = None;
    let mut entry = Vec::new();
    let emit = |code: u16, table: &Vec<(u16, u8, u16)>, buf: &mut Vec<u8>| {
        buf.clear();
        let mut c = code;
        while c != u16::MAX {
            let (p, b, _) = table[c as usize];
            buf.push(b);
            c = p;
        }
        buf.reverse();
    };
    for &byte in data {
        bitbuf = (bitbuf << 8) | byte as u32;
        bits += 8;
        while bits >= code_len {
            let code = ((bitbuf >> (bits - code_len)) & ((1 << code_len) - 1)) as u16;
            bits -= code_len;
            if code == 256 {
                reset(&mut table);
                code_len = 9;
                prev = None;
                continue;
            }
            if code == 257 {
                return out;
            }
            match prev {
                None => {
                    if (code as usize) >= table.len() {
                        return out;
                    }
                    emit(code, &table, &mut entry);
                    out.extend_from_slice(&entry);
                }
                Some(p) => {
                    let first;
                    if (code as usize) < table.len() {
                        emit(code, &table, &mut entry);
                        first = entry[0];
                        out.extend_from_slice(&entry);
                    } else if code as usize == table.len() {
                        emit(p, &table, &mut entry);
                        first = entry[0];
                        entry.push(first);
                        out.extend_from_slice(&entry);
                    } else {
                        return out;
                    }
                    if table.len() < 4096 {
                        let plen = table[p as usize].2;
                        table.push((p, first, plen.saturating_add(1)));
                    }
                }
            }
            prev = Some(code);
            let next = table.len() as u32 + early;
            code_len = if next >= 2048 {
                12
            } else if next >= 1024 {
                11
            } else if next >= 512 {
                10
            } else {
                9
            };
        }
    }
    out
}

pub fn ascii_hex(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 2);
    let mut hi: Option<u8> = None;
    for &b in data {
        if b == b'>' {
            break;
        }
        if let Some(v) = crate::lex::hex_val(b) {
            match hi.take() {
                Some(h) => out.push(h << 4 | v),
                None => hi = Some(v),
            }
        }
    }
    if let Some(h) = hi {
        out.push(h << 4);
    }
    out
}

pub fn ascii85(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 4 / 5);
    let mut group = [0u8; 5];
    let mut n = 0;
    let mut i = 0;
    if data.starts_with(b"<~") {
        i = 2;
    }
    while i < data.len() {
        let b = data[i];
        i += 1;
        match b {
            b'~' => break,
            b'z' if n == 0 => out.extend_from_slice(&[0, 0, 0, 0]),
            b'!'..=b'u' => {
                group[n] = b - b'!';
                n += 1;
                if n == 5 {
                    let v = group.iter().fold(0u64, |acc, &g| acc * 85 + g as u64);
                    out.extend_from_slice(&(v as u32).to_be_bytes());
                    n = 0;
                }
            }
            _ => {}
        }
    }
    if n > 1 {
        for g in group.iter_mut().skip(n) {
            *g = 84;
        }
        let v = group.iter().fold(0u64, |acc, &g| acc * 85 + g as u64);
        out.extend_from_slice(&(v as u32).to_be_bytes()[..n - 1]);
    }
    out
}

pub fn run_length(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 2);
    let mut i = 0;
    while i < data.len() {
        let len = data[i];
        i += 1;
        if len == 128 {
            break;
        } else if len < 128 {
            let n = len as usize + 1;
            let end = (i + n).min(data.len());
            out.extend_from_slice(&data[i..end]);
            i = end;
        } else if i < data.len() {
            let n = 257 - len as usize;
            out.extend(std::iter::repeat_n(data[i], n));
            i += 1;
        }
    }
    out
}

/// PNG and TIFF predictors.
pub fn predict(data: Vec<u8>, parms: &Dict) -> Vec<u8> {
    let predictor = parms.get_i64(b"Predictor").unwrap_or(1);
    if predictor <= 1 {
        return data;
    }
    let colors = parms.get_i64(b"Colors").unwrap_or(1).clamp(1, 32) as usize;
    let bpc = parms.get_i64(b"BitsPerComponent").unwrap_or(8).clamp(1, 16) as usize;
    let columns = parms.get_i64(b"Columns").unwrap_or(1).clamp(1, 1 << 20) as usize;
    let bpp = (colors * bpc).div_ceil(8).max(1);
    let row_len = (colors * bpc * columns).div_ceil(8);
    if predictor == 2 {
        // TIFF predictor 2, 8-bit components only
        let mut out = data;
        if bpc == 8 {
            for row in out.chunks_mut(row_len) {
                for i in bpp..row.len() {
                    row[i] = row[i].wrapping_add(row[i - bpp]);
                }
            }
        }
        return out;
    }
    // PNG predictors: each row starts with a filter type byte.
    let mut out = Vec::with_capacity(data.len());
    let mut prev = vec![0u8; row_len];
    let mut cur = vec![0u8; row_len];
    for chunk in data.chunks(row_len + 1) {
        if chunk.is_empty() {
            break;
        }
        let ft = chunk[0];
        let src = &chunk[1..];
        cur[..src.len()].copy_from_slice(src);
        for b in cur[src.len()..].iter_mut() {
            *b = 0;
        }
        match ft {
            1 => {
                for i in bpp..row_len {
                    cur[i] = cur[i].wrapping_add(cur[i - bpp]);
                }
            }
            2 => {
                for i in 0..row_len {
                    cur[i] = cur[i].wrapping_add(prev[i]);
                }
            }
            3 => {
                for i in 0..row_len {
                    let left = if i >= bpp { cur[i - bpp] as u16 } else { 0 };
                    cur[i] = cur[i].wrapping_add(((left + prev[i] as u16) / 2) as u8);
                }
            }
            4 => {
                for i in 0..row_len {
                    let a = if i >= bpp { cur[i - bpp] as i16 } else { 0 };
                    let b = prev[i] as i16;
                    let c = if i >= bpp { prev[i - bpp] as i16 } else { 0 };
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    let pred = if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    };
                    cur[i] = cur[i].wrapping_add(pred as u8);
                }
            }
            _ => {}
        }
        out.extend_from_slice(&cur[..src.len()]);
        std::mem::swap(&mut prev, &mut cur);
    }
    out
}

/// Decode all filters of a stream dictionary over `data`.
pub fn decode_all(dict: &Dict, data: &[u8], resolve: &dyn Fn(&Object) -> Object) -> Vec<u8> {
    let filter = dict.get(b"Filter").or_else(|| dict.get(b"F")).map(resolve);
    let parms = dict.get(b"DecodeParms").or_else(|| dict.get(b"DP")).map(resolve);
    let filters: Vec<Vec<u8>> = match &filter {
        Some(Object::Name(n)) => vec![n.clone()],
        Some(Object::Array(a)) => a.iter().filter_map(|o| resolve(o).as_name().map(|n| n.to_vec())).collect(),
        _ => Vec::new(),
    };
    if filters.is_empty() {
        return data.to_vec();
    }
    let parm_at = |i: usize| -> Option<Dict> {
        match &parms {
            Some(Object::Dict(d)) if i == 0 => Some(d.clone()),
            Some(Object::Array(a)) => a.get(i).map(resolve).and_then(|o| o.as_dict().cloned()),
            _ => None,
        }
    };
    let mut cur: Option<Vec<u8>> = None;
    for (i, f) in filters.iter().enumerate() {
        if f.as_slice() == b"Crypt" {
            continue;
        }
        let p = parm_at(i);
        let input: &[u8] = cur.as_deref().unwrap_or(data);
        let next = decode(f, input, p.as_ref());
        cur = Some(next);
    }
    cur.unwrap_or_else(|| data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flate_roundtrip_and_truncation() {
        use flate2::{Compression, write::ZlibEncoder};
        use std::io::Write;
        let text: Vec<u8> = (0..20000).map(|i| (i % 251) as u8).collect();
        let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
        e.write_all(&text).unwrap();
        let z = e.finish().unwrap();
        assert_eq!(flate(&z), text);
        let partial = flate(&z[..z.len() / 2]);
        assert!(!partial.is_empty() && text.starts_with(&partial));
    }

    #[test]
    fn ascii85_basic() {
        assert_eq!(ascii85(b"87cURD]j7BEbo80~>"), b"Hello world!");
        assert_eq!(ascii85(b"z~>"), vec![0, 0, 0, 0]);
    }

    #[test]
    fn ascii_hex_basic() {
        assert_eq!(ascii_hex(b"48 69>"), b"Hi");
    }

    #[test]
    fn run_length_basic() {
        assert_eq!(run_length(&[2, b'a', b'b', b'c', 254, b'x', 128]), b"abcxxx");
    }

    #[test]
    fn lzw_spec_example() {
        // Example from the PDF spec, 7.4.4.2
        let data = [0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01];
        assert_eq!(lzw(&data, true), vec![45, 45, 45, 45, 45, 65, 45, 45, 45, 66]);
    }

    #[test]
    fn png_up_predictor() {
        let mut parms = Dict::new();
        parms.set(b"Predictor", Object::Int(12));
        parms.set(b"Columns", Object::Int(3));
        let data = vec![0, 1, 2, 3, 2, 1, 1, 1];
        assert_eq!(predict(data, &parms), vec![1, 2, 3, 2, 3, 4]);
    }
}
