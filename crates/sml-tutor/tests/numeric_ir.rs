//! Parallel IR parity against the existing native path. These are existing
//! public targeted fixtures, not a held-out general math qualification.
use sml_tutor::episodic::operations::{fit, fit_linked, NumericAnfExecutor};
const LESSON:&str="How many cats?\tI own 8 cats.\t8\nHow many altogether?\tI own 9 cats. She owns 4 dogs.\t13\nHow many more?\tI own 9 cats. She owns 4 dogs.\t5\n";
const EXTENDED: &str = include_str!("data/numeric-extended.tsv");
const SKILLS: &str = include_str!("data/numeric-skills.tsv");

#[test]
fn legacy_ir_shadow_matches_frozen_native_path_on_all_existing_tsv_rows() {
    let mut cases = Vec::new();
    for line in EXTENDED.lines() {
        let v: Vec<_> = line.split('\t').collect();
        assert_eq!(v.len(), 3);
        cases.push((v[1], v[0]));
    }
    for line in SKILLS.lines() {
        let v: Vec<_> = line.split('\t').collect();
        assert_eq!(v.len(), 3);
        cases.push((v[0], v[1]));
    }
    assert_eq!(cases.len(), 124);
    for s in [
        fit(LESSON).unwrap().0,
        fit_linked(LESSON).unwrap().0,
        fit(LESSON).unwrap().0.with_checked_numbers(),
        fit_linked(LESSON).unwrap().0.with_checked_numbers(),
    ] {
        let before = s.encode();
        let mut old = NumericAnfExecutor::new().unwrap();
        let mut new = NumericAnfExecutor::new().unwrap();
        let mut counts = [0usize; 3];
        for &(q, p) in &cases {
            let a = s.predict_anf(q, p, &mut old);
            let b = s.predict_anf_ir(q, p, &mut new);
            match (a, b) {
                (Ok((answer, native)), Ok(ir)) => {
                    assert_eq!(answer, ir.answer, "{q}");
                    assert_eq!(native, ir.native, "{q}");
                    if let Some(audit) = ir.audit {
                        assert!(ir.answer.is_some());
                        counts[usize::from(ir.native.is_some()) + 1] += 1;
                        assert_eq!(
                            audit.backend,
                            if ir.native.is_some() {
                                "native_anf_cpu"
                            } else {
                                "identity_read"
                            }
                        );
                        let repeated = s.predict_anf_ir(q, p, &mut new).unwrap();
                        let repeated = repeated.audit.unwrap();
                        assert_eq!(audit.graph_digest, repeated.graph_digest);
                        assert_eq!(audit.result_digest, repeated.result_digest);
                    } else {
                        assert!(ir.answer.is_none());
                        counts[0] += 1;
                    }
                }
                (Err(a), Err(b)) => {
                    assert_eq!(
                        sml_tutor::episodic::operations::NumericIrExecutionError::Native(a),
                        b,
                        "{q}"
                    );
                    counts[0] += 1;
                }
                _ => panic!("IR route parity failed: {q}"),
            }
        }
        assert_eq!(counts.iter().sum::<usize>(), cases.len());
        assert_eq!(before, s.encode());
        eprintln!(
            "NUMERIC_IR_SHADOW_PARITY rows={} abstain_or_refusal={} identity={} native={}",
            cases.len(),
            counts[0],
            counts[1],
            counts[2]
        );
    }
}

#[test]
fn typed_normalized_operands_execute_native_and_rate_refuses_native() {
    use sml_tutor::episodic::operations::extended::ir::{
        Literal, Node, NumericIrGraph, Operator, Profile, Role, Source, Span,
    };
    let p = "2 kg and 50 g";
    let span = |start, end| Span {
        source: Source::Passage,
        start,
        end,
    };
    let fact = |number, unit| {
        Node::Quantity(Literal {
            number,
            unit: Some(unit),
            object: None,
            owner: None,
            role: Role::Measure,
        })
    };
    let graph = NumericIrGraph {
        profile: Profile::TypedReference,
        french: false,
        nodes: vec![
            fact(span(0, 1), span(2, 4)),
            fact(span(9, 11), span(12, 13)),
            Node::Binary {
                op: Operator::Add,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    let mut native = NumericAnfExecutor::new().unwrap();
    let (value, receipt, audit) = native.execute_ir(graph.clone(), "mass?", p).unwrap();
    assert_eq!(value, 2050);
    let r = receipt.unwrap();
    assert_eq!((r.wide_nodes, r.truth2_nodes), (20, 40));
    let (_, _, again) = native.execute_ir(graph.clone(), "mass?", p).unwrap();
    assert_eq!(audit.graph_digest, again.graph_digest);
    assert_eq!(audit.result_digest, again.result_digest);
    let mut unsupported = graph;
    unsupported.nodes[2] = Node::Binary {
        op: Operator::Div,
        left: 0,
        right: 1,
    };
    assert_eq!(unsupported.evaluate("ratio?", p).unwrap().value, "40");
    assert!(native.execute_ir(unsupported, "ratio?", p).is_err());
}

#[test]
fn cli_shadow_digest_and_legacy_outputs() {
    use sml_core::tutor::hash::Digest;
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!("sml-numeric-ir-cli-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let weights = root.join("weights");
    let journal = root.join("journal");
    let image = fit_linked(LESSON).unwrap().0.encode();
    let input=b"M\t1\tI own 12 cats. She owns 5 dogs.\nQ\t-\tHow many altogether?\nM\t2\tI own some cats.\nQ\t-\tHow many cats?\n";
    fs::write(&weights, &image).unwrap();
    fs::write(&journal, input).unwrap();
    let pin = Digest::of(&image).to_hex();
    let journal_pin = Digest::of(input).to_hex();
    let run = |cmd: &str, pin: &str| {
        Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
            .arg(cmd)
            .arg(&weights)
            .arg(pin)
            .arg(&journal)
            .arg(&journal_pin)
            .output()
            .unwrap()
    };
    let a = run("--numeric-read-anf", &pin);
    let b = run("--numeric-read-ir", &pin);
    let c = run("--numeric-read-ir", &pin);
    assert!(a.status.success() && b.status.success() && c.status.success());
    let rows = |s: &[u8]| {
        String::from_utf8(s.to_vec())
            .unwrap()
            .lines()
            .map(|r| r.split_once('\t').unwrap().1.to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(&a.stdout), rows(&b.stdout));
    assert_eq!(rows(&b.stdout), rows(&c.stdout));
    let markers = String::from_utf8(b.stderr.clone()).unwrap();
    assert!(markers.contains("SML_NUMERIC_IR session=1 graph_sha256="));
    assert!(markers.contains("backend=native_anf_cpu semantic_binding=false"));
    assert!(markers.contains("SML_NUMERIC_IR session=2 backend=abstain"));
    assert_eq!(b.stderr, c.stderr);
    let refused = run("--numeric-read-ir", &"0".repeat(64));
    assert!(!refused.status.success() && refused.stdout.is_empty());
    assert_eq!(fs::read(&weights).unwrap(), image);
    fs::remove_dir_all(&root).unwrap();
}
