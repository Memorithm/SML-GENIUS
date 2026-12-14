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
