//! Read-only native R7h replay of the exact archived physical R7g curriculum.
//! The caller verifies the ZIP digest before extracting to a disposable root.
//! Append --control for matched R3 costs (R7m) and control-flow tests (R7n, R7o).
use sml_core::tutor_rust_r6::curriculum::control::{control_transfer, ControlReport};
use sml_core::tutor_rust_r6::curriculum::{composition_transfer, Goal, TransferReport};
use sml_tutor::{hash::Digest, store::KnowledgeStore};
use std::error::Error;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const HEAD: &str = "5be968bd6795d1b4848902d032e60d66ca1756d8b466d20c703eda12d467407d";
const R2: &str = "1add08b91a97bc1078af04af4ed5015e33a3f0bed9caa5fce3542d8865ec44ab";
const R3: &str = "799e8700d49276223d85288e125ea83876dac56f1dde6bc483ea348c12c09052";
const R6: &str = "e53a3425e55c24ed715ed33883f6f6fe9c87647fe79996aa18c2a08e63cf9a17";
const GOAL_OBJECTS: [&str; 3] = [
    "887fa7f651f6b4951415dee689ab0713f17fa84d51406e2e0c14ae06e2f006f6",
    "f2e4d6a90d53f4013592b7217b17d5f4757a830b5ec2d304af27d8a126100e19",
    "55db0455825260af1683fe3d80fc71cf2729d57ee76fb59059a6db59c43f625b",
];

fn checked_text(bytes: Vec<u8>, digest: &str) -> Result<String> {
    if Digest::of(&bytes).to_hex() != digest {
        return Err("pinned content digest mismatch".into());
    }
    Ok(String::from_utf8(bytes)?)
}

fn bounded_read(path: &Path) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > 65_536 {
        return Err("nonregular or oversized replay input".into());
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(65_537).read_to_end(&mut bytes)?;
    if bytes.len() > 65_536 {
        return Err("oversized replay input".into());
    }
    Ok(bytes)
}

fn pinned_object(store: &KnowledgeStore, digest: &str) -> Result<String> {
    let snapshot = store.snapshot()?;
    let record = snapshot
        .entries
        .values()
        .find(|record| record.object.to_hex() == digest)
        .ok_or("pinned object absent from HEAD")?;
    let bytes = store.get(&record.key)?.ok_or("missing object")?;
    checked_text(bytes, digest)
}

fn evidence_bank<'a>(root: &Path, goal: Goal, evidence: &'a str) -> Result<&'a str> {
    let mut parts = evidence.splitn(5, '\n');
    if parts.next() != Some("SML_TUTOR_R7G_EVIDENCE_V1") {
        return Err("invalid evidence marker".into());
    }
    for name in ["request.txt", "teacher/train.txt", "teacher/lineage.json"] {
        let digest = parts.next().ok_or("missing evidence digest")?;
        checked_text(bounded_read(&root.join(goal.id()).join(name))?, digest)?;
    }
    let bank = parts.next().ok_or("missing evidence bank")?;
    let prefix = format!("SML_TUTOR_R7G_BANK_V1\n{}\n", goal.id());
    if !bank.starts_with(&prefix) {
        return Err("wrong goal bank".into());
    }
    Ok(bank)
}

fn replay(root: &Path, control: bool) -> Result<(TransferReport, Option<ControlReport>)> {
    let shared = root.join("shared");
    let expected_head = format!("SML_TUTOR_HEAD_V1\n6 {HEAD}\n");
    if bounded_read(&shared.join("HEAD"))? != expected_head.as_bytes()
        || !shared.join("objects").is_dir()
        || !shared.join("manifests").is_dir()
    {
        return Err("missing or foreign physical store".into());
    }
    // Existing disposable store only: open cannot initialize a missing HEAD.
    let store = KnowledgeStore::open(&shared)?;
    let before = store.snapshot()?;
    let stats = store.audit_stats()?;
    if before.version != 6
        || before.manifest.map(|digest| digest.to_hex()).as_deref() != Some(HEAD)
        || stats.manifests != 6
        || stats.entries != 10
        || stats.unique_objects != 10
    {
        return Err("physical store audit mismatch".into());
    }
    let r2 = pinned_object(&store, R2)?;
    let r3 = pinned_object(&store, R3)?;
    let r6 = pinned_object(&store, R6)?;
    let branch = pinned_object(&store, GOAL_OBJECTS[0])?;
    let compose = pinned_object(&store, GOAL_OBJECTS[1])?;
    let repeat = pinned_object(&store, GOAL_OBJECTS[2])?;
    let banks = [
        evidence_bank(root, Goal::ALL[0], &branch)?,
        evidence_bank(root, Goal::ALL[1], &compose)?,
        evidence_bank(root, Goal::ALL[2], &repeat)?,
    ];
    let report = composition_transfer(&r2, &r3, &r6, banks)?;
    let extra = control
        .then(|| control_transfer(&r2, &r3, &r6, banks))
        .transpose()?;
    if store.snapshot()? != before || store.audit_stats()? != stats {
        return Err("store changed during replay".into());
    }
    Ok((report, extra))
}

fn print_control(report: ControlReport) {
    for p in report.matched {
        println!(
            "SML_TUTOR_R7M budget={} baseline={} enriched={} baseline_hits={} enriched_hits={} without_branch={} branch_only={}",
            p.budget,
            p.baseline_reachable,
            p.enriched_reachable,
            p.baseline_hits,
            p.enriched_hits,
            p.redundant_only_reachable,
            p.branch_only_reachable
        );
    }
    for g in report.families {
        for (subset, c) in [("all", g.all), ("strict", g.strict)] {
            println!(
                "SML_TUTOR_R7N family={} subset={} targets={} baseline={:?} enriched={:?}",
                g.name, subset, c.targets, c.baseline, c.enriched
            );
        }
    }
    for p in report.selection {
        for (policy, counts) in [("fixed", p.fixed), ("active", p.active)] {
            let outcomes = counts.map(|c| [c.exact, c.incorrect, c.ambiguous, c.no_match]);
            println!(
                "SML_TUTOR_R7O arm={} candidates={} policy={} observations={} outcomes={:?}",
                p.arm, p.candidates, policy, p.observations, outcomes
            );
        }
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let root = args
        .next()
        .ok_or("usage: sml_tutor_r7g_replay EXTRACTED_ARCHIVE [--control]")?;
    let control = match args.next() {
        None => false,
        Some(flag) if flag == "--control" => true,
        _ => return Err("expected --control".into()),
    };
    if args.next().is_some() {
        return Err("unexpected arguments".into());
    }
    let (report, extra) = replay(Path::new(&root), control)?;
    if report
        != (TransferReport {
            targets: 64,
            baseline_reachable: 20,
            enriched_reachable: 53,
            baseline_hits: 0,
            enriched_hits: 15,
        })
    {
        return Err(format!("native R7h replay differs from reference: {report:?}").into());
    }
    println!(
        "SML_TUTOR_R7H_NATIVE_REPLAY=PASS manifest={HEAD} targets={} baseline_reachable={} enriched_reachable={} baseline_hits={} enriched_hits={} teacher_calls=0",
        report.targets,
        report.baseline_reachable,
        report.enriched_reachable,
        report.baseline_hits,
        report.enriched_hits,
    );
    if let Some(extra) = extra {
        print_control(extra);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_changed_payload_and_wrong_identity() {
        let bytes = b"example".to_vec();
        let digest = Digest::of(&bytes).to_hex();
        assert_eq!(checked_text(bytes, &digest).unwrap(), "example");
        assert!(checked_text(b"changed".to_vec(), &digest).is_err());
        assert!(checked_text(b"example".to_vec(), HEAD).is_err());
    }
}
