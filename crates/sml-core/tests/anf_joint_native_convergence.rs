//! The joint learner exports directly into the shared packed execution program.
use sml_core::anf_local_incremental::{LaneBlock, LaneData};
use sml_core::anf_native_program::{NativeAnfOp, NativeAnfProgram, NativeProgramLimits};
use sml_core::anf_wide_joint_learn::{fit_joint_wide_anf, JointLimits};
use sml_core::anf_wide_sparse::{WideAnfLimits, WideAnfPruningPolicy};
use sml_core::train::TruthTable2;

#[test]
fn learned_wide_gate_feeds_factored_packed_program_without_reconstruction() {
    let k = 1024usize;
    let mut train_inputs = vec![0u64; k];
    train_inputs[0] = 0xaaaaaaaaaaaaaaaa;
    train_inputs[511] = 0xcccccccccccccccc;
    train_inputs[1023] = 0xf0f0f0f0f0f0f0f0;
    let target = train_inputs[0] ^ (train_inputs[511] & train_inputs[1023]);
    let train = LaneData {
        input_bits: k,
        target_bits: 1,
        blocks: vec![LaneBlock {
            steps: 1,
            inputs: train_inputs,
            targets: vec![target],
            valid: u64::MAX,
        }],
    };
    let fit = fit_joint_wide_anf(
        &train,
        &(0..k).collect::<Vec<_>>(),
        &[vec![], vec![0], vec![511], vec![1023], vec![511, 1023]],
        JointLimits {
            max_rows: 64,
            max_feature_refs: 16,
            max_workspace_bytes: 1 << 20,
            max_feature_ands: 1 << 20,
            max_row_scans: 1 << 20,
            max_word_xors: 1 << 20,
            max_backsolve_words: 1 << 20,
            max_export_steps: 1 << 20,
            gate: WideAnfLimits::new(1024, 16, 64, 1024, 64),
        },
    )
    .unwrap();
    assert_eq!((fit.receipt.rank, fit.receipt.active_terms), (5, 2));
    let p = NativeAnfProgram::new(
        k,
        vec![
            NativeAnfOp::Wide(fit.gate),
            NativeAnfOp::Truth2 {
                left: k,
                right: 7,
                table: TruthTable2::AND,
            },
        ],
        k + 1,
        NativeProgramLimits {
            max_inputs: k,
            max_operations: 2,
            max_program_payload_bytes: 1 << 20,
            max_scratch_words: 1 << 20,
        },
    )
    .unwrap();
    let off = p.prepare(WideAnfPruningPolicy::Unconditional, 0).unwrap();
    let on = p.prepare(WideAnfPruningPolicy::Adaptive, 1 << 20).unwrap();
    let mut scratch = vec![0; p.scratch_words()];
    let mut x = 1u64;
    for _ in 0..16 {
        let source = (0..k)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x
            })
            .collect::<Vec<_>>();
        let expected = (source[0] ^ (source[511] & source[1023])) & source[7];
        assert_eq!(
            off.evaluate_lanes(&source, &mut scratch).unwrap().output,
            expected
        );
        assert_eq!(
            on.evaluate_lanes(&source, &mut scratch).unwrap().output,
            expected
        );
    }
}
