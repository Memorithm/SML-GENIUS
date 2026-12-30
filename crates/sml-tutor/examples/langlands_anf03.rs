//! Two separate processes. The proposer cannot update a model from a panel.
use serde::Deserialize;
use serde_json::json;
use sml_core::elastic_ngram_paged_sha::{hex, sha256};
use sml_tutor::langlands::routing::{fit, Policy, ARMS, TAILS};
use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

const DEV: &str = "49ffa8045474d445729fcce0d6717e16b90245143e731e27d5e8ae207fabb22c";
const TEST: &str = "3ef899ab86f2d0ede92662c100ab9f948c3b01b7e7c193c23fc98ed3e9b894d3";

#[derive(Deserialize)]
struct Task {
    id: String,
    statement: String,
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let start = Instant::now();
    match args.as_slice() {
        [op, train, out] if op == "fit" => {
            let raw = fs::read(train)?;
            let (model, stats) = fit(&raw)?;
            let bytes = serde_json::to_vec(&model)?;
            fs::File::create_new(out)?.write_all(&bytes)?;
            let report = json!({
                "train": hex(&sha256(&raw)),
                "policy": hex(&sha256(&bytes)),
                "bytes": bytes.len(),
                "fit_us": start.elapsed().as_micros(),
                "stats": stats
            });
            println!("{report}");
        }
        [op, frozen, pin, panel, out] if op == "propose" => {
            let bytes = fs::read(frozen)?;
            if hex(&sha256(&bytes)) != *pin {
                return Err("frozen policy mismatch".into());
            }
            let model: Policy = serde_json::from_slice(&bytes)?;
            let raw = fs::read(panel)?;
            let digest = hex(&sha256(&raw));
            if digest != DEV && digest != TEST {
                return Err("unknown panel".into());
            }
            let mut rows = ARMS.map(|_| Vec::<u8>::new());
            let mut counts = [[0usize; 6]; 7];
            for line in std::str::from_utf8(&raw)?.lines() {
                let t: Task = serde_json::from_str(line)?;
                let body = t.statement.strip_prefix("theorem ").ok_or("declaration")?;
                let body = body.strip_prefix(&t.id).ok_or("id mismatch")?;
                for (i, j) in model.choices(body)?.into_iter().enumerate() {
                    let action = format!("norm_num at * <;> {}", TAILS[j as usize]);
                    let pred = json!({"id":t.id, "action":action});
                    writeln!(rows[i], "{pred}")?;
                    counts[i][j as usize] += 1;
                }
            }
            fs::create_dir(out)?;
            for (name, data) in ARMS.into_iter().zip(rows) {
                fs::write(Path::new(out).join(name), data)?;
            }
            let report = json!({
                "panel": digest,
                "routing_us": start.elapsed().as_micros(),
                "arms": ARMS,
                "choices": counts
            });
            println!("{report}");
        }
        _ => return Err("fit TRAIN OUT | propose POLICY SHA256 TASKS DIR".into()),
    }
    Ok(())
}
