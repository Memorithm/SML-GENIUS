#![forbid(unsafe_code)]
//! Train the actual residual on authored, paired delayed-cue examples.
//! This is an independent synthetic context-capacity diagnostic, not language
//! quality, production training, or the protected TEST partition.
use sml_core::{
    elastic_ngram_paged_sha::{hex, sha256, Sha256},
    r3_context_contrastive::{ContrastiveResidual, MAX_FEATURES},
    r3_context_residual::{ContextResidual, FrozenR3Prior, MsbPrior, UniformMsbPrior, WINDOWS},
};
#[path = "sml-r3-context-window-probe/language.rs"]
mod language;
use std::{collections::BTreeSet, env, path::Path, time::Instant};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const DISTANCES: [usize; 6] = [24, 48, 96, 192, 384, 512];
const TRAIN_PAIRS: usize = 128;
const DEV_PAIRS: usize = 64;
const EPOCHS: usize = 4;
const RATE: f64 = 0.4;
const A: u8 = b'X';
const B: u8 = b'Y';

struct Pair {
    distance: usize,
    a: Vec<u8>,
    b: Vec<u8>,
}
fn rng(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}
fn pairs(mut seed: u64, count: usize) -> Vec<Pair> {
    let mut result = Vec::new();
    for _ in 0..count {
        for distance in DISTANCES {
            let mut a: Vec<u8> = (0..512).map(|_| (rng(&mut seed) & 127) as u8).collect();
            a[510] = b':';
            a[511] = b' ';
            a[512 - distance] = 0x80;
            let mut b = a.clone();
            b[512 - distance] = 0x81;
            result.push(Pair { distance, a, b });
        }
    }
    result
}
fn roster_digest(rows: &[Pair]) -> String {
    let mut h = Sha256::default();
    for pair in rows {
        h.update(&(pair.distance as u32).to_le_bytes());
        h.update(&pair.a);
        h.update(&pair.b);
    }
    hex(&h.finish())
}
fn distinct(train: &[Pair], dev: &[Pair]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for p in train.iter().chain(dev) {
        if p.a.len() != 512
            || p.b.len() != 512
            || p.a[510..] != p.b[510..]
            || p.a
                .iter()
                .zip(&p.b)
                .enumerate()
                .any(|(i, (a, b))| (a != b) != (i == 512 - p.distance))
        {
            return Err("invalid authored paired cue geometry".into());
        }
        for h in [&p.a, &p.b] {
            if !seen.insert(sha256(h)) {
                return Err("duplicate train/held-out history".into());
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct Metrics {
    pairs: usize,
    both: usize,
    rows: usize,
    invariant: usize,
    loss: f64,
}

fn width(prior: &mut impl MsbPrior, w: usize, train: &[Pair], dev: &[Pair]) -> Result<()> {
    let mut model = ContextResidual::new(w)?;
    let parent_digest = model.weight_digest();
    let start = Instant::now();
    for epoch in 0..EPOCHS {
        for (i, p) in train.iter().enumerate() {
            if (i + epoch) % 2 == 0 {
                model.train_example(prior, &p.a, A, RATE)?;
                model.train_example(prior, &p.b, B, RATE)?;
            } else {
                model.train_example(prior, &p.b, B, RATE)?;
                model.train_example(prior, &p.a, A, RATE)?;
            }
        }
    }
    let train_s = start.elapsed().as_secs_f64();
    let trained = model.weight_digest();
    let mut metrics: Vec<Metrics> = (0..DISTANCES.len()).map(|_| Metrics::default()).collect();
    let start = Instant::now();
    for p in dev {
        let i = DISTANCES
            .iter()
            .position(|&x| x == p.distance)
            .ok_or("distance")?;
        let sa = [
            model.log2_probability(prior, &p.a, A)?,
            model.log2_probability(prior, &p.a, B)?,
        ];
        let sb = [
            model.log2_probability(prior, &p.b, A)?,
            model.log2_probability(prior, &p.b, B)?,
        ];
        let x = sa[0] >= sa[1];
        let y = sb[1] > sb[0];
        let invariant = sa.iter().zip(sb).all(|(a, b)| a.to_bits() == b.to_bits());
        if p.distance > w && (!invariant || (x && y)) {
            return Err("context-window isolation violation".into());
        }
        let m = &mut metrics[i];
        m.pairs += 1;
        m.rows += usize::from(x) + usize::from(y);
        m.both += usize::from(x && y);
        m.invariant += usize::from(invariant);
        m.loss -= sa[0] + sb[1];
    }
    let eval_s = start.elapsed().as_secs_f64();
    if model.weight_digest() != trained {
        return Err("held-out evaluation mutated residual".into());
    }
    // Exact two-byte fallback: a trained residual has no older features.
    let mut retained = 0;
    for head in 1..=255 {
        let a = prior.p1(b':', b' ', head)?;
        let b = model.probability(prior, b": ", head)?;
        if a.to_bits() != b.to_bits() {
            return Err("two-byte fallback changed parent".into());
        }
        retained += 1;
    }
    let counts = model.accounting();
    println!("CONTEXT_WINDOW width={w} parameters={} payload_bytes={} nonzero={} train_examples={} scalar_updates={} train_seconds={train_s:.6} eval_seconds={eval_s:.6} exact_two_byte_heads={retained} before={parent_digest} after={trained}",
        model.parameter_count(),model.payload_bytes(),model.nonzero_parameters(),counts.examples,counts.scalar_updates);
    for (d, m) in DISTANCES.into_iter().zip(metrics) {
        println!("CONTEXT_ANF_PAIR width={w} distance={d} unique_pairs={} both_correct={} correct_rows={} rows={} invariant_pairs={} mean_gold_loss_bits={:.9}",
            m.pairs,m.both,m.rows,m.pairs*2,m.invariant,m.loss/(2*m.pairs) as f64);
    }
    Ok(())
}

fn contrastive_width(
    prior: &mut impl MsbPrior,
    w: usize,
    train: &[Pair],
    dev: &[Pair],
) -> Result<()> {
    let mut model = ContrastiveResidual::new(w, MAX_FEATURES)?;
    let before = model.weight_digest();
    let start = Instant::now();
    for _ in 0..EPOCHS {
        for p in train {
            model.train_pair(prior, &p.a, A, &p.b, B, RATE)?;
        }
    }
    let train_s = start.elapsed().as_secs_f64();
    let trained = model.weight_digest();
    let mut metrics: Vec<Metrics> = (0..DISTANCES.len()).map(|_| Metrics::default()).collect();
    let start = Instant::now();
    for p in dev {
        let i = DISTANCES
            .iter()
            .position(|&x| x == p.distance)
            .ok_or("distance")?;
        let sa = [
            model.log2_probability(prior, &p.a, A)?,
            model.log2_probability(prior, &p.a, B)?,
        ];
        let sb = [
            model.log2_probability(prior, &p.b, A)?,
            model.log2_probability(prior, &p.b, B)?,
        ];
        let x = sa[0] >= sa[1];
        let y = sb[1] > sb[0];
        let invariant = sa.iter().zip(sb).all(|(a, b)| a.to_bits() == b.to_bits());
        if p.distance > w && (!invariant || (x && y)) {
            return Err("contrastive window isolation violation".into());
        }
        let m = &mut metrics[i];
        m.pairs += 1;
        m.rows += usize::from(x) + usize::from(y);
        m.both += usize::from(x && y);
        m.invariant += usize::from(invariant);
        m.loss -= sa[0] + sb[1];
    }
    let eval_s = start.elapsed().as_secs_f64();
    if model.weight_digest() != trained {
        return Err("contrastive held-out evaluation mutated residual".into());
    }
    let mut retained = 0;
    for head in 1..=255 {
        let a = prior.p1(b':', b' ', head)?;
        let b = model.probability(prior, b": ", head)?;
        if a.to_bits() != b.to_bits() {
            return Err("contrastive two-byte fallback changed parent".into());
        }
        retained += 1;
    }
    let counts = model.accounting();
    println!("CONTRASTIVE_WINDOW width={w} features={} active_lag_head_pairs={} logical_payload_bytes={} train_pairs={} inaccessible_pairs={} scalar_updates={} train_seconds={train_s:.6} eval_seconds={eval_s:.6} exact_two_byte_heads={retained} before={before} after={trained}",
        model.feature_count(),model.active_lag_head_pairs(),model.logical_payload_bytes(),counts.pairs,counts.inaccessible_pairs,counts.scalar_updates);
    for (d, m) in DISTANCES.into_iter().zip(metrics) {
        println!("CONTRASTIVE_ANF_PAIR width={w} distance={d} unique_pairs={} both_correct={} correct_rows={} rows={} invariant_pairs={} mean_gold_loss_bits={:.9}",
            m.pairs,m.both,m.rows,m.pairs*2,m.invariant,m.loss/(2*m.pairs) as f64);
    }
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [flag] if flag == "--binding-uniform" || flag == "--binding-centered-uniform" => {
            language::binding(&mut UniformMsbPrior, flag == "--binding-centered-uniform")?
        }
        [flag, root, q4, metrics, manifest]
            if flag == "--binding-q4" || flag == "--binding-centered-q4" =>
        {
            let mut p = FrozenR3Prior::open(Path::new(root), q4, metrics, manifest)?;
            language::binding(&mut p, flag == "--binding-centered-q4")?;
            p.verify_unchanged()?;
            println!(
                "R3_BINDING_PARENT_REVERIFIED page_loads={} binding={}",
                p.page_loads(),
                p.binding()
            );
        }
        _ => return original(&args),
    }
    println!("R3_BINDING_COMPLETE protected_test_opened=false promoted=false");
    Ok(())
}
fn original(args: &[String]) -> Result<()> {
    let train = pairs(0x534d4c52434f4e54, TRAIN_PAIRS);
    let dev = pairs(0x5245534944455631, DEV_PAIRS);
    distinct(&train, &dev)?;
    println!("SML_R3_CONTEXT_SYNTHETIC_TRAIN_CONTROL train_pairs={} heldout_pairs={} epochs={EPOCHS} rate={RATE} train_sha256={} heldout_sha256={} protected_test_opened=false",
        train.len(),dev.len(),roster_digest(&train),roster_digest(&dev));
    match args {
        [flag] if flag == "--uniform" => {
            println!("CONTEXT_PARENT kind=uniform_synthetic");
            for w in WINDOWS {
                width(&mut UniformMsbPrior, w, &train, &dev)?;
                contrastive_width(&mut UniformMsbPrior, w, &train, &dev)?;
                language::run(&mut UniformMsbPrior, w)?;
            }
        }
        [flag, root, q4, metrics, manifest] if flag == "--q4" => {
            // New prior per window, same immutable artifact and initial page cache.
            for w in WINDOWS {
                let mut p = FrozenR3Prior::open(Path::new(root), q4, metrics, manifest)?;
                println!(
                    "CONTEXT_PARENT kind=frozen_q4 width={w} binding={}",
                    p.binding()
                );
                width(&mut p, w, &train, &dev)?;
                p.verify_unchanged()?;
                println!(
                    "CONTEXT_PARENT_REVERIFIED width={w} page_loads={} model_mutated=false",
                    p.page_loads()
                );
                let mut p = FrozenR3Prior::open(Path::new(root), q4, metrics, manifest)?;
                contrastive_width(&mut p, w, &train, &dev)?;
                p.verify_unchanged()?;
                println!(
                    "CONTRASTIVE_PARENT_REVERIFIED width={w} page_loads={} model_mutated=false",
                    p.page_loads()
                );
                let mut p = FrozenR3Prior::open(Path::new(root), q4, metrics, manifest)?;
                language::run(&mut p, w)?;
                p.verify_unchanged()?;
                println!(
                    "LANGUAGE_PARENT_REVERIFIED width={w} page_loads={} model_mutated=false",
                    p.page_loads()
                );
            }
        }
        _ => {
            return Err("usage: --uniform | --q4 DIRECTORY Q4_PIN METRICS_PIN MANIFEST_PIN".into())
        }
    }
    println!("R3_CONTEXT_WINDOW_DIAGNOSTIC_OK actual_heldout_language=false training_real_model=false promotion=false");
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("R3_CONTEXT_WINDOW_REFUSED {e}");
        std::process::exit(1);
    }
}
