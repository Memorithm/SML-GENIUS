//! Closed local syntactic count candidates; source only, never numerical answers.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::learned_relation_witness::facts::inspect;
use std::io::{self, BufRead};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    index: usize,
    passage: String,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let req: Request = serde_json::from_str(&line?)?;
        let report = inspect(&req.passage);
        println!("{}", serde_json::json!({"index":req.index,"report":report}));
    }
    Ok(())
}
