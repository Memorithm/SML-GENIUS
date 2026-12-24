//! A circuit learned by the compositional learner runs unchanged on the
//! native SML two-input decision executor (`sml-decision`), bit-exactly.

use sml_compose::data::{sample_disjoint, Dataset, Dist};
use sml_compose::learn::compose::Compose;
use sml_compose::learn::{FitContext, StructureLearner};
use sml_compose::tasks;
use sml_decision::{
    DecisionHead, DecisionOutcome, DecisionProgram, DecisionValue, GateSpec, HeadKind, InputRecord,
    ProgramLimits, SignalRef, TruthTable2,
};

fn signal(s: u32, n: u32) -> SignalRef {
    if s < n {
        SignalRef::Input(s as u16)
    } else {
        SignalRef::Gate((s - n) as u16)
    }
}

#[test]
fn learned_circuit_compiles_to_the_native_decision_program() {
    let n = 20u8;
    let task = tasks::sum_of_two_products(n, 9);
    let sets = sample_disjoint(n, &[(1024, Dist::Uniform), (2048, Dist::Uniform)], 4);
    let train = Dataset::labelled(n, sets[0].clone(), |x| task.label(x));
    let model = Compose::default()
        .fit(&train, &FitContext::exact(n))
        .expect("learned");
    let (gates, out) = model.net.two_input_gates(model.root);
    let nn = u32::from(n);
    let mut specs: Vec<GateSpec> = gates
        .iter()
        .map(|&(l, r, code)| GateSpec {
            left: signal(l, nn),
            right: signal(r, nn),
            table: TruthTable2::new(code).unwrap(),
        })
        .collect();
    specs.push(GateSpec {
        left: SignalRef::Input(0),
        right: SignalRef::Input(0),
        table: TruthTable2::TRUE,
    });
    let always = SignalRef::Gate((specs.len() - 1) as u16);
    let program = DecisionProgram::compile(
        7,
        1,
        n as usize,
        specs,
        vec![DecisionHead {
            question_id: 1,
            applicable: always,
            kind: HeadKind::Binary(signal(out, nn)),
        }],
        ProgramLimits::default(),
    )
    .unwrap();
    let records: Vec<InputRecord> = sets[1]
        .iter()
        .enumerate()
        .map(|(i, &x)| InputRecord {
            record_id: i as u64,
            schema_id: 7,
            values: x,
            known: (1u64 << n) - 1,
        })
        .collect();
    let result = program
        .evaluate(&records, sml_decision::BatchBudget::default())
        .unwrap();
    assert_eq!(result.abstentions, 0);
    for (rec, &x) in result.decisions.iter().zip(&sets[1]) {
        let DecisionOutcome::Proposed(DecisionValue::Binary(v)) = rec.outcome else {
            panic!("unexpected outcome {:?}", rec.outcome)
        };
        assert_eq!(v, model.eval(x));
        assert_eq!(v, task.label(x), "independent oracle disagrees");
    }
    assert_eq!(program.logical_table_bits(), 4 * (gates.len() as u64 + 1));
}
