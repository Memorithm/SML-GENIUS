//! Matched candidate generation only. No target answer in input.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::{
    grounded_problem::inventory,
    synthesis::{propose, propose_diverse, propose_source_diverse},
};
use std::io::{BufRead, Read};
#[derive(Deserialize)]
struct Request {
    question: String,
    passage: String,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = std::io::stdin().lock();
    for _ in 0..8192 {
        let mut line = String::new();
        if (&mut input).take(131073).read_line(&mut line)? == 0 {
            break;
        }
        if line.len() > 131072 {
            return Err("bounded input".into());
        }
        let r: Request = serde_json::from_str(&line)?;
        if let Ok(s) = inventory(&r.question, &r.passage) {
            println!(
                "{}",
                serde_json::json!({"baseline":propose(&r.question,&r.passage,&s),"diverse":propose_diverse(&r.question,&r.passage,&s),"source_diverse":propose_source_diverse(&r.question,&r.passage,&s)})
            )
        } else {
            println!("null")
        }
    }
    Ok(())
}
