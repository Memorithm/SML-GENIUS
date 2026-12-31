//! Offline, explicitly opted-in native semantic-transform qualification.
//! SHA-pinned TRAIN and DEV JSONL rosters, never the official TEST split.
//! The caller is responsible for independent partition authorization.
use sml_core::{
    semantic::{fibre::FibreBudget, predicate_conservation::Limits},
    tutor::hash::Digest,
};
use sml_tutor::episodic::operations::extended::ir::characterization::semantic_transform::{
    CertifiedTutor, Pair,
};
use std::{
    ffi::OsString,
    fs::File,
    io::{BufWriter, Read, Write},
    path::Path,
};

fn load(path: &Path, pin: &str, max_bytes: usize, max_rows: usize) -> super::Result<Vec<Pair>> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err("not a regular input file".into());
    }
    let bound = u64::try_from(max_bytes)?
        .checked_add(1)
        .ok_or("byte budget overflow")?;
    let mut bytes = Vec::new();
    file.take(bound).read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes || Digest::of(&bytes).to_hex() != pin {
        return Err("input byte budget or SHA mismatch".into());
    }
    let text = std::str::from_utf8(&bytes)?;
    let mut rows = Vec::new();
    for line in text.lines() {
        if rows.len() == max_rows {
            return Err("row budget exceeded".into());
        }
        rows.push(serde_json::from_str(line)?);
    }
    if rows.is_empty() {
        return Err("empty partition".into());
    }
    Ok(rows)
}

pub(super) fn run(args: &[OsString], chain: bool) -> super::Result<()> {
    let [train, train_sha, dev, dev_sha, bytes, rows, words, ops, fibre] = args else {
        return Err("expected TRAIN TRAIN_SHA DEV DEV_SHA MAX_BYTES_PER_FILE MAX_ROWS_PER_FILE MAX_BASIS_WORDS MAX_BASIS_OPS MAX_FIBRE_BYTES".into());
    };
    let number = |x: &OsString| -> super::Result<usize> {
        Ok(x.to_str().ok_or("invalid numeric budget")?.parse()?)
    };
    let max_bytes = number(bytes)?;
    let max_rows = number(rows)?;
    let train_sha = train_sha.to_str().ok_or("invalid TRAIN SHA")?;
    let dev_sha = dev_sha.to_str().ok_or("invalid DEV SHA")?;
    if train_sha == dev_sha {
        return Err("identical partition digests".into());
    }
    let train = load(Path::new(train), train_sha, max_bytes, max_rows)?;
    let dev = load(Path::new(dev), dev_sha, max_bytes, max_rows)?;
    let limits = Limits {
        max_width: 65,
        max_rows,
        max_words: number(words)?,
        max_operations: number(ops)?,
    };
    let fibre_budget = FibreBudget {
        max_payload_bytes: number(fibre)?,
    };
    let mut tutor = CertifiedTutor::fit(&train, limits).ok_or("TRAIN refused")?;
    let mut output = BufWriter::new(std::io::stdout().lock());
    if chain {
        let receipt = tutor.examine_chain(&dev, fibre_budget);
        writeln!(
            output,
            "{}",
            serde_json::json!({
                "complete": true, "train_sha256": train_sha, "dev_sha256": dev_sha,
                "train_rows": train.len(), "dev_rows": dev.len(), "chain_receipt": receipt,
                "scope": "closed_transfer_chain_DEV_not_official_benchmark"
            })
        )?;
        output.flush()?;
        return Ok(());
    }
    let mut verified = 0;
    let mut refused = 0;
    let mut predicted = 0;
    let mut correct = 0;
    let mut reversible = 0;
    for (i, row) in dev.iter().enumerate() {
        let receipt = tutor.examine(row, fibre_budget);
        if let Some(r) = &receipt {
            verified += 1;
            predicted += usize::from(r.learned_equivalence.is_some());
            correct += usize::from(r.learned_equivalence == Some(r.independent_equivalence));
            reversible += usize::from(r.reversible_state_verified);
        } else {
            refused += 1;
        }
        writeln!(
            output,
            "{}",
            serde_json::json!({"dev_ordinal": i + 1, "receipt": receipt})
        )?;
    }
    writeln!(
        output,
        "{}",
        serde_json::json!({
            "complete": true, "train_sha256": train_sha, "dev_sha256": dev_sha,
            "train_rows": train.len(), "dev_rows": dev.len(), "independently_checked": verified,
            "refused": refused, "predicted": predicted, "correct": correct,
            "reversible": reversible, "admissible": false,
            "scope": "closed_transfer_DEV_not_official_benchmark"
        })
    )?;
    output.flush()?;
    Ok(())
}
