//! Linux-only measurement of resident overhead above the payload. This is
//! a synthetic probe of real NIR containers, not a model benchmark.
#![forbid(unsafe_code)]
use sml_core::tutor::hash::Digest;
use sml_runtime::native_exec::{
    derived::{DerivedCache, Limits, Policy, Recipe, Scope},
    Binding, OperatorId, OutputSize,
};
use std::time::Instant;

fn resident() -> Result<u64, Box<dyn std::error::Error>> {
    let status = std::fs::read_to_string("/proc/self/smaps_rollup")?;
    let kib = status
        .lines()
        .find(|line| line.starts_with("Rss:"))
        .and_then(|line| line.split_whitespace().nth(1))
        .ok_or("no RSS")?;
    Ok(kib.parse::<u64>()? * 1024)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tenant = Digest::of(b"synthetic");
    let scope = Scope {
        tenant,
        binding: Binding {
            model: Digest::of(b"model"),
            memory: Digest::of(b"snapshot"),
        },
    };
    let operator = OperatorId {
        name: "synthetic-96",
        revision: Digest::of(b"v1"),
    };
    let _warm = resident()?;
    let baseline = resident()?;
    let mut shards = Vec::new();
    for _ in 0..512 {
        let mut c = DerivedCache::new(
            Limits {
                host_bytes: 16384,
                storage_bytes: 0,
                max_entries: 8,
                read_work_per_kib: 0,
            },
            Policy::Recency,
        );
        c.activate(scope);
        shards.push(c);
    }
    let empty = resident()?;
    for (i, c) in shards.iter_mut().enumerate() {
        for j in 0..8 {
            let input = Digest::of(&(8 * i + j).to_le_bytes());
            let bytes = input.0.repeat(3);
            let recipe = Recipe {
                scope,
                operator,
                input,
                deps: vec![],
                output: OutputSize::Exact(96),
                scratch_bytes: 0,
            };
            let id = c.declare(&[recipe])?[0];
            let t = c.reserve(&scope, id)?;
            let digest = Digest::of(&bytes);
            c.publish(t, bytes, digest, 1)?;
        }
    }
    let payload: u64 = shards.iter().map(DerivedCache::held_bytes).sum();
    let floor: usize = shards.iter().map(DerivedCache::metadata_bytes).sum();
    assert_eq!(payload, 4096 * 96);
    let full = resident()?;
    let mut next = scope;
    next.binding.model = Digest::of(b"new model");
    let t = Instant::now();
    for c in &mut shards {
        c.activate(next);
    }
    let invalidate_ns = t.elapsed().as_nanos();
    assert!(shards.iter().all(|c| c.is_empty() && c.held_bytes() == 0));
    let after = resident()?;
    println!("entries=4096 base={baseline} empty={empty} full={full} payload={payload} metadata_floor={floor} invalidation_ns={invalidate_ns} after={after}");
    Ok(())
}
