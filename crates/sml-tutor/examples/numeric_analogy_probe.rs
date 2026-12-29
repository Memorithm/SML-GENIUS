//! Private source-only analogue evaluation; no gold used at inference.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::{
    analogy::{train, train_role_aware},
    grounded_program::GroundedProgram,
    synthesis::WeakDocument,
};
use std::{
    fs::File,
    io::{BufRead, BufReader, Write},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Train {
    question: String,
    passage: String,
    grounded_program: GroundedProgram,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Eval {
    question: String,
    passage: String,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !(args.len() == 3 || args.len() == 4 && args[3] == "role-aware") {
        return Err("TRAIN JSONL, EVAL JSONL, output JSONL required".into());
    }
    let mut docs = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for l in BufReader::new(File::open(&args[0])?).lines() {
        let l = l?;
        if l.len() > 131072 || docs.len() >= 4096 {
            return Err("training bound".into());
        }
        let x: Train = serde_json::from_str(&l)?;
        if !seen.insert((x.question.clone(), x.passage.clone())) {
            return Err("duplicate train".into());
        }
        docs.push(WeakDocument {
            question: x.question,
            passage: x.passage,
            program: x.grounded_program,
        });
    }
    let memory = if args.len() == 4 {
        train_role_aware(&docs)
    } else {
        train(&docs)
    };
    eprintln!("{}", serde_json::to_string(&memory.receipt)?);
    let mut out = std::io::BufWriter::new(File::create(&args[2])?);
    for (index, line) in BufReader::new(File::open(&args[1])?).lines().enumerate() {
        let l = line?;
        if l.len() > 131072 || index >= 4096 {
            return Err("eval bound".into());
        }
        let x: Eval = serde_json::from_str(&l)?;
        if seen.contains(&(x.question.clone(), x.passage.clone())) {
            return Err("TRAIN/eval overlap".into());
        }
        writeln!(
            out,
            "{}",
            serde_json::to_string(&memory.propose(&x.question, &x.passage))?
        )?;
    }
    Ok(())
}
