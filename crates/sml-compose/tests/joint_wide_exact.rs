//! Independent comparison of CSL-1's finite row solver and the native
//! bounded streaming declared-basis learner. Rank-deficient outcomes differ
//! deliberately: this test must never silently admit an unidentifiable gate.
use sml_compose::bits::Col;
use sml_compose::gf2;
use sml_core::anf_local_incremental::{LaneBlock, LaneData};
use sml_core::anf_wide_joint_learn::{fit_joint_wide_anf, JointError, JointLimits};
use sml_core::anf_wide_sparse::{WideAnfGate, WideAnfLimits};

fn limits() -> JointLimits {
    JointLimits {
        max_rows: 1024,
        max_feature_refs: 4096,
        max_workspace_bytes: 1 << 20,
        max_feature_ands: 1 << 20,
        max_row_scans: 1 << 22,
        max_word_xors: 1 << 24,
        max_backsolve_words: 1 << 20,
        max_export_steps: 1 << 20,
        gate: WideAnfLimits::new(64, 4096, 4096, 4096, 4096),
    }
}
fn lane_data(xs: &[u64], labels: &[bool], k: usize) -> LaneData {
    let blocks = xs
        .chunks(64)
        .zip(labels.chunks(64))
        .map(|(x, y)| {
            let inputs = (0..k)
                .map(|p| {
                    x.iter()
                        .enumerate()
                        .fold(0, |acc, (lane, v)| acc | (((v >> p) & 1) << lane))
                })
                .collect();
            let target = y
                .iter()
                .enumerate()
                .fold(0, |acc, (lane, v)| acc | ((u64::from(*v)) << lane));
            LaneBlock {
                steps: 1,
                inputs,
                targets: vec![target],
                valid: if x.len() == 64 {
                    u64::MAX
                } else {
                    (1u64 << x.len()) - 1
                },
            }
        })
        .collect();
    LaneData {
        input_bits: k,
        target_bits: 1,
        blocks,
    }
}
#[test]
fn full_rank_solutions_match_csl1_and_rank_deficient_is_not_admitted() {
    let k = 6;
    let wiring = (0..k).rev().collect::<Vec<_>>();
    let features = (0..1 << k)
        .filter(|m: &usize| m.count_ones() <= 2)
        .map(|m| (0..k).filter(|i| m & (1 << i) != 0).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let xs = (0..1 << k).collect::<Vec<u64>>();
    let feature = |term: &[usize], x: u64| term.iter().all(|&i| x >> wiring[i] & 1 != 0);
    for mask in [0u64, 1, 3, 7, 0x54321, 0x3fffff] {
        let ys = xs
            .iter()
            .map(|&x| {
                features.iter().enumerate().fold(false, |acc, (j, term)| {
                    acc ^ ((mask >> j & 1 != 0) && feature(term, x))
                })
            })
            .collect::<Vec<_>>();
        let cols = features
            .iter()
            .map(|term| Col::from_fn(xs.len(), |r| feature(term, xs[r])))
            .collect::<Vec<_>>();
        let refs = cols.iter().collect::<Vec<_>>();
        let y = Col::from_fn(xs.len(), |r| ys[r]);
        let reference = gf2::solve(&refs, &y, &Col::ones(xs.len()));
        assert!(reference.consistent);
        assert_eq!(reference.rank, features.len());
        let active = features
            .iter()
            .zip(reference.coeffs)
            .filter(|(_, c)| *c)
            .map(|(f, _)| f.clone())
            .collect();
        let gate = WideAnfGate::from_monomials(wiring.clone(), active, k, limits().gate).unwrap();
        let learned =
            fit_joint_wide_anf(&lane_data(&xs, &ys, k), &wiring, &features, limits()).unwrap();
        assert_eq!(learned.gate, gate);
        let subset = (0..8).collect::<Vec<_>>();
        let partial = gf2::solve_rows(&refs, &y, &subset);
        assert!(partial.consistent);
        assert!(partial.rank < features.len());
        assert!(
            matches!(fit_joint_wide_anf(&lane_data(&xs[..8],&ys[..8],k),&wiring,&features,limits()),Err(JointError::Underdetermined{rank,..}) if rank==partial.rank)
        );
    }
}
