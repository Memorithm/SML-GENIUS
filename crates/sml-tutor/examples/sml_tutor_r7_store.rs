//! Physical R7a/R7b integration gate: replay externally admitted labels into
//! a fresh experimental shared store and compare against native bank bytes.
use sml_core::tutor_rust_r6 as r6;
use sml_tutor::domain::KnowledgeState;
use sml_tutor::engine::{
    math_curriculum, reexamine_rust_composition, rust_composition_key, Engine, EngineConfig,
    RustCompositionInput, RustControlInput,
};
use sml_tutor::executor::CancellationToken;
use sml_tutor::hash::Digest;
use sml_tutor::store::KnowledgeStore;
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
    let reopened = KnowledgeStore::open(root.join("shared"))?;
    if reopened.snapshot()? != after || reopened.audit()? != 7 {
        return Err("shared store reload failed".into());
    }
    if reexamine_rust_composition(&reopened, input.composition)? != (458_752, 458_752) {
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
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 10 {
        return Err(
            "usage: root r2.train r3.train r6.train r2.bank r3.bank r6.bank r2_archive_sha r3_archive_sha r6_archive_sha".into(),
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
