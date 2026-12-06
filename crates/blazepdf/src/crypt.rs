//! The standard security handler: RC4 and AES (revisions 2 to 6).

use md5::{Digest, Md5};
use sha2::{Sha256, Sha384, Sha512};

use crate::object::{Dict, Object, ObjRef};

const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08, 0x2E, 0x2E, 0x00,
    0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

const NO_METADATA: [u8; 4] = [0xff; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    None,
    Rc4,
    Aes128,
    Aes256,
}

#[derive(Clone, Debug)]
pub struct Crypt {
    key: Vec<u8>,
    stm: Method,
    strf: Method,
    pub encrypt_metadata: bool,
}

fn md5(parts: &[&[u8]]) -> [u8; 16] {
    let mut h = Md5::new();
    for p in parts {
        h.update(p);
    }
    let out = h.finalize();
    let mut r = [0u8; 16];
    r.copy_from_slice(&out[..]);
    r
}

fn method_of(cf: Option<&Dict>, name: Option<&[u8]>) -> Method {
    let Some(name) = name else { return Method::None };
    if name == b"Identity" {
        return Method::None;
    }
    let Some(filter) = cf.and_then(|cf| cf.get(name)).and_then(|o| o.as_dict()) else {
        return Method::None;
    };
    match filter.get_name(b"CFM") {
        Some(b"V2") => Method::Rc4,
        Some(b"AESV2") => Method::Aes128,
        Some(b"AESV3") => Method::Aes256,
        _ => Method::None,
    }
}

impl Crypt {
    /// Set up decryption from the /Encrypt dictionary. Tries `password` as
    /// the user password and then as the owner password.
    pub fn new(enc: &Dict, id0: &[u8], password: &[u8]) -> Result<Crypt, String> {
        if enc.get_name(b"Filter").is_some_and(|f| f != b"Standard") {
            return Err(format!(
                "unsupported security handler {}",
                String::from_utf8_lossy(enc.get_name(b"Filter").unwrap_or_default())
            ));
        }
        let v = enc.get_i64(b"V").unwrap_or(0);
        let r = enc.get_i64(b"R").unwrap_or(2);
        let o = enc.get(b"O").and_then(Object::as_str_bytes).unwrap_or_default();
        let u = enc.get(b"U").and_then(Object::as_str_bytes).unwrap_or_default();
        let p = enc.get_i64(b"P").unwrap_or(0) as i32;
        let encrypt_metadata = !matches!(enc.get(b"EncryptMetadata"), Some(Object::Bool(false)));
        let (stm, strf) = if v >= 4 {
            let cf = enc.get(b"CF").and_then(|o| o.as_dict());
            (
                method_of(cf, Some(enc.get_name(b"StmF").unwrap_or(b"Identity"))),
                method_of(cf, Some(enc.get_name(b"StrF").unwrap_or(b"Identity"))),
            )
        } else {
            (Method::Rc4, Method::Rc4)
        };
        if r >= 5 {
            let oe = enc.get(b"OE").and_then(Object::as_str_bytes).unwrap_or_default();
            let ue = enc.get(b"UE").and_then(Object::as_str_bytes).unwrap_or_default();
            let key = aes256_key(r, password, o, u, oe, ue).ok_or("wrong password")?;
            return Ok(Crypt { key, stm, strf, encrypt_metadata });
        }
        let len_bits = if v == 1 { 40 } else { enc.get_i64(b"Length").unwrap_or(40) };
        let n = ((len_bits / 8) as usize).clamp(5, 16);
        // user password first
        if let Some(key) = check_user(password, o, u, p, id0, r, n, encrypt_metadata) {
            return Ok(Crypt { key, stm, strf, encrypt_metadata });
        }
        // then as owner password: recover the user password from /O
        let mut okey = md5(&[&pad_password(password)]);
        if r >= 3 {
            for _ in 0..50 {
                okey = md5(&[&okey[..n]]);
            }
        }
        let mut user = o[..o.len().min(32)].to_vec();
        if r == 2 {
            rc4(&okey[..n], &mut user);
        } else {
            for i in (0..20u8).rev() {
                let k: Vec<u8> = okey[..n].iter().map(|b| b ^ i).collect();
                rc4(&k, &mut user);
            }
        }
        if let Some(key) = check_user(&user, o, u, p, id0, r, n, encrypt_metadata) {
            return Ok(Crypt { key, stm, strf, encrypt_metadata });
        }
        Err("wrong password".into())
    }

    fn object_key(&self, r: ObjRef, method: Method) -> Vec<u8> {
        if method == Method::Aes256 {
            return self.key.clone();
        }
        let num = r.num.to_le_bytes();
        let gen = r.gen.to_le_bytes();
        let mut parts: Vec<&[u8]> = vec![self.key.as_slice(), &num[..3], &gen[..2]];
        if method == Method::Aes128 {
            parts.push(b"sAlT");
        }
        let h = md5(&parts);
        h[..(self.key.len() + 5).min(16)].to_vec()
    }

    fn apply(&self, r: ObjRef, data: &[u8], method: Method) -> Vec<u8> {
        match method {
            Method::None => data.to_vec(),
            Method::Rc4 => {
                let mut out = data.to_vec();
                rc4(&self.object_key(r, method), &mut out);
                out
            }
            Method::Aes128 | Method::Aes256 => aes_cbc_decrypt(&self.object_key(r, method), data),
        }
    }

    pub fn decrypt_stream(&self, r: ObjRef, data: &[u8]) -> Vec<u8> {
        self.apply(r, data, self.stm)
    }

    pub fn decrypt_string(&self, r: ObjRef, data: &[u8]) -> Vec<u8> {
        self.apply(r, data, self.strf)
    }

    pub fn has_string_crypt(&self) -> bool {
        self.strf != Method::None
    }

    /// Decrypt every string inside an object in place.
    pub fn decrypt_object(&self, r: ObjRef, obj: &mut Object) {
        if self.strf == Method::None {
            return;
        }
        match obj {
            Object::String(s) => *s = self.decrypt_string(r, s),
            Object::Array(a) => a.iter_mut().for_each(|o| self.decrypt_object(r, o)),
            Object::Dict(d) => d.0.iter_mut().for_each(|(_, o)| self.decrypt_object(r, o)),
            Object::Stream(s) => s.dict.0.iter_mut().for_each(|(_, o)| self.decrypt_object(r, o)),
            _ => {}
        }
    }
}

fn pad_password(pw: &[u8]) -> [u8; 32] {
    let mut out = PAD;
    let n = pw.len().min(32);
    out[..n].copy_from_slice(&pw[..n]);
    out[n..].copy_from_slice(&PAD[..32 - n]);
    out
}

#[allow(clippy::too_many_arguments)]
fn check_user(pw: &[u8], o: &[u8], u: &[u8], p: i32, id0: &[u8], r: i64, n: usize, meta: bool) -> Option<Vec<u8>> {
    let padded = pad_password(pw);
    let pb = p.to_le_bytes();
    let mut parts: Vec<&[u8]> = vec![&padded[..], &o[..o.len().min(32)], &pb[..], id0];
    if r >= 4 && !meta {
        parts.push(&NO_METADATA);
    }
    let mut key = md5(&parts);
    if r >= 3 {
        for _ in 0..50 {
            key = md5(&[&key[..n]]);
        }
    }
    let key = key[..n].to_vec();
    if r == 2 {
        let mut t = PAD.to_vec();
        rc4(&key, &mut t);
        if u.len() >= 32 && t[..] == u[..32] {
            return Some(key);
        }
    } else {
        let mut t = md5(&[&PAD, id0]).to_vec();
        for i in 0..20u8 {
            let k: Vec<u8> = key.iter().map(|b| b ^ i).collect();
            rc4(&k, &mut t);
        }
        if u.len() >= 16 && t[..16] == u[..16] {
            return Some(key);
        }
    }
    None
}

/// Revision 5/6 key derivation (AES-256). Returns the file key.
fn aes256_key(r: i64, password: &[u8], o: &[u8], u: &[u8], oe: &[u8], ue: &[u8]) -> Option<Vec<u8>> {
    let pw = &password[..password.len().min(127)];
    if u.len() < 48 || o.len() < 48 {
        return None;
    }
    // user password
    if hash_r6(r, pw, &u[32..40], &[]) == u[..32] {
        let k = hash_r6(r, pw, &u[40..48], &[]);
        return Some(aes_cbc_decrypt_no_iv(&k, &ue[..ue.len().min(32)]));
    }
    // owner password
    if hash_r6(r, pw, &o[32..40], &u[..48]) == o[..32] {
        let k = hash_r6(r, pw, &o[40..48], &u[..48]);
        return Some(aes_cbc_decrypt_no_iv(&k, &oe[..oe.len().min(32)]));
    }
    None
}

/// Algorithm 2.A / 2.B hash.
fn hash_r6(r: i64, pw: &[u8], salt: &[u8], udata: &[u8]) -> Vec<u8> {
    let mut h = Sha256::new();
    h.update(pw);
    h.update(salt);
    h.update(udata);
    let mut k: Vec<u8> = h.finalize()[..].to_vec();
    if r < 6 {
        return k;
    }
    let mut round = 0u32;
    loop {
        let mut k1 = Vec::with_capacity((pw.len() + k.len() + udata.len()) * 64);
        for _ in 0..64 {
            k1.extend_from_slice(pw);
            k1.extend_from_slice(&k);
            k1.extend_from_slice(udata);
        }
        let aes = Aes::new(&k[..16]);
        let mut iv = [0u8; 16];
        iv.copy_from_slice(&k[16..32]);
        // AES-128-CBC encrypt, no padding (length is a multiple of 16)
        let mut e = k1;
        for block in e.chunks_mut(16) {
            for i in 0..16 {
                block[i] ^= iv[i];
            }
            let mut b = [0u8; 16];
            b.copy_from_slice(block);
            aes.encrypt_block(&mut b);
            block.copy_from_slice(&b);
            iv = b;
        }
        let sum: u32 = e[..16].iter().map(|&b| b as u32).sum();
        k = match sum % 3 {
            0 => Sha256::digest(&e)[..].to_vec(),
            1 => Sha384::digest(&e)[..].to_vec(),
            _ => Sha512::digest(&e)[..].to_vec(),
        };
        round += 1;
        let last = *e.last().unwrap_or(&0) as u32;
        if round >= 64 && last <= round - 32 {
            break;
        }
        if round > 2000 {
            break;
        }
    }
    k.truncate(32);
    k
}

pub fn rc4(key: &[u8], data: &mut [u8]) {
    if key.is_empty() {
        return;
    }
    let mut s: [u8; 256] = [0; 256];
    for (i, v) in s.iter_mut().enumerate() {
        *v = i as u8;
    }
    let mut j: u8 = 0;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    for b in data.iter_mut() {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        *b ^= s[s[i as usize].wrapping_add(s[j as usize]) as usize];
    }
}

/// AES-CBC decrypt where the first 16 bytes are the IV; strips PKCS#7 padding.
pub fn aes_cbc_decrypt(key: &[u8], data: &[u8]) -> Vec<u8> {
    if data.len() < 16 || (key.len() != 16 && key.len() != 32) {
        return Vec::new();
    }
    let aes = Aes::new(key);
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&data[..16]);
    let body = &data[16..];
    let full = body.len() / 16 * 16;
    let mut out = Vec::with_capacity(full);
    for chunk in body[..full].chunks(16) {
        let mut b = [0u8; 16];
        b.copy_from_slice(chunk);
        aes.decrypt_block(&mut b);
        for i in 0..16 {
            b[i] ^= iv[i];
        }
        out.extend_from_slice(&b);
        iv.copy_from_slice(chunk);
    }
    if let Some(&pad) = out.last() {
        let pad = pad as usize;
        if (1..=16).contains(&pad) && pad <= out.len() && out[out.len() - pad..].iter().all(|&b| b as usize == pad) {
            out.truncate(out.len() - pad);
        }
    }
    out
}

fn aes_cbc_decrypt_no_iv(key: &[u8], data: &[u8]) -> Vec<u8> {
    let aes = Aes::new(key);
    let mut iv = [0u8; 16];
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        if chunk.len() < 16 {
            break;
        }
        let mut b = [0u8; 16];
        b.copy_from_slice(chunk);
        aes.decrypt_block(&mut b);
        for i in 0..16 {
            b[i] ^= iv[i];
        }
        out.extend_from_slice(&b);
        iv.copy_from_slice(chunk);
    }
    out
}

// ---------------------------------------------------------------------------
// A small table-free AES (FIPS-197), enough for PDF decryption.

const SBOX: [u8; 256] = {
    let mut s = [0u8; 256];
    let mut p: u8 = 1;
    let mut q: u8 = 1;
    loop {
        // multiply p by 3
        p = p ^ (p << 1) ^ (if p & 0x80 != 0 { 0x1B } else { 0 });
        // divide q by 3
        q ^= q << 1;
        q ^= q << 2;
        q ^= q << 4;
        if q & 0x80 != 0 {
            q ^= 0x09;
        }
        let x = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4);
        s[p as usize] = x ^ 0x63;
        if p == 1 {
            break;
        }
    }
    s[0] = 0x63;
    s
};

const INV_SBOX: [u8; 256] = {
    let mut inv = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        inv[SBOX[i] as usize] = i as u8;
        i += 1;
    }
    inv
};

#[inline(always)]
fn xtime(b: u8) -> u8 {
    (b << 1) ^ (if b & 0x80 != 0 { 0x1B } else { 0 })
}

#[inline(always)]
fn gmul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    while b != 0 {
        if b & 1 != 0 {
            p ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    p
}

pub struct Aes {
    round_keys: Vec<[u8; 16]>,
}

impl Aes {
    pub fn new(key: &[u8]) -> Aes {
        let nk = key.len() / 4; // 4 or 8
        let nr = nk + 6;
        let total = 4 * (nr + 1);
        let mut w: Vec<[u8; 4]> = Vec::with_capacity(total);
        for i in 0..nk {
            w.push([key[4 * i], key[4 * i + 1], key[4 * i + 2], key[4 * i + 3]]);
        }
        let mut rcon: u8 = 1;
        for i in nk..total {
            let mut t = w[i - 1];
            if i % nk == 0 {
                t = [SBOX[t[1] as usize] ^ rcon, SBOX[t[2] as usize], SBOX[t[3] as usize], SBOX[t[0] as usize]];
                rcon = xtime(rcon);
            } else if nk > 6 && i % nk == 4 {
                t = [SBOX[t[0] as usize], SBOX[t[1] as usize], SBOX[t[2] as usize], SBOX[t[3] as usize]];
            }
            let prev = w[i - nk];
            w.push([prev[0] ^ t[0], prev[1] ^ t[1], prev[2] ^ t[2], prev[3] ^ t[3]]);
        }
        let round_keys = (0..=nr)
            .map(|r| {
                let mut k = [0u8; 16];
                for c in 0..4 {
                    k[4 * c..4 * c + 4].copy_from_slice(&w[4 * r + c]);
                }
                k
            })
            .collect();
        Aes { round_keys }
    }

    pub fn encrypt_block(&self, s: &mut [u8; 16]) {
        let nr = self.round_keys.len() - 1;
        add_round_key(s, &self.round_keys[0]);
        for r in 1..=nr {
            for b in s.iter_mut() {
                *b = SBOX[*b as usize];
            }
            shift_rows(s);
            if r != nr {
                mix_columns(s);
            }
            add_round_key(s, &self.round_keys[r]);
        }
    }

    pub fn decrypt_block(&self, s: &mut [u8; 16]) {
        let nr = self.round_keys.len() - 1;
        add_round_key(s, &self.round_keys[nr]);
        for r in (0..nr).rev() {
            inv_shift_rows(s);
            for b in s.iter_mut() {
                *b = INV_SBOX[*b as usize];
            }
            add_round_key(s, &self.round_keys[r]);
            if r != 0 {
                inv_mix_columns(s);
            }
        }
    }
}

#[inline(always)]
fn add_round_key(s: &mut [u8; 16], k: &[u8; 16]) {
    for i in 0..16 {
        s[i] ^= k[i];
    }
}

// state layout: s[4*c + r] (column-major, as the bytes come in)
fn shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    for c in 0..4 {
        for r in 0..4 {
            s[4 * c + r] = t[4 * ((c + r) % 4) + r];
        }
    }
}

fn inv_shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    for c in 0..4 {
        for r in 0..4 {
            s[4 * ((c + r) % 4) + r] = t[4 * c + r];
        }
    }
}

fn mix_columns(s: &mut [u8; 16]) {
    for c in 0..4 {
        let a = [s[4 * c], s[4 * c + 1], s[4 * c + 2], s[4 * c + 3]];
        s[4 * c] = xtime(a[0]) ^ (xtime(a[1]) ^ a[1]) ^ a[2] ^ a[3];
        s[4 * c + 1] = a[0] ^ xtime(a[1]) ^ (xtime(a[2]) ^ a[2]) ^ a[3];
        s[4 * c + 2] = a[0] ^ a[1] ^ xtime(a[2]) ^ (xtime(a[3]) ^ a[3]);
        s[4 * c + 3] = (xtime(a[0]) ^ a[0]) ^ a[1] ^ a[2] ^ xtime(a[3]);
    }
}

fn inv_mix_columns(s: &mut [u8; 16]) {
    for c in 0..4 {
        let a = [s[4 * c], s[4 * c + 1], s[4 * c + 2], s[4 * c + 3]];
        s[4 * c] = gmul(a[0], 14) ^ gmul(a[1], 11) ^ gmul(a[2], 13) ^ gmul(a[3], 9);
        s[4 * c + 1] = gmul(a[0], 9) ^ gmul(a[1], 14) ^ gmul(a[2], 11) ^ gmul(a[3], 13);
        s[4 * c + 2] = gmul(a[0], 13) ^ gmul(a[1], 9) ^ gmul(a[2], 14) ^ gmul(a[3], 11);
        s[4 * c + 3] = gmul(a[0], 11) ^ gmul(a[1], 13) ^ gmul(a[2], 9) ^ gmul(a[3], 14);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn sbox_values() {
        assert_eq!(SBOX[0x00], 0x63);
        assert_eq!(SBOX[0x01], 0x7c);
        assert_eq!(SBOX[0x53], 0xed);
        assert_eq!(INV_SBOX[0x63], 0x00);
    }

    #[test]
    fn aes128_fips197() {
        let key = hex("000102030405060708090a0b0c0d0e0f");
        let aes = Aes::new(&key);
        let mut b = [0u8; 16];
        b.copy_from_slice(&hex("00112233445566778899aabbccddeeff"));
        aes.encrypt_block(&mut b);
        assert_eq!(b.to_vec(), hex("69c4e0d86a7b0430d8cdb78070b4c55a"));
        aes.decrypt_block(&mut b);
        assert_eq!(b.to_vec(), hex("00112233445566778899aabbccddeeff"));
    }

    #[test]
    fn aes256_fips197() {
        let key = hex("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
        let aes = Aes::new(&key);
        let mut b = [0u8; 16];
        b.copy_from_slice(&hex("00112233445566778899aabbccddeeff"));
        aes.encrypt_block(&mut b);
        assert_eq!(b.to_vec(), hex("8ea2b7ca516745bfeafc49904b496089"));
        aes.decrypt_block(&mut b);
        assert_eq!(b.to_vec(), hex("00112233445566778899aabbccddeeff"));
    }

    #[test]
    fn rc4_vector() {
        let mut d = b"Plaintext".to_vec();
        rc4(b"Key", &mut d);
        assert_eq!(d, hex("bbf316e8d940af0ad3"));
    }
}
