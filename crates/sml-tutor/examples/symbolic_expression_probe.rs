//! Source-only experimental explicitly closed scalar-expression reader.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::symbolic_expression;
use std::io::{self, BufRead};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    index: usize,
    question: String,
    passage: String,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for l in io::stdin().lock().lines() {
        let r: Request = serde_json::from_str(&l?)?;
        let result = symbolic_expression::read(&r.question, &r.passage);
        println!(
            "{}",
            match result {
                Ok(c) => serde_json::json!({"index":r.index,"result":c,"admissible":false}),
                Err(e) => serde_json::json!({"index":r.index,"refusal":e,"admissible":false}),
            }
        );
    }
    Ok(())
}
