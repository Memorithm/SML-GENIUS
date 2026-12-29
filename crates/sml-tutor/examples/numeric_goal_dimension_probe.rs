//! Private source-only goal-dimension experiment; no expected answer or eval label.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::{
    goal_dimension::{train, SourceDocument},
    grounded_problem::inventory,
};
use std::{
    fs::File,
    io::{BufRead, BufReader, Write},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    question: String,
    passage: String,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        return Err("TRAIN JSONL, EVAL JSONL, output JSONL required".into());
    }
    let mut docs = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for l in BufReader::new(File::open(&args[0])?).lines() {
        let l = l?;
        if l.len() > 131072 || docs.len() >= 8192 {
            return Err("training bound".into());
        }
        let x: Source = serde_json::from_str(&l)?;
        if !seen.insert((x.question.clone(), x.passage.clone())) {
            return Err("duplicate train".into());
        }
        docs.push(SourceDocument {
            question: x.question,
            passage: x.passage,
        });
    }
    let model = train(&docs);
    eprintln!("{}", serde_json::to_string(&model.receipt)?);
    let mut out = std::io::BufWriter::new(File::create(&args[2])?);
    for (index, line) in BufReader::new(File::open(&args[1])?).lines().enumerate() {
        let l = line?;
        if l.len() > 131072 || index >= 4096 {
            return Err("eval bound".into());
        }
        let x: Source = serde_json::from_str(&l)?;
        if seen.contains(&(x.question.clone(), x.passage.clone())) {
            return Err("TRAIN/eval overlap".into());
        }
        let pred = inventory(&x.question, &x.passage)
            .ok()
            .and_then(|s| model.predict(&x.question, &s));
        writeln!(out, "{}", serde_json::to_string(&pred)?)?;
    }
    Ok(())
}
