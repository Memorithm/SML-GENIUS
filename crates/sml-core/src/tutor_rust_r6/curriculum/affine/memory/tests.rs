use super::super::tests::{branches, verified_fixture};
use super::*;

fn panel(mask: u16) -> Vec<Vec<u8>> {
    branches(
        |a, b| u16::from_be_bytes([a, b]) & mask == mask,
        |_, b| b & 1 != 0,
    )
}

#[test]
fn successive_lessons() {
    let bank = verified_fixture();
    let mut memory = Memory::new(&bank);
    let mut lessons = Vec::new();
    let mut replay = 0;
    for mask in [0x0700, 0x0f00, 0x5554, 0xabfe, 0xfffe] {
        let targets = panel(mask);
        let Outcome::Exact(skill) = bank.learn_conjunction(&targets[0]).unwrap().outcome else {
            panic!()
        };
        assert!(memory.remember(&skill).unwrap());
        assert!(!memory.remember(&skill).unwrap());
        lessons.push(targets);
        let (data, pin) = memory.snapshot();
        memory = Memory::restore(&bank, &data, pin).unwrap();
        assert_eq!(memory.rule_count(), lessons.len());
        for old in &lessons {
            let report = memory.recall(&old[0]).unwrap();
            assert!(matches!(report.outcome, Outcome::Exact(_)));
            replay += 1;
        }
    }
    let before = memory.snapshot();
    let path = std::env::temp_dir().join(format!(
        "sml-r7w-{}-{}.bin",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let pin = memory.save_new(&path).unwrap();
    assert!(Memory::new(&bank).save_new(&path).is_err());
    drop(memory);
    let memory = Memory::load(&bank, &path, pin).unwrap();
    std::fs::remove_file(path).unwrap();
    let mut stats = [0usize; 6];
    for targets in &lessons {
        let Outcome::Exact(skill) = bank.learn_conjunction(&targets[0]).unwrap().outcome else {
            panic!()
        };
        let known = skill.predicate().prepare();
        for t in &targets[1..] {
            let r = memory.recall(t).unwrap();
            stats[0] += usize::from(matches!(r.outcome, Outcome::Exact(_)));
            stats[1] += r.counts.labels;
            stats[2] = stats[2].max(r.counts.labels);
            stats[3] += r.counts.exam_comparisons;
            let single = bank.rebind(&known, t).unwrap();
            assert!(matches!(single.outcome, Outcome::Exact(_)));
            stats[4] += single.counts.labels;
            let cold = bank.learn_conjunction(t).unwrap();
            assert!(matches!(cold.outcome, Outcome::Exact(_)));
            stats[5] += cold.counts.labels;
        }
    }
    println!("replay {replay} stats {stats:?}");
    assert_eq!(replay, 15);
    assert_eq!(before.0.len(), 464);
    assert_eq!(stats, [175, 979, 8, 175 * DOMAIN, 549, 6952]);
    assert_eq!(before, memory.snapshot());
}

fn toy() -> Bank {
    Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    }
}

#[test]
fn regression_is_localized_and_restore_is_atomic() {
    use super::super::tests::domain;
    let bank = toy();
    let mut memory = Memory::new(&bank);
    let mut changed = toy();
    let mut saved = Vec::new();
    for mask in [7, 15, 31] {
        let t = domain(|a, b| {
            if b & 1 != 0 {
                3
            } else {
                u8::from(a & mask == mask)
            }
        });
        let Outcome::Exact(skill) = bank.learn_conjunction(&t).unwrap().outcome else {
            panic!()
        };
        assert!(memory.remember(&skill).unwrap());
        assert!(Memory::new(&changed).remember(&skill).is_err());
        saved.push(memory.snapshot());
    }
    let (data, pin) = &saved[2];
    assert!(memory.regressions(&changed).is_empty());
    // At a=15,b=0 only the third witness uses operation zero.
    changed.tables[0][15 << 8] = 99;
    assert_eq!(memory.regressions(&changed), [2]);
    assert!(Memory::restore(&changed, data, *pin).is_err());
    changed.tables[1][7 << 8] = 99;
    assert_eq!(memory.regressions(&changed), [0, 2]);
    assert!(Memory::restore(&bank, &saved[0].0, *pin).is_err());
    for end in 0..data.len() {
        assert!(Memory::restore(&bank, &data[..end], *pin).is_err());
    }
    let mut duplicate = data.clone();
    duplicate.extend_from_slice(&data[4..4 + ENTRY]);
    assert!(Memory::restore(&bank, &duplicate, sha256(&duplicate)).is_err());
    for offset in [4 + 2 * ENTRY + 57, data.len() - 1] {
        let mut bad = data.clone();
        bad[offset] ^= 0x80;
        assert!(Memory::restore(&bank, &bad, sha256(&bad)).is_err());
    }
    assert_eq!(memory.snapshot(), saved[2]);
    assert_eq!(
        Memory::restore(&bank, data, *pin).unwrap().snapshot(),
        saved[2]
    );
}

#[test]
fn mixed_rules_and_blind_refusal() {
    use super::super::tests::domain;
    let bank = toy();
    let mut memory = Memory::new(&bank);
    let mut targets = Vec::new();
    for degree in 1..=4 {
        let t = domain(|a, b| {
            if b & 1 != 0 {
                3
            } else {
                let mask = (1u8 << degree) - 1;
                u8::from((a & mask == mask) ^ (degree < 4 && b & 32 != 0))
            }
        });
        let result = match degree {
            1 => bank.learn(&t).unwrap(),
            2 => bank.learn_adaptive(&t).unwrap().result,
            3 => bank.learn_sparse_cubic(&t).unwrap().result,
            _ => bank.learn_conjunction(&t).unwrap(),
        };
        let Outcome::Exact(skill) = result.outcome else {
            panic!("degree {degree}")
        };
        memory.remember(&skill).unwrap();
        targets.push(t);
    }
    let (bytes, pin) = memory.snapshot();
    let memory = Memory::restore(&bank, &bytes, pin).unwrap();
    assert!(memory.recall(&[]).is_err());
    for mut t in targets {
        let r = memory.recall(&t).unwrap();
        assert!(matches!(r.outcome, Outcome::Exact(_)));
        assert_eq!(r.counts.initial_systems, 4 * 48);
        assert_eq!(r.counts.exam_comparisons, DOMAIN);
        t[0] = 255;
        let bad = memory.recall(&t).unwrap();
        assert!(matches!(bad.outcome, Outcome::Refuted));
        assert_eq!(bad.counts.labels, r.counts.labels);
        assert_eq!(bad.counts.exam_comparisons, 1);
    }
    let outside = memory.recall(&vec![255; DOMAIN]).unwrap();
    assert!(matches!(outside.outcome, Outcome::Outside));
    assert_eq!(outside.counts.exam_comparisons, 0);
    assert_eq!(memory.snapshot(), (bytes, pin));
}

#[test]
fn full_memory_never_evicts_silently() {
    use super::super::tests::domain;
    let bank = toy();
    let mut memory = Memory::new(&bank);
    let masks = (0u8..=255)
        .filter(|m| m.count_ones() >= 3)
        .take(CAPACITY + 1);
    for (n, mask) in masks.enumerate() {
        let t = domain(|a, b| {
            if b & 1 != 0 {
                3
            } else {
                u8::from(a & mask == mask)
            }
        });
        let Outcome::Exact(skill) = bank.learn_conjunction(&t).unwrap().outcome else {
            panic!()
        };
        if n < CAPACITY {
            assert!(memory.remember(&skill).unwrap());
        } else {
            let before = memory.snapshot();
            assert!(memory.remember(&skill).is_err());
            assert_eq!(before, memory.snapshot());
            assert_eq!(memory.rule_count(), CAPACITY);
        }
    }
}
