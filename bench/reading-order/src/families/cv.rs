//! A one-column CV: entries with a date (and sometimes a place) at the right, a skills block in two columns.

use crate::page::*;
use crate::rng::Rng;

/// Keys are the literal strings. One chain per entry (name, then its date on
/// the same line), one per place row (role, then place on the same line), the
/// entries in order, and the skills block read column by column: reading its
/// rows across is a mistake (reading-order docs, Limits).
pub fn generate(rng: &mut Rng) -> Page {
    let cv = make_cv(rng);
    let mut t = Truth::default();
    let mut entry_order = Vec::new();
    for (i, (name, date, place)) in cv.entries.iter().enumerate() {
        t.chains.push(vec![(name.clone(), false), (date.clone(), true)]);
        entry_order.push(name.clone());
        if let Some(pl) = place {
            let role = format!("Role title number {}", i + 1);
            t.chains.push(vec![(role.clone(), false), (pl.clone(), true)]);
            entry_order.push(role);
        }
    }
    let experience_end = entry_order.last().cloned();
    let experience_start = entry_order.first().cloned();
    if entry_order.len() > 1 {
        t.ordered.push(entry_order);
    }
    if let (Some(first_left), Some(last_left)) = (cv.skills_left.first(), cv.skills_left.last()) {
        t.chains.push(cv.skills_left.iter().map(|k| (k.clone(), false)).collect());
        t.chains.push(cv.skills_right.iter().map(|k| (k.clone(), false)).collect());
        let (first_right, last_right) = (&cv.skills_right[0], &cv.skills_right[cv.skills_right.len() - 1]);
        t.ordered.push(vec![last_left.clone(), first_right.clone()]);
        match (cv.skills_first, experience_start, experience_end) {
            (true, Some(start), _) => t.ordered.push(vec![last_right.clone(), start]),
            (false, _, Some(end)) => t.ordered.push(vec![end, first_left.clone()]),
            _ => {}
        }
    }
    Page { runs: cv.page, truths: vec![t], cluster: String::new(), desc: cv.desc }
}

struct Cv {
    page: PageRuns,
    /// (entry name, date, optional place)
    entries: Vec<(String, String, Option<String>)>,
    skills_left: Vec<String>,
    skills_right: Vec<String>,
    skills_first: bool,
    desc: String,
}

fn make_cv(rng: &mut Rng) -> Cv {
    let mut p = PageRuns::default();
    let size = [9.0f32, 10.0, 11.0][rng.below(3)];
    let pitch = size * [1.2f32, 1.3, 1.45][rng.below(3)];
    let n_entries = 1 + rng.below(7);
    let align = rng.below(3); // 0 right-aligned at 561, 1 left-aligned at a tab stop, 2 right-aligned, date over place
    let place = rng.below(3) == 0;
    let bullets_max = rng.below(5);
    let skills_rows = [0, 0, 2, 3, 5, 8][rng.below(6)];
    let skills_first = rng.below(4) == 0;
    let summary = rng.below(3);
    let long_bullets = rng.below(3) == 0;
    let months = rng.below(4) == 0;
    let heading_size = size + [0.0f32, 2.0, 4.0][rng.below(3)];
    let name_size = size + [0.0f32, 0.0, 1.0, 2.0][rng.below(4)];
    let mut y = 760.0f32;
    let desc = format!(
        "size {size} pitch {pitch} entries {n_entries} align {align} place {place} bullets<= {bullets_max} skills_rows {skills_rows} skills_first {skills_first} summary {summary} long_bullets {long_bullets} months {months} heading {heading_size} name {name_size}"
    );
    for i in 0..summary {
        l(&mut p, &words("Sum", i, 100), 51.0, y, size);
        y -= pitch;
    }
    if summary > 0 {
        y -= pitch;
    }
    let mut skills_left = Vec::new();
    let mut skills_right = Vec::new();
    let mut skills = |p: &mut PageRuns, y: &mut f32| {
        if skills_rows == 0 {
            return;
        }
        l(p, "Skills", 51.0, *y, heading_size);
        *y -= pitch * 1.4;
        // pushed column by column, the order a reader expects; the positions are row by row
        let mut yr = *y;
        for i in 0..skills_rows {
            let a = format!("- left skill number {} with detail", i + 1);
            l(p, &a, 51.0, *y, size);
            skills_left.push(a);
            *y -= pitch;
        }
        for i in 0..skills_rows {
            let b = format!("- right skill number {} with detail", i + 1);
            l(p, &b, 310.0, yr, size);
            skills_right.push(b);
            yr -= pitch;
        }
        *y -= pitch;
    };
    if skills_first {
        skills(&mut p, &mut y);
    }
    l(&mut p, "Experience", 51.0, y, heading_size);
    y -= pitch * 1.4;
    let orgs = ["Northfield Institute", "Eastbrook Academy of Arts", "Four Partner Schools", "Lakeside Evening College", "Harbor Street Labs", "Quiet River Software Company", "Pine and Oak Consulting Group"];
    let short = ["Feb 2021 - Present", "Sep 2015 - Jun 2019", "Apr 2018 - Oct 2018", "Jan 2012 - Dec 2014", "2010 - 2011", "Mar 2008 - Nov 2009", "Jul 2006 - Feb 2008"];
    let long = ["February 2021 - Present", "September 2015 - June 2019", "April 2018 - October 2018", "January 2012 - December 2014", "2010 - 2011", "March 2008 - November 2009", "July 2006 - February 2008"];
    let places = ["Springfield, Ohio", "Lakeside, Vermont", "Remote", "Portland, Oregon", "Austin, Texas", "Leeds, United Kingdom", "Denver, Colorado"];
    let mut entries = Vec::new();
    for i in 0..n_entries {
        let date = if months { long[i] } else { short[i] };
        l(&mut p, orgs[i], 51.0, y, name_size);
        match align {
            1 => l(&mut p, date, 430.0, y, size),
            _ => r(&mut p, date, 561.0, y, size),
        }
        let mut pl = None;
        y -= pitch;
        if place {
            l(&mut p, &format!("Role title number {}", i + 1), 51.0, y, size);
            match align {
                1 => l(&mut p, places[i], 430.0, y, size),
                _ => r(&mut p, places[i], 561.0, y, size),
            }
            pl = Some(places[i].to_string());
            y -= pitch;
        }
        entries.push((orgs[i].to_string(), date.to_string(), pl));
        let nb = if bullets_max == 0 { 0 } else { 1 + rng.below(bullets_max) };
        for b in 0..nb {
            let chars = if long_bullets { 60 + rng.below(30) } else { 20 + rng.below(30) };
            l(&mut p, &format!("- {}", words("b", i * 10 + b, chars)), 51.0, y, size);
            y -= pitch;
        }
        y -= pitch * [0.0f32, 0.4, 1.0][rng.below(3)];
    }
    if !skills_first {
        y -= pitch * 0.5;
        skills(&mut p, &mut y);
    }
    Cv { page: p, entries, skills_left, skills_right, skills_first, desc }
}
