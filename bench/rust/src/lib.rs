//! Shared harness glue for the Rust adapters. See bench/PROTOCOL.md.

use std::time::Instant;

pub type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

pub struct Outcome {
    pub pages: usize,
    pub text: Option<String>,
}

pub type TaskFn = fn(&[String], &str) -> AnyResult<Outcome>;

const MAX_ITER: usize = 20;

pub fn run(tasks: &[(&str, TaskFn)], version: &str) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (task, budget, output, inputs) = (&args[0], args[1].parse::<f64>().unwrap(), &args[2], &args[3..]);
    let Some((_, f)) = tasks.iter().find(|(name, _)| name == task) else {
        println!("{}", serde_json::json!({"error": format!("unsupported task {task}")}));
        std::process::exit(3);
    };
    let fail = |e: String| -> ! {
        eprintln!("{e}");
        let e: String = e.chars().take(500).collect();
        println!("{}", serde_json::json!({"error": e, "version": version}));
        std::process::exit(1);
    };
    let call = || -> Outcome {
        match std::panic::catch_unwind(|| f(inputs, output)) {
            Ok(Ok(o)) => o,
            Ok(Err(e)) => fail(format!("{e}")),
            Err(p) => fail(format!(
                "panic: {}",
                p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()
            )),
        }
    };
    let t0 = Instant::now();
    let mut result = call();
    let first = t0.elapsed().as_secs_f64() * 1000.0;
    let min_iter = if first * 3.0 > budget { 1 } else { 3 };
    let mut times: Vec<f64> = Vec::new();
    while times.len() < MAX_ITER && (times.len() < min_iter || times.iter().sum::<f64>() < budget) {
        let t0 = Instant::now();
        result = call();
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    if task == "extract" {
        if let Some(t) = &result.text {
            std::fs::write(output, t).unwrap();
        }
    }
    println!(
        "{}",
        serde_json::json!({
            "first_ms": first,
            "times_ms": times,
            "pages": result.pages,
            "chars": result.text.as_ref().map(|t| t.chars().count()),
            "version": version,
        })
    );
}
