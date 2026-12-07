//! QWL-07B software bench (SIMULATION on surrogate states; no Qwen4).
//!
//! ```text
//! sml-qwl07b-bench [--section projection|residual|correction|all]
//!                  [--worlds 1,2,3] [--dim 256]
//! ```
//!
//! * `projection` (B2): 7 encodings of 2 048-wide surrogate states; fitting on
//!   dev samples only, metrics on disjoint qual samples.
//! * `residual` (B3): alpha sweep of ANF / GF(2) / random / linear residual
//!   adapters through the frozen surrogate head.
//! * `correction` (B5/B6): six correction families at identical budget on four
//!   teacher rules; train on dev, report on qual.

use std::{process::ExitCode, time::Instant};

use sml_core::anf::{AnfMonomial, AnfPolynomial};
use sml_core::gf2::{Gf2LinearMap, Gf2Vector};
use sml_qwl07::boolean::{
    correction::{evaluate, train, Family, Rule, Task},
    projection::{
        reconstruction_metrics, signature_similarity, Projection, ProjectionFamily, SBG_WIDTH,
    },
    residual::{random_directions, DeltaKind, ResidualAdapter},
    surrogate::{Surrogate, SurrogateSpec},
};
use sml_qwl07::codec::SplitMix64;

const DEV_SEED: u64 = 0xD0;
const QUAL_SEED: u64 = 0x0A1;

fn parse_list(v: &str) -> Result<Vec<u64>, String> {
    v.split(',')
        .map(|s| s.trim().parse::<u64>().map_err(|e| e.to_string()))
        .collect()
}

fn projection_section(world: u64) -> Result<(), Box<dyn std::error::Error>> {
    // Harder than the default: within-class spread comparable to class
    // separation, so discrimination is not saturated by construction.
    let s = Surrogate::new(
        SurrogateSpec {
            class_jitter: 1.0,
            noise: 1.5,
            ..SurrogateSpec::qwen4_width()
        },
        world,
    );
    let (dev, dev_y) = s.batch(512, world ^ DEV_SEED);
    let (qual, qual_y) = s.batch(512, world ^ QUAL_SEED);
    let classes = s.spec().classes;
    let mut rng = SplitMix64::new(world ^ 0x9);
    let queries: Vec<Vec<f32>> = qual
        .iter()
        .map(|x| {
            let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
            x.iter()
                .map(|v| v + 3.0 * rms * rng.normal() as f32)
                .collect()
        })
        .collect();
    // Float controls.
    let cos = |a: &[f32], b: &[f32]| {
        let d: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        d / (a.iter().map(|v| v * v).sum::<f32>().sqrt()
            * b.iter().map(|v| v * v).sum::<f32>().sqrt())
        .max(1e-12)
    };
    let nn_float = queries
        .iter()
        .enumerate()
        .filter(|(i, q)| {
            let best = (0..qual.len())
                .max_by(|&a, &b| cos(q, &qual[a]).total_cmp(&cos(q, &qual[b])))
                .unwrap_or(0);
            best == *i
        })
        .count();
    let mut centroids = vec![vec![0.0_f32; SBG_WIDTH]; classes];
    for (x, &c) in dev.iter().zip(&dev_y) {
        for (a, b) in centroids[c].iter_mut().zip(x) {
            *a += b;
        }
    }
    let nc_float = qual
        .iter()
        .zip(&qual_y)
        .filter(|(x, &c)| {
            (0..classes).max_by(|&a, &b| cos(x, &centroids[a]).total_cmp(&cos(x, &centroids[b])))
                == Some(c)
        })
        .count();
    println!(
        "projection\t{world}\tfloat-control\t{}\t0.000000\t1.000000\t{nn_float}\t{nc_float}\t512\t0",
        SBG_WIDTH * 32
    );
    for family in [
        ProjectionFamily::Sign,
        ProjectionFamily::AdaptiveThreshold,
        ProjectionFamily::LearnedPcaSign { components: 256 },
        ProjectionFamily::Gf2Mixed { row_weight: 3 },
        ProjectionFamily::SbgHadamard,
        ProjectionFamily::Ternary,
        ProjectionFamily::SignPlusOutliers { kept: 16 },
    ] {
        let mut p = Projection::new(family, SBG_WIDTH, world)?;
        if family.needs_fit() {
            p.fit(&dev, world)?;
        }
        let t = Instant::now();
        let enc: Vec<_> = qual.iter().map(|x| p.encode(x)).collect::<Result<_, _>>()?;
        let ns = t.elapsed().as_nanos() / qual.len() as u128;
        let (mut err, mut cs) = (0.0, 0.0);
        for (x, e) in qual.iter().zip(&enc) {
            let (a, b) = reconstruction_metrics(x, &e.reconstruction);
            err += a;
            cs += b;
        }
        let qenc: Vec<_> = queries
            .iter()
            .map(|x| p.encode(x))
            .collect::<Result<_, _>>()?;
        let nn = qenc
            .iter()
            .enumerate()
            .filter(|(i, q)| {
                (0..enc.len()).max_by(|&a, &b| {
                    signature_similarity(&q.signature, &enc[a].signature)
                        .total_cmp(&signature_similarity(&q.signature, &enc[b].signature))
                }) == Some(*i)
            })
            .count();
        let dev_enc: Vec<_> = dev.iter().map(|x| p.encode(x)).collect::<Result<_, _>>()?;
        let width = enc[0].signature.len();
        let mut cents = vec![vec![0.0_f64; width]; classes];
        for (e, &c) in dev_enc.iter().zip(&dev_y) {
            for (a, &b) in cents[c].iter_mut().zip(&e.signature) {
                *a += f64::from(b);
            }
        }
        let nc = enc
            .iter()
            .zip(&qual_y)
            .filter(|(e, &c)| {
                let score = |k: usize| -> f64 {
                    let dotp: f64 = cents[k]
                        .iter()
                        .zip(&e.signature)
                        .map(|(a, &b)| a * f64::from(b))
                        .sum();
                    dotp / cents[k]
                        .iter()
                        .map(|v| v * v)
                        .sum::<f64>()
                        .sqrt()
                        .max(1e-12)
                };
                (0..classes).max_by(|&a, &b| score(a).total_cmp(&score(b))) == Some(c)
            })
            .count();
        println!(
            "projection\t{world}\t{}\t{}\t{:.6}\t{:.6}\t{nn}\t{nc}\t512\t{ns}",
            family.label(),
            enc[0].payload_bits,
            err / qual.len() as f64,
            cs / qual.len() as f64
        );
    }
    Ok(())
}

fn residual_section(world: u64, dim: usize) -> Result<(), Box<dyn std::error::Error>> {
    let (task, s) = Task::new(dim, Rule::None, world);
    let data = task.samples(&s, 512, world ^ QUAL_SEED);
    let mut rng = SplitMix64::new(world);
    let inputs: Vec<usize> = (0..16).map(|_| rng.below(dim as u64) as usize).collect();
    let dirs = random_directions(dim, 16, world ^ 7);
    let polys: Vec<AnfPolynomial> = (0..16)
        .map(|j| {
            let a = j as u16;
            let b = ((j + 5) % 16) as u16;
            let (lo, hi) = (a.min(b), a.max(b));
            AnfPolynomial::new(
                16,
                j % 2 == 0,
                vec![
                    AnfMonomial::new(vec![lo]).expect("m"),
                    AnfMonomial::new(vec![lo, hi]).expect("m"),
                ],
            )
            .expect("poly")
        })
        .collect();
    let rows: Vec<Gf2Vector> = (0..16)
        .map(|j| {
            Gf2Vector::from_bits(
                &(0..16)
                    .map(|i| i == j || (i * 7 + j) % 5 == 0)
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let kinds = || -> Vec<DeltaKind> {
        vec![
            DeltaKind::Anf {
                inputs: inputs.clone(),
                polynomials: polys.clone(),
                directions: dirs.clone(),
                structure_bits: 16 * 3 * 16,
            },
            DeltaKind::Gf2 {
                inputs: inputs.clone(),
                map: Gf2LinearMap::new(16, rows.clone()).expect("map"),
                directions: dirs.clone(),
            },
            DeltaKind::RandomControl {
                seed: world,
                directions: dirs.clone(),
            },
            DeltaKind::LinearLowRank {
                down: random_directions(dim, 16, world ^ 11),
                up: dirs.clone(),
            },
        ]
    };
    for alpha in [0.0_f32, 0.05, 0.1, 0.25, 1.0] {
        for kind in kinds() {
            let label = kind.label();
            let bits = kind.parameter_bits();
            let mut adapter = ResidualAdapter::new(dim, alpha, 0.25, kind)?;
            let (mut identical, mut kept, mut clipped, mut ratio, mut dl) = (0, 0, 0, 0.0, 0.0);
            let t = Instant::now();
            for x in &data.xs {
                let out = adapter.apply(x)?;
                if out
                    .output
                    .iter()
                    .zip(x)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
                {
                    identical += 1;
                }
                let (l0, l1) = (task.logits(x), task.logits(&out.output));
                let am = |v: &[f32]| {
                    (0..v.len())
                        .max_by(|&a, &b| v[a].total_cmp(&v[b]))
                        .unwrap_or(0)
                };
                kept += usize::from(am(&l0) == am(&l1));
                clipped += usize::from(out.clipped);
                ratio += out.applied_ratio;
                dl += l0
                    .iter()
                    .zip(&l1)
                    .map(|(a, b)| f64::from((a - b).abs()))
                    .sum::<f64>()
                    / l0.len() as f64;
            }
            let ns = t.elapsed().as_nanos() / data.xs.len() as u128;
            let n = data.xs.len() as f64;
            println!(
                "residual\t{world}\t{dim}\t{label}\t{alpha}\t{bits}\t{identical}\t{kept}\t{clipped}\t{:.6}\t{:.6}\t{}\t{ns}",
                ratio / n,
                dl / n,
                data.xs.len()
            );
        }
    }
    Ok(())
}

fn correction_section(world: u64, dim: usize) {
    for rule in Rule::ALL {
        let (task, s) = Task::new(dim, rule, world);
        let dev = task.samples(&s, 4096, world ^ DEV_SEED);
        let qual = task.samples(&s, 4096, world ^ QUAL_SEED);
        let base = evaluate(&task, None, &qual);
        println!(
            "correction\t{world}\t{dim}\t{}\tbase-qwen-proxy\t0\t{}\t{}\t{}\t{}\t{:.6}\t{:.6}\t{:.6}\t{}\t{:.0}\t{}",
            rule.label(),
            base.base_correct,
            base.corrected_correct,
            base.conserved,
            base.new_errors,
            base.base_loss,
            base.corrected_loss,
            base.mean_abs_logit_change,
            base.non_finite,
            base.ns_per_inference,
            base.samples
        );
        for family in Family::ALL {
            let t = Instant::now();
            let gate = train(family, &task, &dev, world);
            let train_ms = t.elapsed().as_millis();
            let e = evaluate(&task, Some(&gate), &qual);
            println!(
                "correction\t{world}\t{dim}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.6}\t{:.6}\t{:.6}\t{}\t{:.0}\t{}\ttrain_ms={train_ms}",
                rule.label(),
                family.label(),
                gate.parameter_bits,
                e.base_correct,
                e.corrected_correct,
                e.conserved,
                e.new_errors,
                e.base_loss,
                e.corrected_loss,
                e.mean_abs_logit_change,
                e.non_finite,
                e.ns_per_inference,
                e.samples
            );
        }
    }
}

fn main() -> ExitCode {
    let mut section = "all".to_string();
    let mut worlds = vec![1, 2, 3];
    let mut dim = 256_usize;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let v = args.next().unwrap_or_default();
        let ok = match a.as_str() {
            "--section" => {
                section = v;
                true
            }
            "--worlds" => parse_list(&v).map(|l| worlds = l).is_ok(),
            "--dim" => v.parse().map(|d| dim = d).is_ok(),
            _ => false,
        };
        if !ok {
            eprintln!("usage: sml-qwl07b-bench [--section projection|residual|correction|all] [--worlds 1,2] [--dim 256]");
            return ExitCode::from(2);
        }
    }
    println!("# QWL-07B software bench; SIMULATION on surrogate states; no Qwen4 in the loop");
    println!("# dev sample seed = world^{DEV_SEED:#x}, qual sample seed = world^{QUAL_SEED:#x}; fitting/training on dev only");
    if section == "all" || section == "projection" {
        println!("## projection (B2, d={SBG_WIDTH})\nsection\tworld\tencoding\tpayload_bits\trel_l2_error\tcosine\tnn_recall_at1\tcentroid_correct\tsamples\tencode_ns");
        for &w in &worlds {
            if let Err(e) = projection_section(w) {
                eprintln!("projection failed: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    if section == "all" || section == "residual" {
        println!("## residual (B3)\nsection\tworld\tdim\tdelta\talpha\tparameter_bits\tbit_identical\tdecision_kept\tclipped\tapplied_ratio\tmean_abs_logit_change\tsamples\tns_per_apply");
        for &w in &worlds {
            if let Err(e) = residual_section(w, dim) {
                eprintln!("residual failed: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    if section == "all" || section == "correction" {
        println!("## correction (B5/B6)\nsection\tworld\tdim\trule\tfamily\tparameter_bits\tbase_correct\tcorrected_correct\tconserved\tnew_errors\tbase_loss\tcorrected_loss\tmean_abs_logit_change\tnon_finite\tns_per_inference\tsamples");
        for &w in &worlds {
            correction_section(w, dim);
        }
    }
    ExitCode::SUCCESS
}
