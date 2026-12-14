use super::super::{induce, prior_oracle as op, Goal, TRAIN, TRAIN_MARKER};
use super::*;
use crate::{tutor_rust_r2 as r2, tutor_rust_r3 as r3, tutor_rust_r6 as r6};
use std::collections::BTreeSet;

fn domain(f: impl Fn(u8, u8) -> u8) -> Vec<u8> {
    (0..=u16::MAX)
        .map(|p| {
            let [a, b] = p.to_be_bytes();
            f(a, b)
        })
        .collect()
}

fn constants() -> Bank {
    Bank {
        tables: (0..TASKS).map(|i| vec![i as u8; DOMAIN]).collect(),
    }
}

#[test]
fn rejects_partial_references_and_rechecks_even_the_last_byte() {
    let bank = constants();
    let mut t = vec![0; DOMAIN];
    assert!(bank.reconstruct(&t[1..]).is_err());
    assert!(bank.reconstruct(&vec![0; DOMAIN + 1]).is_err());
    let a = bank.reconstruct(&t).unwrap();
    assert!(matches!(a.outcome, Outcome::Exact(_)));
    assert_eq!((a.labels, a.comparisons), (SEEDS, DOMAIN));
    t[DOMAIN - 1] = 255;
    let b = bank.run(&t, MAX_NODES, SEEDS).unwrap();
    assert!(matches!(b.outcome, Outcome::Limit));
    assert_eq!((b.labels, b.comparisons), (SEEDS, DOMAIN));
    let c = bank.reconstruct(&t).unwrap();
    assert!(matches!(c.outcome, Outcome::Inconsistent));
    assert_eq!((c.labels, c.comparisons), (SEEDS + 1, DOMAIN));
}

#[test]
fn both_nesting_directions_and_the_high_evidence_bit_are_live() {
    let bank = constants();
    for odd in [false, true] {
        let target = domain(|a, b| {
            if (b & 1 != 0) == odd {
                u8::from(a < b)
            } else {
                2
            }
        });
        assert!(matches!(
            bank.run(&target, 1, 64).unwrap().outcome,
            Outcome::Inconsistent
        ));
        let Outcome::Exact(router) = bank.reconstruct(&target).unwrap().outcome else {
            panic!()
        };
        assert_eq!(domain(|a, b| router.predict(a, b)), target);
    }
    let mut e = Evidence::default();
    for p in 0..63 {
        e.add(p, 0, &bank);
    }
    assert!(matches!(e.fit(MAX_NODES), Some(Tree::Leaf(0))));
    e.add(63, 255, &bank);
    assert_eq!(e.used, u64::MAX);
    assert!(e.fit(MAX_NODES).is_none());
}

#[test]
fn minimum_size_agrees_with_independent_truth_table_enumeration() {
    // At a=255 and b=0..7, only the low three b bits vary.
    // Enumerate all truth tables bottom-up, independently of solve().
    let mut reachable = vec![BTreeSet::from([0u8, 255])];
    for n in 1..=MAX_NODES {
        let mut next = reachable[n - 1].clone();
        for left in 0..n {
            for &a in &reachable[left] {
                for &b in &reachable[n - 1 - left] {
                    for mask in [0xaa, 0xcc, 0xf0] {
                        next.insert((a & !mask) | (b & mask));
                    }
                }
            }
        }
        reachable.push(next);
    }
    let bank = constants();
    for truth in 0u8..=255 {
        let mut e = Evidence::default();
        for b in 0..8 {
            e.add(0xff00 + b, (truth >> b) & 1, &bank);
        }
        let expected = reachable.iter().position(|set| set.contains(&truth));
        let tree = e.fit(MAX_NODES);
        assert_eq!(tree.as_ref().map(Tree::nodes), expected);
        if let Some(tree) = tree {
            for b in 0..8 {
                assert_eq!(tree.select(0xff00 + b), usize::from((truth >> b) & 1));
            }
        }
    }
}

fn verified_fixture() -> Bank {
    let r2 = r2::induce(&r2::fixture()).unwrap();
    let r3 = r3::induce(&r2, &r3::fixture()).unwrap();
    let r6 = r6::induce(&r2, &r3, &r6::fixture()).unwrap();
    let banks = Goal::ALL.map(|goal| {
        let mut train = format!("{TRAIN_MARKER}\n{}\n", goal.id());
        for (a, b) in TRAIN {
            train.push_str(&format!("0|{a}|{b}|{}\n", goal.expected(a, b)));
        }
        induce(goal, &r2, &r3, &r6, &train).unwrap()
    });
    let banks = banks.each_ref().map(String::as_str);
    assert!(Bank::restore(&r2, &r3, &r6, [banks[1], banks[0], banks[2]]).is_err());
    Bank::restore(&r2, &r3, &r6, banks).unwrap()
}

fn branches(inner: impl Fn(u8, u8) -> bool) -> BTreeSet<Vec<u8>> {
    let mut targets = BTreeSet::new();
    for i in 0..TASKS {
        for j in 0..TASKS {
            for k in 0..TASKS {
                if i == j || j == k {
                    continue;
                }
                let t = domain(|a, b| {
                    let child = if b & 1 != 0 {
                        k
                    } else if inner(a, b) {
                        i
                    } else {
                        j
                    };
                    op(child, a, b)
                });
                assert!(targets.insert(t));
            }
        }
    }
    targets
}

fn loops() -> BTreeSet<Vec<u8>> {
    (0..TASKS)
        .map(|i| {
            domain(|a, b| {
                let mut x = a;
                for _ in 0..3 {
                    x = op(i, x, b);
                    if x < b {
                        break;
                    }
                }
                x
            })
        })
        .collect()
}

#[test]
fn reconstruct_verified_branches_and_challenge_with_parity_and_loops() {
    let bank = verified_fixture();
    let mut seen = BTreeSet::new();
    for (name, targets, minimum, seeded, totals) in [
        ("nested", branches(|a, b| a < b), 2, 0, (366, 11, 2_380_986)),
        (
            "bit4",
            branches(|a, _| a & 16 == 0),
            2,
            30,
            (294, 9, 2_359_326),
        ),
        (
            "xor",
            branches(|a, _| (a & 3).count_ones() == 1),
            4,
            0,
            (495, 15, 2_388_423),
        ),
        (
            "parity3",
            branches(|a, _| (a & 7).count_ones() % 2 == 1),
            usize::MAX,
            0,
            (608, 19, 67_570),
        ),
        ("loop", loops(), usize::MAX, 0, (32, 8, 0)),
    ] {
        for (nodes, limit) in [(1, 64), (2, 64), (3, 64), (4, SEEDS), (4, 64)] {
            let mut outcomes = [0; 3];
            let mut labels = 0;
            let mut max_labels = 0;
            let mut comparisons = 0;
            for t in &targets {
                let report = if nodes == MAX_NODES && limit == 64 {
                    bank.reconstruct(t)
                } else {
                    bank.run(t, nodes, limit)
                }
                .unwrap();
                labels += report.labels;
                max_labels = max_labels.max(report.labels);
                comparisons += report.comparisons;
                match report.outcome {
                    Outcome::Exact(router) => {
                        assert_eq!(&domain(|a, b| router.predict(a, b)), t);
                        assert_eq!(router.nodes(), minimum);
                        outcomes[0] += 1;
                    }
                    Outcome::Inconsistent => outcomes[1] += 1,
                    Outcome::Limit => outcomes[2] += 1,
                }
            }
            let n = targets.len();
            let expected = if limit == SEEDS && name != "loop" {
                [seeded, 0, n - seeded]
            } else if nodes < minimum {
                [0, n, 0]
            } else {
                [n, 0, 0]
            };
            assert_eq!(outcomes, expected, "{name} nodes={nodes} limit={limit}");
            if nodes == MAX_NODES && limit == 64 {
                assert_eq!((labels, max_labels, comparisons), totals);
            }
            println!("{name} nodes={nodes} limit={limit} outcomes={outcomes:?} labels={labels} max={max_labels} comparisons={comparisons}");
        }
        assert!(seen.is_disjoint(&targets));
        seen.extend(targets);
    }
    assert_eq!(seen.len(), 148);
}
