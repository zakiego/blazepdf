//! Reading order: turns positioned runs into plain text.
//!
//! 1. Runs are grouped by writing direction and rotated so text is horizontal.
//! 2. Runs on the same baseline form a line; a line is split into segments at
//!    gaps wider than about one em (column gutters, table cells).
//! 3. Segments are ordered by a restricted XY-cut: a vertical cut is taken only
//!    where the text on both sides looks like real columns (wide segments on
//!    several lines), so tables stay row by row while columns read one after
//!    the other. Horizontal cuts are taken only when they unlock a column cut
//!    (a full-width title above two columns, for example).

use crate::text::{PageRuns, Run};

#[derive(Clone, Copy)]
struct Item {
    run: usize,
    x0: f32,
    x1: f32,
    y: f32,
    size: f32,
}

#[derive(Clone)]
struct Seg {
    line: usize,
    x0: f32,
    x1: f32,
    y: f32,
    size: f32,
    /// range into `order`
    a: usize,
    b: usize,
}

/// Lay out a page's runs as text.
pub fn layout(page: &PageRuns) -> String {
    let runs = &page.runs;
    if runs.is_empty() {
        return String::new();
    }
    // group by direction, upright first
    let mut groups: Vec<(i32, Vec<Item>)> = Vec::new();
    for (i, r) in runs.iter().enumerate() {
        let dx = (r.x1 - r.x0) as f64;
        let dy = (r.y1 - r.y0) as f64;
        let angle = if dx.abs() < 1e-6 && dy.abs() < 1e-6 {
            0
        } else if dy.abs() <= 0.02 * dx.abs() && dx > 0.0 {
            0
        } else {
            (dy.atan2(dx).to_degrees().round() as i32).rem_euclid(360)
        };
        let item = if angle == 0 {
            Item { run: i, x0: r.x0, x1: r.x1.max(r.x0), y: r.y0, size: r.size }
        } else {
            let (s, c) = (-(angle as f64).to_radians()).sin_cos();
            let rot = |x: f32, y: f32| -> (f32, f32) {
                let (x, y) = (x as f64, y as f64);
                ((x * c - y * s) as f32, (x * s + y * c) as f32)
            };
            let (ax, ay) = rot(r.x0, r.y0);
            let (bx, _) = rot(r.x1, r.y1);
            Item { run: i, x0: ax.min(bx), x1: ax.max(bx), y: ay, size: r.size }
        };
        match groups.iter_mut().find(|(a, _)| *a == angle) {
            Some((_, v)) => v.push(item),
            None => groups.push((angle, vec![item])),
        }
    }
    groups.sort_by_key(|(a, _)| if *a == 0 { -1 } else { *a });
    let mut out = String::with_capacity(page.text.len() + page.text.len() / 8);
    for (_, items) in groups {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        layout_group(page, items, &mut out);
    }
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

fn median(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mid = v.len() / 2;
    v.select_nth_unstable_by(mid, |a, b| a.total_cmp(b));
    v[mid]
}

fn layout_group(page: &PageRuns, mut items: Vec<Item>, out: &mut String) {
    let runs = &page.runs;
    // top to bottom, then left to right
    items.sort_by(|a, b| b.y.total_cmp(&a.y).then(a.x0.total_cmp(&b.x0)));

    // 1. lines
    let mut lines: Vec<(usize, usize)> = Vec::new(); // ranges into items
    let mut start = 0;
    let mut line_y = items[0].y;
    let mut line_size = items[0].size;
    for i in 1..items.len() {
        let it = &items[i];
        let tol = 0.45 * it.size.min(line_size).max(0.5 * it.size.max(line_size));
        if (line_y - it.y).abs() <= tol {
            line_size = line_size.max(it.size);
            continue;
        }
        lines.push((start, i));
        start = i;
        line_y = it.y;
        line_size = it.size;
    }
    lines.push((start, items.len()));

    // 2. segments
    let mut order: Vec<usize> = Vec::with_capacity(items.len()); // indices into items
    let mut segs: Vec<Seg> = Vec::new();
    for (li, &(a, b)) in lines.iter().enumerate() {
        let line = &mut items[a..b];
        line.sort_by(|p, q| p.x0.total_cmp(&q.x0));
        let mut seg_start = order.len();
        let mut cur: Option<Seg> = None;
        let mut last: Option<Item> = None;
        for k in a..b {
            let it = items[k];
            // drop exact duplicates (text drawn twice for a bold effect)
            if let Some(l) = last {
                if (it.x0 - l.x0).abs() < 0.05 * it.size
                    && (it.y - l.y).abs() < 0.05 * it.size
                    && run_text(page, &runs[it.run]) == run_text(page, &runs[l.run])
                {
                    continue;
                }
            }
            let split = match &cur {
                Some(s) => it.x0 - s.x1 > 1.0 * s.size.max(it.size),
                None => false,
            };
            if split {
                let mut s = cur.take().unwrap();
                s.b = order.len();
                segs.push(s);
                seg_start = order.len();
            }
            match cur.as_mut() {
                Some(s) => {
                    s.x1 = s.x1.max(it.x1);
                    s.size = s.size.max(it.size);
                }
                None => {
                    cur = Some(Seg { line: li, x0: it.x0, x1: it.x1, y: it.y, size: it.size, a: seg_start, b: seg_start });
                }
            }
            order.push(k);
            last = Some(it);
        }
        if let Some(mut s) = cur.take() {
            s.b = order.len();
            segs.push(s);
        }
    }

    // 3. reading order of segments
    let all: Vec<usize> = (0..segs.len()).collect();
    let mut leaves: Vec<Vec<usize>> = Vec::new();
    xy_cut(&segs, all, &mut leaves, 0);

    // 4. emit
    let mut first_leaf = true;
    for mut leaf in leaves {
        leaf.sort_by(|&p, &q| segs[p].line.cmp(&segs[q].line).then(segs[p].x0.total_cmp(&segs[q].x0)));
        if !first_leaf {
            out.push('\n');
        }
        first_leaf = false;
        let mut prev_line = usize::MAX;
        for si in leaf {
            let s = &segs[si];
            if prev_line != usize::MAX {
                if s.line != prev_line {
                    out.push('\n');
                } else if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            prev_line = s.line;
            emit_segment(page, &items, &order[s.a..s.b], out);
        }
    }
}

fn run_text<'a>(page: &'a PageRuns, r: &Run) -> &'a str {
    page.text.get(r.start as usize..r.end as usize).unwrap_or("")
}

fn emit_segment(page: &PageRuns, items: &[Item], order: &[usize], out: &mut String) {
    let mut prev: Option<&Item> = None;
    for &k in order {
        let it = &items[k];
        let r = &page.runs[it.run];
        let text = run_text(page, r);
        if let Some(p) = prev {
            let gap = it.x0 - p.x1;
            let pr = &page.runs[p.run];
            let thr = (0.15 * p.size.max(it.size)).min(0.6 * pr.space.max(0.05 * p.size));
            if gap > thr && !out.ends_with(' ') && !text.starts_with(' ') {
                out.push(' ');
            }
        }
        out.push_str(text);
        prev = Some(it);
    }
}

fn line_count(segs: &[Seg], idx: &[usize]) -> usize {
    let mut lines: Vec<usize> = idx.iter().map(|&i| segs[i].line).collect();
    lines.sort_unstable();
    lines.dedup();
    lines.len()
}

/// Find a column gutter: returns the cut x if one is valid.
fn vertical_cut(segs: &[Seg], idx: &[usize]) -> Option<f32> {
    if idx.len() < 4 {
        return None;
    }
    let med = median(idx.iter().map(|&i| segs[i].size).collect()).max(1.0);
    let mut iv: Vec<(f32, f32)> = idx.iter().map(|&i| (segs[i].x0, segs[i].x1)).collect();
    iv.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut cur = iv[0].1;
    let mut best: Option<(f32, f32)> = None; // (width, cut)
    for &(a, b) in &iv[1..] {
        if a - cur >= 1.0 * med {
            let cut = (a + cur) / 2.0;
            let width = a - cur;
            if best.is_none_or(|(w, _)| width > w) && valid_columns(segs, idx, cut, med) {
                best = Some((width, cut));
            }
        }
        cur = cur.max(b);
    }
    best.map(|(_, c)| c)
}

fn valid_columns(segs: &[Seg], idx: &[usize], cut: f32, med: f32) -> bool {
    let (left, right): (Vec<usize>, Vec<usize>) = idx.iter().partition(|&&i| segs[i].x1 <= cut);
    if left.len() < 2 || right.len() < 2 {
        return false;
    }
    if line_count(segs, &left) < 2 || line_count(segs, &right) < 2 {
        return false;
    }
    let wl = median(left.iter().map(|&i| segs[i].x1 - segs[i].x0).collect());
    let wr = median(right.iter().map(|&i| segs[i].x1 - segs[i].x0).collect());
    wl >= 6.0 * med && wr >= 6.0 * med
}

fn xy_cut(segs: &[Seg], idx: Vec<usize>, leaves: &mut Vec<Vec<usize>>, depth: u32) {
    if depth > 24 || idx.len() < 4 {
        if !idx.is_empty() {
            leaves.push(idx);
        }
        return;
    }
    if let Some(cut) = vertical_cut(segs, &idx) {
        let (left, right): (Vec<usize>, Vec<usize>) = idx.iter().partition(|&&i| segs[i].x1 <= cut);
        xy_cut(segs, left, leaves, depth + 1);
        xy_cut(segs, right, leaves, depth + 1);
        return;
    }
    if let Some((top, bottom)) = horizontal_cut(segs, &idx) {
        xy_cut(segs, top, leaves, depth + 1);
        xy_cut(segs, bottom, leaves, depth + 1);
        return;
    }
    leaves.push(idx);
}

/// Split into bands at a vertical gap, but only when that unlocks a column cut.
fn horizontal_cut(segs: &[Seg], idx: &[usize]) -> Option<(Vec<usize>, Vec<usize>)> {
    let mut sorted: Vec<usize> = idx.to_vec();
    sorted.sort_by(|&a, &b| segs[b].y.total_cmp(&segs[a].y));
    let top_of = |i: usize| segs[i].y + 0.8 * segs[i].size;
    let bottom_of = |i: usize| segs[i].y - 0.25 * segs[i].size;
    let mut gaps: Vec<(f32, usize)> = Vec::new();
    let mut band_bottom = bottom_of(sorted[0]);
    for k in 1..sorted.len() {
        let i = sorted[k];
        let t = top_of(i);
        if t < band_bottom {
            gaps.push((band_bottom - t, k));
        }
        band_bottom = band_bottom.min(bottom_of(i));
    }
    if gaps.is_empty() {
        return None;
    }
    gaps.sort_by(|a, b| b.0.total_cmp(&a.0));
    for &(_, k) in gaps.iter().take(6) {
        let top = &sorted[..k];
        let bottom = &sorted[k..];
        if vertical_cut(segs, top).is_some() || vertical_cut(segs, bottom).is_some() {
            return Some((top.to_vec(), bottom.to_vec()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(items: &[(&str, f32, f32)], size: f32) -> PageRuns {
        let mut p = PageRuns::default();
        for (t, x, y) in items {
            let start = p.text.len() as u32;
            p.text.push_str(t);
            let w = t.chars().count() as f32 * size * 0.5;
            p.runs.push(Run {
                start,
                end: p.text.len() as u32,
                x0: *x,
                y0: *y,
                x1: *x + w,
                y1: *y,
                size,
                space: size * 0.25,
            });
        }
        p
    }

    #[test]
    fn shuffled_lines_sorted() {
        let p = page(&[("third line", 72.0, 660.0), ("first line", 72.0, 700.0), ("second line", 72.0, 680.0)], 10.0);
        assert_eq!(layout(&p), "first line\nsecond line\nthird line");
    }

    #[test]
    fn word_gaps_become_spaces() {
        // "hello" ends at 72 + 25 = 97, "world" starts 3pt later
        let p = page(&[("hello", 72.0, 700.0), ("world", 100.0, 700.0)], 10.0);
        assert_eq!(layout(&p), "hello world");
        let p = page(&[("hel", 72.0, 700.0), ("lo", 87.2, 700.0)], 10.0);
        assert_eq!(layout(&p), "hello");
    }

    #[test]
    fn two_columns_read_in_order() {
        let mut items = Vec::new();
        let left = ["aaaa aaaa aaaa aaaa 1", "aaaa aaaa aaaa aaaa 2", "aaaa aaaa aaaa aaaa 3"];
        let right = ["bbbb bbbb bbbb bbbb 1", "bbbb bbbb bbbb bbbb 2", "bbbb bbbb bbbb bbbb 3"];
        for i in 0..3 {
            items.push((left[i], 50.0, 700.0 - 12.0 * i as f32));
            items.push((right[i], 320.0, 700.0 - 12.0 * i as f32));
        }
        let p = page(&items, 10.0);
        assert_eq!(layout(&p), [left.join("\n"), right.join("\n")].join("\n"));
    }

    #[test]
    fn table_rows_stay_together() {
        let mut items = Vec::new();
        for r in 0..5 {
            let y = 700.0 - 18.0 * r as f32;
            items.push(("North", 50.0, y));
            items.push(("Widget", 110.0, y));
            items.push(("1234", 180.0, y));
            items.push(("56.78", 230.0, y));
        }
        let p = page(&items, 10.0);
        let text = layout(&p);
        assert_eq!(text.lines().next().unwrap(), "North Widget 1234 56.78");
        assert_eq!(text.lines().count(), 5);
    }
}
