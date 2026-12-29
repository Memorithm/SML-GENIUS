//! Closed source-only stock-flow proposal and independent semantic examination.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::stock_chain::inspect;
use std::io::{self, BufRead};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    index: usize,
    question: String,
    passage: String,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let r: Request = serde_json::from_str(&line?)?;
        let x = inspect(&r.question, &r.passage);
        println!("{}", serde_json::json!({"index":r.index,"report":x}));
    }
    Ok(())
}
