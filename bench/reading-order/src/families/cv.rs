//! A one-column CV: entries with a date (and sometimes a place) at the right, a skills block in two columns.

use crate::page::*;
use crate::rng::Rng;

/// Keys are the literal strings. The summary is one chain. The experience
/// section is one chain: its heading, then per entry the name and its date on
/// the same line, the role and its place on the same line, and the bullets.
/// The skills block is read column by column, its heading before the left
/// column: reading its rows across is a mistake (reading-order docs, Limits).
pub fn generate(rng: &mut Rng) -> Page {
    let cv = make_cv(rng);
    let mut t = Truth::default();
    let mut experience = vec![("Experience".to_string(), Join::Any)];
    for e in &cv.entries {
        experience.push((e.name.clone(), NL));
        experience.push((e.date.clone(), Join::SameLine));
        if let Some((role, place)) = &e.place {
            experience.push((role.clone(), NL));
            experience.push((place.clone(), Join::SameLine));
        }
        experience.extend(e.bullets.iter().map(|b| (b.clone(), NL)));
    }
    let experience_end = experience
        .last()
        .map(|(k, _)| k.clone())
        .unwrap_or_default();
    // the first key after the summary
    let mut after_summary = "Experience".to_string();
    if let (Some(last_left), Some(first_right), Some(last_right)) = (
        cv.skills_left.last(),
        cv.skills_right.first(),
        cv.skills_right.last(),
    ) {
        // one skill per line
        let mut left = vec![("Skills".to_string(), Join::Any)];
        left.extend(cv.skills_left.iter().map(|k| (k.clone(), NL)));
        t.chains.push(left);
        t.chains.push(
            cv.skills_right
                .iter()
                .enumerate()
                .map(|(i, k)| (k.clone(), if i == 0 { Join::Any } else { NL }))
                .collect(),
        );
        t.ordered.push(vec![last_left.clone(), first_right.clone()]);
        if cv.skills_first {
            t.ordered
                .push(vec![last_right.clone(), "Experience".to_string()]);
            after_summary = "Skills".to_string();
        } else {
            t.ordered.push(vec![experience_end, "Skills".to_string()]);
        }
    }
    t.chains.push(experience);
    if let Some(last_summary) = cv.summary.last() {
        t.chains
            .push(cv.summary.iter().map(|k| (k.clone(), Join::Any)).collect());
        t.ordered.push(vec![last_summary.clone(), after_summary]);
    }
    Page {
        runs: cv.page,
        truths: vec![t],
        cluster: String::new(),
        desc: cv.desc,
        before: Vec::new(),
        after: Vec::new(),
    }
}

struct Entry {
    name: String,
    date: String,
    /// (role, place) when the entry has a place row
    place: Option<(String, String)>,
    bullets: Vec<String>,
}

struct Cv {
    page: PageRuns,
    summary: Vec<String>,
    entries: Vec<Entry>,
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
    let mut summary_lines = Vec::new();
    for i in 0..summary {
        let t = words("Sum", i, 100);
        l(&mut p, &t, 51.0, y, size);
        summary_lines.push(t);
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
    let orgs = [
        "Northfield Institute",
        "Eastbrook Academy of Arts",
        "Four Partner Schools",
        "Lakeside Evening College",
        "Harbor Street Labs",
        "Quiet River Software Company",
        "Pine and Oak Consulting Group",
    ];
    let short = [
        "Feb 2021 - Present",
        "Sep 2015 - Jun 2019",
        "Apr 2018 - Oct 2018",
        "Jan 2012 - Dec 2014",
        "2010 - 2011",
        "Mar 2008 - Nov 2009",
        "Jul 2006 - Feb 2008",
    ];
    let long = [
        "February 2021 - Present",
        "September 2015 - June 2019",
        "April 2018 - October 2018",
        "January 2012 - December 2014",
        "2010 - 2011",
        "March 2008 - November 2009",
        "July 2006 - February 2008",
    ];
    let places = [
        "Springfield, Ohio",
        "Lakeside, Vermont",
        "Remote",
        "Portland, Oregon",
        "Austin, Texas",
        "Leeds, United Kingdom",
        "Denver, Colorado",
    ];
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
            let role = format!("Role title number {}", i + 1);
            l(&mut p, &role, 51.0, y, size);
            match align {
                1 => l(&mut p, places[i], 430.0, y, size),
                _ => r(&mut p, places[i], 561.0, y, size),
            }
            pl = Some((role, places[i].to_string()));
            y -= pitch;
        }
        let nb = if bullets_max == 0 {
            0
        } else {
            1 + rng.below(bullets_max)
        };
        let mut bullets = Vec::new();
        for b in 0..nb {
            let chars = if long_bullets {
                60 + rng.below(30)
            } else {
                20 + rng.below(30)
            };
            let t = format!("- {}", words("b", i * 10 + b, chars));
            l(&mut p, &t, 51.0, y, size);
            bullets.push(t);
            y -= pitch;
        }
        entries.push(Entry {
            name: orgs[i].to_string(),
            date: date.to_string(),
            place: pl,
            bullets,
        });
        y -= pitch * [0.0f32, 0.4, 1.0][rng.below(3)];
    }
    if !skills_first {
        y -= pitch * 0.5;
        skills(&mut p, &mut y);
    }
    Cv {
        page: p,
        summary: summary_lines,
        entries,
        skills_left,
        skills_right,
        skills_first,
        desc,
    }
}
