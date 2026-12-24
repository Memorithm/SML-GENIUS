//! The flat learner of this crate reproduces the historical SML-Tutor ANF
//! witness (`sml_core::tutor::anf_lesson::learn`) on the witness's own class.

use sml_compose::data::{sample_disjoint, Dataset, Dist};
use sml_compose::learn::flat::DenseAnf;
use sml_compose::learn::{FitContext, StructureLearner};
use sml_core::tutor::anf_lesson::{evaluate, learn, monomials, random_task, LearnOutcome};

#[test]
fn dense_anf_matches_the_tutor_witness() {
    for (inputs, degree, seed) in [(8u8, 2u8, 1u64), (10, 3, 2), (12, 2, 3)] {
        let task = random_task(inputs, degree, seed);
        let monos = monomials(inputs, degree);
        let oracle = |x: u64| evaluate(&monos, &task.target, x as u32);
        let rows = monos.len() * 2 + 16;
        let xs = sample_disjoint(inputs, &[(rows, Dist::Uniform)], seed).remove(0);
        let examples: Vec<(u32, bool)> = xs.iter().map(|&x| (x as u32, oracle(x))).collect();
        let LearnOutcome::Learned { coeffs } = learn(inputs, degree, &examples) else {
            panic!("witness did not learn")
        };
        let data = Dataset::labelled(inputs, xs, oracle);
        let ours = DenseAnf {
            degree: u32::from(degree),
        }
        .fit(&data, &FitContext::exact(inputs))
        .expect("flat learner did not learn");
        for x in 0..(1u32 << inputs) {
            assert_eq!(ours.eval(u64::from(x)), evaluate(&monos, &coeffs, x));
        }
        // Both abstain below one row per unknown.
        let few = &examples[..monos.len() - 1];
        assert!(matches!(
            learn(inputs, degree, few),
            LearnOutcome::Underdetermined { .. }
        ));
        let few_data = data.subset(&(0..monos.len() - 1).collect::<Vec<_>>());
        assert!(DenseAnf {
            degree: u32::from(degree)
        }
        .fit(&few_data, &FitContext::exact(inputs))
        .is_none());
    }
}
