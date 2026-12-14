use super::*;
use crate::elastic_ngram_paged_sha::sha256;
use paged::notebook::{recognition::Strategy, Notebook};
use std::collections::BTreeSet;

#[test]
#[ignore = "R8c open-set controls with independent reference digests"]
fn open_set() {
    let bank = verified_fixture();
    let mut book = Notebook::new(&bank);
    let known: Vec<_> = panels(1, false).into_iter().flatten().collect();
    let mut digests = BTreeSet::new();
    for (i, t) in known.iter().enumerate() {
        digests.insert(sha256(t));
        let r = book.study(i as u64, 0, t).unwrap();
        assert!(matches!(
            r.decision.action,
            Action::Learned | Action::Reused
        ));
    }
    let snapshot = book.snapshot();
    let book = Notebook::restore(&bank, &snapshot.0, snapshot.1).unwrap();
    let index = book.archive_recognizer(Strategy::Balanced);
    let mut hidden = known.clone();
    for t in &mut hidden {
        t[0] ^= 1;
    }
    let mut sparse = known.clone();
    for (n, t) in sparse.iter_mut().enumerate() {
        t[usize::from(!(1u16 << (n % 16)))] ^= 1;
    }
    // Independent single changes away from the deliberately targeted inputs.
    let mut scattered = known.clone();
    for (n, t) in scattered.iter_mut().enumerate() {
        let mut p = (n as u16).wrapping_mul(4057).wrapping_add(0x2468);
        loop {
            let [a, b] = p.to_be_bytes();
            if !TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)) {
                break;
            }
            p = p.wrapping_add(1);
        }
        t[usize::from(p)] ^= 1;
    }
    for (name, targets) in [
        ("known", known),
        ("rotated", panels(4, false).into_iter().flatten().collect()),
        ("reversed", panels(2, true).into_iter().flatten().collect()),
        ("hidden", hidden),
        ("scattered", scattered),
        ("sparse", sparse),
        ("holdout", panels(7, false).into_iter().flatten().collect()),
        ("fresh", panels(11, false).into_iter().flatten().collect()),
    ] {
        let mut totals = [[0usize; 6]; 5];
        for t in &targets {
            let member = digests.contains(&sha256(t));
            for (arm, (s, budget)) in totals.iter_mut().zip([64, 16, 32, 64, 64]).enumerate() {
                let r = if arm == 0 {
                    index.recognize(t, 64)
                } else if arm == 4 {
                    index.spread_control(t, 64)
                } else {
                    index.audit(t, budget)
                }
                .unwrap();
                assert!(r.counts.labels <= budget);
                let kind = match r.outcome {
                    Outcome::Exact(_) => {
                        assert!(member);
                        assert_eq!(r.counts.exam_comparisons, DOMAIN);
                        0
                    }
                    Outcome::Outside => {
                        assert!(!member);
                        assert_eq!(r.counts.exam_comparisons, 0);
                        1
                    }
                    Outcome::Refuted => {
                        assert!(!member);
                        assert!(r.counts.exam_comparisons > 0);
                        2
                    }
                    Outcome::Unresolved => {
                        assert_eq!(r.counts.exam_comparisons, 0);
                        3
                    }
                };
                s[kind] += 1;
                s[4] += r.counts.labels;
                s[5] += r.counts.exam_comparisons;
            }
        }
        assert_eq!(targets.len(), 360);
        let early = totals.map(|s| s[1]);
        for s in totals {
            assert_eq!(s[3], 0);
            assert_eq!(s[0], if name == "known" { 360 } else { 0 });
        }
        match name {
            "known" | "hidden" => assert_eq!(early, [0; 5]),
            "sparse" => assert_eq!(early, [0, 0, 177, 360, 0]),
            "rotated" | "holdout" => assert_eq!(early, [252, 360, 360, 360, 360]),
            "reversed" => assert_eq!(early, [24, 360, 360, 360, 360]),
            "fresh" => assert_eq!(early, [324, 360, 360, 360, 360]),
            "scattered" => assert!(totals[3][2] > 0),
            _ => unreachable!(),
        }
        println!("{name} {totals:?}");
    }
    assert_eq!(book.snapshot(), snapshot);
}
