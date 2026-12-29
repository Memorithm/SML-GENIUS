//! Frozen source-only fit and complete stock-chain replay.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::{
    learned_antecedent::{Learner, Lesson},
    stock_chain::inspect_connected,
};
use std::io::{self, BufRead};
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Fit {
        document: usize,
        text: String,
        reference: [usize; 2],
        antecedents: Vec<[usize; 2]>,
    },
    Evaluate {
        index: usize,
        question: String,
        passage: String,
    },
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = io::stdin().lock().lines();
    let mut rows = vec![];
    // Exactly 38 independently annotated source individuals from TRAIN.
    for _ in 0..38 {
        let line = input.next().ok_or("missing fit input")??;
        match serde_json::from_str::<Request>(&line)? {
            Request::Fit {
                document,
                text,
                reference,
                antecedents,
            } => rows.push((document, text, reference, antecedents)),
            _ => return Err("unexpected fit record".into()),
        }
    }
    let lessons: Vec<_> = rows
        .iter()
        .map(|(document, text, reference, antecedents)| Lesson {
            document: *document,
            source: text,
            reference: *reference,
            antecedents,
        })
        .collect();
    let m = Learner::fit(&lessons)?;
    eprintln!("{}", serde_json::to_string(&m.fit)?);
    let mut seen = std::collections::BTreeSet::new();
    for line in input {
        match serde_json::from_str::<Request>(&line?)? {
            Request::Evaluate {
                index,
                question,
                passage,
            } => {
                if !seen.insert(index) {
                    return Err("duplicate evaluation id".into());
                }
                println!(
                    "{}",
                    serde_json::json!({"index":index,"report":inspect_connected(&question,&passage,&m)})
                );
            }
            _ => return Err("fit after freeze".into()),
        }
    }
    Ok(())
}
