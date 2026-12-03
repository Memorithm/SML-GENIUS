//! Issue #603, hypotheses 1 and 3 (synthetic, frozen parameters, no corpus):
//! UORO eligibility versus exact dense RTRL sensitivity for H x K, with the
//! MOR pilot coupling (M = 2 for H > 1), under the symmetric MOR
//! initialization and under the asymmetric standalone one. Prints TSV.
//! This measures the estimator only; it is not a language-model result.
//!
//! Usage: `sml-rtrl3-uoro-audit [SEEDS [STEPS]]` (defaults 256 and 64).
use sml_core::rtrl3_elastic::{ElasticRtrl3, Rtrl3Config};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let seeds: u64 = args.get(1).map_or(Ok(256), |v| v.parse())?;
    let steps: u32 = args.get(2).map_or(Ok(64), |v| v.parse())?;
    if !(1..=1 << 16).contains(&seeds) || !(1..=1 << 16).contains(&steps) || args.len() > 3 {
        return Err("usage: sml-rtrl3-uoro-audit [SEEDS 1..=65536 [STEPS 1..=65536]]".into());
    }
    let text: Vec<u8> = (0u32..steps + 1)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let inputs: Vec<(u8, u8)> = text.windows(2).map(|w| (w[0], w[1])).collect();
    let seeds: Vec<u64> = (1..=seeds).collect();
    println!(
        "init\thidden\tmixing_rank\teligibility_rank\tsteps\tseeds\tmean_cosine\trelative_bias\trelative_rmse\texact_rms\testimate_rms\tmean_state_spread"
    );
    for init in ["mor_symmetric", "standalone_asymmetric"] {
        for hidden in [1usize, 2, 4, 8, 16] {
            let mixing_rank = if hidden == 1 { 0 } else { 2 };
            for rank in [1usize, 2, 4, 8] {
                if hidden == 1 && rank > 1 {
                    continue;
                }
                let cfg = Rtrl3Config {
                    hidden,
                    eligibility_rank: rank,
                    mixing_rank,
                    learning_rate: 0.005,
                    recurrent_clip_norm: 1e30,
                    seed: 1,
                };
                let model = if init == "mor_symmetric" {
                    ElasticRtrl3::for_mor(cfg)?
                } else {
                    ElasticRtrl3::new(cfg)?
                };
                let a = model.audit_uoro_against_exact(&inputs, &seeds)?;
                println!(
                    "{init}\t{hidden}\t{mixing_rank}\t{rank}\t{}\t{}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}",
                    a.steps,
                    a.seeds,
                    a.mean_cosine,
                    a.relative_bias,
                    a.relative_rmse,
                    a.exact_rms,
                    a.estimate_rms,
                    a.mean_state_spread
                );
            }
        }
    }
    Ok(())
}
