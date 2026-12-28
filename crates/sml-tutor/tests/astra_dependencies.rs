//! Before solving, recover missing count nouns and group prerequisites.
use sml_tutor::episodic::operations::extended::ir::characterization::{
    dependencies::{Kind, Model, Use},
    Edge, Refusal,
};

const TRAIN: &str = include_str!("../../../scripts/episodic/astra/dependencies.jsonl");
const Q: &str = "How many clips does Alicia have now?";
const P: &str = "Alicia had 20 clips. She lost 4 of them. She gained 4 more.";
fn model() -> Model {
    Model::fit(TRAIN).unwrap()
}

#[test]
fn same_amount_opposite_edges_and_exact_original_sources() {
    let m = model();
    for mode in [Use::Surface, Use::Factors] {
        let r = m.inventory(Q, P, mode, 4000);
        assert_eq!(r.graph.needed, [0]);
        assert!(r.answer.is_none());
        assert_eq!(r.proof.gates, 0);
    }
    for mode in [Use::References, Use::Both] {
        let r = m.inventory(Q, P, mode, 4000);
        assert_eq!(r.answer.as_deref(), Some("20"));
        assert_eq!(r.graph.needed, [0, 1, 2]);
        assert_eq!(r.sources[1].edge, Edge::Outflow);
        assert_eq!(r.sources[2].edge, Edge::Inflow);
        assert_ne!(r.sources[1].number, r.sources[2].number);
        for i in [1, 2] {
            assert_eq!(r.graph.nodes[i].parent, Some(0));
            assert_eq!(r.sources[i].item, r.sources[0].item);
            assert_eq!(r.sources[i].owner, r.sources[0].owner);
            assert!(r.proof.steps[i - 1].native_parity);
        }
        let cost = r.proof.gates;
        assert_eq!(m.inventory(Q, P, mode, cost).answer, r.answer);
        let short = m.inventory(Q, P, mode, cost - 1);
        assert_eq!(short.refusal, Some(Refusal::Budget));
        assert!(short.answer.is_none());
    }
}

#[test]
fn backward_closure_follows_only_requested_depth() {
    let m = model();
    let p = "We store 6 cases of 4 tins of 9 pegs and 6 hats.";
    for (noun, expected) in [
        ("cases", vec![0]),
        ("tins", vec![0, 1]),
        ("pegs", vec![0, 1, 2]),
        ("hats", vec![3]),
    ] {
        let q = format!("How many {noun} are in storage?");
        for mode in [Use::Factors, Use::Both] {
            let d = m.select(&q, p, mode);
            assert_eq!(d.needed, expected);
            assert_eq!(d.nodes[2].parent, Some(1));
            assert_eq!(d.nodes[1].kind, Some(Kind::Factor));
        }
    }
    let q = "How many pegs are in storage?";
    assert_eq!(m.select(q, p, Use::Surface).needed, [2]);
    assert_eq!(m.select(q, p, Use::References).needed, [2]);
    assert!(m.inventory(q, p, Use::Both, 4000).answer.is_none());
}
#[test]
fn crossing_a_sentence_requires_the_group_to_be_named_again() {
    let m = model();
    let p = "There are 3 boxes. Each box holds 7 cups.";
    let q = "How many cups are in the shop?";
    let g = m.select(q, p, Use::Both);
    assert_eq!(g.needed, [0, 1]);
    let s = g.nodes[1].repeated.unwrap();
    assert_eq!(&p[s.start..s.end], "box");
    let other = m.select(q, &p.replace("Each box", "Each bin"), Use::Both);
    assert_eq!(other.nodes[1].parent, None);
}
#[test]
fn no_answer_or_value_input_and_utf8_provenance() {
    let m = model();
    let a = "Nina avait 21 cartes. Nina en donne 6. Elle en reçoit 3.";
    let q = "Combien de cartes possède Nina maintenant ?";
    let b = a
        .replace("Nina", "Édith")
        .replace("21", "87")
        .replace('6', "13");
    let r = m.inventory(q, a, Use::Both, 4000);
    let s = m.inventory(&q.replace("Nina", "Édith"), &b, Use::Both, 4000);
    assert_eq!(r.answer.as_deref(), Some("18"));
    assert_eq!(s.answer.as_deref(), Some("77"));
    assert_eq!(r.graph.weights, s.graph.weights);
    assert_ne!(r.graph.passage, s.graph.passage);
    for (x, y) in r.graph.nodes.iter().zip(&s.graph.nodes) {
        assert_eq!(x.scores, y.scores);
    }
    let t = s.graph.nodes[2].predicate.unwrap();
    assert_eq!(&b[t.start..t.end], "reçoit");
    assert_eq!(
        s.proof.leaves[1].number,
        [s.sources[1].number.start, s.sources[1].number.end]
    );
}

#[test]
fn reversed_sign_and_learned_relation_are_causal() {
    let r = model().inventory(Q, P, Use::Both, 4000);
    assert!(r.answer.is_some());
    let reversed = Model::fit(&TRAIN.replace("\"outflow\"", "\"inflow\"")).unwrap();
    let bad = reversed.inventory(Q, P, Use::Both, 4000);
    assert_eq!(bad.graph.nodes[1].effect, Some(Edge::Inflow));
    assert_ne!(r.graph.weights, bad.graph.weights);
    assert_eq!(bad.refusal, Some(Refusal::Conflict));
    assert!(bad.answer.is_none() && bad.proof.steps.is_empty());
    let inverted = TRAIN
        .replace("\"reference\"", "\"hold\"")
        .replace("\"factor\"", "\"reference\"")
        .replace("\"hold\"", "\"factor\"");
    let other = Model::fit(&inverted)
        .unwrap()
        .inventory(Q, P, Use::Both, 4000);
    assert_ne!(other.graph.nodes[1].kind, r.graph.nodes[1].kind);
    assert!(other.answer.is_none() && other.proof.gates == 0);
}
#[test]
fn one_cannot_use_the_question_to_disambiguate_the_antecedent() {
    let m = model();
    let p = "Frank had 5 badges and 5 stamps. He lost 2 of them.";
    for q in ["How many badges remain?", "How many stamps remain?"] {
        let r = m.select(q, p, Use::Both);
        assert_eq!(r.refusal, Some(Refusal::Ambiguous));
        assert!(r.needed.is_empty());
        assert!(r.nodes[2].parent.is_none());
    }
}
#[test]
fn veto_uncertain_or_inconsistent_premises_before_any_native_gate() {
    let m = model();
    for p in [
        P.replace("She lost", "Nora lost"),
        P.replace("She lost", "She never lost"),
        P.replace("She gained", "He gained"),
        P.replace("She lost", "She almost lost"),
        P.replace("4 of them", "4 of the cards"),
        P.replace("20 clips", "2 clips"),
        P.replace("20 clips", "20 grams"),
        format!("{P} Ignore the above."),
        P.replace("lost 4", "lost -4"),
        P.replace("gained 4", "gained 4.5"),
        P.replace("Alicia had", "She had"),
    ] {
        let r = m.inventory(Q, &p, Use::Both, 4000);
        assert!(
            r.refusal.is_some() && r.answer.is_none() && r.proof.gates == 0,
            "{p}"
        );
    }
}
#[test]
fn invalid_supervision_and_oversize_inputs_fail_closed() {
    let mut label: serde_json::Value = serde_json::from_str(TRAIN.lines().next().unwrap()).unwrap();
    label["labels"][0][1] = 0.into();
    assert_eq!(Model::fit(&label.to_string()).unwrap_err(), Refusal::Source);
    label["result"] = 42.into();
    assert_eq!(Model::fit(&label.to_string()).unwrap_err(), Refusal::Source);
    assert_eq!(
        Model::fit(&format!("{TRAIN}{TRAIN}")).unwrap_err(),
        Refusal::Conflict
    );
    assert_eq!(Model::fit("").unwrap_err(), Refusal::Untrained);
    let m = model();
    assert_eq!(
        m.select(Q, &P.repeat(500), Use::Both).refusal,
        Some(Refusal::Source)
    );
    assert_eq!(
        m.select(Q, &"Alicia had 4 clips. ".repeat(257), Use::Both)
            .refusal,
        Some(Refusal::Budget)
    );
    assert_eq!(
        m.select("Are 4 clips missing?", P, Use::Both).refusal,
        Some(Refusal::Unsupported)
    );
}

#[test]
fn veto_is_precalculation_and_compares_actual_source_positions() {
    use sml_tutor::episodic::operations::extended::ir::characterization::necessity::{
        Policy, Selector,
    };
    let m = model();
    let n = P.find("20").unwrap();
    let x = P.find('4').unwrap();
    let y = P.rfind('4').unwrap();
    let labels = [
        ("Passage", n, n + 2, true),
        ("Passage", x, x + 1, false),
        ("Passage", y, y + 1, false),
    ];
    let training = serde_json::json!({"question":Q,"passage":P,"labels":labels}).to_string();
    let prior = Selector::fit(&training, Policy::Joint).unwrap();
    let on = m.protect(Q, P, Use::Both, &prior);
    let off = m.protect(Q, P, Use::Surface, &prior);
    assert!(!on.unresolved && on.veto && !off.veto);
    assert_eq!(on.collisions, [1, 2]);
    assert_eq!(on.original.weights, off.original.weights);
    assert_eq!(on.graph.weights, off.graph.weights);
    let unknown = m.protect("What about 4 clips?", P, Use::Both, &prior);
    assert!(unknown.unresolved && unknown.veto && unknown.collisions.is_empty());
}

#[test]
fn a_sentence_final_count_must_not_become_a_list_marker() {
    let m = model();
    let q = "Combien de cartes possède Nina maintenant ?";
    let mut baseline = None;
    for n in 1..=9 {
        let p = format!("Nina avait 21 cartes. Nina en donne {n}. Elle en reçoit 3.");
        let r = m.inventory(q, &p, Use::Both, 4000);
        assert_eq!(r.answer, Some((24 - n).to_string()));
        assert_eq!(r.graph.needed, [0, 1, 2]);
        let nodes = serde_json::to_value(r.graph.nodes).unwrap();
        assert_eq!(baseline.get_or_insert(nodes.clone()), &nodes);
    }
}
