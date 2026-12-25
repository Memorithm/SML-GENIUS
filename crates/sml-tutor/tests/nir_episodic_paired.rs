//! NIR-01 destination check: the checked episodic reader, which answers first
//! on the `--a26-read` path, called directly (off) and as scheduled operations
//! (on). Same questions, same memory. Synthetic image with zero votes; the
//! real lessons are private. No command uses the scheduled path.
use sml_core::tutor::hash::{Canonical, Digest};
use sml_runtime::native_exec::{
    run_threaded, serial_reference, AdmissionError, Backend, BackendClass, Binding, Effect, End,
    Fault, Limits, OpId, OpRequest, OperatorId, OutputSize, Plan, Planner, Scheduler, WorkOrder,
};
use sml_tutor::episodic::{
    engine::{Conversation, Engine},
    inference::{Judge, BITS, CLASSES},
    kinds::Kinds,
    reader::Reader,
    signature::Signatures,
    syntax::{Syntax, Votes, ARC_BITS, ARC_ROW, TAG_BITS, TAG_ROW},
};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

const FACTS: [(u64, &str); 5] = [
    (11, "2026-04-02 I ordered the gearbox on March 28, 2026."),
    (12, "2026-04-03 The seal arrived on April 2, 2026."),
    (13, "2026-04-09 I received the gearbox on April 7, 2026."),
    (14, "2026-04-10 J’ai commandé le palan le 28/03/2026."),
    (15, "2026-04-11 J’ai reçu le palan le 07/04/2026."),
];
const CORRECTION: (u64, &str) = (
    16,
    "2026-04-12 Correction: I ordered the gearbox on March 30, 2026 and not on March 28.",
);
const QUESTIONS: [&str; 6] = [
    "How many days passed between ordering and receiving the gearbox?",
    "Combien de jours se sont écoulés entre la commande et la réception du palan ?",
    "When did the seal arrive?",
    "How many days passed between ordering and receiving the turbine?",
    "Quel jour ai-je commandé la turbine ?",
    "@2026-04-20 When did I order the gearbox?",
];

fn engine() -> Engine {
    let votes = || Votes {
        tag: vec![0; TAG_ROW << TAG_BITS],
        arc: vec![0; ARC_ROW << ARC_BITS],
    };
    Engine {
        reader: Reader::new(Signatures::new(vec![]), Kinds::default(), vec![0], 1.).unwrap(),
        syntax: Syntax::new([votes(), votes()], Default::default()).unwrap(),
        judge: Judge::new(vec![0; CLASSES << BITS]).unwrap(),
    }
}

fn remember<'a>(engine: &'a Engine, facts: &[(u64, &str)]) -> (Conversation<'a>, Digest) {
    let mut talk = Conversation::new(engine);
    let mut memory = Canonical::new("NIR_TEST_JOURNAL");
    for &(session, text) in facts {
        talk.observe(session, text);
        memory.u64(session).str(text);
    }
    (talk, memory.finish())
}

/// Complete outcome: text, citations, byte count, operator, or the kind of
/// abstention.
fn direct(talk: &Conversation, question: &str) -> Vec<u8> {
    format!("{:?}", talk.ask_checked(question)).into_bytes()
}

struct Asker<'a> {
    talk: Conversation<'a>,
    questions: BTreeMap<OpId, &'static str>,
}

impl Backend for Asker<'_> {
    fn execute(&self, order: &WorkOrder) -> Result<Vec<u8>, Fault> {
        let q = self.questions.get(&order.op());
        let q = q.ok_or_else(|| Fault::Operator("unknown question".into()))?;
        Ok(direct(&self.talk, q))
    }
}

/// One plan per question, bound to the image and to the exact memory.
fn plans(engine: &Digest, memory: Digest) -> (Vec<Plan>, BTreeMap<OpId, &'static str>) {
    let mut questions = BTreeMap::new();
    let plans = QUESTIONS.map(|q| {
        let input = Digest::of(q.as_bytes());
        let binding = Binding {
            model: *engine,
            memory,
        };
        let mut p = Planner::new(input, binding, 1);
        let id = p.push(OpRequest {
            operator: OperatorId {
                name: "episodic-ask-checked",
                revision: *engine,
            },
            input,
            deps: vec![],
            effect: Effect::Pure,
            backend: BackendClass::Cpu,
            output: OutputSize::AtMost(4096),
            scratch_bytes: 0,
        });
        questions.insert(id.unwrap(), q);
        p.finish().unwrap()
    });
    (plans.to_vec(), questions)
}

#[test]
fn scheduled_answers_equal_direct_answers_before_and_after_a_correction() {
    let engine = engine();
    let image = Digest::of(&engine.encode());
    let mut journal = FACTS.to_vec();
    let mut scheduler: Option<Scheduler> = None;
    let mut previous: Vec<Plan> = vec![];
    let mut seen = vec![];
    for _ in 0..2 {
        let (talk, memory) = remember(&engine, &journal);
        let (plans, questions) = plans(&image, memory);
        let off: Vec<_> = QUESTIONS.iter().map(|q| direct(&talk, q)).collect();
        let asker = Asker { talk, questions };
        let binding = plans[0].binding();
        let limits = Limits {
            host_bytes: 3 * 4096,
            max_in_flight: 4,
            max_live_ops: 4,
            max_batch: 1,
            max_bypass: 4,
        };
        let s = scheduler
            .get_or_insert_with(|| Scheduler::new(limits, BackendClass::Cpu, binding).unwrap());
        assert!(s.advance(binding).is_empty());
        // Questions planned on the memory before the correction are refused.
        let run = AtomicBool::new(false);
        for old in run_threaded(s, previous, &asker, 2, &run) {
            assert_eq!(old, Err(AdmissionError::StaleGeneration));
        }
        let on = run_threaded(s, plans.clone(), &asker, 3, &run);
        for ((plan, records), off) in plans.iter().zip(on).zip(&off) {
            let records = records.unwrap();
            assert_eq!(records, serial_reference(plan, &asker));
            let End::Committed { output, .. } = &records[0].end else {
                panic!("{records:?}");
            };
            assert_eq!(output.as_slice(), off.as_slice());
        }
        seen.push(off);
        previous = plans;
        journal.push(CORRECTION);
    }
    // The comparison is not vacuous: real answers, a correction that changes
    // one, and refusals.
    let text = |r: usize, q: usize| String::from_utf8(seen[r][q].clone()).unwrap();
    assert!(text(0, 0).contains("10 days"), "{}", text(0, 0));
    assert!(text(1, 0).contains("8 days"), "{}", text(1, 0));
    assert!(text(0, 1).contains("10 jours"), "{}", text(0, 1));
    for q in [3, 4] {
        assert!(!text(1, q).contains("Answer"), "{}", text(1, q));
    }
}
