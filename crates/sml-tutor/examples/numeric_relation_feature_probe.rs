//! Version 2 diagnostic relation encoder, source-only input, no labels in process.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::necessity::diagnostic_relation_features;
use std::io::{BufRead, Read};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    question: String,
    passage: String,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = std::io::stdin().lock();
    for _ in 0..8192 {
        let mut line = String::new();
        let n = (&mut input).take(131073).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if n > 131072 {
            return Err("bounded input".into());
        }
        let r: Request = serde_json::from_str(&line)?;
        println!(
            "{}",
            serde_json::to_string(&diagnostic_relation_features(&r.question, &r.passage))?
        );
    }
    Ok(())
}
