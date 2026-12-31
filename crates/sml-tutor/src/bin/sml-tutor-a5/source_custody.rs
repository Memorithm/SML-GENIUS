//! Bound, opt-in real reader acquisition diagnostic; no answers or source text
//! exported, no training or official TEST scoring.
use serde::Deserialize;
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::operations::extended::ir::characterization::source_custody;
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
}

pub(super) fn run(args: &[OsString]) -> super::Result<()> {
    let [path, pin, bytes, rows, source_bytes] = args else {
        return Err("expected DEV DEV_SHA MAX_FILE_BYTES MAX_ROWS MAX_SOURCE_BYTES".into());
    };
    let number =
        |x: &OsString| -> super::Result<usize> { Ok(x.to_str().ok_or("invalid budget")?.parse()?) };
    let max_bytes = number(bytes)?;
    let max_rows = number(rows)?;
    let source_bytes = number(source_bytes)?;
    let pin = pin.to_str().ok_or("invalid SHA")?;
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err("not a regular input file".into());
    }
    let mut bytes = Vec::new();
    file.take(
        u64::try_from(max_bytes)?
            .checked_add(1)
            .ok_or("byte budget overflow")?,
    )
    .read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes || Digest::of(&bytes).to_hex() != pin {
        return Err("input byte budget or SHA mismatch".into());
    }
    let mut rows = Vec::<Row>::new();
    for line in std::str::from_utf8(&bytes)?.lines() {
        if rows.len() == max_rows {
            return Err("row budget exceeded".into());
        }
        rows.push(serde_json::from_str(line)?);
    }
    if rows.is_empty() {
        return Err("empty DEV roster".into());
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut exact_replay = 0usize;
    let mut refused = 0usize;
    let mut pipeline_available = 0usize;
    let mut goal_contract = 0usize;
    let mut unresolved_goal = 0usize;
    let mut truncated = 0usize;
    let mut unknown_nonspace_bytes = 0u128;
    let mut candidate_bytes = 0u128;
    let mut total_nonspace_bytes = 0u128;
    let mut observations = 0u128;
    let mut scalar_candidates = 0u128;
    let mut unparsed = 0u128;
    let mut role_conflicts = 0u128;
    for (i, row) in rows.iter().enumerate() {
        match source_custody::audit(&row.question, &row.passage, source_bytes) {
            Ok(r) => {
                let c = r.custody;
                exact_replay += usize::from(c.exact_replay_verified);
                pipeline_available += usize::from(c.base_pipeline_available);
                goal_contract += usize::from(c.goal_contract_present);
                unresolved_goal += usize::from(c.goal_referent_unresolved);
                truncated += usize::from(c.acquisition_truncated);
                unknown_nonspace_bytes += c.unresolved_nonspace_bytes as u128;
                candidate_bytes += c.lexical_candidate_bytes as u128;
                total_nonspace_bytes += c.nonspace_bytes as u128;
                observations += c.observation_count as u128;
                scalar_candidates += c.observations_with_scalar as u128;
                unparsed += c.unparsed_count as u128;
                role_conflicts += c.local_role_conflicts as u128;
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({
                        "ordinal":i+1, "question_sha256":c.question_sha256, "passage_sha256":c.passage_sha256,
                        "exact_replay_verified":c.exact_replay_verified,
                        "pipeline_available":c.base_pipeline_available, "goal_contract_present":c.goal_contract_present,
                        "goal_referent_unresolved":c.goal_referent_unresolved, "acquisition_truncated":c.acquisition_truncated,
                        "observation_count":c.observation_count, "scalar_candidates":c.observations_with_scalar,
                        "unparsed":c.unparsed_count, "role_conflicts":c.local_role_conflicts,
                        "nonspace_bytes":c.nonspace_bytes, "candidate_bytes":c.lexical_candidate_bytes,
                        "unresolved_nonspace_bytes":c.unresolved_nonspace_bytes, "semantic_verified":false, "admissible":false
                    })
                )?;
            }
            Err(e) => {
                refused += 1;
                // Refused documents remain counted; don't inflate candidate
                // coverage by silently dropping their source denominator.
                let n: usize = row
                    .question
                    .chars()
                    .chain(row.passage.chars())
                    .filter(|c| !c.is_whitespace())
                    .map(char::len_utf8)
                    .sum();
                total_nonspace_bytes += n as u128;
                unknown_nonspace_bytes += n as u128;
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"ordinal":i+1,"refusal":e,"question_sha256":Digest::of(row.question.as_bytes()).to_hex(),"passage_sha256":Digest::of(row.passage.as_bytes()).to_hex(),"exact_replay_verified":false,"nonspace_bytes":n,"candidate_bytes":0,"unresolved_nonspace_bytes":n,"semantic_verified":false,"admissible":false})
                )?;
            }
        }
    }
    writeln!(
        out,
        "{}",
        serde_json::json!({
            "complete":true, "dev_sha256":pin, "raw_rows":rows.len(), "refused":refused,
            "exact_replay":exact_replay, "pipeline_available":pipeline_available, "goal_contract_present":goal_contract,
            "goal_referent_unresolved":unresolved_goal, "acquisition_truncated":truncated,
            "nonspace_bytes":total_nonspace_bytes, "candidate_bytes":candidate_bytes,
            "unresolved_nonspace_bytes":unknown_nonspace_bytes,
            "observation_count":observations, "scalar_candidates":scalar_candidates,
            "unparsed":unparsed, "role_conflicts":role_conflicts,
            "semantic_verified":false,"admissible":false,"scope":"native_source_custody_DEV_not_official_benchmark"
        })
    )?;
    out.flush()?;
    Ok(())
}
