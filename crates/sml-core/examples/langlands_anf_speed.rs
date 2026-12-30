//! Paired sparse readout timings on the original seed-0 ANF snapshot.
//! cargo run --release -p sml-core --example langlands_anf_speed -- <windows-directory>
//! TRAIN and VAL only. A = fitted sparse reader, B = compiled reader.
use sml_core::{
    anf_char::{self, pack_bytes, CharAnfConfig, CharMetrics, BYTE_BITS, LANES},
    anf_sparse_byte::SparseByteReadouts,
    elastic_ngram_paged_sha::{hex, sha256},
};
use std::{error::Error, fs, io::Read, path::Path, time::Instant};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const WINDOW: usize = 256;
const BLOCK: usize = LANES * WINDOW;
const TRAIN: &str = "fa97faede93239509ce5111c089fcff68a83f897f7347c52db2ca457e3267e22";
const VAL: &str = "b6b445a2bdd41a7cb5185595ef20606c3e6fe2d58f7bdda071fa40a90b55cf34";

fn read(dir: &Path, file: &str, blocks: usize, digest: &str) -> Result<Vec<u8>> {
    let len = blocks * BLOCK;
    let mut bytes = Vec::with_capacity(len + 1);
    fs::File::open(dir.join(file))?
        .take((len + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() != len || hex(&sha256(&bytes)) != digest {
        return Err(format!("wrong size or SHA-256 for {file}").into());
    }
    Ok(bytes)
}

fn timed<T>(f: impl FnOnce() -> T) -> (T, f64) {
    let start = Instant::now();
    let value = f();
    (value, start.elapsed().as_secs_f64() * 1000.0)
}

fn check(reference: CharMetrics, measured: CharMetrics) {
    assert_eq!(measured, reference);
    assert_eq!(
        measured.bits_per_byte.to_bits(),
        reference.bits_per_byte.to_bits()
    );
    assert_eq!(measured.accuracy.to_bits(), reference.accuracy.to_bits());
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (Some(dir), None) = (args.next(), args.next()) else {
        return Err("usage: langlands_anf_speed <windows-directory>".into());
    };
    let dir = Path::new(&dir);
    let raw = read(dir, "train.bin", 9, TRAIN)?;
    let mut train = pack_bytes(&raw[..BLOCK])?;
    for bytes in raw[BLOCK..].chunks_exact(BLOCK) {
        train.blocks.extend(pack_bytes(bytes)?.blocks);
    }
    let val = pack_bytes(&read(dir, "val.bin", 1, VAL)?)?;
    let cfg = CharAnfConfig {
        seed: 0,
        free_gates: 64,
        lags: 4,
        fan_in: 6,
        context_bits: 12,
        max_readout_fan_in: 16,
        proposals_per_epoch: 16,
        max_epochs: 1,
        ..CharAnfConfig::default()
    };
    let model = anf_char::train(cfg, &train, &val)?.model;
    let sparse = SparseByteReadouts::fit(&model, &train)?;
    let (compiled, compile_ms) = timed(|| sparse.compile_with_alpha(4.0, 100_000));
    let compiled = compiled?;

    assert_eq!(sparse.bits.len(), BYTE_BITS);
    assert_eq!(compiled.bits.len(), BYTE_BITS);
    assert_eq!(compiled.stored_contexts(), sparse.stored_contexts());
    let mut addresses = 0u64;
    for (bit, spec) in model.readouts.iter().enumerate() {
        for addr in 0..(1u64 << spec.inputs.len()) {
            let a = sparse.bits[bit].predict_one(addr).expect("valid address");
            let b = compiled.bits[bit].predict_one(addr).expect("valid address");
            assert_eq!(a.to_bits(), b.to_bits(), "bit={bit} address={addr}");
            addresses += 1;
        }
    }

    let original = || sparse.evaluate(&model, &val, true);
    let fast = || compiled.evaluate(&model, &val, true);
    let reference = original()?;
    assert_eq!(reference.tokens, (LANES * (WINDOW - 1)) as u64);
    assert!(reference.bits_per_byte.is_finite() && (0.0..=1.0).contains(&reference.accuracy));
    check(reference, fast()?);
    println!("#config\t{cfg:?}\talpha=4\tmax_nodes=100000\targmax=true");
    println!(
        "#compiled\tnodes={}\tnode_bytes={}\tcompile_ms={compile_ms:.6}\taddresses={addresses}",
        compiled.stored_contexts(),
        compiled.node_bytes()
    );
    println!(
        "#val\ttokens={}\tbpb={:.12}\ttop1_pct={:.9}",
        reference.tokens,
        reference.bits_per_byte,
        reference.accuracy * 100.0
    );
    println!("pair\torder\tsparse_ms\tcompiled_ms\ttokens\tbpb\ttop1_pct");
    for pair in 1..=6 {
        let (order, (a, a_ms), (b, b_ms)) = if pair % 2 == 1 {
            ("AB", timed(original), timed(fast))
        } else {
            let b = timed(fast);
            ("BA", timed(original), b)
        };
        let a = a?;
        check(reference, a);
        check(reference, b?);
        println!(
            "{pair}\t{order}\t{a_ms:.6}\t{b_ms:.6}\t{}\t{:.12}\t{:.9}",
            a.tokens,
            a.bits_per_byte,
            a.accuracy * 100.0
        );
    }
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        if let Some(line) = status.lines().find(|line| line.starts_with("VmHWM:")) {
            println!("#{line}");
        }
    }
    Ok(())
}
