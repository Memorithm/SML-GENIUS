//! Exact synthetic decimal ingress/IR/native/widened result controls. The
//! independent fixtures were computed with Python integer arithmetic.
use sml_tutor::episodic::operations::{
    extended::ir::{IrError, Literal, Node, NumericIrGraph, Operator, Profile, Role, Source, Span},
    NumericAnfExecutor, WideNumericAnfExecutor,
};
fn span(start: usize, end: usize) -> Span {
    Span {
        source: Source::Passage,
        start,
        end,
    }
}
fn lit(number: Span, unit: Option<Span>) -> Node {
    Node::Quantity(Literal {
        number,
        unit,
        object: None,
        owner: None,
        role: Role::Measure,
    })
}
fn graph(p: &str, a: &str, b: &str, op: Operator) -> NumericIrGraph {
    let x = p.find(a).unwrap();
    let y = p[x + a.len()..].find(b).unwrap() + x + a.len();
    NumericIrGraph {
        profile: Profile::TypedWideUnsigned,
        french: false,
        nodes: vec![
            lit(span(x, x + a.len()), None),
            lit(span(y, y + b.len()), None),
            Node::Binary {
                op,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    }
}
#[test]
fn exact_155_digit_ingress_native_widening_and_digest() {
    let mut native = WideNumericAnfExecutor::new().unwrap();
    let mut old = NumericAnfExecutor::new().unwrap();
    let mut total = 0;
    let mut reverse = 0;
    let mut wide_carries = 0;
    for row in include_str!("data/numeric-ir-wide-python.tsv").lines() {
        let fields = row.split('\t').collect::<Vec<_>>();
        assert_eq!(fields.len(), 5);
        let p = format!("First amount: {}. Second amount: {}.", fields[0], fields[1]);
        for (i, op) in [Operator::Add, Operator::Sub, Operator::AbsGap]
            .into_iter()
            .enumerate()
        {
            let g = graph(&p, fields[0], fields[1], op);
            let out = native
                .execute(&g, "Compute the requested value.", &p)
                .unwrap();
            assert_eq!(out.value, fields[2 + i]);
            assert!(out
                .receipts
                .iter()
                .all(|r| r.truth2_nodes > 0 && r.wide_nodes == 512));
            let replay = native
                .execute(&g, "Compute the requested value.", &p)
                .unwrap();
            assert_eq!(out.graph_digest, replay.graph_digest);
            assert_eq!(out.result_digest, replay.result_digest);
            assert!(old
                .execute_ir(g.clone(), "Compute the requested value.", &p)
                .is_err());
            if op == Operator::Add && out.receipts[0].output & 1 != 0 {
                wide_carries += 1;
            }
            if out.receipts.len() == 2 {
                reverse += 1;
            }
            total += 1;
        }
    }
    assert_eq!(total, 120);
    assert!(wide_carries > 0 && reverse > 0);
    eprintln!("WIDE_IR_EXACT rows={total} widened_carries={wide_carries} reverse_native={reverse}");
}
#[test]
fn reject_partial_literal_dimension_conversion_and_out_of_range() {
    let mut native = WideNumericAnfExecutor::new().unwrap();
    let p = "12 kg and 3 kg";
    let g = NumericIrGraph {
        profile: Profile::TypedWideUnsigned,
        french: false,
        nodes: vec![
            lit(span(1, 2), Some(span(3, 5))),
            lit(span(10, 11), Some(span(12, 14))),
            Node::Binary {
                op: Operator::Add,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    assert!(matches!(
        g.native_wide_plan("total?", p),
        Err(IrError::UnsupportedNative | IrError::Source)
    ));
    // Same suffix with base-unit factor one must specifically fail token binding.
    let p = "12 g and 3 g";
    let g = NumericIrGraph {
        profile: Profile::TypedWideUnsigned,
        french: false,
        nodes: vec![
            lit(span(1, 2), Some(span(3, 4))),
            lit(span(9, 10), Some(span(11, 12))),
            Node::Binary {
                op: Operator::Add,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    assert!(matches!(
        g.native_wide_plan("total?", p),
        Err(IrError::Source)
    ));
    let mut old = g.clone();
    old.profile = Profile::TypedReference;
    assert_eq!(old.evaluate("total?", p), Err(IrError::Source));
    let p = "12 g and 3 m";
    let g = NumericIrGraph {
        profile: Profile::TypedWideUnsigned,
        french: false,
        nodes: vec![
            lit(span(0, 2), Some(span(3, 4))),
            lit(span(9, 10), Some(span(11, 12))),
            Node::Binary {
                op: Operator::Add,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    assert!(matches!(
        g.native_wide_plan("total?", p),
        Err(IrError::Dimension)
    ));
    // 2^512 is a valid widened output, but not a valid input operand.
    let limit = include_str!("data/numeric-ir-wide-python.tsv")
        .lines()
        .next()
        .unwrap()
        .split('\t')
        .nth(2)
        .unwrap();
    let p = format!("A: {limit}. B: 1.");
    let g = graph(&p, limit, "1", Operator::Add);
    assert!(native.execute(&g, "total?", &p).is_err());
}
