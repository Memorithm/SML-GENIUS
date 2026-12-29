use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::obligation_reader;
use std::io::{self, BufRead};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    question: String,
    passage: String,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let input: Request = serde_json::from_str(&line?)?;
        println!(
            "{}",
            serde_json::to_string(&obligation_reader::audit(&input.question, &input.passage))?
        );
    }
    Ok(())
}
