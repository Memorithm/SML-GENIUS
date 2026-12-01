//! Native R7e bridge for the trusted, bounded RemoteOps teacher collector.
//! No network, teacher execution, or store publication occurs in this module.
use super::shared_control::{digest, frozen_train, validate_root};
use super::{read_frozen, HostGate};
use sml_core::tutor_rust_r6 as r6;
use sml_tutor::engine::{
    admit_dynamic_control, plan_dynamic_control, recall_dynamic_control, rust_curriculum,
    DynamicControlRequest, RustCompositionInput,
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
fn check_row(line: &str, goal: Option<rust_curriculum::Goal>) -> Result<bool, String> {
    let fields: Vec<_> = line.split('|').collect();
    if fields.len() != 4 {
        return Err("expected task|a|b|label".into());
    }
    let task = fields[0].parse::<usize>().map_err(|_| "invalid task")?;
    let number = |s: &str| s.parse::<u8>().map_err(|_| "invalid u8");
    let a = number(fields[1])?;
    let b = number(fields[2])?;
    let label = number(fields[3])?;
    match goal {
        Some(goal) if task == 0 => goal.check_teacher_label(a, b, label),
        Some(_) => return Err("curriculum request only admits task zero".into()),
        None => r6::check_teacher_label(task, a, b, label),
    }
    .map_err(|e| e.to_string())
}

fn check_labels<R: BufRead, W: Write>(
    mut input: R,
    mut output: W,
    goal: Option<rust_curriculum::Goal>,
) -> Result<(), String> {
    // At most three candidate responses per admitted TRAIN row. Reject
    // repeated probing beyond that bound, even if a controller is buggy.
    let mut attempts = std::collections::BTreeMap::new();
    let limit = if goal.is_some() { 72 } else { 288 };
    for _ in 0..limit {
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
        let accepted = check_row(line, goal)?;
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

fn goal_named(name: &str) -> Result<rust_curriculum::Goal, String> {
    rust_curriculum::Goal::ALL
        .into_iter()
        .find(|goal| goal.id() == name)
        .ok_or_else(|| "unknown curriculum goal".into())
}

fn write_request(path: &Path, text: &str) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())
}

fn curriculum_action(action: &str, rest: &[String]) -> Result<(), String> {
    let listing = action == "curriculum-plan";
    if rest.len() != if listing { 13 } else { 16 } {
        return Err("curriculum requires ROOT R2TRAIN R3TRAIN R2PROV R3PROV R2SHA R3SHA LOCK ORIGINAL_REQUEST ORIGINAL_TRAIN ORIGINAL_TRAIN_SHA ORIGINAL_LINEAGE REQUEST_PATH [GOAL_TRAIN GOAL_TRAIN_SHA GOAL_LINEAGE]".into());
    }
    let config = Config::parse(&rest[..8])?;
    let _gate = config.gate()?;
    let store = KnowledgeStore::open(config.root.join("shared")).map_err(|e| e.to_string())?;
    let origin = rust_curriculum::Origin {
        composition: config.composition,
        request: read_request(Path::new(&rest[8]))?,
        train: frozen_train(Path::new(&rest[9]), digest(&rest[10])?)?,
        raw_lineage: digest(&rest[11])?,
    };
    let path = Path::new(&rest[12]);
    if listing {
        if let Some(request) = rust_curriculum::next(&store, origin)? {
            write_request(path, &request.text)?;
            println!(
                "SML_TUTORD_CURRICULUM_PLAN=PASS goal={} version={} request_sha256={}",
                request.goal.id(),
                request.base_version,
                request.digest().to_hex()
            );
        } else {
            println!("SML_TUTORD_CURRICULUM_COMPLETE");
        }
        return Ok(());
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("invalid curriculum request filename")?;
    let bytes = read_frozen(
        path.parent().ok_or("invalid curriculum request parent")?,
        name,
    )?;
    if bytes.len() > 8192 {
        return Err("curriculum request too large".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "invalid curriculum request UTF-8")?;
    let mut lines = text.lines();
    if lines.next() != Some("SML_TUTOR_R7G_REQUEST_V1") {
        return Err("invalid curriculum request marker".into());
    }
    let base_version = lines
        .next()
        .and_then(|line| line.strip_prefix("base_version|"))
        .and_then(|version| version.parse().ok())
        .ok_or("missing curriculum base version")?;
    let goal = goal_named(
        lines
            .nth(2)
            .and_then(|line| line.strip_prefix("goal|"))
            .ok_or("missing curriculum goal")?,
    )?;
    let request = rust_curriculum::Request {
        goal,
        base_version,
        text,
    };
    let train = frozen_train(Path::new(&rest[13]), digest(&rest[14])?)?;
    let receipt =
        rust_curriculum::consolidate(&store, origin, &request, &train, digest(&rest[15])?)?;
    println!(
        "SML_TUTORD_CURRICULUM_CONSOLIDATE=PASS goal={} version={} induced={} new_cases={} learning_ns={} examination_ns={} new_payload_bytes={}",
        goal.id(), receipt.version, receipt.induced, receipt.cases, receipt.learning_nanos,
        receipt.examination_nanos, receipt.payload_bytes
    );
    Ok(())
}

pub(super) fn execute(args: &[String]) -> Result<(), String> {
    let (action, rest) = args.split_first().ok_or("missing dynamic action")?;
    if action == "check-labels" {
        if !rest.is_empty() {
            return Err("check-labels takes only stdin".into());
        }
        return check_labels(std::io::stdin().lock(), std::io::stdout().lock(), None);
    }
    if action == "curriculum-check-labels" {
        let [goal] = rest else {
            return Err("curriculum-check-labels requires a goal and label rows on stdin".into());
        };
        return check_labels(
            std::io::stdin().lock(),
            std::io::stdout().lock(),
            Some(goal_named(goal)?),
        );
    }
    if matches!(
        action.as_str(),
        "curriculum-plan" | "curriculum-consolidate"
    ) {
        return curriculum_action(action, rest);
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
        write_request(request_path, &request.text)?;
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
        check_labels(Cursor::new(b"0|0|0|0\n0|0|0|1\n"), &mut output, None).unwrap();
        assert_eq!(output, b"ACCEPT\nREJECT\n");
        assert!(check_labels(Cursor::new(b"4|0|0|0\n"), Vec::new(), None).is_err());
        assert!(check_labels(Cursor::new(b"0|00|0|0\n"), Vec::new(), None).is_err());
        assert!(check_labels(Cursor::new(b"0|0|0|0"), Vec::new(), None).is_err());
        assert!(check_labels(Cursor::new(b"0|0|0|0\n".repeat(4)), Vec::new(), None).is_err());
        let goal = Some(rust_curriculum::Goal::ComposeControl);
        assert!(check_labels(Cursor::new(b"1|0|0|0\n"), Vec::new(), goal).is_err());
        let mut output = Vec::new();
        check_labels(Cursor::new(b"0|0|0|0\n0|0|0|1\n"), &mut output, goal).unwrap();
        assert_eq!(output, b"ACCEPT\nREJECT\n");
    }
}
