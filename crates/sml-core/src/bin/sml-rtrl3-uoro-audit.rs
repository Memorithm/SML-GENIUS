//! Issue #603, hypotheses 1 and 3 (synthetic, frozen parameters, no corpus):
//! UORO eligibility versus exact dense RTRL sensitivity for H x K, with the
//! MOR pilot coupling (M = 2 for H > 1), under the symmetric MOR
//! initialization and under the asymmetric standalone one. Prints TSV.
//! This measures the estimator only; it is not a language-model result.
use sml_core::rtrl3_elastic::{ElasticRtrl3, Rtrl3Config};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let text: Vec<u8> = (0u32..65)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let inputs: Vec<(u8, u8)> = text.windows(2).map(|w| (w[0], w[1])).collect();
    let seeds: Vec<u64> = (1..=256).collect();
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
