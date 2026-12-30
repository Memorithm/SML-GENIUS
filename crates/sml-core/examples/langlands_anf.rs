//! Frozen research comparison. See docs/LANGLANDS-ANF-01.md.
//! cargo run --release -p sml-core --example langlands_anf -- <windows-directory>
//! Append --audit to replay TRAIN counts and skip all EVAL reads.
//! Entries count observed prefix contexts for sparse, occupied addresses for
//! dense, and (context, follower) pairs for Witten–Bell. Times are milliseconds.
use sml_core::{
    anf_char::{self, pack_bytes, CharAnfConfig, CharAnfModel, CharMetrics, LANES},
    anf_local_incremental::{count_readout, LaneData, ReadoutInput, Trajectory},
    anf_sparse_byte::{reorder_for_sparse_backoff, SparseByteReadouts},
    char_baselines::NGramModel,
    elastic_ngram_paged_sha::{hex, sha256},
};
use std::{error::Error, fs, io::Read, path::Path, time::Instant};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const WINDOW: usize = 256;
const BLOCK: usize = LANES * WINDOW;
const TARGETS: u64 = (LANES * (WINDOW - 1)) as u64;
const TRAIN: &str = "fa97faede93239509ce5111c089fcff68a83f897f7347c52db2ca457e3267e22";
const VAL: &str = "b6b445a2bdd41a7cb5185595ef20606c3e6fe2d58f7bdda071fa40a90b55cf34";
const EVAL: &str = "8f0f00cb57edb1ed312b40fc0bf7afa716df9e4dea2d060653e1fc994fc70cea";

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

struct Arm {
    model: CharAnfModel,
    sparse: SparseByteReadouts,
    fit_ms: f64,
}

impl Arm {
    fn fit(model: CharAnfModel, train: &LaneData, val: &LaneData) -> Result<Self> {
        let (sparse, fit_ms) = timed(|| SparseByteReadouts::fit(&model, train));
        let sparse = sparse?;
        let _warmup = sparse.evaluate(&model, val, true)?;
        Ok(Self {
            model,
            sparse,
            fit_ms,
        })
    }
}

fn score(
    run: &str,
    name: &str,
    entries: usize,
    fit_ms: f64,
    blocks: &[(&[u8], LaneData)],
    predict: impl Fn(&[u8], &LaneData) -> Result<CharMetrics>,
) -> Result<Vec<CharMetrics>> {
    let mut rows = Vec::new();
    let (mut bpb, mut accuracy, mut elapsed) = (0.0, 0.0, 0.0);
    for (i, (bytes, data)) in blocks.iter().enumerate() {
        let (m, ms) = timed(|| predict(bytes, data));
        let m = m?;
        if m.tokens != TARGETS || !m.bits_per_byte.is_finite() || !(0.0..=1.0).contains(&m.accuracy)
        {
            return Err("invalid score or mismatched lanes".into());
        }
        println!(
            "{run}\t{name}\t{i}\t{TARGETS}\t{:.10}\t{:.8}\t{entries}\t-\t{ms:.3}",
            m.bits_per_byte,
            m.accuracy * 100.0
        );
        rows.push(m);
        bpb += m.bits_per_byte;
        accuracy += m.accuracy;
        elapsed += ms;
    }
    // Equal number of scored bytes in every block.
    let n = rows.len() as f64;
    println!(
        "{run}\t{name}\tall\t{}\t{:.10}\t{:.8}\t{entries}\t{fit_ms:.3}\t{elapsed:.3}",
        rows.len() as u64 * TARGETS,
        bpb / n,
        100.0 * accuracy / n
    );
    Ok(rows)
}

// Separate audit mode keeps both fitting and scoring timings free of checks.
// Recount each table from the trajectory, then compare even unoccupied bins.
fn audit_counts(
    run: &str,
    free: usize,
    train: &LaneData,
    base: &CharAnfModel,
    candidate: &CharAnfModel,
) -> Result<()> {
    assert_eq!(base.network, candidate.network);
    assert_eq!(base.bits_read_per_token(), candidate.bits_read_per_token());
    let tr = Trajectory::simulate(&base.network, train)?;
    let (mut direct, mut changed, mut checked) = (0, 0, 0);
    for (i, (from, to)) in base.readouts.iter().zip(&candidate.readouts).enumerate() {
        direct += from
            .inputs
            .iter()
            .filter(|x| matches!(x, ReadoutInput::Source(p) if *p < free))
            .count();
        changed += usize::from(from != to);
        assert_eq!(from.target, to.target);
        assert_eq!(from.inputs.len(), to.inputs.len());
        assert_eq!(count_readout(from, &tr, train), base.counts[i]);
        assert_eq!(count_readout(to, &tr, train), candidate.counts[i]);
        let perm: Vec<_> = to
            .inputs
            .iter()
            .map(|x| from.inputs.iter().position(|y| x == y).expect("same wires"))
            .collect();
        for (addr, bin) in base.counts[i].iter().enumerate() {
            let new = perm
                .iter()
                .enumerate()
                .fold(0, |acc, (j, bit)| acc | (((addr >> bit) & 1) << j));
            assert_eq!(bin, &candidate.counts[i][new]);
            checked += 1;
        }
    }
    let bits = base.bits_read_per_token();
    println!("#audit\t{run}\tdirect_free_inputs={direct}\tbits_read={bits}\tchanged_heads={changed}\taddresses={checked}");
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let usage = "usage: langlands_anf <windows-directory> [--audit]";
    let dir = args.next().ok_or(usage)?;
    let audit = match (args.next(), args.next()) {
        (None, None) => false,
        (Some(flag), None) if flag == "--audit" => true,
        _ => return Err(usage.into()),
    };
    let dir = Path::new(&dir);
    let raw = read(dir, "train.bin", 9, TRAIN)?;
    let mut train = pack_bytes(&raw[..BLOCK])?;
    for bytes in raw[BLOCK..].chunks_exact(BLOCK) {
        train.blocks.extend(pack_bytes(bytes)?.blocks);
    }
    let val = pack_bytes(&read(dir, "val.bin", 1, VAL)?)?;
    let (wb, wb_ms) = timed(|| NGramModel::train_windows(raw.chunks_exact(WINDOW), 4));
    let mut frozen = Vec::new();
    for (seed, free_gates) in [(0, 64), (1, 64), (2, 64), (0, 0)] {
        let cfg = CharAnfConfig {
            seed,
            free_gates,
            lags: 4,
            fan_in: 6,
            context_bits: 12,
            max_readout_fan_in: 16,
            proposals_per_epoch: 16,
            max_epochs: u32::from(free_gates != 0),
            ..CharAnfConfig::default()
        };
        let (report, train_ms) = timed(|| anf_char::train(cfg, &train, &val));
        let model = report?.model;
        let mut candidate = model.clone();
        let (swaps, reorder_ms) = timed(|| reorder_for_sparse_backoff(&mut candidate));
        let swaps = swaps?;
        let run = format!("s{seed}_f{free_gates}");
        println!("#fit\t{run}\ttrain_ms={train_ms:.3}\treorder_ms={reorder_ms:.3}\tswaps={swaps}");
        if audit {
            audit_counts(&run, free_gates, &train, &model, &candidate)?;
            continue;
        }
        let base = Arm::fit(model, &train, &val)?;
        let reordered = Arm::fit(candidate, &train, &val)?;
        if reordered.sparse.stored_contexts() > base.sparse.stored_contexts() {
            return Err("extra contexts".into());
        }
        frozen.push((run, seed, base, reordered));
    }

    if audit {
        return Ok(());
    }
    let eval = read(dir, "eval.bin", 8, EVAL)?;
    let blocks = eval
        .chunks_exact(BLOCK)
        .map(|b| Ok((b, pack_bytes(b)?)))
        .collect::<Result<Vec<_>>>()?;
    println!("run\tarm\tblock\ttokens\tbpb\ttop1_pct\tentries\tfit_ms\tscore_ms");
    score(
        "shared",
        "wb4",
        wb.parameters(),
        wb_ms,
        &blocks,
        |bytes, _| {
            let m = wb.score(bytes);
            Ok(CharMetrics {
                tokens: m.tokens,
                bits_per_byte: m.bits_per_byte,
                accuracy: m.accuracy,
            })
        },
    )?;
    for (run, seed, base, reordered) in frozen {
        let dense = |name, arm: &Arm| {
            score(
                &run,
                name,
                arm.model.calibration_entries(),
                0.0,
                &blocks,
                |_, data| Ok(anf_char::evaluate(&arm.model, data, true)?),
            )
        };
        if dense("dense", &base)? != dense("dense_swap", &reordered)? {
            return Err("dense metrics changed".into());
        }
        let mut order = [("sparse", base), ("sparse_swap", reordered)];
        if seed % 2 == 1 {
            order.reverse();
        }
        for (name, arm) in order {
            score(
                &run,
                name,
                arm.sparse.stored_contexts(),
                arm.fit_ms,
                &blocks,
                |_, data| Ok(arm.sparse.evaluate(&arm.model, data, true)?),
            )?;
        }
    }
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        if let Some(hwm) = status.lines().find_map(|s| s.strip_prefix("VmHWM:")) {
            println!("#process_peak_rss\t{}", hwm.trim());
        }
    }
    Ok(())
}
