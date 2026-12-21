//! Explicit offline inventory. No default root, training, inference or publication.
//! Read private pins on stdin, never echo identifiers or paths.
use sml_tutor::{
    g25::{DENSE_BYTES, UNITS},
    g25_population::{inventory::ordered_slots, Limits, Population},
    hash::Digest,
    store::PinnedKnowledge,
};
use std::{fs::File, io::Read, process::ExitCode};

fn inspect() -> Result<bool, &'static str> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [root, key_path] = args.as_slice() else {
        return Err("usage: sml-g25-inventory STORE ORDERED_KEYS < PINS");
    };
    let mut pins = String::new();
    std::io::stdin()
        .take(257)
        .read_to_string(&mut pins)
        .map_err(|_| "pins")?;
    let fields = pins.split_ascii_whitespace().collect::<Vec<_>>();
    let [version, manifest, catalog] = fields.as_slice() else {
        return Err("pins");
    };
    if pins.len() > 256 {
        return Err("pins");
    }
    let version = version.parse::<u64>().map_err(|_| "version")?;
    let manifest = Digest::from_hex(manifest)
        .filter(|m| *m != Digest::ZERO)
        .ok_or("manifest")?;
    let catalog = Digest::from_hex(catalog).ok_or("catalog")?;
    let pinned = PinnedKnowledge::open(root, version, Some(manifest)).map_err(|_| "snapshot")?;
    let mut keys = Vec::new();
    File::open(key_path)
        .map_err(|_| "keys")?
        .take(u64::from(UNITS) * 32 + 1)
        .read_to_end(&mut keys)
        .map_err(|_| "keys")?;
    let slots = ordered_slots(&pinned, &keys).map_err(|_| "key layout")?;
    let limits = Limits {
        active: 1,
        vector_xors: 1,
        logical_payload_bytes: 2 * DENSE_BYTES,
    };
    let pop = Population::open(&pinned, slots, catalog, limits).map_err(|_| "catalog binding")?;
    let inv = pop.inventory().map_err(|_| "object read")?;
    println!("G25 slots={} lesson_ids={} certificate_ids={} objects={} aliases={} dense={} missing={} malformed={} corrupt={} provenance=unchecked mastery=unchecked",
        inv.slots, inv.lesson_ids, inv.certificate_ids, inv.referenced_objects,
        inv.slots - inv.referenced_objects, inv.dense_objects, inv.missing_objects,
        inv.malformed_objects, inv.corrupt_objects);
    Ok(inv.dense_objects == inv.slots)
}

fn main() -> ExitCode {
    match inspect() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(stage) => {
            eprintln!("G25 refused at {stage}");
            ExitCode::FAILURE
        }
    }
}
