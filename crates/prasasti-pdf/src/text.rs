//! Content stream interpretation for text: tracks the graphics and text
//! state and records positioned runs of text.

use std::collections::HashMap;
use std::sync::Arc;

use crate::content::{ContentLexer, Operand, Token};
use crate::document::{Document, PageInfo};
use crate::font::{Font, load_font};
use crate::object::{Dict, Object, ObjRef};

pub type Matrix = [f64; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

#[inline]
pub fn mul(a: &Matrix, b: &Matrix) -> Matrix {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

/// A run of text drawn along one baseline, in user space.
#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub start: u32,
    pub end: u32,
    /// Start and end of the baseline.
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// Font size in user space.
    pub size: f32,
    /// Width of a space in user space.
    pub space: f32,
}

/// Text in no marked-content sequence with an MCID.
pub const NO_TAG: u32 = u32::MAX;
/// Text inside an `/Artifact` marked-content sequence.
pub const ARTIFACT: u32 = u32::MAX - 1;

/// The marked-content sequence that the page text belongs to from byte `at`
/// on, until the next mark. On a page with text the first mark is at 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub at: u32,
    /// Baseline start of the text at `at`.
    pub x: f32,
    pub y: f32,
    /// The MCID, or [`NO_TAG`] or [`ARTIFACT`].
    pub mcid: u32,
    /// 0: the page's content stream. Else the object number of the form
    /// XObject whose own marked content this is (the `/Stm` of a marked-content
    /// reference). Always 0 with `NO_TAG` and `ARTIFACT`.
    pub scope: u32,
}

#[derive(Default)]
pub struct PageRuns {
    pub text: String,
    pub runs: Vec<Run>,
    /// Where the marked-content sequence changes, in text order. Runs are
    /// merged across sequences, so a mark can fall inside a run.
    pub marks: Vec<Mark>,
}

#[derive(Clone)]
struct GState {
    ctm: Matrix,
    font: Option<Arc<Font>>,
    size: f64,
    char_spacing: f64,
    word_spacing: f64,
    hscale: f64,
    leading: f64,
    rise: f64,
}

impl Default for GState {
    fn default() -> Self {
        GState {
            ctm: IDENTITY,
            font: None,
            size: 0.0,
            char_spacing: 0.0,
            word_spacing: 0.0,
            hscale: 1.0,
            leading: 0.0,
            rise: 0.0,
        }
    }
}

struct Interp<'d> {
    doc: &'d Document,
    gs: GState,
    stack: Vec<GState>,
    tm: Matrix,
    tlm: Matrix,
    out: PageRuns,
    fallback: Arc<Font>,
    forms: Vec<ObjRef>,
    /// The tag under each open marked-content sequence.
    mc: Vec<u32>,
    /// The effective tag: the innermost MCID or artifact, else `NO_TAG`.
    cur: u32,
    /// The scope of MCIDs met now (see `Mark::scope`).
    scope: u32,
    /// Inside a form painted under an MCID or an artifact: the form's
    /// content belongs to that tag, and its own MCIDs don't change it.
    owned: bool,
    /// (mcid, scope) of the last mark.
    last: (u32, u32),
}

/// Open marked-content sequences kept at most; deeper ones inherit the tag.
const MAX_MARKED: usize = 4096;
/// MCIDs at or above this are ignored (they would collide with the sentinels).
const MAX_MCID: f64 = 4.0e9;

/// Extract positioned text runs from a page.
pub fn page_runs(doc: &Document, page: &PageInfo) -> PageRuns {
    let content = doc.page_content(page);
    let mut it = Interp {
        doc,
        gs: GState::default(),
        stack: Vec::new(),
        tm: IDENTITY,
        tlm: IDENTITY,
        out: PageRuns { text: String::with_capacity(content.len() / 2), runs: Vec::with_capacity(64), marks: Vec::new() },
        fallback: Arc::new(Font::fallback()),
        forms: Vec::new(),
        mc: Vec::new(),
        cur: NO_TAG,
        scope: 0,
        owned: false,
        last: (NO_TAG, 0),
    };
    let empty = Dict::new();
    let res = page.resources.as_ref().unwrap_or(&empty);
    it.run(&content, res, 0);
    it.out
}

struct ResCache {
    fonts: HashMap<Vec<u8>, Arc<Font>>,
    /// MCID of a named property list (`NO_TAG` when it has none).
    props: HashMap<Vec<u8>, u32>,
}

impl<'d> Interp<'d> {
    fn run(&mut self, content: &[u8], resources: &Dict, depth: u32) {
        let mut lx = ContentLexer::new(content);
        let mut cache = ResCache { fonts: HashMap::new(), props: HashMap::new() };
        let base_stack = self.stack.len();
        let base_mc = self.mc.len();
        loop {
            lx.reset();
            let op = match lx.next_op() {
                Token::Op(op) => op,
                Token::Eof => break,
            };
            let ops = &lx.operands;
            let num = |i: usize| -> f64 {
                match ops.get(i) {
                    Some(Operand::Num(v)) => *v,
                    _ => 0.0,
                }
            };
            // operands are numbers at the end of the list for most operators
            let tail = |k: usize| -> [f64; 6] {
                let mut r = [0.0; 6];
                let n = ops.len();
                if n >= k {
                    for j in 0..k {
                        if let Operand::Num(v) = ops[n - k + j] {
                            r[j] = v;
                        }
                    }
                }
                r
            };
            match op {
                b"q" => {
                    if self.stack.len() < 256 {
                        self.stack.push(self.gs.clone());
                    }
                }
                b"Q" => {
                    if self.stack.len() > base_stack {
                        if let Some(g) = self.stack.pop() {
                            self.gs = g;
                        }
                    }
                }
                b"cm" => {
                    let t = tail(6);
                    self.gs.ctm = mul(&t, &self.gs.ctm);
                }
                b"BT" => {
                    self.tm = IDENTITY;
                    self.tlm = IDENTITY;
                }
                b"ET" => {}
                b"Tf" => {
                    let size = num(ops.len().saturating_sub(1));
                    self.gs.size = size;
                    let name = ops.iter().rev().find_map(|o| match o {
                        Operand::Name(a, b) => Some((*a, *b)),
                        _ => None,
                    });
                    if let Some((a, b)) = name {
                        let key = lx.bytes(a, b).to_vec();
                        let font = match cache.fonts.get(&key) {
                            Some(f) => f.clone(),
                            None => {
                                let f = self.lookup_font(resources, &key);
                                cache.fonts.insert(key, f.clone());
                                f
                            }
                        };
                        self.gs.font = Some(font);
                    }
                }
                b"Tc" => self.gs.char_spacing = tail(1)[0],
                b"Tw" => self.gs.word_spacing = tail(1)[0],
                b"Tz" => self.gs.hscale = tail(1)[0] / 100.0,
                b"TL" => self.gs.leading = tail(1)[0],
                b"Ts" => self.gs.rise = tail(1)[0],
                b"Tr" | b"Tk" => {}
                b"Td" => {
                    let t = tail(2);
                    self.tlm = mul(&[1.0, 0.0, 0.0, 1.0, t[0], t[1]], &self.tlm);
                    self.tm = self.tlm;
                }
                b"TD" => {
                    let t = tail(2);
                    self.gs.leading = -t[1];
                    self.tlm = mul(&[1.0, 0.0, 0.0, 1.0, t[0], t[1]], &self.tlm);
                    self.tm = self.tlm;
                }
                b"Tm" => {
                    let t = tail(6);
                    self.tlm = t;
                    self.tm = t;
                }
                b"T*" => self.next_line(),
                b"Tj" => {
                    if let Some(Operand::Str(a, b)) = ops.iter().rev().find(|o| matches!(o, Operand::Str(..))) {
                        self.show(lx.bytes(*a, *b));
                    }
                }
                b"'" => {
                    self.next_line();
                    if let Some(Operand::Str(a, b)) = ops.iter().rev().find(|o| matches!(o, Operand::Str(..))) {
                        self.show(lx.bytes(*a, *b));
                    }
                }
                b"\"" => {
                    if ops.len() >= 3 {
                        self.gs.word_spacing = num(ops.len() - 3);
                        self.gs.char_spacing = num(ops.len() - 2);
                    }
                    self.next_line();
                    if let Some(Operand::Str(a, b)) = ops.iter().rev().find(|o| matches!(o, Operand::Str(..))) {
                        self.show(lx.bytes(*a, *b));
                    }
                }
                b"TJ" => {
                    for o in ops.iter() {
                        match *o {
                            Operand::Str(a, b) => self.show(lx.bytes(a, b)),
                            Operand::Num(v) => self.adjust(v),
                            _ => {}
                        }
                    }
                }
                b"Do" => {
                    if depth < 12 {
                        if let Some(Operand::Name(a, b)) = ops.last() {
                            let name = lx.bytes(*a, *b).to_vec();
                            self.do_xobject(resources, &name, depth);
                        }
                    }
                }
                b"BMC" | b"BDC" => {
                    let mut tag = self.cur;
                    if let Some(Operand::Name(a, b)) = ops.first() {
                        if lx.bytes(*a, *b) == b"Artifact" {
                            tag = ARTIFACT;
                        } else if op == b"BDC" && !self.owned {
                            match ops.get(1) {
                                // a named property list in the resources
                                Some(Operand::Name(a, b)) => {
                                    let key = lx.bytes(*a, *b);
                                    let v = match cache.props.get(key) {
                                        Some(v) => *v,
                                        None => {
                                            let v = self.lookup_mcid(resources, key);
                                            cache.props.insert(key.to_vec(), v);
                                            v
                                        }
                                    };
                                    if v != NO_TAG {
                                        tag = v;
                                    }
                                }
                                // an inline dictionary: /MCID at its top level
                                Some(Operand::DictStart) => {
                                    let mut level = 0i32;
                                    for k in 1..ops.len() {
                                        match ops[k] {
                                            Operand::DictStart | Operand::ArrayStart => level += 1,
                                            Operand::DictEnd | Operand::ArrayEnd => level -= 1,
                                            Operand::Name(a, b) if level == 1 && lx.bytes(a, b) == b"MCID" => {
                                                if let Some(Operand::Num(v)) = ops.get(k + 1) {
                                                    if (0.0..MAX_MCID).contains(v) {
                                                        tag = *v as u32;
                                                    }
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    if self.mc.len() < MAX_MARKED {
                        self.mc.push(self.cur);
                        self.cur = tag;
                    }
                }
                b"EMC" => {
                    if self.mc.len() > base_mc {
                        if let Some(t) = self.mc.pop() {
                            self.cur = t;
                        }
                    }
                }
                b"BI" => {}
                b"ID" => lx.skip_inline_image(),
                _ => {}
            }
        }
        // sequences left open by this stream end with it
        while self.mc.len() > base_mc {
            if let Some(t) = self.mc.pop() {
                self.cur = t;
            }
        }
        // unbalanced q inside a form or page: restore
        while self.stack.len() > base_stack {
            if let Some(g) = self.stack.pop() {
                self.gs = g;
            }
        }
    }

    fn next_line(&mut self) {
        self.tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -self.gs.leading], &self.tlm);
        self.tm = self.tlm;
    }

    fn lookup_font(&self, resources: &Dict, name: &[u8]) -> Arc<Font> {
        let fonts = match self.doc.dict_get(resources, b"Font") {
            Some(f) => f,
            None => return self.fallback.clone(),
        };
        let Some(fd) = fonts.as_dict() else { return self.fallback.clone() };
        match fd.get(name) {
            Some(o) => load_font(self.doc, o),
            None => self.fallback.clone(),
        }
    }

    /// The MCID of the property list `name` in the resources' `/Properties`.
    fn lookup_mcid(&self, resources: &Dict, name: &[u8]) -> u32 {
        let Some(props) = self.doc.dict_get(resources, b"Properties") else { return NO_TAG };
        let Some(pd) = props.as_dict() else { return NO_TAG };
        let Some(entry) = pd.get(name) else { return NO_TAG };
        let o = self.doc.resolve(entry);
        match o.as_dict().and_then(|d| self.doc.dict_get(d, b"MCID")).and_then(|v| v.as_f64()) {
            Some(v) if (0.0..MAX_MCID).contains(&v) && v.fract() == 0.0 => v as u32,
            _ => NO_TAG,
        }
    }

    /// TJ number: move the text position by -v/1000 em.
    fn adjust(&mut self, v: f64) {
        let tx = -v / 1000.0 * self.gs.size * self.gs.hscale;
        self.tm[4] += tx * self.tm[0];
        self.tm[5] += tx * self.tm[1];
    }

    fn show(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let font = self.gs.font.clone().unwrap_or_else(|| self.fallback.clone());
        let size = self.gs.size;
        let th = self.gs.hscale;
        let tc = self.gs.char_spacing;
        let tw = self.gs.word_spacing;
        let single_byte = !font.is_multibyte();
        let m = mul(&self.tm, &self.gs.ctm);
        // start of the baseline (with rise)
        let x0 = self.gs.rise * m[2] + m[4];
        let y0 = self.gs.rise * m[3] + m[5];
        let text_start = self.out.text.len();
        let mut advance = 0.0f64;
        let out = &mut self.out.text;
        let vertical = font.vertical;
        font.for_each_char(bytes, |code, n, uni, w| {
            if let Some(u) = uni {
                u.push_to(out);
            }
            let is_space = code == 32 && n == 1 && single_byte;
            if vertical {
                advance += size + tc + if is_space { tw } else { 0.0 };
            } else {
                advance += (w as f64 * size + tc + if is_space { tw } else { 0.0 }) * th;
            }
        });
        // move the text matrix
        if vertical {
            self.tm[4] -= advance * self.tm[2];
            self.tm[5] -= advance * self.tm[3];
        } else {
            self.tm[4] += advance * self.tm[0];
            self.tm[5] += advance * self.tm[1];
        }
        let text_end = self.out.text.len();
        if text_end == text_start {
            return;
        }
        let scope = if self.cur == NO_TAG || self.cur == ARTIFACT { 0 } else { self.scope };
        if self.last != (self.cur, scope) || self.out.marks.is_empty() {
            self.last = (self.cur, scope);
            self.out.marks.push(Mark { at: text_start as u32, x: x0 as f32, y: y0 as f32, mcid: self.cur, scope });
        }
        let (x1, y1) = if vertical {
            (x0 - advance * m[2], y0 - advance * m[3])
        } else {
            (x0 + advance * m[0], y0 + advance * m[1])
        };
        let vscale = (m[2] * m[2] + m[3] * m[3]).sqrt();
        let fsize = (size.abs() * vscale) as f32;
        let hscale = (m[0] * m[0] + m[1] * m[1]).sqrt();
        let space = (font.space_width as f64 * size.abs() * hscale * th + tw.max(0.0) * hscale) as f32;
        let run = Run {
            start: text_start as u32,
            end: text_end as u32,
            x0: x0 as f32,
            y0: y0 as f32,
            x1: x1 as f32,
            y1: y1 as f32,
            size: if fsize.is_finite() && fsize > 0.0 { fsize } else { 1.0 },
            space: if space.is_finite() && space > 0.0 { space } else { fsize * 0.25 },
        };
        // Extend the previous run when this one continues it seamlessly.
        if let Some(prev) = self.out.runs.last_mut() {
            if prev.end as usize == text_start
                && (prev.size - run.size).abs() < 0.01 * run.size.max(1.0)
                && (prev.y1 - run.y0).abs() < 0.01 * run.size.max(1.0)
                && (prev.x1 - run.x0).abs() < 0.05 * run.size.max(1.0)
                && (prev.y0 - prev.y1).abs() < 1e-3
                && (run.y0 - run.y1).abs() < 1e-3
            {
                prev.end = run.end;
                prev.x1 = run.x1;
                prev.y1 = run.y1;
                return;
            }
        }
        self.out.runs.push(run);
    }

    fn do_xobject(&mut self, resources: &Dict, name: &[u8], depth: u32) {
        let Some(xobjs) = self.doc.dict_get(resources, b"XObject") else { return };
        let Some(xd) = xobjs.as_dict() else { return };
        let Some(entry) = xd.get(name) else { return };
        let r = entry.as_ref();
        if let Some(r) = r {
            if self.forms.contains(&r) {
                return;
            }
        }
        let obj = self.doc.resolve_arc(entry);
        let Some(stream) = obj.as_stream() else { return };
        if stream.dict.get_name(b"Subtype") != Some(&b"Form"[..]) {
            return;
        }
        let content = self.doc.decode_stream(stream);
        let matrix: Matrix = match stream.dict.get(b"Matrix").map(|o| self.doc.resolve(o)) {
            Some(Object::Array(a)) if a.len() == 6 => {
                let mut m = [0.0; 6];
                for (i, v) in a.iter().enumerate() {
                    m[i] = self.doc.resolve(v).as_f64().unwrap_or(0.0);
                }
                m
            }
            _ => IDENTITY,
        };
        let form_res = stream.dict.get(b"Resources").map(|o| self.doc.resolve(o)).and_then(|o| o.as_dict().cloned());
        let saved = self.gs.clone();
        let saved_tm = (self.tm, self.tlm);
        // A form painted inside an MCID or an artifact belongs to it. One
        // painted outside has marked content of its own, which the structure
        // tree reaches through /Stm with the form's object number.
        let (saved_scope, saved_owned) = (self.scope, self.owned);
        if self.cur == NO_TAG {
            if let Some(r) = r {
                self.scope = r.num;
            }
        } else {
            self.owned = true;
        }
        self.gs.ctm = mul(&matrix, &self.gs.ctm);
        if let Some(r) = r {
            self.forms.push(r);
        }
        match &form_res {
            Some(fr) => self.run(&content, fr, depth + 1),
            None => self.run(&content, resources, depth + 1),
        }
        if r.is_some() {
            self.forms.pop();
        }
        self.scope = saved_scope;
        self.owned = saved_owned;
        self.gs = saved;
        self.tm = saved_tm.0;
        self.tlm = saved_tm.1;
    }
}
