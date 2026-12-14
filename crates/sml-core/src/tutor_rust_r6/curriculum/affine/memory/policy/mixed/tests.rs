use super::super::super::super::tests::{branches, domain, verified_fixture};
use super::*;

fn rule(k: usize, p: u16) -> (bool, bool) {
    let [a, b] = p.to_be_bytes();
    let odd = b & 1 != 0;
    let reversed = b & 64 == 0;
    match k {
        0 => ((a & 7).count_ones() % 2 == 1, odd),
        1 => (a & 15 == 15, odd),
        2 => (a & 3 == 3, odd),
        3 => (
            (a & 0x81 == 0x81 && b & 4 != 0) ^ ((a ^ b) & 16 != 0),
            reversed,
        ),
        4 => (
            (a & 8 != 0 && b & 2 != 0) ^ (a & 0x81 == 0x81) ^ (b & 32 != 0),
            reversed,
        ),
        5 => (((a ^ b) & 0x35).count_ones() % 2 == 1, reversed),
        6 => (a & 0x55 == 0x55 && b & 0x54 == 0x54, odd),
        7 => ((a & 0x42 == 0x42) ^ (b & 8 != 0), reversed),
        8 => ((a & 0x32 == 0x32) ^ (b & 128 != 0), odd),
        9 => ((a & 6 == 6) ^ (b & 0xc == 0xc) ^ (a & 128 != 0), odd),
        _ => unreachable!(),
    }
}

// Permute only the generating predicates. R6 still receives the original input.
fn panels(shift: u32, reverse: bool) -> Vec<Vec<Vec<u8>>> {
    (0..10)
        .map(|k| {
            let route = |a, b| {
                let p = u16::from_be_bytes([a, b]);
                rule(
                    k,
                    if reverse { p.reverse_bits() } else { p }.rotate_right(shift),
                )
            };
            branches(|a, b| route(a, b).0, |a, b| route(a, b).1)
        })
        .collect()
}

#[derive(Default, Debug)]
struct Stats {
    learned: usize,
    reused: usize,
    refused: usize,
    refuted: usize,
    labels: usize,
    peak: usize,
    expansions: usize,
}

impl Stats {
    fn totals(&self) -> [usize; 7] {
        [
            self.learned,
            self.reused,
            self.refused,
            self.refuted,
            self.labels,
            self.peak,
            self.expansions,
        ]
    }

    fn add(&mut self, r: LessonReport<'_>) {
        let c = r.decision.result.counts;
        assert!(r.decision.recall_labels <= LIMIT);
        assert!(r.decision.recall_labels <= r.prefix_labels && r.prefix_labels <= c.labels);
        assert!(c.labels <= adaptive::TOTAL_LIMIT);
        let mut charged = r.prefix_labels;
        if let Some(t) = r.expansion {
            self.expansions += 1;
            for s in [Some(t.affine), t.single, t.full].into_iter().flatten() {
                charged += s.selection_labels + s.challenge_labels;
            }
        }
        assert_eq!(charged, c.labels);
        self.labels += c.labels;
        self.peak = self.peak.max(c.labels);
        match r.decision.action {
            Action::Learned => self.learned += 1,
            Action::Reused => self.reused += 1,
            Action::Outside | Action::Unresolved => self.refused += 1,
            Action::Refuted => self.refuted += 1,
            Action::Full => panic!("capacity"),
        }
        match r.decision.action {
            Action::Learned | Action::Reused => assert_eq!(c.exam_comparisons, DOMAIN),
            Action::Refuted => assert!((1..=DOMAIN).contains(&c.exam_comparisons)),
            _ => assert_eq!(c.exam_comparisons, 0),
        }
    }
}

#[test]
#[ignore = "R7y interleaved challenge controls"]
fn comparison() {
    let bank = verified_fixture();
    let lessons = panels(0, false);
    let expected = [
        [5, 162, 0, 193, 4995, 128, 3],
        [10, 349, 0, 1, 13027, 141, 8],
        [10, 349, 0, 1, 7395, 141, 8],
        [10, 350, 0, 0, 7394, 141, 8],
        [10, 350, 0, 0, 7388, 141, 8],
    ];
    for (probing, totals) in [
        Probing {
            limit: 0,
            hints: Hints::None,
        },
        Probing {
            limit: 24,
            hints: Hints::None,
        },
        Probing {
            limit: 8,
            hints: Hints::None,
        },
        Probing {
            limit: 8,
            hints: Hints::Deletions,
        },
        DEFAULT,
    ]
    .into_iter()
    .zip(expected)
    {
        let mut mem = Memory::new(&bank);
        let mut stats = Stats::default();
        for round in 0..36 {
            for j in 0..10 {
                let k = (j + round * 3) % 10;
                let target = &lessons[k][(round * 17) % 36];
                stats.add(mem.run_mixed(None, target, probing).unwrap());
            }
        }
        assert_eq!(stats.totals(), totals);
        println!("{} {:?} {stats:?}", probing.limit, probing.hints);
    }
}

#[test]
#[ignore = "R7y 2160 targets and cumulative retention after reload"]
fn retention() {
    let bank = verified_fixture();
    let mut memory = Memory::new(&bank);
    let mut previous = Vec::new();
    let mut cold = Stats::default();
    let mut hashes = std::collections::BTreeSet::new();
    // Rotations followed by two bit-reversed blocks with the policy fixed.
    let schedule = [
        (1, 10, 7235, 133, 10, 1848),
        (4, 10, 7554, 125, 20, 4718),
        (9, 10, 7696, 126, 30, 7234),
        (13, 10, 7342, 125, 40, 10504),
        (2, 9, 7589, 125, 49, 13814),
        (7, 10, 7107, 126, 59, 16888),
    ];
    for (block, (shift, learned, cost, peak, rules, replay_cost)) in
        schedule.into_iter().enumerate()
    {
        let mut stats = Stats::default();
        let lessons = panels(shift, block >= 4);
        for round in 0..36 {
            for j in 0..10 {
                let k = (j + round * 3 + block) % 10;
                let target = &lessons[k][(round * 17 + block * 5) % 36];
                hashes.insert(crate::elastic_ngram_paged_sha::sha256(target));
                stats.add(memory.study_mixed(target).unwrap());
                cold.add(Memory::new(&bank).study_mixed(target).unwrap());
            }
        }
        assert_eq!(
            stats.totals(),
            [learned, 360 - learned, 0, 0, cost, peak, 8]
        );
        assert_eq!(memory.rule_count(), rules);
        previous.extend(lessons.into_iter().flatten());
        let (bytes, pin) = memory.snapshot();
        memory = Memory::restore(&bank, &bytes, pin).unwrap();
        let mut retained = 0;
        let mut labels = 0;
        for t in &previous {
            let r = memory.recall(t).unwrap();
            retained += usize::from(matches!(r.outcome, Outcome::Exact(_)));
            assert_eq!(r.counts.exam_comparisons, DOMAIN);
            assert!(r.counts.labels <= LIMIT);
            labels += r.counts.labels;
        }
        assert_eq!(retained, 360 * (block + 1));
        assert_eq!(labels, replay_cost);
        assert_eq!(memory.snapshot(), (bytes, pin));
        println!(
            "block {block} {stats:?} rules {} retained {retained}/{} replay labels {labels}",
            memory.rule_count(),
            previous.len()
        );
    }
    assert_eq!(hashes.len(), 2124);
    assert_eq!(cold.totals(), [2158, 0, 0, 2, 129702, 134, 1728]);
    println!("cold {cold:?} distinct {}", hashes.len());
    saturation(&mut memory, &previous);
}

// Evaluate admission separately from success once storage fills.
fn saturation(memory: &mut Memory<'_>, previous: &[Vec<u8>]) {
    let (bytes, digest) = memory.snapshot();
    let mut two = paged::PagedMemory::from(Memory::restore(memory.bank, &bytes, digest).unwrap());
    let mut extended = Stats::default();
    let lessons = panels(11, true);
    let mut actions = [0usize; 5];
    let mut labels = 0;
    let mut peak = 0;
    for round in 0..36 {
        for j in 0..10 {
            let k = (j + round * 3 + 6) % 10;
            let target = &lessons[k][(round * 17 + 30) % 36];
            let before = memory.snapshot();
            extended.add(two.study_mixed(target).unwrap());
            let d = memory.study_mixed(target).unwrap().decision;
            let c = d.result.counts;
            labels += c.labels;
            peak = peak.max(c.labels);
            assert!(c.labels <= adaptive::TOTAL_LIMIT);
            if d.action != Action::Learned {
                assert_eq!(memory.snapshot(), before);
            }
            if d.action == Action::Full {
                assert_eq!(memory.rule_count(), CAPACITY);
                assert!(matches!(d.result.outcome, Outcome::Exact(_)));
                assert_eq!(c.exam_comparisons, DOMAIN);
            }
            let index = match d.action {
                Action::Learned => 0,
                Action::Reused => 1,
                Action::Full => 2,
                Action::Refuted => 3,
                Action::Outside | Action::Unresolved => 4,
            };
            actions[index] += 1;
        }
    }
    let (data, pin) = memory.snapshot();
    let restored = Memory::restore(memory.bank, &data, pin).unwrap();
    let exact = |t: &Vec<u8>| matches!(restored.recall(t).unwrap().outcome, Outcome::Exact(_));
    assert!(previous.iter().all(exact));
    let recent = lessons.iter().flatten().filter(|t| exact(t)).count();
    println!(
        "capacity {actions:?}, labels {labels}, peak {peak}, retained {} + {recent}, bytes {}",
        previous.len(),
        data.len()
    );
    assert_eq!(actions, [5, 211, 144, 0, 0]);
    assert_eq!((labels, peak, recent), (13827, 131, 216));
    assert_eq!(restored.rule_count(), CAPACITY);
    assert_eq!(restored.snapshot(), (data.clone(), pin));

    let (bytes, digest) = two.snapshot();
    let loaded = paged::PagedMemory::restore(memory.bank, &bytes, digest).unwrap();
    // The full first page is identical to the single-page control.
    assert_eq!(&bytes[4..4 + data.len()], data);
    let mut distinct = std::collections::BTreeSet::new();
    let mut replay_labels = 0;
    let mut passed = 0;
    for target in previous.iter().chain(lessons.iter().flatten()) {
        distinct.insert(crate::elastic_ngram_paged_sha::sha256(target));
        let r = loaded.recall(target).unwrap();
        assert_eq!(r.counts.exam_comparisons, DOMAIN);
        assert!(r.counts.labels <= LIMIT);
        replay_labels += r.counts.labels;
        passed += usize::from(matches!(r.outcome, Outcome::Exact(_)));
    }
    println!(
        "two {extended:?}, passed {passed}, replay labels {replay_labels}, stored {}, bytes {}",
        loaded.rule_count(),
        bytes.len()
    );
    println!("Seven blocks, {} distinct references", distinct.len());
    assert_eq!(extended.totals(), [9, 351, 0, 0, 7914, 124, 8]);
    assert_eq!(
        (passed, replay_labels, loaded.rule_count(), bytes.len()),
        (2520, 20250, 68, 6268)
    );
    assert_eq!(loaded.snapshot(), (bytes, digest));
}

#[test]
fn shared_transcript_and_single_hidden_exam() {
    let bank = Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    };
    let mut memory = Memory::new(&bank);
    for k in 0..5 {
        let target = domain(|a, b| {
            let (inner, outer) = rule(k, u16::from_be_bytes([a, b]));
            if outer {
                3
            } else {
                u8::from(inner)
            }
        });
        let before = memory.snapshot();
        let mut seen = std::collections::BTreeSet::new();
        let p = memory.propose_mixed(
            &[],
            None,
            |at| {
                let [a, b] = at.to_be_bytes();
                assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
                assert!(seen.insert(at));
                target[usize::from(at)]
            },
            DEFAULT,
        );
        assert!(matches!(p.choice, Selection::Nominated(_)), "rule {k}");
        assert_eq!(p.counts.labels, seen.len());
        assert_eq!(p.counts.exam_comparisons, 0);
        assert!(seen.len() <= adaptive::TOTAL_LIMIT);
        assert_eq!(p.expansion.is_some(), k != 1);
        let mut corrupted = target.clone();
        corrupted[0] = 255;
        let bad = memory.study_mixed(&corrupted).unwrap();
        assert_eq!(bad.decision.action, Action::Refuted);
        assert_eq!(bad.decision.result.counts.labels, seen.len());
        assert_eq!(bad.decision.result.counts.exam_comparisons, 1);
        assert_eq!(memory.snapshot(), before);
        let good = memory.study_mixed(&target).unwrap();
        assert_eq!(good.decision.action, Action::Learned);
        assert_eq!(good.decision.result.counts.labels, seen.len());
        assert_eq!(
            memory.study_mixed(&target).unwrap().decision.action,
            Action::Reused
        );
    }
    assert_eq!(memory.rule_count(), 5);
}

#[test]
fn abstention_has_no_side_effects() {
    let mut tables = vec![vec![0; DOMAIN]; TASKS];
    tables[1][0] = 1;
    let bank = Bank { tables };
    let mut memory = Memory::new(&bank);
    let before = memory.snapshot();
    assert!(memory.study_mixed(&[0; 32]).is_err());
    let r = memory.study_mixed(&vec![0; DOMAIN]).unwrap();
    assert_eq!(r.decision.action, Action::Unresolved);
    assert!(r.expansion.is_none());
    assert_eq!(r.decision.result.counts.exam_comparisons, 0);
    assert_eq!(memory.snapshot(), before);

    // With distinct leaves the very first answer can refute all assignments.
    let distinct = Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    };
    let mut memory = Memory::new(&distinct);
    let before = memory.snapshot();
    let outside = memory.study_mixed(&vec![255; DOMAIN]).unwrap();
    assert_eq!(outside.decision.action, Action::Outside);
    assert!(outside.expansion.is_some());
    assert_eq!(outside.decision.result.counts.exam_comparisons, 0);
    assert_eq!(memory.snapshot(), before);
}

#[test]
fn minimal_positive_probe_distinguishes_parity_from_a_product() {
    let bank = verified_fixture();
    let lessons = panels(1, false);
    let mut memory = Memory::new(&bank);
    for panel in &lessons[1..] {
        assert_eq!(
            memory.study_mixed(&panel[0]).unwrap().decision.action,
            Action::Learned
        );
    }
    let before = memory.snapshot();
    let t = &lessons[0][0];
    let deletion_only = memory
        .run_mixed(
            None,
            t,
            Probing {
                limit: 8,
                hints: Hints::Deletions,
            },
        )
        .unwrap();
    assert_eq!(deletion_only.decision.action, Action::Refuted);
    assert_eq!(memory.snapshot(), before);
    let result = memory.study_mixed(t).unwrap();
    assert!(result.expansion.is_some());
    assert_eq!(result.decision.action, Action::Learned);
}

mod notebook;

mod novelty;

mod automatic;
