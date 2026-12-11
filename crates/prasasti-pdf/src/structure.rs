//! The structure tree of a tagged PDF: the order its author gave the content.
//!
//! The tree is walked once, depth first, from `/StructTreeRoot`. Each
//! marked-content sequence it reaches (an integer kid or a `/Type /MCR`
//! dictionary) is a [`Leaf`] of the page it sits on, in tree order. A block
//! element (a paragraph, heading, list item, table cell) numbers its leaves
//! with one `block`; inline roles (`Span`, `Link`, ...) keep their parent's.
//!
//! Elements are read from their unparsed bytes: only `/S`, `/Type`, `/Pg`,
//! `/MCID`, `/Stm` and `/K` are looked at, so a tree of 100,000 elements costs
//! a few milliseconds and nothing is kept in the object cache. An element the
//! cross-reference data can't place is parsed the usual way instead.

use std::collections::HashMap;
use std::sync::Arc;

use crate::document::{Document, ObjStm, Raw};
use crate::lex::{
    lex_hex_string, lex_keyword, lex_literal_string, lex_name, lex_number, skip_ws, Number,
};
use crate::object::{Dict, ObjRef, Object};
use crate::parser::Parser;

/// One marked-content sequence reached from the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leaf {
    pub mcid: u32,
    /// 0: the page's content stream. Else the object number of the form
    /// XObject (`/Stm` of a marked-content reference) whose sequence it is.
    pub scope: u32,
    /// The block element it sits under, numbered from 1 in tree order over
    /// the whole document.
    pub block: u32,
    /// Index into [`StructTree::roles`] of the block's role, after the role map.
    pub role: u16,
    /// Under an element whose role is `Artifact` (PDF 2.0).
    pub artifact: bool,
}

/// The leaves of the structure tree per page, in tree order.
#[derive(Debug, Default)]
pub struct StructTree {
    /// Leaves per page index.
    pub pages: Vec<Vec<Leaf>>,
    /// Role names; 0 is an element without `/S`.
    pub roles: Vec<Vec<u8>>,
    /// `/MarkInfo` has `/Marked true`.
    pub marked: bool,
    /// `/MarkInfo` has `/Suspects true`.
    pub suspects: bool,
    /// Object references (annotations, form fields): not read.
    pub objr: usize,
}

impl StructTree {
    /// The role name of a leaf's block.
    pub fn role(&self, leaf: &Leaf) -> &[u8] {
        self.roles
            .get(leaf.role as usize)
            .map_or(&[][..], |r| r.as_slice())
    }

    /// Leaves on all pages.
    pub fn leaves(&self) -> usize {
        self.pages.iter().map(Vec::len).sum()
    }
}

/// Roles that don't start a block (as `INLINE` in bench/tagged_truth.py).
const INLINE: &[&[u8]] = &[
    b"Span",
    b"Link",
    b"Quote",
    b"Reference",
    b"Code",
    b"Em",
    b"Strong",
    b"Annot",
    b"Sub",
    b"Sup",
    b"BibEntry",
    b"Note",
    b"Lbl",
    b"NonStruct",
    b"Ruby",
    b"RB",
    b"RT",
    b"RP",
    b"Warichu",
    b"WT",
    b"WP",
    b"FENote",
];
/// References followed in a row at most; deeper elements are dropped.
const MAX_DEPTH: u16 = 400;
/// Dictionaries and arrays nested inside one element read at most.
const MAX_INLINE: u32 = 8;
/// Leaves in a document at most; more gives no tree.
const MAX_LEAVES: usize = 4_000_000;
/// Nodes visited at most; more gives no tree.
const MAX_NODES: usize = 20_000_000;
/// Steps through the role map at most.
const MAX_ROLE_STEPS: usize = 8;
const MAX_MCID: i64 = 4_000_000_000;
const NONE: u32 = u32::MAX;

/// The tree: per page, the leaves in tree order. `None` when there is no
/// `/StructTreeRoot` or a cap was hit.
pub(crate) fn read(doc: &Document) -> Option<StructTree> {
    walk(doc, true)
}

/// The same walk with every element parsed into an `Object`: slower, and the
/// reference the byte scanner is tested against.
#[cfg(test)]
pub(crate) fn read_generic(doc: &Document) -> Option<StructTree> {
    walk(doc, false)
}

/// What an element passes down to its kids.
#[derive(Clone, Copy)]
struct Ctx {
    page: u32,
    block: u32,
    role: u16,
    artifact: bool,
}

enum Entry {
    Leaf(Leaf, u32),
    Ref(u32, Ctx, u16),
}

/// A role after the role map: (id, inline, artifact).
type Role = (u16, bool, bool);

struct Walk<'d> {
    doc: &'d Document,
    tree: StructTree,
    rolemap: HashMap<Vec<u8>, Vec<u8>>,
    /// By the name an element gives, before the role map.
    roles: HashMap<Vec<u8>, Role>,
    /// Index into `tree.roles` by the name after the role map.
    role_ids: HashMap<Vec<u8>, u16>,
    page_of: HashMap<u32, u32>,
    blocks: u32,
    /// Leaves read so far, counted as they are read: past `MAX_LEAVES` the
    /// walk stops, before a huge /K array is held in memory.
    leaves: usize,
    /// Whether a leaf read now is the next one in tree order: no reference
    /// came before it among the kids being read, so it goes straight into
    /// the tree instead of onto the stack.
    direct: bool,
}

fn walk(doc: &Document, fast: bool) -> Option<StructTree> {
    let cat = doc.catalog()?;
    let root_obj = cat.get(b"StructTreeRoot")?;
    let root_num = root_obj.as_ref().map(|r| r.num);
    // The root's /K can hold every element inline: read it with the scanner,
    // as the elements are, and parse only /RoleMap. Document::get would parse
    // the whole root into objects and keep them for the life of the document
    // (review-2-2 finding 7: 450 MB for a 9.8 MB file).
    let mut root_last: Option<(u32, Arc<ObjStm>)> = None;
    let raw_root = match root_obj.as_ref() {
        Some(r) if fast => doc.raw(r, &mut root_last),
        _ => Raw::None,
    };
    let scanned = match &raw_root {
        Raw::Stm(s, off, end) => root_entries(&s.data[..*end], *off).map(|e| (&s.data[..*end], e)),
        Raw::File(off) => root_entries(doc.data(), *off).map(|e| (doc.data(), e)),
        Raw::None => None,
    };
    let parsed;
    let (root_k, rolemap_obj): (RootK, Option<Object>) = match scanned {
        Some((d, (k, rm))) => {
            let rm = rm.and_then(|at| Parser::new(d, at).parse().ok()).map(|o| doc.resolve(&o));
            (k.map_or(RootK::None, |at| RootK::Raw(d, at)), rm)
        }
        None => {
            parsed = doc.resolve(root_obj);
            let root = parsed.as_dict()?;
            (root.get(b"K").map_or(RootK::None, RootK::Obj), doc.dict_get(root, b"RoleMap"))
        }
    };
    let mut tree = StructTree::default();
    if let Some(Object::Dict(d)) = doc.dict_get(&cat, b"MarkInfo") {
        tree.marked = matches!(doc.dict_get(&d, b"Marked"), Some(Object::Bool(true)));
        tree.suspects = matches!(doc.dict_get(&d, b"Suspects"), Some(Object::Bool(true)));
    }
    let mut rolemap = HashMap::new();
    if let Some(Object::Dict(d)) = rolemap_obj {
        for (k, v) in d.iter() {
            if let Some(n) = doc.resolve(v).as_name() {
                rolemap.insert(k.to_vec(), n.to_vec());
            }
        }
    }
    let pages = doc.pages();
    let mut page_of = HashMap::with_capacity(pages.len());
    for (i, p) in pages.iter().enumerate() {
        if let Some(r) = p.obj {
            page_of.entry(r.num).or_insert(i as u32);
        }
    }
    tree.pages = vec![Vec::new(); pages.len()];
    tree.roles.push(Vec::new());
    let keep = doc.objstm_keys();
    let mut w = Walk {
        doc,
        tree,
        rolemap,
        roles: HashMap::new(),
        role_ids: HashMap::from([(Vec::new(), 0)]),
        page_of,
        blocks: 0,
        leaves: 0,
        direct: true,
    };
    let mut seen = vec![false; doc.xref_len() + 1];
    let mut seen_past = std::collections::HashSet::new();
    if let Some(n) = root_num {
        if let Some(s) = seen.get_mut(n as usize) {
            *s = true;
        }
    }
    let top = Ctx {
        page: NONE,
        block: 0,
        role: 0,
        artifact: false,
    };
    let mut stack: Vec<Entry> = Vec::new();
    let mut kids: Vec<Entry> = Vec::new();
    let mut scratch = Vec::with_capacity(256);
    match root_k {
        RootK::Raw(d, at) => w.raw_value(d, &mut { at }, &mut scratch, top, 0, &mut kids, 0),
        RootK::Obj(k) => w.object(k, top, 0, &mut kids, 0),
        RootK::None => {}
    }
    stack.extend(kids.drain(..).rev());
    drop(raw_root);
    drop(root_last);
    let mut last: Option<(u32, Arc<ObjStm>)> = None;
    // the object streams the walk read elements from
    let mut used: Vec<u32> = Vec::new();
    let mut nodes = 0usize;
    let mut capped = w.leaves > MAX_LEAVES;
    while let Some(e) = stack.pop() {
        if capped {
            break;
        }
        nodes += 1;
        if nodes > MAX_NODES {
            capped = true;
            break;
        }
        match e {
            Entry::Leaf(leaf, page) => w.tree.pages[page as usize].push(leaf),
            Entry::Ref(num, ctx, depth) => {
                if depth > MAX_DEPTH {
                    continue;
                }
                let first = match seen.get_mut(num as usize) {
                    Some(s) => !std::mem::replace(s, true),
                    // past the cross-reference data (a damaged file)
                    None => seen_past.insert(num),
                };
                if !first {
                    continue;
                }
                let r = ObjRef::new(num, 0);
                scratch.clear();
                // the kids of this element are the next entries in tree order
                w.direct = true;
                let raw = if fast {
                    doc.raw(r, &mut last)
                } else {
                    Raw::None
                };
                if let Some((n, _)) = &last {
                    if used.last() != Some(n) && !used.contains(n) {
                        used.push(*n);
                    }
                }
                match raw {
                    Raw::Stm(s, off, end) => w.raw_value(
                        &s.data[..end],
                        &mut { off },
                        &mut scratch,
                        ctx,
                        depth,
                        &mut kids,
                        0,
                    ),
                    Raw::File(off) => w.raw_value(
                        doc.data(),
                        &mut { off },
                        &mut scratch,
                        ctx,
                        depth,
                        &mut kids,
                        0,
                    ),
                    Raw::None => {
                        let o = doc.get_uncached(r);
                        w.object(&o, ctx, depth, &mut kids, 0);
                    }
                }
                stack.extend(kids.drain(..).rev());
                capped = w.leaves > MAX_LEAVES;
            }
        }
    }
    drop(last);
    // object streams decoded only for the walk aren't kept. Only the ones it
    // read from: pages read on other threads meanwhile keep theirs.
    used.retain(|n| !keep.contains(n));
    doc.objstm_forget(&used);
    (!capped).then_some(w.tree)
}

/// Where the root's /K is: unparsed bytes and the position of its value, or
/// a parsed object.
enum RootK<'a> {
    Raw(&'a [u8], usize),
    Obj(&'a Object),
    None,
}

/// The positions of the values of /K and /RoleMap in the root dictionary at
/// `pos`. `None` when no dictionary starts there.
fn root_entries(d: &[u8], mut pos: usize) -> Option<(Option<usize>, Option<usize>)> {
    let mut scratch = Vec::new();
    let Val::Dict(start) = read_value(d, &mut pos, &mut scratch) else {
        return None;
    };
    let (mut k, mut rm) = (None, None);
    let mut p = start;
    loop {
        skip_ws(d, &mut p);
        if at_end(d, p) {
            break;
        }
        match d.get(p) {
            None | Some(b'>') => break,
            Some(b'/') => {
                scratch.clear();
                lex_name(d, &mut p, &mut scratch);
                let at = p;
                skip_ws(d, &mut p);
                // a repeated key keeps its first value, as Dict::get does
                match scratch.as_slice() {
                    b"K" if k.is_none() => k = Some(p),
                    b"RoleMap" if rm.is_none() => rm = Some(p),
                    _ => {}
                }
                read_value(d, &mut p, &mut scratch);
                if p == at {
                    p += 1;
                }
            }
            _ => p += 1,
        }
    }
    Some((k, rm))
}

impl Walk<'_> {
    /// The role an element names, through the role map: followed up to
    /// `MAX_ROLE_STEPS` steps and stopped on a name met before.
    fn role(&mut self, raw: &[u8]) -> Role {
        if let Some(r) = self.roles.get(raw) {
            return *r;
        }
        let mut cur = raw;
        let mut met: Vec<&[u8]> = vec![raw];
        for _ in 0..MAX_ROLE_STEPS {
            match self.rolemap.get(cur) {
                Some(n) if !met.contains(&n.as_slice()) => {
                    cur = n;
                    met.push(n);
                }
                _ => break,
            }
        }
        let name = cur.to_vec();
        let inline = INLINE.contains(&name.as_slice());
        let artifact = name == b"Artifact";
        let id = match self.role_ids.get(&name) {
            Some(&i) => i,
            None if self.tree.roles.len() < u16::MAX as usize => {
                let i = self.tree.roles.len() as u16;
                self.role_ids.insert(name.clone(), i);
                self.tree.roles.push(name);
                i
            }
            None => 0,
        };
        let r = (id, inline, artifact);
        self.roles.insert(raw.to_vec(), r);
        r
    }

    /// One dictionary of the tree, from the entries the walk reads. Returns
    /// what its kids inherit when they are to be read.
    #[allow(clippy::too_many_arguments)]
    fn element(
        &mut self,
        typ: &[u8],
        s: Option<&[u8]>,
        pg: Option<u32>,
        mcid: Option<i64>,
        stm: u32,
        ctx: Ctx,
        out: &mut Vec<Entry>,
    ) -> Option<Ctx> {
        let page = match pg {
            Some(n) => self.page_of.get(&n).copied().unwrap_or(NONE),
            None => ctx.page,
        };
        match typ {
            b"MCR" => {
                if let Some(m) = mcid {
                    if page != NONE && ctx.block != 0 && (0..MAX_MCID).contains(&m) {
                        let leaf = Leaf {
                            mcid: m as u32,
                            scope: stm,
                            block: ctx.block,
                            role: ctx.role,
                            artifact: ctx.artifact,
                        };
                        self.push_leaf(leaf, page, out);
                    }
                }
                return None;
            }
            b"OBJR" => {
                self.tree.objr += 1;
                return None;
            }
            _ => {}
        }
        let (id, inline, artifact) = match s {
            Some(name) => self.role(name),
            None => (0, false, false),
        };
        let (block, role) = if (inline || s.is_none()) && ctx.block != 0 {
            (ctx.block, ctx.role)
        } else {
            self.blocks += 1;
            (self.blocks, id)
        };
        Some(Ctx {
            page,
            block,
            role,
            artifact: ctx.artifact || artifact,
        })
    }

    fn leaf(&mut self, n: i64, ctx: Ctx, out: &mut Vec<Entry>) {
        if ctx.page != NONE && ctx.block != 0 && (0..MAX_MCID).contains(&n) {
            let leaf = Leaf {
                mcid: n as u32,
                scope: 0,
                block: ctx.block,
                role: ctx.role,
                artifact: ctx.artifact,
            };
            self.push_leaf(leaf, ctx.page, out);
        }
    }

    /// A leaf in tree order: into the tree when it is the next one, else
    /// after the references before it.
    fn push_leaf(&mut self, leaf: Leaf, page: u32, out: &mut Vec<Entry>) {
        self.leaves += 1;
        if self.leaves > MAX_LEAVES {
            return;
        }
        if self.direct {
            self.tree.pages[page as usize].push(leaf);
        } else {
            out.push(Entry::Leaf(leaf, page));
        }
    }

    fn push_ref(&mut self, num: u32, ctx: Ctx, depth: u16, out: &mut Vec<Entry>) {
        self.direct = false;
        out.push(Entry::Ref(num, ctx, depth));
    }

    /// Past the leaf cap: stop reading.
    fn full(&self) -> bool {
        self.leaves > MAX_LEAVES
    }

    /// A parsed value of the tree: a content id, a reference, a list of kids or a dictionary.
    fn object(&mut self, o: &Object, ctx: Ctx, depth: u16, out: &mut Vec<Entry>, inline: u32) {
        match o {
            Object::Int(n) => self.leaf(*n, ctx, out),
            Object::Ref(r) => self.push_ref(r.num, ctx, depth + 1, out),
            Object::Array(a) if inline <= MAX_INLINE => {
                for k in a.iter() {
                    if self.full() {
                        break;
                    }
                    self.object(k, ctx, depth, out, inline + 1);
                }
            }
            Object::Dict(d) if inline <= MAX_INLINE => self.object_dict(d, ctx, depth, out, inline),
            _ => {}
        }
    }

    fn object_dict(&mut self, d: &Dict, ctx: Ctx, depth: u16, out: &mut Vec<Entry>, inline: u32) {
        let doc = self.doc;
        let s = d.get(b"S").map(|o| doc.resolve(o));
        let s = s.as_ref().and_then(|o| o.as_name());
        let pg = d.get(b"Pg").and_then(|o| o.as_ref()).map(|r| r.num);
        let mcid = doc.dict_get(d, b"MCID").and_then(|o| o.as_i64());
        let stm = d.get(b"Stm").and_then(|o| o.as_ref()).map_or(0, |r| r.num);
        let typ = d.get_name(b"Type").unwrap_or_default();
        if let Some(kids) = self.element(typ, s, pg, mcid, stm, ctx, out) {
            if let Some(k) = d.get(b"K") {
                self.object(k, kids, depth, out, inline + 1);
            }
        }
    }

    /// The same as `object`, over unparsed bytes at `pos`.
    #[allow(clippy::too_many_arguments)]
    fn raw_value(
        &mut self,
        d: &[u8],
        pos: &mut usize,
        scratch: &mut Vec<u8>,
        ctx: Ctx,
        depth: u16,
        out: &mut Vec<Entry>,
        inline: u32,
    ) {
        match read_value(d, pos, scratch) {
            Val::Int(n) => self.leaf(n, ctx, out),
            Val::Ref(n) => self.push_ref(n, ctx, depth + 1, out),
            Val::Array(start) if inline <= MAX_INLINE => {
                let mut p = start;
                loop {
                    skip_ws(d, &mut p);
                    if at_end(d, p) || self.full() {
                        break;
                    }
                    match d.get(p) {
                        None | Some(b']') => break,
                        _ => {
                            let before = p;
                            self.raw_value(d, &mut p, scratch, ctx, depth, out, inline + 1);
                            if p == before {
                                p += 1;
                            }
                        }
                    }
                }
            }
            Val::Dict(start) if inline <= MAX_INLINE => {
                // an object that is a stream is no element (the generic walk skips it)
                if inline == 0 && next_is_stream(d, *pos) {
                    return;
                }
                self.raw_dict(d, start, scratch, ctx, depth, out, inline)
            }
            _ => {}
        }
    }

    /// A dictionary whose entries start at `start` (after `<<`).
    #[allow(clippy::too_many_arguments)]
    fn raw_dict(
        &mut self,
        d: &[u8],
        start: usize,
        scratch: &mut Vec<u8>,
        ctx: Ctx,
        depth: u16,
        out: &mut Vec<Entry>,
        inline: u32,
    ) {
        let base = scratch.len();
        let mut p = start;
        let (mut typ, mut s) = ((base, base), None);
        let (mut pg, mut mcid, mut stm, mut k) = (None, None, 0u32, None);
        // keys read so far: a repeated key keeps its first value, as Dict::get does
        let mut read = [false; KEYS.len()];
        loop {
            skip_ws(d, &mut p);
            if at_end(d, p) {
                break;
            }
            match d.get(p) {
                None | Some(b'>') => break,
                Some(b'/') => {
                    let a = scratch.len();
                    lex_name(d, &mut p, scratch);
                    let key = KEYS
                        .iter()
                        .position(|k| *k == &scratch[a..])
                        .filter(|&i| !std::mem::replace(&mut read[i], true));
                    scratch.truncate(a);
                    let at = p;
                    match key {
                        Some(0) => {
                            skip_ws(d, &mut p);
                            k = Some(p);
                            read_value(d, &mut p, scratch);
                            scratch.truncate(a);
                        }
                        Some(1) => match read_value(d, &mut p, scratch) {
                            Val::Name(x, y) => s = Some((x, y)),
                            // a role in an object of its own
                            Val::Ref(n) => {
                                if let Object::Name(name) = self.doc.resolve(&Object::Ref(ObjRef::new(n, 0))) {
                                    let x = scratch.len();
                                    scratch.extend_from_slice(&name);
                                    s = Some((x, scratch.len()));
                                }
                            }
                            _ => {}
                        },
                        Some(2) => {
                            if let Val::Name(x, y) = read_value(d, &mut p, scratch) {
                                typ = (x, y);
                            }
                        }
                        Some(3) => {
                            if let Val::Ref(n) = read_value(d, &mut p, scratch) {
                                pg = Some(n);
                            }
                        }
                        Some(4) => {
                            mcid = match read_value(d, &mut p, scratch) {
                                Val::Int(n) => Some(n),
                                // as Object::as_i64 reads it
                                Val::Real(r) if r.is_finite() => Some(r as i64),
                                Val::Ref(n) => self.doc.resolve(&Object::Ref(ObjRef::new(n, 0))).as_i64(),
                                _ => None,
                            }
                        }
                        Some(5) => {
                            if let Val::Ref(n) = read_value(d, &mut p, scratch) {
                                stm = n;
                            }
                        }
                        _ => {
                            read_value(d, &mut p, scratch);
                            scratch.truncate(a);
                        }
                    }
                    if p == at {
                        p += 1;
                    }
                }
                _ => p += 1,
            }
        }
        let kids = self.element(
            &scratch[typ.0..typ.1],
            s.map(|(x, y)| &scratch[x..y]),
            pg,
            mcid,
            stm,
            ctx,
            out,
        );
        scratch.truncate(base);
        if let (Some(kids), Some(mut kp)) = (kids, k) {
            self.raw_value(d, &mut kp, scratch, kids, depth, out, inline + 1);
        }
    }
}

/// The keys of an element the walk reads, in the order `raw_dict` matches them.
const KEYS: [&[u8]; 6] = [b"K", b"S", b"Type", b"Pg", b"MCID", b"Stm"];

enum Val {
    Int(i64),
    Real(f64),
    Ref(u32),
    /// A range of the scratch buffer.
    Name(usize, usize),
    /// Position after `<<`.
    Dict(usize),
    /// Position after `[`.
    Array(usize),
    Other,
}

/// Read one value at `pos` and move past it. Names land in `scratch`;
/// strings are skipped; dictionaries and arrays are skipped whole and
/// returned by where their contents start.
fn read_value(d: &[u8], pos: &mut usize, scratch: &mut Vec<u8>) -> Val {
    skip_ws(d, pos);
    let Some(&b) = d.get(*pos) else {
        return Val::Other;
    };
    match b {
        b'/' => {
            let a = scratch.len();
            lex_name(d, pos, scratch);
            Val::Name(a, scratch.len())
        }
        b'(' => {
            let a = scratch.len();
            lex_literal_string(d, pos, scratch);
            scratch.truncate(a);
            Val::Other
        }
        b'<' if d.get(*pos + 1) == Some(&b'<') => {
            *pos += 2;
            let start = *pos;
            skip_composite(d, pos, scratch);
            Val::Dict(start)
        }
        b'<' => {
            let a = scratch.len();
            lex_hex_string(d, pos, scratch);
            scratch.truncate(a);
            Val::Other
        }
        b'[' => {
            *pos += 1;
            let start = *pos;
            skip_composite(d, pos, scratch);
            Val::Array(start)
        }
        b'0'..=b'9' | b'+' | b'-' | b'.' => {
            let v = match lex_number(d, pos) {
                Number::Int(v) => v,
                Number::Real(r) => return Val::Real(r),
            };
            // `num gen R`
            let mut p = *pos;
            skip_ws(d, &mut p);
            let g = p;
            while p < d.len() && d[p].is_ascii_digit() {
                p += 1;
            }
            if p > g && (0..=u32::MAX as i64).contains(&v) {
                skip_ws(d, &mut p);
                if d.get(p) == Some(&b'R')
                    && d.get(p + 1).is_none_or(|c| !c.is_ascii_alphanumeric())
                {
                    *pos = p + 1;
                    return Val::Ref(v as u32);
                }
            }
            Val::Int(v)
        }
        _ => {
            // the end of the object: left for the loop around to stop at
            if at_end(d, *pos) {
                return Val::Other;
            }
            if lex_keyword(d, pos).is_empty() {
                *pos += 1;
            }
            Val::Other
        }
    }
}

/// Whether the `stream` keyword follows `pos`, after white space.
fn next_is_stream(d: &[u8], mut pos: usize) -> bool {
    skip_ws(d, &mut pos);
    lex_keyword(d, &mut pos) == b"stream"
}

/// Whether a keyword that ends an object starts at `pos` (`endobj`, `obj`,
/// `stream`, `endstream`): a damaged element whose array or dictionary never
/// closes is read up to there and not into the objects after it.
fn at_end(d: &[u8], pos: usize) -> bool {
    // every reference ends in `R`: look at the first letter before lexing
    if !matches!(d.get(pos), Some(b'e' | b'o' | b's')) {
        return false;
    }
    let mut p = pos;
    matches!(lex_keyword(d, &mut p), b"endobj" | b"obj" | b"stream" | b"endstream")
}

/// Move past the rest of a dictionary or an array, nested ones included,
/// without recursion.
fn skip_composite(d: &[u8], pos: &mut usize, scratch: &mut Vec<u8>) {
    let mark = scratch.len();
    let mut open = 1usize;
    while open > 0 {
        skip_ws(d, pos);
        let Some(&b) = d.get(*pos) else { break };
        match b {
            b'>' => {
                *pos += if d.get(*pos + 1) == Some(&b'>') { 2 } else { 1 };
                open -= 1;
            }
            b']' => {
                *pos += 1;
                open -= 1;
            }
            b'[' => {
                *pos += 1;
                open += 1;
            }
            b'<' if d.get(*pos + 1) == Some(&b'<') => {
                *pos += 2;
                open += 1;
            }
            b'<' => lex_hex_string(d, pos, scratch),
            b'(' => lex_literal_string(d, pos, scratch),
            b'/' => lex_name(d, pos, scratch),
            _ if at_end(d, *pos) => break,
            _ => {
                // numbers, keywords and references are regular characters
                if lex_keyword(d, pos).is_empty() {
                    *pos += 1;
                }
            }
        }
        scratch.truncate(mark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Raw;
    use crate::object::ObjRef;
    use crate::tests::make_pdf_cat;

    const TAGGED: &str = "/MarkInfo << /Marked true >> /StructTreeRoot 6 0 R";
    /// The catalog of a two-page file, whose extra objects start at 8.
    const TAGGED2: &str = "/MarkInfo << /Marked true >> /StructTreeRoot 8 0 R";

    fn doc(catalog: &str, pages: usize, extra: &[&str]) -> Document {
        let pages = vec![("", "", ""); pages];
        let extra: Vec<String> = extra.iter().map(|s| s.to_string()).collect();
        Document::from_bytes(make_pdf_cat(catalog, &pages, &extra)).unwrap()
    }

    type Seen = (Vec<Vec<(u32, u32, u32, Vec<u8>, bool)>>, bool, bool, usize);

    fn seen(t: &StructTree) -> Seen {
        let pages = t
            .pages
            .iter()
            .map(|p| {
                p.iter()
                    .map(|l| (l.mcid, l.scope, l.block, t.role(l).to_vec(), l.artifact))
                    .collect()
            })
            .collect();
        (pages, t.marked, t.suspects, t.objr)
    }

    /// The tree read by the byte scanner, after checking that the generic walk reads the same.
    fn both(d: &Document) -> StructTree {
        let fast = read(d).expect("a tree");
        let slow = read_generic(d).expect("a tree");
        assert_eq!(
            seen(&fast),
            seen(&slow),
            "the scanner and the generic walk differ"
        );
        fast
    }

    #[test]
    fn root_is_read_by_the_scanner_and_not_kept() {
        // review-2-2 finding 7: the root's /K went through Document::get, which
        // parsed every inline element under it and kept them all
        let root = "<< /Type /StructTreeRoot /RoleMap << /Para /P /Head /H1 >> /ParentTree 9 0 R /K [<< /S /Head /Pg 4 0 R /K 0 >> << /S /Para /Pg 4 0 R /K [1 << /S /Span /K 2 >>] >> << /S /Para /Pg 4 0 R /K << /Type /MCR /MCID 3 >> >>] >>";
        let d = doc(TAGGED, 1, &[root]);
        let fast = read(&d).expect("a tree");
        assert!(!d.cached(6), "the root dictionary was parsed and kept");
        let t = both(&d);
        assert_eq!(seen(&fast), seen(&t));
        assert_eq!(leaves(&t, 0).iter().map(|l| (l.0, l.2)).collect::<Vec<_>>(), vec![(0, 1), (1, 2), (2, 2), (3, 3)]);
        assert_eq!(t.role(&t.pages[0][0]), b"H1");
        // a role map in an object of its own, and /K as a reference
        let d = doc(TAGGED, 1, &["<< /Type /StructTreeRoot /RoleMap 7 0 R /K 8 0 R >>", "<< /Para /P >>", "[<< /S /Para /Pg 4 0 R /K 0 >>]"]);
        let t = both(&d);
        assert_eq!(t.role(&t.pages[0][0]), b"P");
    }

    /// (mcid, scope, block) of page `i`.
    fn leaves(t: &StructTree, i: usize) -> Vec<(u32, u32, u32)> {
        t.pages[i]
            .iter()
            .map(|l| (l.mcid, l.scope, l.block))
            .collect()
    }

    #[test]
    fn integer_kids() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K 7 0 R >>",
                "<< /S /Document /K [8 0 R 9 0 R] >>",
                "<< /S /P /Pg 4 0 R /K [0 1] >>",
                "<< /S /P /Pg 4 0 R /K 2 >>",
            ],
        );
        let t = both(&d);
        assert_eq!(leaves(&t, 0), vec![(0, 0, 2), (1, 0, 2), (2, 0, 3)]);
        assert_eq!(t.role(&t.pages[0][0]), b"P");
        assert!(t.marked && !t.suspects);
    }

    #[test]
    fn marked_content_references() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K 7 0 R >>",
                // the last kid has no page: P has none to pass down
                "<< /S /P /K [<< /Type /MCR /Pg 4 0 R /MCID 5 >> << /Type /MCR /Pg 4 0 R /Stm 9 0 R /MCID 0 >> 3] >>",
            ],
        );
        assert_eq!(leaves(&both(&d), 0), vec![(5, 0, 1), (0, 9, 1)]);
    }

    #[test]
    fn object_references_are_skipped() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K 7 0 R >>",
                "<< /S /Link /Pg 4 0 R /K [<< /Type /OBJR /Obj 3 0 R >> 4] >>",
            ],
        );
        let t = both(&d);
        assert_eq!(leaves(&t, 0), vec![(4, 0, 1)]);
        assert_eq!(t.objr, 1);
    }

    #[test]
    fn page_inherited_and_overridden() {
        let d = doc(
            TAGGED2,
            2,
            &[
                "<< /Type /StructTreeRoot /K 9 0 R >>",
                "<< /S /Document /Pg 4 0 R /K [10 0 R 11 0 R] >>",
                "<< /S /P /K 0 >>",
                "<< /S /Sect /Pg 6 0 R /K [12 0 R 1] >>",
                "<< /S /P /K 0 >>",
            ],
        );
        let t = both(&d);
        assert_eq!(leaves(&t, 0), vec![(0, 0, 2)]);
        assert_eq!(leaves(&t, 1), vec![(0, 0, 4), (1, 0, 3)]);
    }

    #[test]
    fn role_map_chain_and_loop() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /RoleMap << /Para /Body /Body /P /L1 /L2 /L2 /L1 /Wrap /Span /Self /Self >> /K [7 0 R 8 0 R 10 0 R] >>",
                "<< /S /Para /Pg 4 0 R /K [0 9 0 R] >>",
                "<< /S /L1 /Pg 4 0 R /K 2 >>",
                "<< /S /Wrap /K 1 >>",
                "<< /S /Self /Pg 4 0 R /K 3 >>",
            ],
        );
        let t = both(&d);
        assert_eq!(
            leaves(&t, 0),
            vec![(0, 0, 1), (1, 0, 1), (2, 0, 2), (3, 0, 3)]
        );
        assert_eq!(t.role(&t.pages[0][0]), b"P");
        assert!(matches!(t.role(&t.pages[0][2]), b"L1" | b"L2"));
        assert_eq!(t.role(&t.pages[0][3]), b"Self");
    }

    #[test]
    fn inline_roles_keep_the_block() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K 7 0 R >>",
                "<< /S /P /Pg 4 0 R /K [8 0 R 0 9 0 R] >>",
                "<< /S /Span /K 1 >>",
                "<< /S /Link /K [2 << /S /Em /K 3 >>] >>",
            ],
        );
        assert_eq!(
            leaves(&both(&d), 0),
            vec![(1, 0, 1), (0, 0, 1), (2, 0, 1), (3, 0, 1)]
        );
    }

    #[test]
    fn kid_pointing_at_its_parent() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K 7 0 R >>",
                "<< /S /Document /Pg 4 0 R /K [8 0 R] >>",
                "<< /S /P /K [0 7 0 R 1] >>",
            ],
        );
        assert_eq!(leaves(&both(&d), 0), vec![(0, 0, 2), (1, 0, 2)]);
    }

    #[test]
    fn root_as_its_own_kid() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K [6 0 R 7 0 R] >>",
                "<< /S /P /Pg 4 0 R /K 0 >>",
            ],
        );
        assert_eq!(leaves(&both(&d), 0), vec![(0, 0, 1)]);
    }

    #[test]
    fn element_reached_twice() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K 7 0 R >>",
                "<< /S /Document /K [8 0 R 8 0 R] >>",
                "<< /S /P /Pg 4 0 R /K 0 >>",
            ],
        );
        assert_eq!(leaves(&both(&d), 0), vec![(0, 0, 2)]);
    }

    #[test]
    fn deep_trees_return() {
        // 10,000 elements, each the only kid of the one before
        let n = 10_000;
        let mut extra = vec!["<< /Type /StructTreeRoot /K 7 0 R >>".to_string()];
        for i in 0..n {
            let k = if i + 1 < n {
                format!("{} 0 R", 8 + i)
            } else {
                "0".into()
            };
            extra.push(format!("<< /S /Div /Pg 4 0 R /K {k} >>"));
        }
        let extra: Vec<&str> = extra.iter().map(String::as_str).collect();
        let t = both(&doc(TAGGED, 1, &extra));
        assert!(t.leaves() <= 1);
        // 1,000 dictionaries nested in one element
        let k = format!("{}0{}", "<< /S /Div /K ".repeat(1000), " >>".repeat(1000));
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K 7 0 R >>",
                &format!("<< /S /Div /Pg 4 0 R /K [1 {k} 2] >>"),
            ],
        );
        let t = both(&d);
        assert_eq!(leaves(&t, 0), vec![(1, 0, 1), (2, 0, 1)]);
    }

    #[test]
    fn too_many_leaves_give_no_tree() {
        let k: String = (0..5_000_000).map(|i| format!("{i} ")).collect();
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K 7 0 R >>",
                &format!("<< /S /P /Pg 4 0 R /K [{k}] >>"),
            ],
        );
        assert!(read(&d).is_none());
        assert!(d.structure().is_none());
    }

    #[test]
    fn missing_objects_and_pages() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K [7 0 R 8 0 R] >>",
                "<< /S /P /Pg 4 0 R /K [99 0 R 0 98 0 R] >>",
                "<< /S /P /Pg 3 0 R /K [1 2] >>",
            ],
        );
        assert_eq!(leaves(&both(&d), 0), vec![(0, 0, 1)]);
    }

    #[test]
    fn artifact_elements() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K [7 0 R 8 0 R] >>",
                "<< /S /Artifact /Pg 4 0 R /K [0 << /S /P /K 1 >>] >>",
                "<< /S /P /Pg 4 0 R /K 2 >>",
            ],
        );
        let t = both(&d);
        let art: Vec<(u32, bool)> = t.pages[0].iter().map(|l| (l.mcid, l.artifact)).collect();
        assert_eq!(art, vec![(0, true), (1, true), (2, false)]);
    }

    #[test]
    fn tree_in_an_object_stream() {
        let a = "<< /S /Document /K 9 0 R >>";
        let b = "<< /S /P /Pg 4 0 R /K [0 1] >>";
        let head = format!("8 0 9 {} ", a.len() + 1);
        let body = format!("{head}{a} {b}");
        let stm = format!(
            "<< /Type /ObjStm /N 2 /First {} /Length {} >>\nstream\n{body}\nendstream",
            head.len(),
            body.len()
        );
        let mut pdf = make_pdf_cat(
            TAGGED,
            &[("", "", "")],
            &["<< /Type /StructTreeRoot /K 8 0 R >>".into(), stm],
        );
        // a broken startxref: the rebuilt cross-reference data finds 8 and 9 in the stream
        let pos = pdf.windows(9).rposition(|w| w == b"startxref").unwrap();
        pdf.truncate(pos);
        pdf.extend_from_slice(b"startxref\n999999\n%%EOF\n");
        let d = Document::from_bytes(pdf).unwrap();
        assert!(matches!(d.raw(ObjRef::new(9, 0), &mut None), Raw::Stm(..)));
        assert_eq!(leaves(&both(&d), 0), vec![(0, 0, 2), (1, 0, 2)]);
    }

    // review-2-1 finding 4: a damaged element must not take other objects' numbers

    #[test]
    fn truncated_element_stops_at_endobj() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K [7 0 R 8 0 R 9 0 R] >>",
                "<< /S /P /Pg 4 0 R /K [0 ",
                "<< /S /P /Pg 4 0 R /K 1 >>",
                "<< /S /P /Pg 4 0 R /K 2 >>",
            ],
        );
        let mcids: Vec<u32> = leaves(&both(&d), 0).iter().map(|l| l.0).collect();
        assert_eq!(mcids, vec![0, 1, 2]);
    }

    #[test]
    fn truncated_dictionary_stops_at_endobj() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K [7 0 R 8 0 R] >>",
                "<< /S /P /Pg 4 0 R /K 0",
                "<< /S /P /Pg 4 0 R /K 1 >>",
            ],
        );
        let mcids: Vec<u32> = leaves(&both(&d), 0).iter().map(|l| l.0).collect();
        assert_eq!(mcids, vec![0, 1]);
    }

    #[test]
    fn truncated_element_stops_at_the_next_object_of_its_stream() {
        let a = "<< /S /Document /K [9 0 R 10 0 R] >>";
        let b = "<< /S /P /Pg 4 0 R /K [0 ";
        let c = "<< /S /P /Pg 4 0 R /K [1 2] >>";
        let head = format!("8 0 9 {} 10 {} ", a.len() + 1, a.len() + 1 + b.len() + 1);
        let body = format!("{head}{a} {b} {c}");
        let stm = format!(
            "<< /Type /ObjStm /N 3 /First {} /Length {} >>\nstream\n{body}\nendstream",
            head.len(),
            body.len()
        );
        let mut pdf = make_pdf_cat(
            TAGGED,
            &[("", "", "")],
            &["<< /Type /StructTreeRoot /K 8 0 R >>".into(), stm],
        );
        let pos = pdf.windows(9).rposition(|w| w == b"startxref").unwrap();
        pdf.truncate(pos);
        pdf.extend_from_slice(b"startxref\n999999\n%%EOF\n");
        let d = Document::from_bytes(pdf).unwrap();
        assert!(matches!(d.raw(ObjRef::new(9, 0), &mut None), Raw::Stm(..)));
        assert_eq!(leaves(&both(&d), 0), vec![(0, 0, 2), (1, 0, 3), (2, 0, 3)]);
    }

    // review-2-1 finding 5: legal but rare syntax reads the same in both walks

    /// (mcid, role, artifact) of page 0, read by both walks.
    fn roles(extra: &[&str]) -> Vec<(u32, String, bool)> {
        let t = both(&doc(TAGGED, 1, extra));
        t.pages[0].iter().map(|l| (l.mcid, String::from_utf8_lossy(t.role(l)).into_owned(), l.artifact)).collect()
    }

    const ROOT7: &str = "<< /Type /StructTreeRoot /K 7 0 R >>";

    #[test]
    fn indirect_role() {
        let got = roles(&[ROOT7, "<< /S 8 0 R /Pg 4 0 R /K [0 << /S 8 0 R /K 1 >>] >>", "/Span"]);
        assert_eq!(got, vec![(0, "Span".into(), false), (1, "Span".into(), false)]);
    }

    #[test]
    fn indirect_artifact_role() {
        let got = roles(&[ROOT7, "<< /S /P /Pg 4 0 R /K [0 << /S 8 0 R /K 1 >>] >>", "/Artifact"]);
        assert_eq!(got, vec![(0, "P".into(), false), (1, "Artifact".into(), true)]);
    }

    #[test]
    fn indirect_mcid() {
        let got = roles(&[ROOT7, "<< /S /P /Pg 4 0 R /K << /Type /MCR /MCID 8 0 R >> >>", "6"]);
        assert_eq!(got, vec![(6, "P".into(), false)]);
    }

    #[test]
    fn real_mcid() {
        let got = roles(&[ROOT7, "<< /S /P /Pg 4 0 R /K [<< /Type /MCR /MCID 4.0 >>] >>"]);
        assert_eq!(got, vec![(4, "P".into(), false)]);
    }

    #[test]
    fn repeated_keys_take_the_first() {
        assert_eq!(roles(&[ROOT7, "<< /S /P /Pg 4 0 R /K 0 /K 1 >>"]), vec![(0, "P".into(), false)]);
        let two = doc(TAGGED2, 2, &[ROOT7.replace("7 0 R", "9 0 R").as_str(), "<< /S /P /Pg 6 0 R /Pg 4 0 R /K 0 >>"]);
        let t = both(&two);
        assert_eq!((t.pages[0].len(), t.pages[1].len()), (0, 1));
        assert_eq!(roles(&[ROOT7, "<< /S /Span /S /P /Pg 4 0 R /K 0 >>"]), vec![(0, "Span".into(), false)]);
    }

    #[test]
    fn a_kid_that_is_a_stream_is_skipped() {
        let got = roles(&[ROOT7, "<< /S /P /Pg 4 0 R /K [8 0 R 1] >>", "<< /S /P /K 5 /Length 3 >>\nstream\nabc\nendstream"]);
        assert_eq!(got, vec![(1, "P".into(), false)]);
    }

    // review-2-1 finding 6: many role names

    #[test]
    fn many_role_names_each_get_an_id_up_to_the_cap() {
        let n = 70_000;
        let kids: String = (0..n).map(|i| format!("<< /S /R{i} /Pg 4 0 R /K {i} >>")).collect::<Vec<_>>().join(" ");
        let root = format!("<< /Type /StructTreeRoot /K [{kids}] >>");
        let t = read(&doc(TAGGED, 1, &[root.as_str()])).expect("a tree");
        assert_eq!(t.roles.len(), u16::MAX as usize);
        let p = &t.pages[0];
        assert_eq!(p.len(), n);
        assert_eq!(t.role(&p[7]), b"R7");
        assert_eq!(t.role(&p[u16::MAX as usize - 2]), format!("R{}", u16::MAX - 2).as_bytes());
        // past the cap: no role
        assert_eq!(t.role(&p[n - 1]), b"");
    }

    // review-2-1 finding 7: leaves counted as they are read

    #[test]
    fn leaves_before_and_after_references_keep_tree_order() {
        let d = doc(
            TAGGED,
            1,
            &[
                "<< /Type /StructTreeRoot /K 7 0 R >>",
                "<< /S /Div /Pg 4 0 R /K [0 << /S /P /K [1 8 0 R 4] >> 5 9 0 R 7] >>",
                "<< /S /Span /K [2 3] >>",
                "<< /S /P /Pg 4 0 R /K 6 >>",
            ],
        );
        let mcids: Vec<u32> = leaves(&both(&d), 0).iter().map(|l| l.0).collect();
        assert_eq!(mcids, (0..8).collect::<Vec<_>>());
    }

    #[test]
    fn mark_info_decides_whether_tags_are_used() {
        let extra = [
            "<< /Type /StructTreeRoot /K 7 0 R >>",
            "<< /S /P /Pg 4 0 R /K 0 >>",
        ];
        let d = doc(TAGGED, 1, &extra);
        assert!(d.is_tagged());
        let d = doc(
            "/MarkInfo << /Marked true /Suspects true >> /StructTreeRoot 6 0 R",
            1,
            &extra,
        );
        assert!(!d.is_tagged() && d.structure().is_none());
        assert_eq!(d.struct_tree().map(|t| t.leaves()), Some(1));
        let d = doc("/StructTreeRoot 6 0 R", 1, &extra);
        assert!(!d.is_tagged());
        assert!(d.struct_tree().is_some_and(|t| !t.marked));
        let d = doc("", 1, &[]);
        assert!(d.struct_tree().is_none() && !d.is_tagged());
    }

    /// The real files of the benchmark: `cargo test --release -p prasasti-pdf -- --ignored structure`
    /// after `uv run --project bench bench/fetch.py --set all`.
    #[test]
    #[ignore = "needs bench/corpus/download"]
    fn structure_of_the_corpus() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/corpus/download");
        let want = [
            ("p17.pdf", 36_670),
            ("fw9--2024.pdf", 295),
            ("NIST.CSWP.29.pdf", 677),
            ("f1040--2024.pdf", 300),
            ("NIST.SP.800-63-3.pdf", 1_920),
        ];
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .expect("bench/corpus/download")
            .flatten()
            .map(|e| e.path())
            .collect();
        files.sort();
        for f in &files {
            let d = Document::open(f).unwrap();
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            // the page tree apart: extraction has it already when the tree is read
            let _ = d.pages();
            let mut times: Vec<f64> = (0..5)
                .map(|_| {
                    let t0 = std::time::Instant::now();
                    let _ = read(&d);
                    t0.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            let fast = read(&d);
            let slow = read_generic(&d);
            assert_eq!(
                fast.as_ref().map(seen),
                slow.as_ref().map(seen),
                "{name}: the scanner and the generic walk differ"
            );
            let n = fast.as_ref().map(|t| t.leaves());
            println!(
                "{name}: leaves {n:?}, tagged {}, tree read in {:.1} ms (median of 5)",
                d.is_tagged(),
                times[2]
            );
            if let Some((_, w)) = want.iter().find(|(f, _)| *f == name) {
                assert_eq!(n, Some(*w), "{name}");
            }
        }
        // an encrypted copy reads the same as the plain file
        let p17 = dir.join("p17.pdf");
        if p17.exists()
            && std::process::Command::new("qpdf")
                .arg("--version")
                .output()
                .is_ok()
        {
            let out =
                std::env::temp_dir().join(format!("prasasti-structure-{}.pdf", std::process::id()));
            let ok = std::process::Command::new("qpdf")
                .args(["--encrypt", "", "owner", "256", "--"])
                .arg(&p17)
                .arg(&out)
                .status()
                .unwrap();
            assert!(ok.success());
            let enc = Document::open(&out).unwrap();
            assert!(enc.is_encrypted());
            let plain = Document::open(&p17).unwrap();
            assert_eq!(
                read(&enc).as_ref().map(seen),
                read(&plain).as_ref().map(seen)
            );
            println!("p17 encrypted with AES-256: same leaves");
            let _ = std::fs::remove_file(&out);
        }
    }
}
