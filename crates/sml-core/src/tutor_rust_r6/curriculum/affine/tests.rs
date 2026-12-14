use super::super::{induce, prior_oracle as op, Goal, TRAIN_MARKER};
use super::*;
use crate::{tutor_rust_r2 as r2, tutor_rust_r3 as r3, tutor_rust_r6 as r6};
use std::collections::BTreeSet;

pub(super) fn domain(f: impl Fn(u8, u8) -> u8) -> Vec<u8> {
    (0..=u16::MAX)
        .map(|p| {
            let [a, b] = p.to_be_bytes();
            f(a, b)
        })
        .collect()
}

pub(super) fn verified_fixture() -> Bank {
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

#[test]
fn partial_linear_systems_match_brute_force_including_contradictions() {
    // All partial labelings of a three-bit domain, with 16 affine functions.
    let predict = |w: u128, x: u128| (w & (8 | x)).count_ones() % 2 == 1;
    for mut id in 0..3u32.pow(8) {
        let mut s = System::default();
        let mut solutions: Vec<_> = (0..16).collect();
        for x in 0..8 {
            let code = id % 3;
            id /= 3;
            if code == 0 {
                continue;
            }
            let y = code == 2;
            solutions.retain(|&w| predict(w, x) == y);
            assert_eq!(s.observe(8 | x, y), !solutions.is_empty());
            if solutions.is_empty() {
                break;
            }
        }
        if solutions.is_empty() {
            continue;
        }
        assert!(solutions.contains(&s.solution()));
        for x in 0..8 {
            let y = predict(solutions[0], x);
            let fixed = solutions.iter().all(|&w| predict(w, x) == y);
            assert_eq!(s.forced(8 | x), fixed.then_some(y));
        }
    }
}

#[test]
fn coincident_outputs_do_not_invent_constraints() {
    let mut c = Candidate {
        product: 0,
        guard: Guard { bit: 1, set: true },
        leaves: [0, 1, 2],
        system: System::default(),
    };
    assert!(c.update(2, &[5, 5, 7, 9], 5));
    assert_eq!(c.system.rank, 0);
    assert_eq!(c.outputs(2, &[5, 6, 7, 9]), [5, 6]);
    assert!(c.update(2, &[5, 6, 7, 9], 6));
    assert_eq!(c.outputs(2, &[5, 6, 7, 9]), [6, 6]);
    assert!(!c.update(2, &[5, 6, 7, 9], 5));
    assert!(!c.update(3, &[5, 6, 7, 9], 6));
}

#[test]
fn no_hidden_labels_no_retries_and_no_acceptance_after_a_hidden_error() {
    let bank = Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    };
    assert!(bank.learn(&[0; 32]).is_err());
    let mut reference = domain(|a, b| if a & 128 == 0 { 2 } else { (b ^ (a >> 1)) & 1 });
    let mut queried = BTreeSet::new();
    let mut counts = Counts::default();
    let selection = select(
        &bank.tables,
        candidates(None),
        LIMIT,
        |p| {
            let [a, b] = p.to_be_bytes();
            assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
            assert!(queried.insert(p));
            reference[usize::from(p)]
        },
        &mut counts,
    );
    assert!(matches!(selection, Selection::Nominated(_)));
    assert_eq!(counts.labels, queried.len());
    assert!(matches!(
        select(
            &bank.tables,
            candidates(None),
            0,
            |_| panic!(),
            &mut Counts::default()
        ),
        Selection::Unresolved
    ));
    let good = bank.learn(&reference).unwrap();
    assert!(matches!(good.outcome, Outcome::Exact(_)));
    let (a, b) = TRAIN[0];
    let hidden = usize::from(u16::from_be_bytes([a, b]));
    reference[hidden] = 255;
    let bad = bank.learn(&reference).unwrap();
    assert!(matches!(bad.outcome, Outcome::Refuted));
    assert_eq!(bad.counts.labels, good.counts.labels);
    assert_eq!(bad.counts.exam_comparisons, hidden + 1);
}

pub(super) fn branches(
    inner: impl Fn(u8, u8) -> bool,
    outer: impl Fn(u8, u8) -> bool,
) -> Vec<Vec<u8>> {
    let mut targets = Vec::new();
    for i in 0..TASKS {
        for j in 0..TASKS {
            for k in 0..TASKS {
                if i == j || j == k {
                    continue;
                }
                targets.push(domain(|a, b| {
                    let child = if outer(a, b) {
                        k
                    } else if inner(a, b) {
                        i
                    } else {
                        j
                    };
                    op(child, a, b)
                }));
            }
        }
    }
    targets
}

#[derive(Default, Debug)]
struct Panel {
    outcomes: [usize; 4],
    labels: usize,
    max: usize,
    inspected: usize,
    exams: usize,
}

fn panel(bank: &Bank, targets: &[Vec<u8>], prior: Option<&Prepared>) -> Panel {
    let mut totals = Panel::default();
    for t in targets {
        let report = match prior {
            Some(p) => bank.rebind(p, t),
            None => bank.learn(t),
        }
        .unwrap();
        let c = report.counts;
        assert_eq!(c.initial_systems, if prior.is_some() { 48 } else { 768 });
        assert_eq!(
            c.cached_exam_routes,
            if prior.is_some() {
                c.exam_comparisons
            } else {
                0
            }
        );
        totals.labels += c.labels;
        totals.max = totals.max.max(c.labels);
        totals.inspected += c.coordinates_inspected;
        totals.exams += c.exam_comparisons;
        let outcome = match report.outcome {
            Outcome::Exact(skill) => {
                assert_eq!(c.exam_comparisons, DOMAIN);
                if let Some(p) = prior {
                    assert_eq!(skill.predicate(), p.predicate);
                }
                assert_eq!(&domain(|a, b| skill.predict(a, b)), t);
                0
            }
            Outcome::Outside => 1,
            Outcome::Unresolved => 2,
            Outcome::Refuted => 3,
        };
        totals.outcomes[outcome] += 1;
    }
    totals
}

#[test]
fn learn_parity_freeze_then_rebind_and_reject_negative_controls() {
    let bank = verified_fixture();
    let odd = |_: u8, b: u8| b & 1 != 0;
    let targets = branches(|a, _| (a & 7).count_ones() % 2 == 1, odd);
    let first = bank.learn(&targets[0]).unwrap();
    println!("first {:?}", first.counts);
    let Outcome::Exact(skill) = first.outcome else {
        panic!("first target unresolved")
    };
    let prior = skill.predicate();
    assert_eq!(first.counts.labels, 24);
    assert_eq!(first.counts.exam_comparisons, DOMAIN);
    assert_eq!(domain(|a, b| skill.predict(a, b)), targets[0]);
    let prepared = prior.prepare();
    assert_eq!(prepared.routes.len(), 16_384);
    println!("prior {prior:?}");
    let cold = panel(&bank, &targets[1..], None);
    let warm = panel(&bank, &targets[1..], Some(&prepared));
    println!("parity3 cold={cold:?} warm={warm:?}");
    let shifted = branches(
        |a, b| ((a & 0xa5).count_ones() + (b & 0x93).count_ones()) % 2 == 0,
        |_, b| b & 64 == 0,
    );
    let mixed = panel(&bank, &shifted, None);
    let stale = panel(&bank, &shifted, Some(&prepared));
    println!("mixed={mixed:?} stale={stale:?}");
    let nonlinear = branches(|a, _| a & 3 == 3, odd);
    let rejected = panel(&bank, &nonlinear, None);
    println!("nonlinear={rejected:?}");
    let distinct: BTreeSet<_> = targets.iter().chain(&shifted).chain(&nonlinear).collect();
    assert_eq!(distinct.len(), 108);
    assert_eq!(prior.mask(), 0x0700);
    assert_eq!(cold.outcomes, [35, 0, 0, 0]);
    assert_eq!(warm.outcomes, [35, 0, 0, 0]);
    assert_eq!(mixed.outcomes, [36, 0, 0, 0]);
    assert_eq!(stale.outcomes, [0, 36, 0, 0]);
    assert_eq!(rejected.outcomes, [0, 0, 0, 36]);
    let costs = |p: Panel| [p.labels, p.max, p.inspected, p.exams];
    assert_eq!(costs(cold), [776, 24, 1939, 35 * DOMAIN]);
    assert_eq!(costs(warm), [105, 3, 105, 35 * DOMAIN]);
    assert_eq!(costs(mixed), [827, 36, 2844, 36 * DOMAIN]);
    assert_eq!(costs(stale), [108, 3, 108, 0]);
    assert_eq!(costs(rejected), [788, 23, 1992, 168]);
}

#[test]
fn all_guard_positions_and_directions_work_with_dense_masks() {
    let bank = Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    };
    for bit in 0..16 {
        let flag = 1u16 << bit;
        for set in [false, true] {
            let t = domain(|a, b| {
                let p = u16::from_be_bytes([a, b]);
                if (p & flag != 0) == set {
                    3
                } else {
                    (p.count_ones() % 2) as u8
                }
            });
            let Outcome::Exact(skill) = bank.learn(&t).unwrap().outcome else {
                panic!("bit {bit} set {set}")
            };
            let predicate = skill.predicate();
            assert_eq!(predicate.guard, Guard { bit: flag, set });
            assert_eq!(predicate.mask(), !flag);
            let prepared = predicate.prepare();
            for p in 0..=u16::MAX {
                let [a, b] = p.to_be_bytes();
                assert_eq!(prepared.region(usize::from(p)), predicate.region(a, b));
            }
            let mut corrupted = t.clone();
            let (a, b) = TRAIN[0];
            corrupted[usize::from(u16::from_be_bytes([a, b]))] = 255;
            assert!(matches!(
                bank.rebind(&prepared, &corrupted).unwrap().outcome,
                Outcome::Refuted
            ));
        }
    }
}
