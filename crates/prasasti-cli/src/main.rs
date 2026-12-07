//! `prasasti` command-line tool.
//!
//! ```text
//! prasasti text <file.pdf> [-o out.txt] [--threads N] [--password PW] [--order auto|geometry|tags]
//! prasasti count <file.pdf>
//! prasasti info <file.pdf>
//! prasasti bench <task> <budget_ms> <output> <input>...   (pdf-bench adapter protocol)
//! ```
//!
//! `--order` picks how a page's text is put in reading order: `geometry` from
//! where the words sit, `tags` from the structure tree of a tagged PDF, `auto`
//! the tags on pages where they can be trusted and positions elsewhere.

use std::io::Write;
use std::process::ExitCode;
use std::time::Instant;

use prasasti::{Document, Order, TextOptions};

fn usage() -> ExitCode {
    eprintln!(
        "prasasti {}\n\nusage:\n  prasasti text <file.pdf> [-o out.txt] [--threads N] [--password PW] [--order auto|geometry|tags]\n  prasasti count <file.pdf>\n  prasasti info <file.pdf>\n  prasasti bench <count|extract> <budget_ms> <output> <input>...",
        prasasti::VERSION
    );
    ExitCode::from(2)
}

fn open(path: &str, password: Option<&str>) -> Result<Document, prasasti::Error> {
    match password {
        Some(pw) => Document::open_with_password(path, pw.as_bytes()),
        None => Document::open(path),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { return usage() };
    match cmd.as_str() {
        "text" => {
            let mut file = None;
            let mut out = None;
            let mut threads: Option<usize> = None;
            let mut password = None;
            let mut order: Option<Order> = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "-o" | "--output" => {
                        out = args.get(i + 1).cloned();
                        i += 1;
                    }
                    "-t" | "--threads" => {
                        threads = args.get(i + 1).and_then(|s| s.parse().ok());
                        i += 1;
                    }
                    "-p" | "--password" => {
                        password = args.get(i + 1).cloned();
                        i += 1;
                    }
                    "--order" => {
                        match args.get(i + 1).map(|s| s.parse::<Order>()) {
                            Some(Ok(o)) => order = Some(o),
                            Some(Err(e)) => {
                                eprintln!("error: {e}");
                                return usage();
                            }
                            None => return usage(),
                        }
                        i += 1;
                    }
                    other => file = Some(other.to_string()),
                }
                i += 1;
            }
            let Some(file) = file else { return usage() };
            let doc = match open(&file, password.as_deref()) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let pages = match (order, threads) {
                (Some(o), Some(t)) if t != 1 => doc.extract_text_parallel_with(t, &TextOptions::with_order(o)),
                (Some(o), _) => doc.extract_text_with(&TextOptions::with_order(o)),
                (None, Some(t)) if t != 1 => doc.extract_text_parallel(t),
                (None, _) => doc.extract_text(),
            };
            let text = pages.join("\x0c");
            match out {
                Some(path) => {
                    if let Err(e) = std::fs::write(&path, text) {
                        eprintln!("error: {e}");
                        return ExitCode::FAILURE;
                    }
                }
                None => {
                    let _ = std::io::stdout().lock().write_all(text.as_bytes());
                }
            }
            ExitCode::SUCCESS
        }
        "count" => {
            let Some(file) = args.get(1) else { return usage() };
            match open(file, None) {
                Ok(d) => {
                    println!("{}", d.page_count());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "info" => {
            let Some(file) = args.get(1) else { return usage() };
            match open(file, None) {
                Ok(d) => {
                    println!("format: {}", d.format());
                    println!("pages: {}", d.page_count());
                    println!("encrypted: {}", d.is_encrypted());
                    println!("recovered: {}", d.was_recovered());
                    println!("tagged: {}", d.is_tagged());
                    for (k, v) in d.metadata() {
                        println!("{k}: {v}");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "bench" => bench(&args[1..]),
        _ => usage(),
    }
}

/// The pdf-bench adapter protocol: time the task until the budget is spent
/// (3 to 20 runs after one warm-up) and print one JSON line.
fn bench(args: &[String]) -> ExitCode {
    if args.len() < 4 {
        return usage();
    }
    let task = args[0].as_str();
    let budget: f64 = args[1].parse().unwrap_or(2000.0);
    let output = &args[2];
    let inputs = &args[3..];
    let threads: usize = std::env::var("PRASASTI_THREADS").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let version = prasasti::VERSION;
    let call = || -> Result<(usize, Option<String>), String> {
        match task {
            "count" => {
                let d = Document::open(&inputs[0]).map_err(|e| e.to_string())?;
                Ok((d.page_count(), None))
            }
            "extract" => {
                let d = Document::open(&inputs[0]).map_err(|e| e.to_string())?;
                let pages = if threads == 1 { d.extract_text() } else { d.extract_text_parallel(threads) };
                Ok((pages.len(), Some(pages.join("\x0c"))))
            }
            other => Err(format!("unsupported task {other}")),
        }
    };
    let fail = |e: String| -> ExitCode {
        let e: String = e.chars().take(500).collect();
        println!("{{\"error\": {}, \"version\": \"{version}\"}}", json_str(&e));
        ExitCode::FAILURE
    };
    let t0 = Instant::now();
    let mut result = match call() {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    let first = t0.elapsed().as_secs_f64() * 1000.0;
    let min_iter = if first * 3.0 > budget { 1 } else { 3 };
    let mut times: Vec<f64> = Vec::new();
    while times.len() < 20 && (times.len() < min_iter || times.iter().sum::<f64>() < budget) {
        let t0 = Instant::now();
        result = match call() {
            Ok(r) => r,
            Err(e) => return fail(e),
        };
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let chars = result.1.as_ref().map(|t| t.chars().count());
    if task == "extract" {
        if let Some(t) = &result.1 {
            if let Err(e) = std::fs::write(output, t) {
                return fail(e.to_string());
            }
        }
    }
    let times_s: Vec<String> = times.iter().map(|t| format!("{t:.4}")).collect();
    println!(
        "{{\"first_ms\": {first:.4}, \"times_ms\": [{}], \"pages\": {}, \"chars\": {}, \"version\": \"{version}\"}}",
        times_s.join(", "),
        result.0,
        chars.map(|c| c.to_string()).unwrap_or_else(|| "null".into())
    );
    ExitCode::SUCCESS
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
