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

/// A straight line drawn on the page, in user space: horizontal (`y0 == y1`,
/// `x0 < x1`) or vertical (`x0 == x1`, `y0 < y1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

#[derive(Default)]
pub struct PageRuns {
    pub text: String,
    pub runs: Vec<Run>,
    /// Drawn rules: stroked lines, thin filled bars and the edges of stroked
    /// rectangles, merged where they continue each other. Sorted: horizontal
    /// rules by y then x, then vertical rules by x then y.
    pub rules: Vec<Rule>,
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
    line_width: f64,
    stroke: Paint,
    fill: Paint,
    /// Opacity of strokes and fills (`/CA`, `/ca` of an ExtGState).
    stroke_alpha: f64,
    fill_alpha: f64,
    /// The clip, when it is known to be a rectangle: x0, y0, x1, y1.
    clip: Option<[f64; 4]>,
}

/// What is known of a colour: its space, and whether it is white.
#[derive(Clone, Copy)]
struct Paint {
    space: Space,
    white: bool,
}

impl Paint {
    const BLACK_GRAY: Paint = Paint { space: Space::Gray, white: false };

    fn new(space: Space) -> Paint {
        // every space starts at a colour that isn't white (black, tint 1, no
        // pattern), but the /None separation paints nothing at all
        Paint { space, white: space == Space::Invisible }
    }
}

/// A colour space, as far as telling white from not white goes.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Space {
    Gray,
    Rgb,
    Cmyk,
    /// Separation or DeviceN: white when every tint is 0.
    Tint,
    /// A pattern is never white.
    Pattern,
    /// Lab: white when L is 100 and a and b are near 0 (L 100 with a
    /// strong a or b is a light colour).
    Lab,
    /// A separation or DeviceN of colourant /None: nothing is painted.
    Invisible,
    /// Indexed or unknown: judged by the number of components.
    Other,
}

impl Space {
    /// Whether the components of `sc`/`scn` (numbers only) paint white.
    fn white(self, v: &[f64]) -> bool {
        match self {
            Space::Gray => v.len() == 1 && v[0] >= 0.999,
            Space::Rgb => v.len() == 3 && v.iter().all(|&c| c >= 0.999),
            Space::Cmyk => v.len() == 4 && v.iter().all(|&c| c <= 0.001),
            Space::Tint => !v.is_empty() && v.iter().all(|&c| c <= 0.001),
            Space::Pattern => false,
            Space::Lab => v.len() == 3 && v[0] >= 99.9 && v[1].abs() < 1.0 && v[2].abs() < 1.0,
            Space::Invisible => true,
            Space::Other => match v.len() {
                3 => v.iter().all(|&c| c >= 0.999),
                4 => v.iter().all(|&c| c <= 0.001),
                _ => false,
            },
        }
    }

    fn of_family(name: &[u8]) -> Option<Space> {
        Some(match name {
            b"DeviceGray" | b"G" | b"CalGray" => Space::Gray,
            b"DeviceRGB" | b"RGB" | b"CalRGB" => Space::Rgb,
            b"DeviceCMYK" | b"CMYK" => Space::Cmyk,
            b"Separation" | b"DeviceN" => Space::Tint,
            b"Pattern" => Space::Pattern,
            b"Lab" => Space::Lab,
            b"Indexed" | b"I" => Space::Other,
            _ => return None,
        })
    }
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
            line_width: 1.0,
            stroke: Paint::BLACK_GRAY,
            fill: Paint::BLACK_GRAY,
            stroke_alpha: 1.0,
            fill_alpha: 1.0,
            clip: None,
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
    /// The path under construction: points in user space, and its subpaths
    /// as (index of the first point, closed).
    pts: Vec<(f64, f64)>,
    subs: Vec<(usize, bool)>,
    /// `W` or `W*` seen: the path becomes the clip at the next painting operator.
    clip_next: bool,
    /// Rules before merging, at most `MAX_RAW_RULES`.
    raw: Vec<Rule>,
}

/// Raw rules kept per page; past this the page is a drawing and the rest
/// are not collected.
const MAX_RAW_RULES: usize = 20_000;
/// Path points kept per path.
const MAX_PATH_POINTS: usize = 4 * MAX_RAW_RULES;
/// Rules shorter than this (in user space) are dropped: check boxes, ticks.
const MIN_RULE: f64 = 4.0;
/// A filled bar at most this thick is a rule; a stroke wider than twice this
/// is a band, not a rule.
const MAX_THICK: f64 = 3.0;
/// How far from horizontal or vertical a piece may be and still be a rule.
const AXIS_SLACK: f64 = 0.5;

/// Open marked-content sequences kept at most; deeper ones inherit the tag.
const MAX_MARKED: usize = 4096;
/// MCIDs at or above this are ignored (they would collide with the sentinels).
const MAX_MCID: f64 = 4.0e9;

#[cfg(test)]
thread_local! {
    /// Pages whose runs this thread read: how often extraction reads a page.
    pub(crate) static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Extract positioned text runs from a page.
pub fn page_runs(doc: &Document, page: &PageInfo) -> PageRuns {
    #[cfg(test)]
    READS.with(|r| r.set(r.get() + 1));
    let content = doc.page_content(page);
    let mut it = Interp {
        doc,
        gs: GState::default(),
        stack: Vec::new(),
        tm: IDENTITY,
        tlm: IDENTITY,
        out: PageRuns {
            text: String::with_capacity(content.len() / 2),
            runs: Vec::with_capacity(64),
            rules: Vec::new(),
            marks: Vec::new(),
        },
        fallback: Arc::new(Font::fallback()),
        forms: Vec::new(),
        mc: Vec::new(),
        cur: NO_TAG,
        scope: 0,
        owned: false,
        last: (NO_TAG, 0),
        pts: Vec::new(),
        subs: Vec::new(),
        clip_next: false,
        raw: Vec::new(),
    };
    let empty = Dict::new();
    let res = page.resources.as_ref().unwrap_or(&empty);
    it.run(&content, res, 0);
    it.out.rules = merge_rules(std::mem::take(&mut it.raw), &page.media_box);
    it.out
}

/// Clip the raw rules to the page, sort them, and join those that continue
/// each other on one line (the borders of neighbouring cells, the dashes of a
/// dashed line drawn one by one). Rules shorter than `MIN_RULE` after joining
/// are dropped.
///
/// A line is the rules within 0.75 of the first one (by position across the
/// rule), and every rule of it is put at that position; along the line, rules
/// that touch or sit within 2 are joined in one sweep. Merging the result
/// again changes nothing.
pub fn merge_rules(raw: Vec<Rule>, media: &[f64; 4]) -> Vec<Rule> {
    if raw.is_empty() {
        return raw;
    }
    let (mx0, my0) = (media[0].min(media[2]) as f32, media[1].min(media[3]) as f32);
    let (mx1, my1) = (media[0].max(media[2]) as f32, media[1].max(media[3]) as f32);
    // (vertical, at, from, to)
    let mut v: Vec<(bool, f32, f32, f32)> = Vec::with_capacity(raw.len());
    for r in raw {
        let vertical = r.x0 == r.x1;
        let (at, a, b, lo, hi, alo, ahi) =
            if vertical { (r.x0, r.y0, r.y1, my0, my1, mx0, mx1) } else { (r.y0, r.x0, r.x1, mx0, mx1, my0, my1) };
        if !(at >= alo && at <= ahi) {
            continue;
        }
        let (a, b) = (a.max(lo), b.min(hi));
        if b - a >= MIN_RULE as f32 / 2.0 {
            v.push((vertical, at, a, b));
        }
    }
    v.sort_by(|p, q| p.0.cmp(&q.0).then(p.1.total_cmp(&q.1)));
    let mut out: Vec<(bool, f32, f32, f32)> = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        let (vertical, at) = (v[i].0, v[i].1);
        let mut j = i;
        while j < v.len() && v[j].0 == vertical && v[j].1 - at <= 0.75 {
            j += 1;
        }
        let line = &mut v[i..j];
        line.sort_by(|p, q| p.2.total_cmp(&q.2).then(p.3.total_cmp(&q.3)));
        let mut cur = (vertical, at, line[0].2, line[0].3);
        for r in &line[1..] {
            if r.2 <= cur.3 + 2.0 {
                cur.3 = cur.3.max(r.3);
            } else {
                out.push(cur);
                cur = (vertical, at, r.2, r.3);
            }
        }
        out.push(cur);
        i = j;
    }
    out.into_iter()
        .filter(|r| r.3 - r.2 >= MIN_RULE as f32)
        .map(|(vertical, at, a, b)| {
            if vertical { Rule { x0: at, y0: a, x1: at, y1: b } } else { Rule { x0: a, y0: at, x1: b, y1: at } }
        })
        .collect()
}

struct ResCache {
    fonts: HashMap<Vec<u8>, Arc<Font>>,
    /// MCID of a named property list (`NO_TAG` when it has none).
    props: HashMap<Vec<u8>, u32>,
    /// Named colour spaces of the resources.
    spaces: HashMap<Vec<u8>, Space>,
}

impl<'d> Interp<'d> {
    fn run(&mut self, content: &[u8], resources: &Dict, depth: u32) {
        let mut lx = ContentLexer::new(content);
        let mut cache = ResCache { fonts: HashMap::new(), props: HashMap::new(), spaces: HashMap::new() };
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
                b"m" => {
                    let t = tail(2);
                    if self.pts.len() < MAX_PATH_POINTS {
                        let p = self.pt(t[0], t[1]);
                        self.subs.push((self.pts.len(), false));
                        self.pts.push(p);
                    }
                }
                b"l" => {
                    let t = tail(2);
                    if self.pts.len() < MAX_PATH_POINTS {
                        let p = self.pt(t[0], t[1]);
                        if self.subs.is_empty() {
                            self.subs.push((self.pts.len(), false));
                        }
                        self.pts.push(p);
                    }
                }
                b"c" | b"v" | b"y" => {
                    // a curve moves the current point; a NaN point before the
                    // end marks the bend so no rule is drawn across it
                    let t = tail(2);
                    if self.pts.len() < MAX_PATH_POINTS {
                        let p = self.pt(t[0], t[1]);
                        if self.subs.is_empty() {
                            self.subs.push((self.pts.len(), false));
                        }
                        self.pts.push((f64::NAN, f64::NAN));
                        self.pts.push(p);
                    }
                }
                b"h" => {
                    if let Some(s) = self.subs.last_mut() {
                        s.1 = true;
                    }
                }
                b"re" => {
                    let t = tail(4);
                    if self.pts.len() < MAX_PATH_POINTS {
                        self.subs.push((self.pts.len(), true));
                        let (x, y, w, h) = (t[0], t[1], t[2], t[3]);
                        for (px, py) in [(x, y), (x + w, y), (x + w, y + h), (x, y + h)] {
                            let p = self.pt(px, py);
                            self.pts.push(p);
                        }
                    }
                }
                b"S" => self.paint(true, false, false),
                b"s" => self.paint(true, false, true),
                b"f" | b"F" | b"f*" => self.paint(false, true, false),
                b"B" | b"B*" => self.paint(true, true, false),
                b"b" | b"b*" => self.paint(true, true, true),
                b"n" => self.paint(false, false, false),
                b"W" | b"W*" => self.clip_next = true,
                b"gs" => {
                    if let Some(Operand::Name(a, b)) = ops.last() {
                        let key = lx.bytes(*a, *b).to_vec();
                        self.ext_gstate(resources, &key);
                    }
                }
                b"w" => self.gs.line_width = tail(1)[0],
                b"G" | b"g" | b"RG" | b"rg" | b"K" | b"k" => {
                    let (space, k) = match op {
                        b"G" | b"g" => (Space::Gray, 1),
                        b"RG" | b"rg" => (Space::Rgb, 3),
                        _ => (Space::Cmyk, 4),
                    };
                    let t = tail(k);
                    let paint = Paint { space, white: space.white(&t[..k]) };
                    if op[0].is_ascii_uppercase() {
                        self.gs.stroke = paint;
                    } else {
                        self.gs.fill = paint;
                    }
                }
                b"CS" | b"cs" => {
                    let space = match ops.last() {
                        Some(Operand::Name(a, b)) => {
                            let key = lx.bytes(*a, *b);
                            match cache.spaces.get(key) {
                                Some(s) => *s,
                                None => {
                                    let s = self.lookup_space(resources, key);
                                    cache.spaces.insert(key.to_vec(), s);
                                    s
                                }
                            }
                        }
                        _ => Space::Other,
                    };
                    if op == b"CS" {
                        self.gs.stroke = Paint::new(space);
                    } else {
                        self.gs.fill = Paint::new(space);
                    }
                }
                b"SC" | b"SCN" | b"sc" | b"scn" => {
                    // a pattern name in the operands: not white
                    let nums = ops.iter().all(|o| matches!(o, Operand::Num(_)));
                    let paint = if op[0] == b'S' { &mut self.gs.stroke } else { &mut self.gs.fill };
                    paint.white = nums && ops.len() <= 32 && {
                        let v: Vec<f64> = ops
                            .iter()
                            .map(|o| match o {
                                Operand::Num(v) => *v,
                                _ => 0.0,
                            })
                            .collect();
                        paint.space.white(&v)
                    };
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

    /// A point in user space.
    #[inline]
    fn pt(&self, x: f64, y: f64) -> (f64, f64) {
        let m = &self.gs.ctm;
        (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5])
    }

    /// Keep the piece from `a` to `b` when it is a horizontal or vertical
    /// rule, clipped to a rectangular clip.
    fn rule(&mut self, a: (f64, f64), b: (f64, f64)) {
        if self.raw.len() >= MAX_RAW_RULES {
            return;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
        // NaN (a bend, or bad operands) fails both tests
        let horizontal = y1 - y0 <= AXIS_SLACK && x1 - x0 >= MIN_RULE / 2.0;
        let vertical = x1 - x0 <= AXIS_SLACK && y1 - y0 >= MIN_RULE / 2.0;
        if !(horizontal || vertical) || !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            return;
        }
        if let Some(c) = self.gs.clip {
            if horizontal {
                let y = (y0 + y1) / 2.0;
                if y < c[1] - AXIS_SLACK || y > c[3] + AXIS_SLACK {
                    return;
                }
                x0 = x0.max(c[0]);
                x1 = x1.min(c[2]);
                if x1 - x0 < MIN_RULE / 2.0 {
                    return;
                }
            } else {
                let x = (x0 + x1) / 2.0;
                if x < c[0] - AXIS_SLACK || x > c[2] + AXIS_SLACK {
                    return;
                }
                y0 = y0.max(c[1]);
                y1 = y1.min(c[3]);
                if y1 - y0 < MIN_RULE / 2.0 {
                    return;
                }
            }
        }
        if horizontal {
            let y = ((y0 + y1) / 2.0) as f32;
            self.raw.push(Rule { x0: x0 as f32, y0: y, x1: x1 as f32, y1: y });
        } else {
            let x = ((x0 + x1) / 2.0) as f32;
            self.raw.push(Rule { x0: x, y0: y0 as f32, x1: x, y1: y1 as f32 });
        }
    }

    /// The axis-aligned rectangle that subpath `k` is, if it is one.
    fn rect_of(&self, k: usize) -> Option<[f64; 4]> {
        let from = self.subs[k].0;
        let to = self.subs.get(k + 1).map_or(self.pts.len(), |s| s.0);
        let p = &self.pts[from..to];
        let n = if p.len() == 5 && p[4] == p[0] { 4 } else { p.len() };
        if n != 4 {
            return None;
        }
        let (x0, x1) = (p[0].0.min(p[2].0), p[0].0.max(p[2].0));
        let (y0, y1) = (p[0].1.min(p[2].1), p[0].1.max(p[2].1));
        let on = |q: (f64, f64)| {
            ((q.0 - x0).abs() <= 0.01 || (q.0 - x1).abs() <= 0.01) && ((q.1 - y0).abs() <= 0.01 || (q.1 - y1).abs() <= 0.01)
        };
        // four corners, each pair of neighbours sharing exactly one side
        let sides = (0..4).all(|i| {
            let (a, b) = (p[i], p[(i + 1) % 4]);
            ((a.0 - b.0).abs() <= 0.01) != ((a.1 - b.1).abs() <= 0.01)
        });
        if p[..4].iter().all(|&q| on(q)) && sides { Some([x0, y0, x1, y1]) } else { None }
    }

    /// A painting operator: turn the path into rules, then drop it.
    fn paint(&mut self, stroke: bool, fill: bool, close: bool) {
        if self.clip_next {
            self.clip_next = false;
            // the clip narrows only when the path is one rectangle; any other
            // clip is left as it was, wider than the truth
            if self.subs.len() == 1 {
                if let Some(r) = self.rect_of(0) {
                    let c = self.gs.clip.unwrap_or([f64::MIN, f64::MIN, f64::MAX, f64::MAX]);
                    self.gs.clip = Some([c[0].max(r[0]), c[1].max(r[1]), c[2].min(r[2]), c[3].min(r[3])]);
                }
            }
        }
        let m = &self.gs.ctm;
        let width = self.gs.line_width.abs() * (m[0] * m[3] - m[1] * m[2]).abs().sqrt();
        // a stroke too wide or white leaves the fill (of `B`, `b`) to look at
        if stroke && width <= 2.0 * MAX_THICK && !self.gs.stroke.white && self.gs.stroke_alpha > 0.0 {
            for k in 0..self.subs.len() {
                let (from, closed) = self.subs[k];
                let to = self.subs.get(k + 1).map_or(self.pts.len(), |s| s.0);
                for i in from + 1..to {
                    let (a, b) = (self.pts[i - 1], self.pts[i]);
                    self.rule(a, b);
                }
                if (closed || close) && to - from > 2 {
                    let (a, b) = (self.pts[to - 1], self.pts[from]);
                    self.rule(a, b);
                }
            }
        } else if fill && !self.gs.fill.white && self.gs.fill_alpha > 0.0 {
            for k in 0..self.subs.len() {
                let Some(r) = self.rect_of(k) else { continue };
                let (w, h) = (r[2] - r[0], r[3] - r[1]);
                if h <= MAX_THICK && w >= MIN_RULE {
                    let y = (r[1] + r[3]) / 2.0;
                    self.rule((r[0], y), (r[2], y));
                } else if w <= MAX_THICK && h >= MIN_RULE {
                    let x = (r[0] + r[2]) / 2.0;
                    self.rule((x, r[1]), (x, r[3]));
                }
            }
        }
        self.pts.clear();
        self.subs.clear();
    }

    /// The colour space named `name` in the resources' `/ColorSpace`, or a
    /// device space by name.
    fn lookup_space(&self, resources: &Dict, name: &[u8]) -> Space {
        if let Some(s) = Space::of_family(name) {
            return s;
        }
        let Some(spaces) = self.doc.dict_get(resources, b"ColorSpace") else { return Space::Other };
        let Some(sd) = spaces.as_dict() else { return Space::Other };
        let Some(entry) = sd.get(name) else { return Space::Other };
        self.space_of(&self.doc.resolve(entry))
    }

    fn space_of(&self, o: &Object) -> Space {
        if let Some(n) = o.as_name() {
            return Space::of_family(n).unwrap_or(Space::Other);
        }
        let Some(a) = o.as_array() else { return Space::Other };
        let Some(family) = a.first().map(|f| self.doc.resolve(f)) else { return Space::Other };
        match family.as_name() {
            Some(b"ICCBased") => {
                let n = a.get(1).map(|s| self.doc.resolve(s)).and_then(|s| s.as_stream().and_then(|s| s.dict.get_i64(b"N")));
                match n {
                    Some(1) => Space::Gray,
                    Some(3) => Space::Rgb,
                    Some(4) => Space::Cmyk,
                    _ => Space::Other,
                }
            }
            // the colourant /None paints nothing (every one of a DeviceN's)
            Some(b"Separation") if a.get(1).map(|n| self.doc.resolve(n)).is_some_and(|n| n.as_name() == Some(&b"None"[..])) => Space::Invisible,
            Some(b"DeviceN")
                if a.get(1).map(|n| self.doc.resolve(n)).is_some_and(|n| {
                    n.as_array().is_some_and(|v| !v.is_empty() && v.iter().all(|c| self.doc.resolve(c).as_name() == Some(&b"None"[..])))
                }) =>
            {
                Space::Invisible
            }
            Some(n) => Space::of_family(n).unwrap_or(Space::Other),
            None => Space::Other,
        }
    }

    /// `gs`: the line width and the opacities of the ExtGState `name`.
    fn ext_gstate(&mut self, resources: &Dict, name: &[u8]) {
        let Some(states) = self.doc.dict_get(resources, b"ExtGState") else { return };
        let Some(sd) = states.as_dict() else { return };
        let Some(entry) = sd.get(name) else { return };
        let o = self.doc.resolve(entry);
        let Some(d) = o.as_dict() else { return };
        let num = |k: &[u8]| self.doc.dict_get(d, k).and_then(|v| v.as_f64()).filter(|v| v.is_finite());
        if let Some(w) = num(b"LW") {
            self.gs.line_width = w;
        }
        if let Some(a) = num(b"CA") {
            self.gs.stroke_alpha = a;
        }
        if let Some(a) = num(b"ca") {
            self.gs.fill_alpha = a;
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
        // the form draws inside its /BBox: the box on the page, as a
        // rectangle round its corners, narrows the clip
        if let Some(Object::Array(b)) = stream.dict.get(b"BBox").map(|o| self.doc.resolve(o)) {
            let v: Vec<f64> = b.iter().filter_map(|o| self.doc.resolve(o).as_f64()).collect();
            if v.len() == 4 && v.iter().all(|x| x.is_finite()) {
                let corners = [self.pt(v[0], v[1]), self.pt(v[2], v[1]), self.pt(v[2], v[3]), self.pt(v[0], v[3])];
                let (x0, x1) = corners.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
                let (y0, y1) = corners.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
                let c = self.gs.clip.unwrap_or([f64::MIN, f64::MIN, f64::MAX, f64::MAX]);
                self.gs.clip = Some([c[0].max(x0), c[1].max(y0), c[2].min(x1), c[3].min(y1)]);
            }
        }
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
