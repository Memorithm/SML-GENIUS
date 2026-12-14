use super::super::super::super::tests::domain;
use super::*;

fn toy() -> Bank {
    Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    }
}

fn target(outer: u8) -> Vec<u8> {
    domain(|a, b| {
        if b & 1 != 0 {
            outer
        } else {
            u8::from(a & 7 == 7)
        }
    })
}

#[test]
fn unchanged_on_stale_revision_or_blind_exam_failure() {
    let bank = toy();
    let mut m = Notebook::new(&bank);
    let id = u64::MAX;
    let first = target(3);
    let next = target(2);
    assert!(m.latest(id).is_none());
    assert_eq!(
        m.study(id, 0, &first).unwrap().decision.action,
        Action::Learned
    );
    let before = m.snapshot();
    assert!(m.study(id, 0, &next).is_err());
    assert!(m.study(0, 1, &next).is_err());
    assert!(m.study(id, 1, &next[..10]).is_err());
    let mut bad = next.clone();
    bad[0] = 255;
    let r = m.study(id, 1, &bad).unwrap();
    assert_eq!(r.decision.action, Action::Refuted);
    assert_eq!(r.decision.result.counts.exam_comparisons, 1);
    assert_eq!(
        m.study(id, 1, &vec![255; DOMAIN]).unwrap().decision.action,
        Action::Outside
    );
    assert_eq!(m.snapshot(), before);
    assert_eq!(
        m.study(id, 1, &next).unwrap().decision.action,
        Action::Reused
    );
    assert_eq!(
        (m.rule_count(), m.revision_count(), m.revision(id)),
        (1, 2, 2)
    );
    assert!(m.at(id, 0).is_none() && m.at(id, 3).is_none() && m.latest(0).is_none());
    assert_eq!(m.at(id, 1).unwrap().predict(0, 1), 3);
    assert_eq!(m.latest(id).unwrap().predict(0, 1), 2);

    // Operation 2 is absent from the first witness. Even a change there
    // must invalidate a generation that uses it for the second revision.
    let mut drift = toy();
    drift.tables[2][1] = 42;
    let (page, pin) = m.pages.snapshot();
    assert!(PagedMemory::restore(&drift, &page, pin).is_ok());
    let (bytes, pin) = m.snapshot();
    assert!(Notebook::restore(&drift, &bytes, pin).is_err());
    assert!(Notebook::restore(&bank, &before.0, pin).is_err());
    let loaded = Notebook::restore(&bank, &bytes, pin).unwrap();
    assert_eq!(loaded.at(id, 1).unwrap().predict(0, 1), 3);
    assert_eq!(loaded.latest(id).unwrap().predict(0, 1), 2);
}

#[test]
fn malformed_and_duplicate_bindings_fail_closed() {
    let bank = toy();
    let mut m = Notebook::new(&bank);
    let (empty, pin) = m.snapshot();
    assert_eq!(
        Notebook::restore(&bank, &empty, pin)
            .unwrap()
            .revision_count(),
        0
    );
    for id in [5, 4] {
        m.study(id, 0, &target(3)).unwrap();
    }
    let (data, pin) = m.snapshot();
    let start = data.len() - 24;
    let reject = |bytes: &[u8]| assert!(Notebook::restore(&bank, bytes, sha256(bytes)).is_err());
    for end in [0, PREFIX - 1, PREFIX, start - 1, start + 9, data.len() - 1] {
        reject(&data[..end]);
    }
    for (offset, byte) in [
        (0, b'X'),
        (36, 255),
        (37, 255),
        (start + 8, 0),
        (start + 9, 255),
        (start + 10, 0),
        (start + 11, 255),
        (start + 12, 4),
        (start + 12, 1),
    ] {
        let mut bad = data.clone();
        bad[offset] = byte;
        reject(&bad);
    }
    let mut redirected = data;
    redirected[start + 10] ^= 1;
    assert!(Notebook::restore(&bank, &redirected, pin).is_err());
}

#[test]
fn revision_limit_is_checked_before_study() {
    let bank = toy();
    let mut m = Notebook::new(&bank);
    m.study(1, 0, &target(3)).unwrap();
    let (mut bytes, _) = m.snapshot();
    let len = bytes.len();
    let binding = [bytes[len - 2], bytes[len - 1]];
    bytes.truncate(len - 4);
    bytes.extend((MAX_REVISIONS as u16).to_le_bytes());
    bytes.extend(binding.repeat(MAX_REVISIONS));
    let pin = sha256(&bytes);
    let mut full = Notebook::restore(&bank, &bytes, pin).unwrap();
    assert!(full.study(1, MAX_REVISIONS, &target(2)).is_err());
    assert!(full.study(2, 0, &target(2)).is_err());
    assert_eq!(full.revision_count(), MAX_REVISIONS);
    assert_eq!(full.snapshot(), (bytes, pin));
}

#[test]
fn recognition_uses_only_active_bindings_and_one_exam() {
    use recognition::{Identification, Strategy};
    let bank = toy();
    let mut m = Notebook::new(&bank);
    let empty = m.recognizer(Strategy::Balanced);
    assert!(matches!(
        empty.nominate(64, |_, _| panic!()),
        Identification::Outside
    ));
    let a = target(3);
    let b = target(2);
    m.study(1, 0, &a).unwrap();
    m.study(2, 0, &b).unwrap();
    m.study(3, 0, &b).unwrap();
    let old = m.snapshot();
    for strategy in [Strategy::FirstDisagreement, Strategy::Balanced] {
        let index = m.recognizer(strategy);
        assert_eq!(index.binding_count(), 2);
        assert!(index.recognize(&a[1..], 64).is_err());
        assert!(matches!(
            index.nominate(0, |_, _| panic!()),
            Identification::Unresolved
        ));
        let unknown = index.recognize(&vec![255; DOMAIN], 64).unwrap();
        assert!(matches!(unknown.outcome, Outcome::Outside));
        assert_eq!(
            (unknown.counts.labels, unknown.counts.exam_comparisons),
            (1, 0)
        );
        let good = index.recognize(&a, 1).unwrap();
        assert!(matches!(good.outcome, Outcome::Exact(_)));
        assert_eq!(
            (good.counts.labels, good.counts.exam_comparisons),
            (1, DOMAIN)
        );
        let mut hidden = a.clone();
        hidden[0] = 255;
        let bad = index.recognize(&hidden, 64).unwrap();
        assert!(matches!(bad.outcome, Outcome::Refuted));
        assert_eq!((bad.counts.labels, bad.counts.exam_comparisons), (1, 1));
    }
    assert_eq!(m.snapshot(), old);
    m.study(1, 1, &b).unwrap();
    let index = m.recognizer(Strategy::Balanced);
    assert_eq!(index.binding_count(), 1);
    assert_eq!(m.at(1, 1).unwrap().predict(0, 1), 3);
    let previous = index.recognize(&a, 64).unwrap();
    assert!(matches!(previous.outcome, Outcome::Refuted));
    assert_eq!(previous.counts.labels, 0);
}

#[test]
fn indistinguishable_bindings_must_abstain() {
    use recognition::{Identification, Strategy};
    let mut bank = toy();
    // Two archived operations now agree at every legal probe. The
    // selector must never ask for the withheld difference at (0,0).
    bank.tables[2] = bank.tables[3].clone();
    bank.tables[2][0] = 42;
    let mut pages = PagedMemory::new(&bank);
    let predicate = Predicate {
        guard: Guard { bit: 1, set: false },
        weights: 2,
        product: 0,
    };
    let skill = Skill {
        bank: &bank,
        predicate,
        leaves: [0, 1, 2],
    };
    pages.first.remember(&skill).unwrap();
    let mut m = Notebook::from(pages);
    for outer in [2, 3] {
        m.history
            .insert(outer as u64, vec![Binding::encode(0, [0, 1, outer])]);
        m.revisions += 1;
    }
    let index = m.recognizer(Strategy::Balanced);
    assert!(matches!(
        index.nominate(64, |_, _| panic!()),
        Identification::Unresolved
    ));
}

#[test]
fn archive_novelty_is_distinct_from_replacement() {
    use recognition::{novelty::Screen, Strategy};
    let bank = toy();
    let mut m = Notebook::new(&bank);
    let first = target(3);
    let second = target(2);
    m.study(8, 0, &first).unwrap();
    m.study(8, 1, &second).unwrap();
    let before = m.snapshot();
    let active = m.recognizer(Strategy::Balanced);
    let all = m.archive_recognizer(Strategy::Balanced);
    assert_eq!((active.binding_count(), all.binding_count()), (1, 2));
    assert!(matches!(
        active.audit(&first, 64).unwrap().outcome,
        Outcome::Outside
    ));
    assert!(matches!(
        all.audit(&first, 64).unwrap().outcome,
        Outcome::Exact(_)
    ));
    assert!(all.audit(&first[..32], 64).is_err());
    assert!(matches!(all.screen(0, |_, _| panic!()), Screen::Unresolved));
    let mut seen = std::collections::BTreeSet::new();
    let result = all.screen(usize::MAX, |a, b| {
        assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
        assert!(seen.insert((a, b)));
        first[usize::from(u16::from_be_bytes([a, b]))]
    });
    assert!(matches!(result, Screen::Compatible(_)));
    assert_eq!(seen.len(), 64);
    let mut hidden = first.clone();
    hidden[0] ^= 1;
    let r = all.audit(&hidden, 64).unwrap();
    assert!(matches!(r.outcome, Outcome::Refuted));
    assert_eq!((r.counts.labels, r.counts.exam_comparisons), (64, 1));
    let r = all.audit(&vec![255; DOMAIN], 64).unwrap();
    assert!(matches!(r.outcome, Outcome::Outside));
    assert_eq!((r.counts.labels, r.counts.exam_comparisons), (1, 0));
    assert_eq!(m.snapshot(), before);
}

#[test]
fn new_rule_changes_from_novel_to_known_only_after_admission() {
    use recognition::Strategy;
    let bank = toy();
    let mut m = Notebook::new(&bank);
    let a = target(3);
    let b = domain(|a, b| {
        if b & 1 != 0 {
            3
        } else {
            u8::from(a & 15 == 15)
        }
    });
    m.study(0, 0, &a).unwrap();
    let before = m.snapshot();
    let tree = m.archive_recognizer(Strategy::Balanced);
    let r = tree.audit(&b, 64).unwrap();
    assert!(matches!(r.outcome, Outcome::Outside));
    assert_eq!(r.counts.exam_comparisons, 0);
    assert_eq!(m.snapshot(), before);
    assert_eq!(m.study(1, 0, &b).unwrap().decision.action, Action::Learned);
    let (bytes, pin) = m.snapshot();
    let m = Notebook::restore(&bank, &bytes, pin).unwrap();
    let tree = m.archive_recognizer(Strategy::Balanced);
    for known in [a, b] {
        let r = tree.audit(&known, 64).unwrap();
        assert!(matches!(r.outcome, Outcome::Exact(_)));
        assert_eq!(r.counts.exam_comparisons, DOMAIN);
    }
}
