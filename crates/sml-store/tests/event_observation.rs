use sml_core::context_ledger::{ContextSegmentId, ContextSegmentRef, ContextStreamId};
use sml_core::elastic_ngram_paged_sha::hex;
use sml_store::event_observation::{producer_revision, EventRequest, ObservationError, Prediction};
use sml_store::raw_context::{build_raw_segment_artifact, sha256_raw_bytes, RawContextSegment};
use std::fs;
use std::process::Command;

const REV: &str = "1111111111111111111111111111111111111111";
const ALT: &str = "2222222222222222222222222222222222222222";
const PASSAGE: &str = "Éva gave the bell to Mina. Mina handed it to Sam.";
const QUESTION: &str = "Who holds the bell?";
const OPTIONS: [&str; 4] = ["Éva", "Mina", "Sam", "Noé"];

fn source(text: &str, id: u64) -> RawContextSegment {
    RawContextSegment {
        reference: ContextSegmentRef::new(
            ContextSegmentId::new(ContextStreamId::new(1).unwrap(), id).unwrap(),
            40,
            text.len() as u64,
            0,
            0,
            0,
            sha256_raw_bytes(text.as_bytes()).unwrap(),
            vec![],
        )
        .unwrap(),
        raw_bytes: text.as_bytes().to_vec(),
    }
}

fn wire(c: &EventRequest<'_>, rev: &str, mask: u8, spans: &str) -> String {
    format!(
        "SML_EVENT_OBSERVATION_V1\nproducer={rev}\nrequest={}\nmask={mask}\n{spans}",
        hex(&c.digest())
    )
}

#[test]
fn routes_off_and_on_preserve_reference_but_expose_a_distinct_candidate() {
    let s = source(PASSAGE, 1);
    let req = EventRequest::new(&s, QUESTION, OPTIONS).unwrap();
    let w = wire(&req, REV, 4, "span=0:26\nspan=27:49\n");
    let r = Prediction::Choice(1);
    let off = req.shadow(r, None).unwrap();
    let on = req
        .shadow(r, Some((producer_revision(REV).unwrap(), w.as_bytes())))
        .unwrap();
    assert_eq!(off.selected, on.selected);
    assert_eq!(on.selected, r);
    assert_eq!(off.comparison, None);
    let p = on.comparison.unwrap();
    assert_eq!(p.prediction, Prediction::Choice(2));
    assert_eq!(p.segment, s.reference.identity);
    assert_eq!((p.spans[0].start, p.spans[1].end), (40, 89));
    assert_eq!(
        req.shadow(r, Some((producer_revision(REV).unwrap(), w.as_bytes())))
            .unwrap()
            .selected,
        r
    );
}

#[test]
fn rejects_stale_identity_and_every_form_of_bad_evidence() {
    let s = source(PASSAGE, 1);
    let req = EventRequest::new(&s, QUESTION, OPTIONS).unwrap();
    let revision = producer_revision(REV).unwrap();
    let r = Prediction::Abstain;
    for (spans, mask, expected) in [
        ("", 4, ObservationError::Evidence),
        ("span=0:1\n", 4, ObservationError::Evidence),
        ("span=1:2\n", 4, ObservationError::Evidence),
        ("span=0:51\n", 4, ObservationError::Evidence),
        ("span=0:26\nspan=0:26\n", 4, ObservationError::Evidence),
        ("span=0:26\nspan=24:49\n", 4, ObservationError::Evidence),
        ("span=0:26\n", 0, ObservationError::Evidence),
        ("span=0:26\n", 3, ObservationError::Choice),
        ("span=0:26\nlabel=4\n", 4, ObservationError::Schema),
    ] {
        let w = wire(&req, REV, mask, spans);
        assert_eq!(
            req.shadow(r, Some((revision, w.as_bytes()))),
            Err(expected),
            "{w}"
        );
    }
    let w = wire(&req, ALT, 4, "span=0:26\n");
    assert_eq!(
        req.shadow(r, Some((revision, w.as_bytes()))),
        Err(ObservationError::Producer)
    );
    let w = wire(&req, REV, 0, "");
    assert_eq!(
        req.shadow(r, Some((revision, w.as_bytes())))
            .unwrap()
            .comparison
            .unwrap()
            .prediction,
        Prediction::Abstain
    );
    let reordered = EventRequest::new(&s, QUESTION, ["Éva", "Sam", "Mina", "Noé"]).unwrap();
    assert_eq!(
        reordered.shadow(r, Some((revision, w.as_bytes()))),
        Err(ObservationError::Binding)
    );
    let changed = EventRequest::new(&s, "Who gave the bell?", OPTIONS).unwrap();
    assert_eq!(
        changed.shadow(r, Some((revision, w.as_bytes()))),
        Err(ObservationError::Binding)
    );
    let other = source(PASSAGE, 2);
    let other = EventRequest::new(&other, QUESTION, OPTIONS).unwrap();
    assert_eq!(
        other.shadow(r, Some((revision, w.as_bytes()))),
        Err(ObservationError::Binding)
    );
    let other = source("Mina kept the bell.", 1);
    let other = EventRequest::new(&other, QUESTION, OPTIONS).unwrap();
    assert_eq!(
        other.shadow(r, Some((revision, w.as_bytes()))),
        Err(ObservationError::Binding)
    );
    assert_eq!(
        req.shadow(r, Some((revision, &vec![b'a'; 2049]))),
        Err(ObservationError::Schema)
    );
}

#[test]
fn real_cli_consumes_an_immutable_store_record_and_never_uses_candidate_as_answer() {
    let root =
        std::env::temp_dir().join(format!("sml-event-observation-cli-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let s = source(PASSAGE, 1);
    let doc = root.join("segment");
    let proof = root.join("receipt");
    let artifact = build_raw_segment_artifact(&s.reference, &s.raw_bytes).unwrap();
    fs::write(&doc, &artifact).unwrap();
    let doc_arg = doc.to_str().unwrap();
    let proof_arg = proof.to_str().unwrap();
    let prog = env!("CARGO_BIN_EXE_sml-event-observe");
    let q = || [QUESTION, OPTIONS[0], OPTIONS[1], OPTIONS[2], OPTIONS[3]];
    let run = |prefix: &[&str]| Command::new(prog).args(prefix).args(q()).output().unwrap();
    let req = EventRequest::new(&s, QUESTION, OPTIONS).unwrap();
    let id = run(&["bind", doc_arg]);
    assert!(id.status.success());
    assert_eq!(
        String::from_utf8(id.stdout).unwrap(),
        format!("request={}\n", hex(&req.digest()))
    );
    let result = run(&["off", doc_arg, "2"]);
    assert!(result.status.success());
    assert_eq!(result.stdout, b"selected=2\n");
    fs::write(&proof, wire(&req, REV, 4, "span=0:26\n")).unwrap();
    let result = run(&["on", doc_arg, "2", REV, proof_arg]);
    assert!(result.status.success(), "{:?}", result.stderr);
    assert_eq!(
        result.stdout,
        b"selected=2\nproposal=4\nsegment=1:1\nsource=40:66\n"
    );
    let failure = run(&["on", doc_arg, "2", ALT, proof_arg]);
    assert!(!failure.status.success());
    assert!(failure.stdout.is_empty());
    assert_eq!(fs::read(&doc).unwrap(), artifact);
    fs::remove_dir_all(&root).unwrap();
}
