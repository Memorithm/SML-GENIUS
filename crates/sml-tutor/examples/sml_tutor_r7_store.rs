//! Physical R7a/R7b integration gate: replay externally admitted labels into
//! a fresh experimental shared store and compare against native bank bytes.
use sml_core::tutor_rust_r6 as r6;
use sml_tutor::domain::KnowledgeState;
use sml_tutor::engine::{
    math_curriculum, publish_control_repair, reexamine_rust_composition, rust_composition_key,
    Engine, EngineConfig, RustCompositionInput, RustControlInput,
};
use sml_tutor::executor::CancellationToken;
use sml_tutor::hash::Digest;
use sml_tutor::store::{FailPoint, KnowledgeStore};
use std::fs;
use std::io::Read;
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn read(path: &Path) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    fs::File::open(path)?.take(8193).read_to_end(&mut data)?;
    if data.is_empty() || data.len() > 8192 {
        return Err("invalid input size".into());
    }
    Ok(data)
}

/// Prepare the certified prefix for an isolated shared-control daemon.
fn seed_shared(
    root: &Path,
    input: RustCompositionInput,
    r2_bank: &[u8],
    r3_bank: &[u8],
) -> Result<()> {
    if !root.is_absolute() {
        return Err("shared seed root must be absolute".into());
    }
    fs::create_dir(root)?;
    let cfg = EngineConfig {
        workers: 1,
        wave: 1,
        ..EngineConfig::default()
    };
    let cancel = CancellationToken::new();
    let target = KnowledgeStore::open(root.join("shared"))?;
    let (mut math, _) = Engine::open(&root.join("math"), math_curriculum(4, 7, 2, 11), cfg)?;
    math.run(&cancel)?;
    if math.publish_certified_cycle(&target)?.added != 4 {
        return Err("shared seed math publication mismatch".into());
    }
    let before = target.snapshot()?;
    let (mut prior, _) = Engine::open_rust_composition(&root.join("prior"), input, cfg)?;
    let summary = prior.run(&cancel)?;
    if summary.states.get(&KnowledgeState::Consolidated) != Some(&2) {
        return Err("shared seed prefix incomplete".into());
    }
    for lesson in prior.registry().iter() {
        let expected = match lesson.spec.level.as_str() {
            "R2" => r2_bank,
            "R3" => r3_bank,
            _ => return Err("unexpected shared seed lesson".into()),
        };
        if prior
            .store()
            .get(&rust_composition_key(&lesson.id))?
            .as_deref()
            != Some(expected)
        {
            return Err("shared seed bank differs from admitted bank".into());
        }
    }
    if prior.publish_certified_cycle(&target)?.added != 2 {
        return Err("shared seed prefix publication mismatch".into());
    }
    let after = target.snapshot()?;
    if after.version != 2
        || after.entries.len() != 6
        || target.audit()? != 6
        || before
            .entries
            .iter()
            .any(|(key, record)| after.entries.get(key) != Some(record))
    {
        return Err("shared seed retention mismatch".into());
    }
    fs::write(
        root.join("SHARED_CONTROL_EXPERIMENT"),
        b"SML_TUTOR_SHARED_CONTROL_V1\n",
    )?;
    println!("SML_TUTOR_SHARED_SEED=PASS entries=6 version=2 exact_prefix=true");
    Ok(())
}

fn qualify(
    root: &Path,
    input: RustControlInput,
    r2_bank: &[u8],
    r3_bank: &[u8],
    r6_bank: &[u8],
) -> Result<()> {
    // Refuse existing roots: never point this experimental gate at production.
    fs::create_dir(root)?;
    let cfg = EngineConfig {
        workers: 1,
        wave: 1,
        ..EngineConfig::default()
    };
    let cancel = CancellationToken::new();
    let target = KnowledgeStore::open(root.join("shared"))?;
    let (mut math, _) = Engine::open(&root.join("math"), math_curriculum(4, 7, 2, 11), cfg)?;
    math.run(&cancel)?;
    if math.publish_certified_cycle(&target)?.added != 4 {
        return Err("math seed publication mismatch".into());
    }
    let before = target.snapshot()?;
    let (mut engine, _) = Engine::open_rust_control(&root.join("rust"), input.clone(), cfg)?;
    let summary = engine.run(&cancel)?;
    if summary.states.get(&KnowledgeState::Consolidated) != Some(&3) {
        return Err("composition engine did not consolidate three banks".into());
    }
    for lesson in engine.registry().iter() {
        let expected = match lesson.spec.level.as_str() {
            "R2" => r2_bank,
            "R3" => r3_bank,
            "R6a" => r6_bank,
            _ => return Err("unexpected lesson".into()),
        };
        let key = rust_composition_key(&lesson.id);
        if engine.store().get(&key)?.as_deref() != Some(expected) {
            return Err("engine bank differs from qualified native bank".into());
        }
    }
    if engine.publish_certified_cycle(&target)?.added != 3 {
        return Err("atomic publication mismatch".into());
    }
    let after = target.snapshot()?;
    if after.entries.len() != 7 || after.version != before.version + 1 {
        return Err("unexpected shared store cardinality or version".into());
    }
    for (key, record) in before.entries {
        if after.entries.get(&key) != Some(&record) {
            return Err("previous math record changed".into());
        }
    }
    if engine.publish_certified_cycle(&target)?.idempotent != 3 || target.snapshot()? != after {
        return Err("non-idempotent replay".into());
    }
    let control = engine
        .registry()
        .iter()
        .find(|lesson| lesson.spec.level == "R6a")
        .ok_or("missing control lesson")?;
    let key = rust_composition_key(&control.id);
    drop(engine);
    drop(target);
    let mut reopened = KnowledgeStore::open(root.join("shared"))?;
    if reopened.snapshot()? != after || reopened.audit()? != 7 {
        return Err("shared store reload failed".into());
    }
    if reexamine_rust_composition(&reopened, input.composition.clone())? != (458_752, 458_752) {
        return Err("independent retained examination failed".into());
    }
    let bank = reopened.get(&key)?.ok_or("missing reloaded R6a bank")?;
    if bank != r6_bank {
        return Err("reloaded control bank differs".into());
    }
    let parent = std::str::from_utf8(r2_bank)?;
    let child = std::str::from_utf8(r3_bank)?;
    let control = std::str::from_utf8(&bank)?;
    if r6::examine(parent, child, control)?.iter().sum::<u64>() != 262_144 {
        return Err("R6a retained examination failed".into());
    }
    println!("SML_TUTOR_R7A=PASS banks=3 programs=18 entries=7 prior_math=4 exact_bank_match=true cases=1179648 replay=true reload=true");
    // Run the existing independent R6b qualification against the actual stored bank.
    // This is a bounded diagnostic experiment, not publication of a repair.
    r6::qualify_repair(parent, child, control, &input.r6_train)?;
    if reopened.snapshot()? != after || reopened.audit()? != 7 {
        return Err("diagnostic changed certified store".into());
    }
    println!("SML_TUTOR_R7B=PASS stored_bank=true store_unchanged=true");
    let damaged = control.replacen("a < b", "a == b", 1);
    if damaged == control || r6::examine(parent, child, &damaged).is_ok() {
        return Err("R7c mutation did not damage control bank".into());
    }
    let zero = r6::propose_repair(parent, child, &damaged, &input.r6_train, 0)?;
    if publish_control_repair(&reopened, input.clone(), &damaged, 0, &zero)?.is_some() {
        return Err("R7c zero-budget publication".into());
    }
    let proposal = r6::propose_repair(parent, child, &damaged, &input.r6_train, 8)?;
    if proposal.candidate.as_deref() != Some(control) {
        return Err("R7c proposal did not exactly recover the bank".into());
    }
    let mut forged = proposal.clone();
    forged.candidate = Some(damaged.clone());
    if publish_control_repair(&reopened, input.clone(), &damaged, 8, &forged).is_ok()
        || reopened.snapshot()? != after
    {
        return Err("R7c forged proposal changed store".into());
    }
    reopened.inject_failure(Some(FailPoint::AfterManifest));
    if publish_control_repair(&reopened, input.clone(), &damaged, 8, &proposal).is_ok()
        || reopened.snapshot()? != after
    {
        return Err("R7c rollback failed".into());
    }
    drop(reopened);
    let reopened = KnowledgeStore::open(root.join("shared"))?;
    if reopened.snapshot()? != after || reopened.audit()? != 7 {
        return Err("R7c rollback did not survive reopen".into());
    }
    let commit = publish_control_repair(&reopened, input.clone(), &damaged, 8, &proposal)?
        .ok_or("R7c valid proposal abstained")?;
    let committed = reopened.snapshot()?;
    if commit.added != 1 || committed.version != after.version + 1 || committed.entries.len() != 8 {
        return Err("R7c publication cardinality mismatch".into());
    }
    for (key, record) in &after.entries {
        if committed.entries.get(key) != Some(record) {
            return Err("R7c previous knowledge changed".into());
        }
    }
    drop(reopened);
    let reopened = KnowledgeStore::open(root.join("shared"))?;
    if reopened.snapshot()? != committed || reopened.audit()? != 8 {
        return Err("R7c committed repair reload failed".into());
    }
    let replay = publish_control_repair(&reopened, input, &damaged, 8, &proposal)?
        .ok_or("R7c replay abstained")?;
    if replay.idempotent != 1 || replay.added != 0 || reopened.snapshot()? != committed {
        return Err("R7c replay changed store".into());
    }
    println!("SML_TUTOR_R7C=PASS entries=8 retained=7 added=1 rollback=true forged_rejected=true zero_budget_abstained=true reload=true replay=true exact_recovery=true");
    Ok(())
}

fn main() -> Result<()> {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let seed = args.first().is_some_and(|arg| arg == "--seed-shared");
    if seed {
        args.remove(0);
    }
    // Dynamic acquisition begins with R2/R3 only: no R6 labels, provenance
    // or reference bank are necessary to prepare the certified prefix.
    if seed && args.len() == 7 {
        let provenance = |i: usize| -> Result<Digest> {
            Digest::from_hex(args[i].to_str().ok_or("invalid digest")?)
                .filter(|d| *d != Digest::ZERO)
                .ok_or_else(|| "invalid archive digest".into())
        };
        return seed_shared(
            Path::new(&args[0]),
            RustCompositionInput {
                r2_train: String::from_utf8(read(Path::new(&args[1]))?)?,
                r3_train: String::from_utf8(read(Path::new(&args[2]))?)?,
                r2_provenance: provenance(5)?,
                r3_provenance: provenance(6)?,
            },
            &read(Path::new(&args[3]))?,
            &read(Path::new(&args[4]))?,
        );
    }
    if args.len() != 10 {
        return Err(
            "usage: [--seed-shared] root r2.train r3.train r6.train r2.bank r3.bank r6.bank r2_archive_sha r3_archive_sha r6_archive_sha".into(),
        );
    }
    let provenance = |i: usize| -> Result<Digest> {
        Digest::from_hex(args[i].to_str().ok_or("invalid digest")?)
            .filter(|d| *d != Digest::ZERO)
            .ok_or_else(|| "invalid archive digest".into())
    };
    let composition = RustCompositionInput {
        r2_train: String::from_utf8(read(Path::new(&args[1]))?)?,
        r3_train: String::from_utf8(read(Path::new(&args[2]))?)?,
        r2_provenance: provenance(7)?,
        r3_provenance: provenance(8)?,
    };
    let input = RustControlInput {
        composition,
        r6_train: String::from_utf8(read(Path::new(&args[3]))?)?,
        r6_provenance: provenance(9)?,
    };
    if seed {
        return seed_shared(
            Path::new(&args[0]),
            input.composition,
            &read(Path::new(&args[4]))?,
            &read(Path::new(&args[5]))?,
        );
    }
    qualify(
        Path::new(&args[0]),
        input,
        &read(Path::new(&args[4]))?,
        &read(Path::new(&args[5]))?,
        &read(Path::new(&args[6]))?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sml_core::{tutor_rust_r2 as r2, tutor_rust_r3 as r3};

    #[test]
    fn stored_control_diagnostic_contract() {
        let root = std::env::temp_dir().join(format!(
            "sml-tutor-r7-physical-example-{}",
            std::process::id()
        ));
        let input = RustControlInput {
            composition: RustCompositionInput {
                r2_train: r2::fixture(),
                r3_train: r3::fixture(),
                r2_provenance: Digest::of(b"synthetic-r7-r2"),
                r3_provenance: Digest::of(b"synthetic-r7-r3"),
            },
            r6_train: r6::fixture(),
            r6_provenance: Digest::of(b"synthetic-r7-r6"),
        };
        let parent = r2::induce(&input.composition.r2_train).unwrap();
        let child = r3::induce(&parent, &input.composition.r3_train).unwrap();
        let control = r6::induce(&parent, &child, &input.r6_train).unwrap();
        let seed = root.with_extension("seed");
        seed_shared(
            &seed,
            input.composition.clone(),
            parent.as_bytes(),
            child.as_bytes(),
        )
        .unwrap();
        assert_eq!(
            KnowledgeStore::open(seed.join("shared"))
                .unwrap()
                .audit()
                .unwrap(),
            6
        );
        assert!(seed_shared(
            &seed,
            input.composition.clone(),
            parent.as_bytes(),
            child.as_bytes(),
        )
        .is_err());
        fs::remove_dir_all(seed).unwrap();
        qualify(
            &root,
            input.clone(),
            parent.as_bytes(),
            child.as_bytes(),
            control.as_bytes(),
        )
        .unwrap();
        assert!(qualify(
            &root,
            input,
            parent.as_bytes(),
            child.as_bytes(),
            control.as_bytes(),
        )
        .is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
