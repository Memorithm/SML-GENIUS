//! Private diagnostic TRAIN-only fit and source-only paired inference. No writes
//! to model banks or general semantic/production admission.
use serde::{Deserialize, Serialize};
use sml_tutor::episodic::operations::extended::ir::characterization::{
    grounded_problem::inventory,
    grounded_program::GroundedProgram,
    synthesis::{propose_ranked, train, train_lexical, ProposalBatch, WeakDocument},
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
#[derive(Serialize)]
struct Pair {
    baseline: ProposalBatch,
    learned: ProposalBatch,
    lexical: ProposalBatch,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        return Err("TRAIN JSONL, EVAL JSONL, output JSONL required".into());
    }
    let mut docs = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for line in BufReader::new(File::open(&args[0])?).lines() {
        let l = line?;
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
    let model = train(&docs);
    let lexical = train_lexical(&docs);
    eprintln!("lexical {}", serde_json::to_string(&lexical.receipt)?);
    eprintln!("{}", serde_json::to_string(&model.receipt)?);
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
        let pair = inventory(&x.question, &x.passage).ok().map(|s| Pair {
            baseline: propose_ranked(&x.question, &x.passage, &s, None),
            learned: propose_ranked(&x.question, &x.passage, &s, Some(&model)),
            lexical: propose_ranked(&x.question, &x.passage, &s, Some(&lexical)),
        });
        writeln!(out, "{}", serde_json::to_string(&pair)?)?;
    }
    Ok(())
}
