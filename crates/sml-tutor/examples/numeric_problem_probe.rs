//! Private diagnostic entry point for externally supplied semantic proposals.
//! A successful certificate is not an answer to free text.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::{
    grounded_problem::{inventory, GroundedProblem},
    grounded_program::GroundedProgram,
    pipeline::audit_research,
    problem::Problem,
};
use std::io::{self, BufRead, Read};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    question: String,
    passage: String,
    problem: Problem,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroundedRequest {
    question: String,
    passage: String,
    grounded_problem: GroundedProblem,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InventoryRequest {
    question: String,
    passage: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PipelineRequest {
    question: String,
    passage: String,
    pipeline_hypotheses: Vec<GroundedProblem>,
    #[serde(default)]
    pipeline_programs: Vec<GroundedProgram>,
    #[serde(default)]
    synthesize: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProgramRequest {
    question: String,
    passage: String,
    grounded_program: GroundedProgram,
    #[serde(default)]
    normalize_output: bool,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Input {
    Program(ProgramRequest),
    Pipeline(PipelineRequest),
    Affine(Request),
    Grounded(GroundedRequest),
    Inventory(InventoryRequest),
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = io::stdin().lock();
    loop {
        let mut line = Vec::new();
        let size = (&mut input).take(131_073).read_until(b'\n', &mut line)?;
        if size == 0 {
            break;
        }
        if size > 131_072 {
            return Err("diagnostic input exceeds bound".into());
        }
        let input: Input = serde_json::from_slice(&line)?;
        let result = match input {
            Input::Program(r) => {
                let result = r
                    .grounded_program
                    .solve(&r.question, &r.passage)
                    .and_then(|c| {
                        r.grounded_program.verify(&r.question, &r.passage, &c)?;
                        Ok(c)
                    });
                if r.normalize_output {
                    serde_json::to_string(&result.and_then(|c| sml_tutor::episodic::operations::extended::ir::characterization::output_unit::verify(&r.question,&r.passage,&r.grounded_program,&c)))?
                } else {
                    serde_json::to_string(&result)?
                }
            }
            Input::Pipeline(r) => serde_json::to_string(&audit_research(
                &r.question,
                &r.passage,
                &r.pipeline_hypotheses,
                &r.pipeline_programs,
                r.synthesize,
            ))?,
            Input::Inventory(r) => serde_json::to_string(&inventory(&r.question, &r.passage))?,
            Input::Affine(r) => serde_json::to_string(&r.problem.solve(&r.question, &r.passage))?,
            Input::Grounded(r) => {
                serde_json::to_string(&r.grounded_problem.solve(&r.question, &r.passage))?
            }
        };
        println!("{result}");
    }
    Ok(())
}
