//! Explicit research-only source custody + referent candidate sidecar.
//! No default weights, no source text export, no semantic or numeric admission.
use serde::Deserialize;
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::operations::extended::ir::characterization::{
    referent_proposal::{lattice::Limits, Checkpoint, ProposalLimits, REFERENT_TYPES},
    source_custody,
};
use std::{
    ffi::OsString,
    fs::File,
    io::{BufWriter, Read, Write},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    question: String,
    passage: String,
    question_results: usize,
    passage_results: usize,
}
fn read(path: &OsString, max: usize) -> super::Result<Vec<u8>> {
    let f = File::open(path)?;
    if !f.metadata()?.is_file() {
        return Err("not a regular input".into());
    }
    let mut b = Vec::new();
    f.take(
        u64::try_from(max)?
            .checked_add(1)
            .ok_or("byte budget overflow")?,
    )
    .read_to_end(&mut b)?;
    if b.len() > max {
        return Err("byte budget".into());
    }
    Ok(b)
}
pub(super) fn run(args: &[OsString]) -> super::Result<()> {
    let [path, pin, base, base_pin, rerank, rerank_pin, file_bytes, rows, model_bytes, source_bytes, endpoints, index_cells, frontier, results, work, total_work] =
        args
    else {
        return Err("expected INPUT SHA BASE SHA RERANK SHA MAX_FILE_BYTES MAX_ROWS MAX_MODEL_BYTES MAX_SOURCE_BYTES MAX_ENDPOINTS MAX_INDEX_CELLS MAX_FRONTIER MAX_RESULTS MAX_RANK_WORK MAX_TOTAL_WORK".into());
    };
    let number =
        |x: &OsString| -> super::Result<usize> { Ok(x.to_str().ok_or("invalid budget")?.parse()?) };
    let text =
        |x: &OsString| -> super::Result<String> { Ok(x.to_str().ok_or("invalid pin")?.to_owned()) };
    let max_file = number(file_bytes)?;
    let max_rows = number(rows)?;
    let max_model = number(model_bytes)?;
    let source_bytes = number(source_bytes)?;
    let max_results = number(results)?;
    let max_work = u64::try_from(number(work)?)?;
    let total_work = u64::try_from(number(total_work)?)?;
    let rank_limits = Limits {
        source_bytes,
        endpoint_count: number(endpoints)?,
        index_cells: number(index_cells)?,
        frontier: number(frontier)?,
        results: max_results,
        work: max_work,
    };
    let inp = read(path, max_file)?;
    let pin = text(pin)?;
    if Digest::of(&inp).to_hex() != pin {
        return Err("input pin".into());
    }
    let base = read(base, max_model)?;
    let rerank = read(
        rerank,
        max_model.checked_sub(base.len()).ok_or("model budget")?,
    )?;
    let base_pin = text(base_pin)?;
    let rerank_pin = text(rerank_pin)?;
    let model = Checkpoint::load(&base, &base_pin, &rerank, &rerank_pin, max_model)
        .map_err(|e| format!("{e:?}"))?;
    let mut roster = Vec::<Row>::new();
    for l in std::str::from_utf8(&inp)?.lines() {
        if roster.len() == max_rows {
            return Err("row budget".into());
        }
        roster.push(serde_json::from_str(l)?);
    }
    if roster.is_empty() {
        return Err("empty roster".into());
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut completed = 0usize;
    let mut refused = 0usize;
    for (i, row) in roster.iter().enumerate() {
        let qsha = Digest::of(row.question.as_bytes()).to_hex();
        let psha = Digest::of(row.passage.as_bytes()).to_hex();
        let process = || -> super::Result<serde_json::Value> {
            if row
                .question_results
                .checked_add(row.passage_results)
                .ok_or("results overflow")?
                > max_results
            {
                return Err("results budget".into());
            }
            let custody = source_custody::audit(&row.question, &row.passage, source_bytes)
                .map_err(|e| format!("{e:?}"))?
                .custody;
            if !custody.exact_replay_verified
                || custody.question_sha256 != qsha
                || custody.passage_sha256 != psha
            {
                return Err("source custody".into());
            }
            let q = model
                .propose(
                    &row.question,
                    ProposalLimits {
                        rank: rank_limits,
                        total_work,
                        results: row.question_results,
                    },
                )
                .map_err(|e| format!("{e:?}"))?;
            let rest = total_work.checked_sub(q.rank_work).ok_or("work budget")?;
            let p = model
                .propose(
                    &row.passage,
                    ProposalLimits {
                        rank: rank_limits,
                        total_work: rest,
                        results: row.passage_results,
                    },
                )
                .map_err(|e| format!("{e:?}"))?;
            if q.source_sha256 != qsha || p.source_sha256 != psha {
                return Err("proposal source custody".into());
            }
            // The rank score is i128, while JSON Value has a narrower integer
            // representation. Fail the complete source row before emitting
            // either part; never let json! panic and lose the roster receipt.
            let q = serde_json::to_value(q).map_err(|_| "proposal JSON integer range")?;
            let p = serde_json::to_value(p).map_err(|_| "proposal JSON integer range")?;
            Ok(
                serde_json::json!({"ordinal":i+1,"question_sha256":qsha,"passage_sha256":psha,"exact_replay_verified":true,"base_pipeline_available":custody.base_pipeline_available,
                  "goal_contract_present":custody.goal_contract_present,"goal_referent_unresolved":custody.goal_referent_unresolved,"acquisition_truncated":custody.acquisition_truncated,
                  "unresolved_nonspace_bytes":custody.unresolved_nonspace_bytes,"question":q,"passage":p,"semantic_verified":false,"admissible":false}),
            )
        };
        match process() {
            Ok(v) => {
                completed += 1;
                writeln!(out, "{v}")?
            }
            Err(e) => {
                refused += 1;
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"ordinal":i+1,"question_sha256":qsha,"passage_sha256":psha,"refusal":e.to_string(),"semantic_verified":false,"admissible":false})
                )?
            }
        }
    }
    writeln!(
        out,
        "{}",
        serde_json::json!({"complete":true,"rows":roster.len(),"completed":completed,"refused":refused,"input_sha256":pin,"base_sha256":base_pin,"reranker_sha256":rerank_pin,"referent_types":REFERENT_TYPES,"admissible":false,"semantic_verified":false,"scope":"referent_proposals_research_only"})
    )?;
    out.flush()?;
    Ok(())
}
