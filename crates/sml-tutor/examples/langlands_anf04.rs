//! CPU-only DEV audit. Fit accepts a single pinned TRAIN. Coverage never
//! loads a policy. Comparison replays a frozen policy, with no training path.
#[path = "langlands_anf04/score.rs"]
mod score;
use serde_json::json;
use sml_core::elastic_ngram_paged_sha::{hex, sha256};
use sml_tutor::langlands::routing04::{fit, Policy, TRAIN};
use std::error::Error;
use std::fs;
use std::io::Write;
use std::time::Instant;

fn pinned(path: &str, pin: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let bytes = fs::read(path)?;
    if hex(&sha256(&bytes)) != pin {
        return Err("unexpected file digest".into());
    }
    Ok(bytes)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let start = Instant::now();
    let mut report = match args.as_slice() {
        [op, train, out] if op == "fit" => {
            let (policy, stats) = fit(&fs::read(train)?)?;
            let bytes = serde_json::to_vec(&policy)?;
            fs::File::create_new(out)?.write_all(&bytes)?;
            json!({"train":TRAIN,"policy":hex(&sha256(&bytes)),"bytes":bytes.len(),"stats":stats})
        }
        [op, tasks, matrix, pin] if op == "coverage" => {
            score::coverage(&fs::read(tasks)?, &pinned(matrix, pin)?)?
        }
        [op, path, hash, tasks, matrix, pin] if op == "compare" => {
            let policy: Policy = serde_json::from_slice(&pinned(path, hash)?)?;
            let mut out = score::compare(&fs::read(tasks)?, &pinned(matrix, pin)?, &policy)?;
            out["policy"] = json!(hash);
            out
        }
        _ => return Err(
            "fit TRAIN OUT | coverage DEV MATRIX SHA256 | compare POLICY SHA256 DEV MATRIX SHA256"
                .into(),
        ),
    };
    report["elapsed_us"] = json!(start.elapsed().as_micros());
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let hwm = status.lines().find_map(|s| {
        s.strip_prefix("VmHWM:")?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
    });
    report["peak_rss_kib"] = json!(hwm);
    println!("{report}");
    Ok(())
}
