//! Opt-in source-bound document comparison. This is diagnostic only,
//! not training, benchmark scoring, or model admission.
use serde::Deserialize;
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::operations::extended::ir::characterization::transfer::document::{
    compare_documents, Relation,
};
use std::{
    ffi::OsString,
    fs::File,
    io::{BufWriter, Read, Write},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    before_question: String,
    before_passage: String,
    after_question: String,
    after_passage: String,
}

pub(super) fn run(args: &[OsString]) -> super::Result<()> {
    let [path, pin, bytes, rows] = args else {
        return Err("expected DEV DEV_SHA MAX_BYTES MAX_ROWS".into());
    };
    let number =
        |x: &OsString| -> super::Result<usize> { Ok(x.to_str().ok_or("invalid budget")?.parse()?) };
    let max_bytes = number(bytes)?;
    let max_rows = number(rows)?;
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
    // Parse the full roster before emitting any result and do not silently
    // filter malformed rows or truncate to the favorable cases.
    let mut pairs = Vec::<Pair>::new();
    for line in std::str::from_utf8(&bytes)?.lines() {
        if pairs.len() == max_rows {
            return Err("row budget exceeded".into());
        }
        pairs.push(serde_json::from_str(line)?);
    }
    if pairs.is_empty() {
        return Err("empty DEV roster".into());
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut refused = 0usize;
    let mut different_inventory = 0usize;
    let mut same_answer_different_inventory = 0usize;
    let mut inventory_only = 0usize;
    let mut same_closed_facts = 0usize;
    let mut goal_projection_equal = 0usize;
    for (i, pair) in pairs.iter().enumerate() {
        let receipt = compare_documents(
            &pair.before_question,
            &pair.before_passage,
            &pair.after_question,
            &pair.after_passage,
        );
        match &receipt {
            Ok(r) => {
                match r.relation {
                    Relation::DifferentInventory => {
                        different_inventory += 1;
                        same_answer_different_inventory += usize::from(r.same_numeric_answer);
                    }
                    Relation::InventoryEquivalentOnly => inventory_only += 1,
                    Relation::SameClosedFacts => same_closed_facts += 1,
                }
                goal_projection_equal += usize::from(r.same_goal_projection);
            }
            Err(_) => refused += 1,
        }
        writeln!(
            out,
            "{}",
            serde_json::json!({"dev_ordinal": i + 1, "receipt": receipt})
        )?;
    }
    writeln!(
        out,
        "{}",
        serde_json::json!({
            "complete": true, "dev_sha256": pin, "raw_rows": pairs.len(), "refused": refused,
            "different_inventory": different_inventory, "same_answer_different_inventory": same_answer_different_inventory,
            "inventory_equivalent_only": inventory_only, "same_closed_facts": same_closed_facts,
            "same_goal_projection": goal_projection_equal, "admissible": false,
            "scope": "closed_transfer_document_comparison_DEV_not_official_benchmark"
        })
    )?;
    out.flush()?;
    Ok(())
}
