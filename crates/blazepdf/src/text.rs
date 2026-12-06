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

#[derive(Default)]
pub struct PageRuns {
    pub text: String,
    pub runs: Vec<Run>,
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
}

/// Extract positioned text runs from a page.
pub fn page_runs(doc: &Document, page: &PageInfo) -> PageRuns {
    let content = doc.page_content(page);
    let mut it = Interp {
        doc,
        gs: GState::default(),
        stack: Vec::new(),
        tm: IDENTITY,
        tlm: IDENTITY,
        out: PageRuns { text: String::with_capacity(content.len() / 2), runs: Vec::with_capacity(64) },
        fallback: Arc::new(Font::fallback()),
        forms: Vec::new(),
    };
    let empty = Dict::new();
    let res = page.resources.as_ref().unwrap_or(&empty);
    it.run(&content, res, 0);
    it.out
}

struct ResCache {
    fonts: HashMap<Vec<u8>, Arc<Font>>,
}

impl<'d> Interp<'d> {
    fn run(&mut self, content: &[u8], resources: &Dict, depth: u32) {
        let mut lx = ContentLexer::new(content);
        let mut cache = ResCache { fonts: HashMap::new() };
        let base_stack = self.stack.len();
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
                b"BI" => {}
                b"ID" => lx.skip_inline_image(),
                _ => {}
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
        self.gs = saved;
        self.tm = saved_tm.0;
        self.tlm = saved_tm.1;
    }
}
