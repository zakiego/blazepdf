//! Document loading: cross-reference tables, object access, recovery of
//! damaged files, object streams, decryption and the page tree.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use crate::crypt::Crypt;
use crate::error::{Error, Result, parse_err};
use crate::filters;
use crate::lex::skip_ws;
use crate::object::*;
use crate::parser::Parser;
use crate::repeats::Edge;
use crate::structure::{self, StructTree};
use crate::text::PageRuns;

/// Pages read only for their edge lines whose runs a document keeps, at most.
const AHEAD_PAGES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum XrefEntry {
    Free,
    Offset(usize, u16),
    Compressed(u32, u32),
}

enum Source {
    #[cfg(feature = "mmap")]
    Mmap(memmap2::Mmap),
    Bytes(Vec<u8>),
}

impl Source {
    #[inline]
    fn bytes(&self) -> &[u8] {
        match self {
            #[cfg(feature = "mmap")]
            Source::Mmap(m) => m,
            Source::Bytes(v) => v,
        }
    }
}

pub(crate) struct ObjStm {
    pub(crate) data: Vec<u8>,
    /// (object number, absolute offset in `data`)
    pub(crate) entries: Vec<(u32, usize)>,
    /// Where each entry's object ends: the next larger offset of the stream,
    /// or the end of `data`.
    pub(crate) ends: Vec<usize>,
}

/// Where the unparsed bytes of an object's value start.
pub(crate) enum Raw {
    /// In a decoded (and decrypted) object stream, from the first offset to
    /// the second (where the next object of the stream starts).
    Stm(Arc<ObjStm>, usize, usize),
    /// In the file, at this offset (after `n g obj`).
    File(usize),
    /// Not found where the cross-reference data says: parse it instead.
    None,
}

/// A page with its inherited attributes resolved.
#[derive(Clone, Debug)]
pub struct PageInfo {
    pub dict: Dict,
    pub obj: Option<ObjRef>,
    pub resources: Option<Dict>,
    pub media_box: [f64; 4],
    pub rotate: i32,
}

thread_local! {
    static LOAD_DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// An open PDF document. Cheap to share between threads (`Send + Sync`).
pub struct Document {
    src: Source,
    xref: Vec<XrefEntry>,
    trailer: Dict,
    cache: Vec<OnceLock<Arc<Object>>>,
    objstms: Mutex<HashMap<u32, Arc<ObjStm>>>,
    scan_index: OnceLock<HashMap<u32, XrefEntry>>,
    crypt: Option<Crypt>,
    encrypt_ref: Option<ObjRef>,
    pages: OnceLock<Vec<PageInfo>>,
    structure: OnceLock<Option<StructTree>>,
    /// The edge lines of each page, filled when `page_text` reads a page's
    /// runs. A whole-document extraction holds its own and drops them as it
    /// goes.
    edges: OnceLock<Vec<OnceLock<Edge>>>,
    /// Runs of pages read only for their edge lines, kept for when the page
    /// itself is read: at most [`AHEAD_PAGES`].
    ahead: Mutex<Vec<(usize, PageRuns)>>,
    pub(crate) fonts: Mutex<HashMap<ObjRef, Arc<crate::font::Font>>>,
    header_offset: usize,
    recovered: bool,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document").field("objects", &self.xref.len()).field("encrypted", &self.crypt.is_some()).finish()
    }
}

impl Document {
    /// Open a file. Uses a memory map when the `mmap` feature is on.
    pub fn open(path: impl AsRef<Path>) -> Result<Document> {
        Self::open_with_password(path, b"")
    }

    pub fn open_with_password(path: impl AsRef<Path>, password: &[u8]) -> Result<Document> {
        let file = std::fs::File::open(path.as_ref())?;
        #[cfg(feature = "mmap")]
        {
            let len = file.metadata()?.len();
            if len > 0 {
                // SAFETY: the map is read-only; like every mmap-based reader we
                // assume the file is not truncated while it is open.
                let map = unsafe { memmap2::Mmap::map(&file)? };
                return Self::load(Source::Mmap(map), password);
            }
        }
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut &file, &mut bytes)?;
        Self::load(Source::Bytes(bytes), password)
    }

    /// Load from an in-memory buffer.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Document> {
        Self::load(Source::Bytes(bytes), b"")
    }

    pub fn from_bytes_with_password(bytes: Vec<u8>, password: &[u8]) -> Result<Document> {
        Self::load(Source::Bytes(bytes), password)
    }

    fn load(src: Source, password: &[u8]) -> Result<Document> {
        let data = src.bytes();
        let header_offset = memchr::memmem::find(&data[..data.len().min(1024)], b"%PDF-").unwrap_or(0);
        let (mut xref, mut trailer, mut recovered) = match read_xref_chain(data, header_offset) {
            Ok((x, t)) if t.get(b"Root").is_some() => (x, t, false),
            _ => {
                let (x, t) = reconstruct(data)?;
                (x, t, true)
            }
        };
        if trailer.get(b"Root").is_none() {
            let (x, t) = reconstruct(data)?;
            xref = x;
            trailer = t;
            recovered = true;
        }
        let n = xref.len();
        let mut doc = Document {
            src,
            xref,
            trailer,
            cache: (0..n).map(|_| OnceLock::new()).collect(),
            objstms: Mutex::new(HashMap::new()),
            scan_index: OnceLock::new(),
            crypt: None,
            encrypt_ref: None,
            pages: OnceLock::new(),
            structure: OnceLock::new(),
            edges: OnceLock::new(),
            ahead: Mutex::new(Vec::new()),
            fonts: Mutex::new(HashMap::new()),
            header_offset,
            recovered,
        };
        // A catalog that does not resolve means the xref lied: rebuild.
        if !doc.recovered && doc.catalog().is_none() {
            if let Ok((x, t)) = reconstruct(doc.data()) {
                doc.cache = (0..x.len()).map(|_| OnceLock::new()).collect();
                doc.xref = x;
                if t.get(b"Root").is_some() {
                    doc.trailer = t;
                }
                doc.recovered = true;
            }
        }
        doc.setup_encryption(password)?;
        Ok(doc)
    }

    fn setup_encryption(&mut self, password: &[u8]) -> Result<()> {
        let Some(enc_obj) = self.trailer.get(b"Encrypt").cloned() else {
            return Ok(());
        };
        self.encrypt_ref = enc_obj.as_ref();
        let enc = self.resolve(&enc_obj);
        let Some(enc) = enc.as_dict() else {
            return Ok(());
        };
        let id0 = match self.trailer.get(b"ID").map(|o| self.resolve(o)) {
            Some(id) => id.as_array().and_then(|a| a.first()).and_then(|o| o.as_str_bytes()).unwrap_or_default().to_vec(),
            None => Vec::new(),
        };
        let crypt = Crypt::new(enc, &id0, password).map_err(Error::Encrypted)?;
        self.crypt = Some(crypt);
        // Objects parsed before the key was known hold encrypted strings.
        self.cache = (0..self.xref.len()).map(|_| OnceLock::new()).collect();
        self.objstms = Mutex::new(HashMap::new());
        Ok(())
    }

    #[inline]
    pub(crate) fn data(&self) -> &[u8] {
        self.src.bytes()
    }

    pub fn trailer(&self) -> &Dict {
        &self.trailer
    }

    pub fn is_encrypted(&self) -> bool {
        self.crypt.is_some()
    }

    /// True when the cross-reference data was broken and had to be rebuilt.
    pub fn was_recovered(&self) -> bool {
        self.recovered
    }

    /// Whether object `num` is held in the object cache.
    #[cfg(test)]
    pub(crate) fn cached(&self, num: u32) -> bool {
        self.cache.get(num as usize).is_some_and(|c| c.get().is_some())
    }

    /// Fetch an indirect object. Missing objects are `Null`.
    pub fn get(&self, r: ObjRef) -> Arc<Object> {
        let idx = r.num as usize;
        if let Some(cell) = self.cache.get(idx) {
            if let Some(o) = cell.get() {
                return o.clone();
            }
        }
        let depth = LOAD_DEPTH.with(|d| {
            let v = d.get() + 1;
            d.set(v);
            v
        });
        let obj = if depth > 48 { Object::Null } else { self.load_object(r).unwrap_or(Object::Null) };
        LOAD_DEPTH.with(|d| d.set(d.get() - 1));
        let obj = Arc::new(obj);
        if let Some(cell) = self.cache.get(idx) {
            let _ = cell.set(obj.clone());
            if let Some(o) = cell.get() {
                return o.clone();
            }
        }
        obj
    }

    /// Like [`Document::get`], without keeping the object: for one walk over
    /// many objects that are never read again (the structure tree).
    pub(crate) fn get_uncached(&self, r: ObjRef) -> Arc<Object> {
        if let Some(o) = self.cache.get(r.num as usize).and_then(|c| c.get()) {
            return o.clone();
        }
        Arc::new(self.load_object_bounded(r, true).unwrap_or(Object::Null))
    }

    /// Where the unparsed value of object `r` starts. `last` holds the object
    /// stream of the previous call, so a run of objects from one stream takes
    /// no lock.
    pub(crate) fn raw(&self, r: ObjRef, last: &mut Option<(u32, Arc<ObjStm>)>) -> Raw {
        match self.xref.get(r.num as usize).copied() {
            Some(XrefEntry::Compressed(stm, idx)) => {
                let s = match last {
                    Some((n, s)) if *n == stm => s.clone(),
                    _ => {
                        let Ok(s) = self.objstm(stm) else { return Raw::None };
                        *last = Some((stm, s.clone()));
                        s
                    }
                };
                match s.entries.get(idx as usize) {
                    Some(&(n, off)) if n == r.num && off < s.data.len() => {
                        let end = s.ends[idx as usize];
                        Raw::Stm(s, off, end)
                    }
                    _ => Raw::None,
                }
            }
            Some(XrefEntry::Offset(off, _)) => {
                let at = |off: usize| -> Option<usize> {
                    let mut p = Parser::new(self.data(), off);
                    p.skip_ws();
                    if p.uint() != Some(r.num as u64) {
                        return None;
                    }
                    p.skip_ws();
                    p.uint()?;
                    p.skip_ws();
                    (p.keyword() == b"obj").then_some(p.pos)
                };
                if off >= self.data().len() {
                    return Raw::None;
                }
                match at(off).or_else(|| if self.header_offset > 0 { at(off + self.header_offset) } else { None }) {
                    Some(pos) => Raw::File(pos),
                    None => Raw::None,
                }
            }
            _ => Raw::None,
        }
    }

    /// Object streams decoded so far.
    pub(crate) fn objstm_keys(&self) -> Vec<u32> {
        self.objstms.lock().unwrap().keys().copied().collect()
    }

    /// Forget every decoded object stream but `keep`.
    /// Forget the decoded object streams `nums`.
    pub(crate) fn objstm_forget(&self, nums: &[u32]) {
        let mut m = self.objstms.lock().unwrap();
        for n in nums {
            m.remove(n);
        }
    }

    /// The structure tree, read once on first use: `None` when there is
    /// none, when a cap was hit or when reading it failed. Whatever
    /// `/MarkInfo` says.
    pub(crate) fn struct_tree(&self) -> Option<&StructTree> {
        self.structure
            .get_or_init(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| structure::read(self))).ok().flatten())
            .as_ref()
    }

    /// The structure tree of a tagged file, when its tags can be used:
    /// `/MarkInfo` has `/Marked true` and no `/Suspects true`, and the tree
    /// was read whole. The first call walks the whole tree.
    pub fn structure(&self) -> Option<&StructTree> {
        self.struct_tree().filter(|t| t.marked && !t.suspects)
    }

    /// True when the file is tagged: see [`Document::structure`].
    pub fn is_tagged(&self) -> bool {
        self.structure().is_some()
    }

    /// Resolve a reference (following chains); other objects pass through.
    pub fn resolve(&self, o: &Object) -> Object {
        match o {
            Object::Ref(r) => {
                let mut cur = self.get(*r);
                for _ in 0..8 {
                    match &*cur {
                        Object::Ref(r2) => cur = self.get(*r2),
                        _ => break,
                    }
                }
                (*cur).clone()
            }
            other => other.clone(),
        }
    }

    /// Resolve without cloning when the object is direct.
    pub fn resolve_arc(&self, o: &Object) -> Arc<Object> {
        match o {
            Object::Ref(r) => {
                let mut cur = self.get(*r);
                for _ in 0..8 {
                    match &*cur {
                        Object::Ref(r2) => {
                            let next = self.get(*r2);
                            cur = next;
                        }
                        _ => break,
                    }
                }
                cur
            }
            other => Arc::new(other.clone()),
        }
    }

    /// Resolve a dictionary entry.
    pub fn dict_get(&self, d: &Dict, key: &[u8]) -> Option<Object> {
        d.get(key).map(|o| self.resolve(o)).filter(|o| !o.is_null())
    }

    fn load_object(&self, r: ObjRef) -> Result<Object> {
        self.load_object_bounded(r, false)
    }

    /// `bounded`: an object of an object stream is read only up to the next
    /// object's offset (the structure walk, which must not read a damaged
    /// element into the next one).
    fn load_object_bounded(&self, r: ObjRef, bounded: bool) -> Result<Object> {
        match self.xref.get(r.num as usize).copied() {
            Some(XrefEntry::Offset(off, _)) => match self.parse_at(off, r.num) {
                Ok(o) => Ok(o),
                Err(_) => self.load_from_scan(r, bounded),
            },
            Some(XrefEntry::Compressed(stm, idx)) => match self.load_compressed(stm, idx, r.num, bounded) {
                Ok(o) => Ok(o),
                Err(_) => self.load_from_scan(r, bounded),
            },
            Some(XrefEntry::Free) => Ok(Object::Null),
            None => self.load_from_scan(r, bounded),
        }
    }

    fn load_from_scan(&self, r: ObjRef, bounded: bool) -> Result<Object> {
        let idx = self.scan_index.get_or_init(|| scan_objects(self.data()).0);
        match idx.get(&r.num).copied() {
            Some(XrefEntry::Offset(off, _)) => self.parse_at(off, r.num),
            Some(XrefEntry::Compressed(stm, i)) => self.load_compressed(stm, i, r.num, bounded),
            _ => Ok(Object::Null),
        }
    }

    fn parse_at(&self, off: usize, expect: u32) -> Result<Object> {
        let data = self.data();
        let try_at = |pos: usize| -> Result<(ObjRef, Object)> {
            if pos >= data.len() {
                return parse_err("offset out of range");
            }
            let length_of = |lr: ObjRef| -> Option<i64> {
                let o = self.get(lr);
                o.as_i64()
            };
            Parser::new(data, pos).parse_indirect(&length_of)
        };
        let res = match try_at(off) {
            Ok((r, o)) if r.num == expect => Ok((r, o)),
            _ if self.header_offset > 0 => try_at(off + self.header_offset),
            other => other,
        };
        let (r, mut obj) = res?;
        if r.num != expect {
            return parse_err("object number mismatch");
        }
        if let Some(c) = &self.crypt {
            if Some(r) != self.encrypt_ref && !matches!(&obj, Object::Stream(s) if s.dict.is_type(b"XRef")) {
                c.decrypt_object(r, &mut obj);
            }
        }
        Ok(obj)
    }

    fn objstm(&self, num: u32) -> Result<Arc<ObjStm>> {
        if let Some(s) = self.objstms.lock().unwrap().get(&num) {
            return Ok(s.clone());
        }
        let obj = self.get(ObjRef::new(num, 0));
        let Some(stream) = obj.as_stream() else {
            return parse_err("object stream missing");
        };
        let data = self.decode_stream(stream);
        let n = stream.dict.get(b"N").map(|o| self.resolve(o)).and_then(|o| o.as_i64()).unwrap_or(0).max(0) as usize;
        let first = stream.dict.get(b"First").map(|o| self.resolve(o)).and_then(|o| o.as_i64()).unwrap_or(0).max(0) as usize;
        let mut entries = Vec::with_capacity(n.min(100_000));
        let mut p = Parser::new(&data, 0);
        for _ in 0..n {
            p.skip_ws();
            let Some(objnum) = p.uint() else { break };
            p.skip_ws();
            let Some(off) = p.uint() else { break };
            entries.push((objnum as u32, first + off as usize));
        }
        let mut offsets: Vec<usize> = entries.iter().map(|e| e.1).collect();
        offsets.sort_unstable();
        let ends = entries
            .iter()
            .map(|e| match offsets.partition_point(|&o| o <= e.1) {
                i if i < offsets.len() => offsets[i].min(data.len()),
                _ => data.len(),
            })
            .collect();
        let s = Arc::new(ObjStm { data, entries, ends });
        self.objstms.lock().unwrap().insert(num, s.clone());
        Ok(s)
    }

    fn load_compressed(&self, stm: u32, idx: u32, expect: u32, bounded: bool) -> Result<Object> {
        let s = self.objstm(stm)?;
        let i = match s.entries.get(idx as usize) {
            Some(&(n, _)) if n == expect => idx as usize,
            _ => match s.entries.iter().position(|(n, _)| *n == expect) {
                Some(i) => i,
                None => return parse_err("object not in object stream"),
            },
        };
        let (off, end) = (s.entries[i].1, s.ends[i]);
        if off >= s.data.len() {
            return parse_err("object stream offset out of range");
        }
        // The structure walk reads up to the next object of the stream, so a
        // damaged element isn't read into it. Everything else reads to the end
        // of the value: an index whose next offset is too small would cut a
        // good object short (review-2-2 finding 6), and a page lost that way
        // is lost for every order.
        let data = if bounded { &s.data[..end] } else { &s.data[..] };
        Parser::new(data, off).parse()
    }

    /// Raw (still encoded) stream bytes, decrypted.
    pub fn stream_raw<'a>(&'a self, s: &'a Stream) -> std::borrow::Cow<'a, [u8]> {
        let raw: &[u8] = match &s.data {
            StreamData::Range(a, b) => {
                let d = self.data();
                &d[(*a).min(d.len())..(*b).min(d.len())]
            }
            StreamData::Owned(v) => v.as_slice(),
        };
        if let (Some(c), Some(owner), StreamData::Range(..)) = (&self.crypt, s.owner, &s.data) {
            let skip = s.dict.is_type(b"XRef")
                || (!c.encrypt_metadata && s.dict.is_type(b"Metadata"))
                || is_identity_crypt(&s.dict);
            if !skip {
                return std::borrow::Cow::Owned(c.decrypt_stream(owner, raw));
            }
        }
        std::borrow::Cow::Borrowed(raw)
    }

    /// Decrypt and decode a stream.
    pub fn decode_stream(&self, s: &Stream) -> Vec<u8> {
        let raw = self.stream_raw(s);
        filters::decode_all(&s.dict, &raw, &|o| self.resolve(o))
    }

    pub fn catalog(&self) -> Option<Dict> {
        let root = self.trailer.get(b"Root")?;
        self.resolve(root).as_dict().cloned()
    }

    /// Document information dictionary entries as text.
    pub fn info(&self) -> Vec<(String, String)> {
        let Some(info) = self.trailer.get(b"Info").map(|o| self.resolve(o)) else {
            return Vec::new();
        };
        let Some(d) = info.as_dict() else { return Vec::new() };
        d.iter()
            .filter_map(|(k, v)| {
                let v = self.resolve(v);
                let s = v.as_str_bytes().map(decode_text_string)?;
                Some((String::from_utf8_lossy(k).into_owned(), s))
            })
            .collect()
    }

    /// Number of pages. Uses the page tree's /Count when it looks sane,
    /// without loading every page.
    pub fn page_count(&self) -> usize {
        if let Some(p) = self.pages.get() {
            return p.len();
        }
        if !self.recovered {
            if let Some(cat) = self.catalog() {
                if let Some(pages) = self.dict_get(&cat, b"Pages") {
                    if let Some(c) = pages.as_dict().and_then(|d| self.dict_get(d, b"Count")).and_then(|o| o.as_i64()) {
                        if c > 0 && (c as usize) < self.xref.len().max(1) * 2 {
                            return c as usize;
                        }
                    }
                }
            }
        }
        self.pages().len()
    }

    /// The edge lines of page `index` (see [`crate::repeats`]). The first
    /// time, read from the page's runs, which are kept for when the page
    /// itself is read. A page whose runs can't be read has none.
    pub(crate) fn edge(&self, index: usize) -> &Edge {
        self.edge_slot(index).get_or_init(|| {
            let runs = crate::read_runs(self, index);
            let edge = self.edge_of(index, runs.as_ref());
            if let Some(runs) = runs {
                let mut ahead = self.ahead.lock().unwrap_or_else(|e| e.into_inner());
                // drop the page furthest from this one: a loop that reaches
                // it later reads it again, but a loop near here needs the rest
                if ahead.len() >= AHEAD_PAGES {
                    if let Some(k) = (0..ahead.len()).max_by_key(|&k| (ahead[k].0.abs_diff(index), std::cmp::Reverse(ahead[k].0))) {
                        ahead.swap_remove(k);
                    }
                }
                ahead.push((index, runs));
            }
            edge
        })
    }

    /// Keep the edge lines of page `index` from its runs, just read.
    pub(crate) fn fill_edge(&self, index: usize, runs: Option<&PageRuns>) {
        self.edge_slot(index).get_or_init(|| self.edge_of(index, runs));
    }

    /// The runs of page `index` when they were read ahead for its edge lines.
    pub(crate) fn take_ahead(&self, index: usize) -> Option<PageRuns> {
        let mut ahead = self.ahead.lock().unwrap_or_else(|e| e.into_inner());
        let k = ahead.iter().position(|(i, _)| *i == index)?;
        Some(ahead.swap_remove(k).1)
    }

    fn edge_slot(&self, index: usize) -> &OnceLock<Edge> {
        &self.edges.get_or_init(|| (0..self.pages().len()).map(|_| OnceLock::new()).collect())[index]
    }

    pub(crate) fn edge_of(&self, index: usize, runs: Option<&PageRuns>) -> Edge {
        let b = self.pages()[index].media_box;
        let width = (b[2] - b[0]).abs() as f32;
        let left = b[0].min(b[2]) as f32;
        let empty = || Edge { width, ..Edge::default() };
        let e = match runs {
            Some(runs) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::repeats::edge(runs, width))).unwrap_or_else(|_| empty()),
            None => empty(),
        };
        Edge { left, ..e }
    }

    /// All pages in order, with inherited attributes.
    pub fn pages(&self) -> &[PageInfo] {
        self.pages.get_or_init(|| {
            let mut pages = self.walk_page_tree();
            if pages.is_empty() {
                pages = self.pages_from_scan();
            }
            pages
        })
    }

    fn walk_page_tree(&self) -> Vec<PageInfo> {
        let mut out = Vec::new();
        let Some(cat) = self.catalog() else { return out };
        let Some(root) = cat.get(b"Pages") else { return out };
        struct Inh {
            resources: Option<Dict>,
            media_box: Option<[f64; 4]>,
            rotate: Option<i32>,
        }
        let mut seen: HashSet<ObjRef> = HashSet::new();
        // explicit stack of (node, inherited); children pushed in reverse
        let mut stack: Vec<(Object, Arc<Inh>)> =
            vec![(root.clone(), Arc::new(Inh { resources: None, media_box: None, rotate: None }))];
        while let Some((node_ref, inh)) = stack.pop() {
            let r = node_ref.as_ref();
            if let Some(r) = r {
                if !seen.insert(r) {
                    continue;
                }
            }
            let node = self.resolve_arc(&node_ref);
            let Some(d) = node.as_dict() else { continue };
            let kids = d.get(b"Kids").map(|k| self.resolve(k));
            let is_pages = d.is_type(b"Pages") || (kids.is_some() && !d.is_type(b"Page"));
            let resources = match d.get(b"Resources") {
                Some(res) => self.resolve(res).as_dict().cloned().or_else(|| inh.resources.clone()),
                None => inh.resources.clone(),
            };
            let media_box = d.get(b"MediaBox").and_then(|m| self.rect(m)).or(inh.media_box);
            let rotate = d.get(b"Rotate").map(|o| self.resolve(o)).and_then(|o| o.as_i64()).map(|v| v as i32).or(inh.rotate);
            if is_pages {
                let inh2 = Arc::new(Inh { resources, media_box, rotate });
                if let Some(Object::Array(kids)) = kids {
                    for k in kids.iter().rev() {
                        stack.push((k.clone(), inh2.clone()));
                    }
                }
            } else {
                out.push(PageInfo {
                    dict: d.clone(),
                    obj: r,
                    resources,
                    media_box: media_box.unwrap_or([0.0, 0.0, 612.0, 792.0]),
                    rotate: rotate.unwrap_or(0),
                });
            }
            if out.len() > 10_000_000 {
                break;
            }
        }
        out
    }

    /// Last resort for damaged files: every /Type /Page object, in object order.
    fn pages_from_scan(&self) -> Vec<PageInfo> {
        let idx = self.scan_index.get_or_init(|| scan_objects(self.data()).0);
        let mut nums: Vec<u32> = idx.keys().copied().collect();
        for (n, e) in self.xref.iter().enumerate() {
            if !matches!(e, XrefEntry::Free) {
                nums.push(n as u32);
            }
        }
        nums.sort_unstable();
        nums.dedup();
        let mut out = Vec::new();
        for n in nums {
            let r = ObjRef::new(n, 0);
            let o = self.get(r);
            if let Some(d) = o.as_dict() {
                if d.is_type(b"Page") {
                    let resources = d.get(b"Resources").and_then(|x| self.resolve(x).as_dict().cloned());
                    let media_box = d.get(b"MediaBox").and_then(|m| self.rect(m)).unwrap_or([0.0, 0.0, 612.0, 792.0]);
                    out.push(PageInfo { dict: d.clone(), obj: Some(r), resources, media_box, rotate: 0 });
                }
            }
        }
        out
    }

    fn rect(&self, o: &Object) -> Option<[f64; 4]> {
        let o = self.resolve(o);
        let a = o.as_array()?;
        if a.len() < 4 {
            return None;
        }
        let mut r = [0.0; 4];
        for (i, v) in a.iter().take(4).enumerate() {
            r[i] = self.resolve(v).as_f64()?;
        }
        Some([r[0].min(r[2]), r[1].min(r[3]), r[0].max(r[2]), r[1].max(r[3])])
    }

    /// Decoded content stream of a page (all parts concatenated).
    pub fn page_content(&self, page: &PageInfo) -> Vec<u8> {
        let Some(c) = page.dict.get(b"Contents") else { return Vec::new() };
        let c = self.resolve_arc(c);
        match &*c {
            Object::Stream(s) => self.decode_stream(s),
            Object::Array(parts) => {
                let mut out = Vec::new();
                for p in parts {
                    let p = self.resolve_arc(p);
                    if let Some(s) = p.as_stream() {
                        out.extend_from_slice(&self.decode_stream(s));
                        out.push(b'\n');
                    }
                }
                out
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn xref_len(&self) -> usize {
        self.xref.len()
    }
}

fn is_identity_crypt(d: &Dict) -> bool {
    match d.get(b"Filter") {
        Some(Object::Name(n)) => n.as_slice() == b"Crypt",
        Some(Object::Array(a)) => a.first().and_then(|o| o.as_name()) == Some(&b"Crypt"[..]),
        _ => false,
    }
}

/// Decode a PDF text string (UTF-16BE with BOM, UTF-8 with BOM, or PDFDocEncoding).
pub fn decode_text_string(b: &[u8]) -> String {
    if b.len() >= 2 && b[0] == 0xFE && b[1] == 0xFF {
        let units: Vec<u16> = b[2..].chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    if b.len() >= 3 && b[..3] == [0xEF, 0xBB, 0xBF] {
        return String::from_utf8_lossy(&b[3..]).into_owned();
    }
    b.iter().map(|&c| crate::font::pdfdoc_char(c)).collect()
}

// ---------------------------------------------------------------------------
// Cross-reference loading

fn find_startxref(d: &[u8]) -> Option<usize> {
    let tail_start = d.len().saturating_sub(64 * 1024);
    let pos = memchr::memmem::rfind(&d[tail_start..], b"startxref")? + tail_start;
    let mut p = pos + 9;
    skip_ws(d, &mut p);
    let mut v: usize = 0;
    let start = p;
    while p < d.len() && d[p].is_ascii_digit() {
        v = v.checked_mul(10)?.checked_add((d[p] - b'0') as usize)?;
        p += 1;
    }
    if p == start { None } else { Some(v) }
}

fn read_xref_chain(d: &[u8], header_offset: usize) -> Result<(Vec<XrefEntry>, Dict)> {
    let start = find_startxref(d).ok_or_else(|| Error::Parse("no startxref".into()))?;
    let mut entries: Vec<Option<XrefEntry>> = Vec::new();
    let mut trailer: Option<Dict> = None;
    let mut next = Some(start);
    let mut visited = HashSet::new();
    while let Some(mut off) = next.take() {
        if !visited.insert(off) || visited.len() > 512 {
            break;
        }
        if off >= d.len() || !looks_like_xref(d, off) {
            if looks_like_xref(d, off + header_offset) {
                off += header_offset;
            } else if let Some(fixed) = search_xref_near(d, off) {
                off = fixed;
            } else {
                return parse_err("startxref points nowhere");
            }
        }
        let section_trailer = if d[off..].starts_with(b"xref") {
            read_xref_table(d, off, &mut entries)?
        } else {
            read_xref_stream(d, off, &mut entries)?
        };
        // Hybrid files: /XRefStm has entries the table omits.
        if let Some(stm) = section_trailer.get_i64(b"XRefStm") {
            if stm > 0 && (stm as usize) < d.len() {
                let _ = read_xref_stream(d, stm as usize, &mut entries);
            }
        }
        if let Some(prev) = section_trailer.get_i64(b"Prev") {
            if prev >= 0 {
                next = Some(prev as usize);
            }
        }
        if trailer.is_none() {
            trailer = Some(section_trailer);
        } else if let Some(t) = trailer.as_mut() {
            // older trailers only fill in what newer ones lack
            for (k, v) in section_trailer.0 {
                if !t.contains(&k) && k.as_slice() != b"Prev" && k.as_slice() != b"XRefStm" {
                    t.0.push((k, v));
                }
            }
        }
    }
    let trailer = trailer.ok_or_else(|| Error::Parse("no trailer".into()))?;
    let size = trailer.get_i64(b"Size").unwrap_or(0).clamp(0, 50_000_000) as usize;
    let mut out: Vec<XrefEntry> = entries.into_iter().map(|e| e.unwrap_or(XrefEntry::Free)).collect();
    if out.len() < size {
        out.resize(size, XrefEntry::Free);
    }
    Ok((out, trailer))
}

fn looks_like_xref(d: &[u8], off: usize) -> bool {
    if off >= d.len() {
        return false;
    }
    let s = &d[off..];
    if s.starts_with(b"xref") {
        return true;
    }
    // "N G obj"
    let mut p = Parser::new(d, off);
    p.uint().is_some() && {
        p.skip_ws();
        p.uint().is_some()
    } && {
        p.skip_ws();
        p.keyword() == b"obj"
    }
}

fn search_xref_near(d: &[u8], off: usize) -> Option<usize> {
    let lo = off.saturating_sub(1024).min(d.len());
    let hi = (off + 1024).min(d.len());
    memchr::memmem::find(&d[lo..hi], b"xref").map(|p| lo + p).filter(|&p| p == 0 || !d[p - 1].is_ascii_alphabetic())
}

fn set_entry(entries: &mut Vec<Option<XrefEntry>>, num: usize, e: XrefEntry) {
    if num > 50_000_000 {
        return;
    }
    if entries.len() <= num {
        entries.resize(num + 1, None);
    }
    if entries[num].is_none() {
        entries[num] = Some(e);
    }
}

fn read_xref_table(d: &[u8], off: usize, entries: &mut Vec<Option<XrefEntry>>) -> Result<Dict> {
    let mut p = Parser::new(d, off + 4);
    loop {
        p.skip_ws();
        if p.starts_with(b"trailer") {
            p.pos += 7;
            p.skip_ws();
            if p.starts_with(b"<<") {
                return p.parse_dict(0);
            }
            return parse_err("bad trailer");
        }
        let Some(first) = p.uint() else {
            // Some writers omit "trailer"; look for the dictionary.
            if p.starts_with(b"<<") {
                return p.parse_dict(0);
            }
            return parse_err("bad xref subsection");
        };
        p.skip_ws();
        let Some(count) = p.uint() else { return parse_err("bad xref subsection count") };
        let mut first = first as usize;
        for i in 0..count as usize {
            p.skip_ws();
            let Some(offset) = p.uint() else { break };
            p.skip_ws();
            let Some(gen) = p.uint() else { break };
            p.skip_ws();
            let kind = p.peek();
            p.pos += 1;
            // Some broken files number the first subsection from 1.
            if i == 0 && first == 1 && kind == Some(b'f') && offset == 0 && gen == 65535 {
                first = 0;
            }
            let num = first + i;
            match kind {
                Some(b'n') => {
                    if offset == 0 {
                        set_entry(entries, num, XrefEntry::Free);
                    } else {
                        set_entry(entries, num, XrefEntry::Offset(offset as usize, gen.min(65535) as u16));
                    }
                }
                _ => set_entry(entries, num, XrefEntry::Free),
            }
        }
    }
}

fn read_xref_stream(d: &[u8], off: usize, entries: &mut Vec<Option<XrefEntry>>) -> Result<Dict> {
    let (_, obj) = Parser::new(d, off).parse_indirect(&|_| None)?;
    let Object::Stream(s) = obj else { return parse_err("xref stream expected") };
    let StreamData::Range(a, b) = s.data else { return parse_err("xref stream data") };
    let data = filters::decode_all(&s.dict, &d[a..b], &|o| o.clone());
    let w: Vec<usize> = match s.dict.get(b"W") {
        Some(Object::Array(a)) => a.iter().map(|o| o.as_i64().unwrap_or(0).clamp(0, 8) as usize).collect(),
        _ => return parse_err("xref stream without /W"),
    };
    if w.len() < 3 {
        return parse_err("bad /W");
    }
    let size = s.dict.get_i64(b"Size").unwrap_or(0).max(0) as usize;
    let index: Vec<(usize, usize)> = match s.dict.get(b"Index") {
        Some(Object::Array(a)) => a
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| (c[0].as_i64().unwrap_or(0).max(0) as usize, c[1].as_i64().unwrap_or(0).max(0) as usize))
            .collect(),
        _ => vec![(0, size)],
    };
    let row = w[0] + w[1] + w[2];
    if row == 0 {
        return parse_err("empty xref rows");
    }
    let field = |b: &[u8]| b.iter().fold(0usize, |acc, &x| (acc << 8) | x as usize);
    let mut pos = 0;
    for (first, count) in index {
        for i in 0..count {
            if pos + row > data.len() {
                break;
            }
            let r = &data[pos..pos + row];
            pos += row;
            let t = if w[0] == 0 { 1 } else { field(&r[..w[0]]) };
            let f2 = field(&r[w[0]..w[0] + w[1]]);
            let f3 = field(&r[w[0] + w[1]..]);
            let e = match t {
                0 => XrefEntry::Free,
                1 => {
                    if f2 == 0 {
                        XrefEntry::Free
                    } else {
                        XrefEntry::Offset(f2, f3.min(65535) as u16)
                    }
                }
                2 => XrefEntry::Compressed(f2 as u32, f3 as u32),
                _ => continue,
            };
            set_entry(entries, first + i, e);
        }
    }
    Ok(s.dict)
}

/// Scan the whole file for `N G obj` headers and trailers. Later
/// definitions win, like incremental updates.
fn scan_objects(d: &[u8]) -> (HashMap<u32, XrefEntry>, Option<Dict>) {
    let mut index: HashMap<u32, XrefEntry> = HashMap::new();
    let mut objstms: Vec<u32> = Vec::new();
    for pos in memchr::memmem::find_iter(d, b"obj") {
        // must be followed by a non-regular byte
        if d.get(pos + 3).is_some_and(|&c| crate::lex::is_regular(c)) {
            continue;
        }
        // walk back: ws, gen digits, ws, num digits
        let mut i = pos;
        let skip_back_ws = |i: &mut usize| {
            while *i > 0 && crate::lex::is_ws(d[*i - 1]) {
                *i -= 1;
            }
        };
        skip_back_ws(&mut i);
        let gen_end = i;
        while i > 0 && d[i - 1].is_ascii_digit() {
            i -= 1;
        }
        if i == gen_end || i == 0 || !crate::lex::is_ws(d[i - 1]) {
            continue;
        }
        let gen_start = i;
        skip_back_ws(&mut i);
        let num_end = i;
        while i > 0 && d[i - 1].is_ascii_digit() {
            i -= 1;
        }
        if i == num_end || num_end - i > 10 {
            continue;
        }
        if i > 0 && crate::lex::is_regular(d[i - 1]) {
            continue;
        }
        let num: u64 = std::str::from_utf8(&d[i..num_end]).ok().and_then(|s| s.parse().ok()).unwrap_or(u64::MAX);
        let gen: u64 = std::str::from_utf8(&d[gen_start..gen_end]).ok().and_then(|s| s.parse().ok()).unwrap_or(0);
        if num > 50_000_000 {
            continue;
        }
        index.insert(num as u32, XrefEntry::Offset(i, gen.min(65535) as u16));
        // remember object streams to index their members
        let head = &d[pos..(pos + 300).min(d.len())];
        if memchr::memmem::find(head, b"/ObjStm").is_some() {
            objstms.push(num as u32);
        }
    }
    // Members of object streams (only where no direct definition exists).
    for stm in objstms {
        let Some(XrefEntry::Offset(off, _)) = index.get(&stm).copied() else { continue };
        let Ok((_, Object::Stream(s))) = Parser::new(d, off).parse_indirect(&|_| None) else { continue };
        let StreamData::Range(a, b) = s.data else { continue };
        let data = filters::decode_all(&s.dict, &d[a..b], &|o| o.clone());
        let n = s.dict.get_i64(b"N").unwrap_or(0).max(0) as usize;
        let mut p = Parser::new(&data, 0);
        for i in 0..n {
            p.skip_ws();
            let Some(objnum) = p.uint() else { break };
            p.skip_ws();
            if p.uint().is_none() {
                break;
            }
            index.entry(objnum as u32).or_insert(XrefEntry::Compressed(stm, i as u32));
        }
    }
    // Trailers: take the last one with a /Root.
    let mut trailer = None;
    for pos in memchr::memmem::find_iter(d, b"trailer") {
        let mut p = Parser::new(d, pos + 7);
        p.skip_ws();
        if p.starts_with(b"<<") {
            if let Ok(t) = p.parse_dict(0) {
                if t.get(b"Root").is_some() {
                    trailer = Some(t);
                }
            }
        }
    }
    (index, trailer)
}

fn reconstruct(d: &[u8]) -> Result<(Vec<XrefEntry>, Dict)> {
    if d.len() < 8 {
        return parse_err("file too small to be a PDF");
    }
    let (index, trailer) = scan_objects(d);
    if index.is_empty() {
        return parse_err("no PDF objects found");
    }
    let max = index.keys().copied().max().unwrap_or(0) as usize;
    let mut xref = vec![XrefEntry::Free; max + 1];
    for (n, e) in &index {
        xref[*n as usize] = *e;
    }
    let mut trailer = trailer.unwrap_or_default();
    let root_ok = |t: &Dict| -> bool {
        match t.get(b"Root") {
            Some(Object::Ref(r)) => index.contains_key(&r.num),
            _ => false,
        }
    };
    if !root_ok(&trailer) {
        // Look for an xref stream dictionary with /Root, then for the catalog.
        let mut found = None;
        let mut nums: Vec<&u32> = index.keys().collect();
        nums.sort_unstable();
        for &n in nums.iter().rev() {
            if let Some(XrefEntry::Offset(off, gen)) = index.get(n).copied() {
                let mut head = &d[off..(off + 400).min(d.len())];
                if let Some(e) = memchr::memmem::find(head, b"endobj") {
                    head = &head[..e];
                }
                if memchr::memmem::find(head, b"/Catalog").is_some() {
                    found = Some(ObjRef::new(*n, gen));
                    break;
                }
            }
        }
        match found {
            Some(r) => trailer.set(b"Root", Object::Ref(r)),
            None => {
                if trailer.get(b"Root").is_none() {
                    // Pages can still be found by scanning for /Type /Page.
                    trailer.set(b"Root", Object::Null);
                }
            }
        }
    }
    trailer.set(b"Size", Object::Int(xref.len() as i64));
    Ok((xref, trailer))
}
