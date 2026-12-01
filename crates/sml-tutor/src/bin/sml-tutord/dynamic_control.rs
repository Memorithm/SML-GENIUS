//! Native R7e bridge for the trusted, bounded RemoteOps teacher collector.
//! No network, teacher execution, or store publication occurs in this module.
use super::shared_control::{digest, frozen_train, validate_root};
use super::{read_frozen, HostGate};
use sml_core::tutor_rust_r6 as r6;
use sml_tutor::engine::{
    admit_dynamic_control, plan_dynamic_control, recall_dynamic_control, DynamicControlRequest,
    RustCompositionInput,
};
use sml_tutor::hash::Digest;
use sml_tutor::host_probe::ResourceBudget;
use sml_tutor::store::KnowledgeStore;
use sml_tutor::supervisor::Gate;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

struct Config {
    root: PathBuf,
    composition: RustCompositionInput,
    lock: PathBuf,
}

impl Config {
    fn parse(args: &[String]) -> Result<Self, String> {
        if args.len() != 8 {
            return Err("expected ROOT R2TRAIN R3TRAIN R2PROV R3PROV R2SHA R3SHA LOCK".into());
        }
        let root = PathBuf::from(&args[0]);
        let lock = PathBuf::from(&args[7]);
        if !root.is_absolute() || !lock.is_absolute() {
            return Err("dynamic root and lock must be absolute".into());
        }
        validate_root(&root)?;
        Ok(Self {
            root,
            composition: RustCompositionInput {
                r2_train: frozen_train(Path::new(&args[1]), digest(&args[5])?)?,
                r3_train: frozen_train(Path::new(&args[2]), digest(&args[6])?)?,
                r2_provenance: digest(&args[3])?,
                r3_provenance: digest(&args[4])?,
            },
            lock,
        })
    }

    fn gate(&self) -> Result<HostGate, String> {
        let mut gate = HostGate {
            budget: ResourceBudget::default(),
            disk: self.root.clone(),
            lock_path: Some(self.lock.clone()),
            held: None,
        };
        gate.admit().map_err(|why| why.join("; "))?;
        Ok(gate)
    }
}

fn read_request(path: &Path) -> Result<DynamicControlRequest, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid request filename")?;
    let bytes = read_frozen(path.parent().ok_or("invalid request parent")?, name)?;
    if bytes.len() > 8192 {
        return Err("dynamic request too large".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "invalid request UTF-8")?;
    let mut lines = text.lines();
    if lines.next() != Some("SML_TUTOR_R7E_REQUEST_V1") {
        return Err("invalid dynamic request marker".into());
    }
    let base_version = lines
        .next()
        .and_then(|line| line.strip_prefix("base_version|"))
        .ok_or("missing request base version")?
        .parse::<u64>()
        .map_err(|_| "invalid request base version")?;
    Ok(DynamicControlRequest { base_version, text })
}

/// The external collector sends candidate labels only. No expected label,
/// protected coordinates, intermediate oracle result, or executable code
/// is returned. A bounded session prevents unbounded probing.
fn check_row(line: &str) -> Result<bool, String> {
    let fields: Vec<_> = line.split('|').collect();
    if fields.len() != 4 {
        return Err("expected task|a|b|label".into());
    }
    let task = fields[0].parse::<usize>().map_err(|_| "invalid task")?;
    let number = |s: &str| s.parse::<u8>().map_err(|_| "invalid u8");
    r6::check_teacher_label(
        task,
        number(fields[1])?,
        number(fields[2])?,
        number(fields[3])?,
    )
    .map_err(|e| e.to_string())
}

fn check_labels<R: BufRead, W: Write>(mut input: R, mut output: W) -> Result<(), String> {
    // At most three candidate responses per admitted TRAIN row. Reject
    // repeated probing beyond that bound, even if a controller is buggy.
    let mut attempts = std::collections::BTreeMap::new();
    for _ in 0..288 {
        let mut bytes = Vec::new();
        // Limit a single line before allocating arbitrary caller data.
        let n = std::io::Read::take(&mut input, 64)
            .read_until(b'\n', &mut bytes)
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        if n == 64 || bytes.last() != Some(&b'\n') {
            return Err("overlong or incomplete label".into());
        }
        let line = std::str::from_utf8(&bytes[..n - 1]).map_err(|_| "invalid label UTF-8")?;
        let accepted = check_row(line)?;
        let key = line.rsplit_once('|').ok_or("missing label")?.0.to_owned();
        // Canonical decimal prevents aliasing the per-coordinate budget.
        let canonical = key
            .split('|')
            .map(|part| part.parse::<u8>().map(|n| n.to_string()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "invalid label coordinate")?
            .join("|");
        if canonical != key {
            return Err("noncanonical label coordinate".into());
        }
        let count = attempts.entry(key).or_insert(0u8);
        *count += 1;
        if *count > 3 {
            return Err("teacher coordinate budget exhausted".into());
        }
        writeln!(output, "{}", if accepted { "ACCEPT" } else { "REJECT" })
            .map_err(|e| e.to_string())?;
        output.flush().map_err(|e| e.to_string())?;
    }
    if !input.fill_buf().map_err(|e| e.to_string())?.is_empty() {
        return Err("teacher session budget exhausted".into());
    }
    Ok(())
}

pub(super) fn execute(args: &[String]) -> Result<(), String> {
    let (action, rest) = args.split_first().ok_or("missing dynamic action")?;
    if action == "check-labels" {
        if !rest.is_empty() {
            return Err("check-labels takes only stdin".into());
        }
        return check_labels(std::io::stdin().lock(), std::io::stdout().lock());
    }
    let expected = match action.as_str() {
        "plan" => 9,
        "admit" | "recall" => 12,
        _ => return Err("unknown dynamic action".into()),
    };
    if rest.len() != expected {
        return Err("dynamic plan/admit/recall requires prefix inputs, lock and request path; admit and recall additionally require TRAIN path, TRAIN SHA and raw-lineage SHA".into());
    }
    let config = Config::parse(&rest[..8])?;
    let _gate = config.gate()?;
    let store = KnowledgeStore::open(config.root.join("shared")).map_err(|e| e.to_string())?;
    let request_path = Path::new(&rest[8]);
    if action == "plan" {
        let request = plan_dynamic_control(&store, config.composition)?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(request_path)
            .map_err(|e| e.to_string())?;
        file.write_all(request.text.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())?;
        println!(
            "SML_TUTORD_DYNAMIC_PLAN=PASS version={} request_sha256={}",
            request.base_version,
            request.digest().to_hex()
        );
    } else {
        let request = read_request(request_path)?;
        let train = frozen_train(Path::new(&rest[9]), digest(&rest[10])?)?;
        let lineage = digest(&rest[11])?;
        if action == "recall" {
            let (snapshot, cases) =
                recall_dynamic_control(&store, config.composition, &request, train, lineage)?;
            let manifest = snapshot.manifest.ok_or("missing recalled manifest")?;
            println!(
                "SML_TUTORD_DYNAMIC_RECALL=PASS version={} manifest={} entries={} cases={} induced=0",
                snapshot.version,
                manifest.to_hex(),
                snapshot.entries.len(),
                cases
            );
            return Ok(());
        }
        let admitted = admit_dynamic_control(&store, config.composition, &request, train, lineage)?;
        println!(
            "SML_TUTORD_DYNAMIC_ADMIT=PASS request_sha256={} train_sha256={} provenance={}",
            request.digest().to_hex(),
            Digest::of(admitted.r6_train.as_bytes()).to_hex(),
            admitted.r6_provenance.to_hex()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn label_bridge_only_returns_verdicts_and_enforces_budget() {
        let mut output = Vec::new();
        check_labels(Cursor::new(b"0|0|0|0\n0|0|0|1\n"), &mut output).unwrap();
        assert_eq!(output, b"ACCEPT\nREJECT\n");
        assert!(check_labels(Cursor::new(b"4|0|0|0\n"), Vec::new()).is_err());
        assert!(check_labels(Cursor::new(b"0|00|0|0\n"), Vec::new()).is_err());
        assert!(check_labels(Cursor::new(b"0|0|0|0"), Vec::new()).is_err());
        assert!(check_labels(Cursor::new(b"0|0|0|0\n".repeat(4)), Vec::new()).is_err());
    }
}
