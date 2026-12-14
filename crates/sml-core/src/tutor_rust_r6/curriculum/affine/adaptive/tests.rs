use super::super::tests::{branches, domain, verified_fixture};
use super::*;
use std::collections::BTreeSet;

fn toy() -> Bank {
    Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    }
}

#[test]
fn product_layout_matches_all_original_pairs_and_guard_positions() {
    for guard in 0..16 {
        let g = Guard {
            bit: 1 << guard,
            set: true,
        };
        let mut codes = BTreeSet::new();
        for high in 0..16 {
            for low in 0..high {
                if high == guard || low == guard {
                    continue;
                }
                let p = (1 << low) | (1 << high);
                let weights = g.products(p);
                assert_eq!(weights.count_ones(), 1);
                assert_eq!(weights, g.products(p | g.bit));
                assert_eq!(
                    Predicate {
                        guard: g,
                        weights,
                        product: 0
                    }
                    .interactions(),
                    vec![(low, high)]
                );
                assert!(codes.insert(weights));
            }
        }
        assert_eq!(codes.len(), 105);
        assert_eq!(g.products(u16::MAX), (1 << QUADRATIC) - (1 << LINEAR));
    }
}

#[test]
fn selection_queries_are_distinct_and_hidden_errors_cannot_trigger_expansion() {
    let bank = toy();
    let mut t = domain(|a, b| if b & 1 != 0 { 3 } else { u8::from(a & 3 == 3) });
    let mut seen = BTreeSet::new();
    let (choice, trace, counts) = Lesson::new(&bank, |p| {
        let [a, b] = p.to_be_bytes();
        assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
        assert!(seen.insert(p));
        t[usize::from(p)]
    })
    .choose();
    println!("single {trace:?} {counts:?}");
    assert!(matches!(choice, Selection::Nominated(_)));
    assert_eq!(counts.labels, seen.len());
    assert_eq!(counts.exam_comparisons, 0);
    assert!(trace.single.is_some() && trace.full.is_none());
    let (a, b) = TRAIN[0];
    let hidden = usize::from(u16::from_be_bytes([a, b]));
    t[hidden] = 255;
    let failed = bank.learn_adaptive(&t).unwrap();
    assert!(matches!(failed.result.outcome, Outcome::Refuted));
    assert_eq!(failed.result.counts.exam_comparisons, hidden + 1);
    assert_eq!(failed.result.counts.labels, seen.len());

    let mut linear = domain(|a, b| if b & 1 != 0 { 3 } else { a & 1 });
    linear[hidden] = 255;
    let failed = bank.learn_adaptive(&linear).unwrap();
    assert_eq!(failed.trace.affine.decision, Decision::Nominate);
    assert!(failed.trace.single.is_none());
    assert!(matches!(failed.result.outcome, Outcome::Refuted));
    assert!(bank.learn_adaptive(&linear[1..]).is_err());
}

#[test]
fn empty_and_undecided_pools_cannot_nominate() {
    let bank = toy();
    let r = bank.learn_adaptive(&vec![255; DOMAIN]).unwrap();
    assert!(matches!(r.result.outcome, Outcome::Outside));
    assert_eq!(r.trace.affine.decision, Decision::NoFit);
    assert_eq!(r.trace.single.unwrap().decision, Decision::NoFit);
    assert_eq!(r.trace.full.unwrap().decision, Decision::NoFit);
    assert_eq!(r.result.counts.labels, 1);
    assert_eq!(r.result.counts.exam_comparisons, 0);

    let mut lesson = Lesson::new(&bank, |_| panic!("no budget"));
    let (choice, stage) = lesson.stage(candidates(None), 0, CHALLENGES);
    assert!(matches!(choice, Selection::Unresolved));
    assert_eq!(stage.decision, Decision::Undecided);
    assert!(lesson.pending.is_none());
    assert_eq!(lesson.counts.labels, 0);
}

#[test]
fn both_branches_are_needed_and_full_replay_never_requeries() {
    let bank = toy();
    // Regression from the first position sweep. The inner-only challenge
    // missed every positive example of the product on this target.
    let target = domain(|a, b| {
        if b & 2 != 0 {
            3
        } else {
            u8::from(a & 128 != 0 && b & 32 != 0)
        }
    });
    let mut fixed = Lesson::new(&bank, |p| target[usize::from(p)]);
    fixed.targeted = false;
    let (choice, _, counts) = fixed.choose();
    let rejected = bank.examine(&target, choice, None, counts);
    assert!(matches!(rejected.outcome, Outcome::Refuted));
    let recovered = bank.learn_adaptive(&target).unwrap();
    let Outcome::Exact(skill) = recovered.result.outcome else {
        panic!("missed product")
    };
    assert_eq!(skill.predicate().interactions(), [(5, 15)]);

    let mut seen = BTreeSet::new();
    let target = domain(|a, b| {
        if b & 1 != 0 {
            3
        } else {
            u8::from((a & 3 == 3) ^ (a & 12 == 12))
        }
    });
    let (choice, trace, counts) = Lesson::new(&bank, |p| {
        let [a, b] = p.to_be_bytes();
        assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
        assert!(seen.insert(p));
        target[usize::from(p)]
    })
    .choose();
    assert_eq!(counts.labels, seen.len());
    assert_eq!(trace.full.unwrap().decision, Decision::Nominate);
    let result = bank.examine(&target, choice, None, counts);
    assert!(matches!(result.outcome, Outcome::Exact(_)));
}

#[derive(Default, Debug)]
struct Panel {
    stages: [usize; 3],
    outcomes: [usize; 4],
    labels: [usize; 3],
    max_labels: usize,
    exams: usize,
    direct_labels: usize,
    direct_exact: usize,
    rebind_labels: usize,
}

#[test]
fn automatic_degree_selection_on_verified_operations() {
    let bank = verified_fixture();
    let odd = |_: u8, b: u8| b & 1 != 0;
    let mut distinct = BTreeSet::new();
    for (name, targets) in [
        (
            "affine",
            branches(|a, _| (a & 7).count_ones() % 2 == 1, odd),
        ),
        ("and", branches(|a, _| a & 3 == 3, odd)),
        (
            "mixed",
            branches(
                |a, b| ((a & 8 != 0) && (b & 2 != 0)) ^ (a & 0x81 == 0x81) ^ (b & 32 != 0),
                |_, b| b & 64 == 0,
            ),
        ),
        ("cubic", branches(|a, _| a & 7 == 7, odd)),
    ] {
        let mut stats = Panel::default();
        let mut prior = None;
        for t in targets {
            let mut direct = Lesson::new(&bank, |p| t[usize::from(p)]);
            let pool = direct.quadratic_pool();
            let (choice, _) = direct.stage(pool, TOTAL_LIMIT, 0);
            let baseline = bank.examine(&t, choice, None, direct.counts);
            stats.direct_exact += usize::from(matches!(baseline.outcome, Outcome::Exact(_)));
            stats.direct_labels += baseline.counts.labels;

            let r = bank.learn_adaptive(&t).unwrap();
            let trace = r.trace;
            let c = r.result.counts;
            let mut charged = 0;
            for (i, stage) in [
                Some(&trace.affine),
                trace.single.as_ref(),
                trace.full.as_ref(),
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(stage) = stage {
                    stats.stages[i] += 1;
                    let count = stage.selection_labels + stage.challenge_labels;
                    charged += count;
                    stats.labels[i] += count;
                }
            }
            assert_eq!(charged, c.labels);
            assert!(c.labels <= TOTAL_LIMIT);
            stats.max_labels = stats.max_labels.max(c.labels);
            stats.exams += c.exam_comparisons;
            let result = match r.result.outcome {
                Outcome::Exact(skill) => {
                    assert_eq!(c.exam_comparisons, DOMAIN);
                    assert_eq!(domain(|a, b| skill.predict(a, b)), t);
                    let products = skill.predicate().interactions();
                    match name {
                        "affine" => assert!(products.is_empty()),
                        "and" => assert_eq!(products, [(8, 9)]),
                        "mixed" => assert_eq!(products, [(1, 11), (8, 15)]),
                        _ => panic!("unexpected exact nonlinear control"),
                    }
                    if let Some(cache) = &prior {
                        let rebound = bank.rebind(cache, &t).unwrap();
                        let Outcome::Exact(bound) = rebound.outcome else {
                            panic!("transfer failed")
                        };
                        assert_eq!(domain(|a, b| bound.predict(a, b)), t);
                        assert_eq!(rebound.counts.cached_exam_routes, DOMAIN);
                        stats.rebind_labels += rebound.counts.labels;
                    } else {
                        println!("{name} {:?} {trace:?}", skill.predicate().interactions());
                        prior = Some(skill.predicate().prepare());
                    }
                    0
                }
                Outcome::Outside => 1,
                Outcome::Unresolved => 2,
                Outcome::Refuted => 3,
            };
            stats.outcomes[result] += 1;
            assert!(distinct.insert(t));
        }
        println!("{name} {stats:?}");
        let expected = match name {
            "affine" => ([36, 0, 0], [1664, 0, 0], 48, 4580),
            "and" => ([36, 36, 0], [824, 588, 0], 41, 4568),
            "mixed" => ([36, 36, 36], [860, 142, 3554], 135, 4554),
            "cubic" => ([36, 36, 36], [939, 231, 3456], 134, 4626),
            _ => unreachable!(),
        };
        assert_eq!(
            (
                stats.stages,
                stats.labels,
                stats.max_labels,
                stats.direct_labels
            ),
            expected
        );
        if name == "cubic" {
            assert_eq!(stats.outcomes, [0, 0, 0, 36]);
            assert_eq!((stats.direct_exact, stats.exams), (0, 240));
        } else {
            assert_eq!(stats.outcomes, [36, 0, 0, 0]);
            assert_eq!(
                (stats.direct_exact, stats.exams, stats.rebind_labels),
                (36, 36 * DOMAIN, 105)
            );
        }
    }
    assert_eq!(distinct.len(), 144);
}

#[test]
#[ignore = "R7t complete single-pair position sweep on constant leaves"]
fn every_guard_pair_position() {
    let bank = toy();
    let mut totals = [0usize; 5]; // direct exact, adaptive exact, refused, direct and adaptive labels
    let mut worse = 0;
    let mut fixed = [0; 3];
    for g in 0..16 {
        let guard = 1u16 << g;
        for high in 1..16 {
            for low in 0..high {
                let pair = (1u16 << high) | (1u16 << low);
                if guard & pair != 0 {
                    continue;
                }
                let target = domain(|a, b| {
                    let p = u16::from_be_bytes([a, b]);
                    if p & guard != 0 {
                        3
                    } else {
                        u8::from(p & pair == pair)
                    }
                });
                let mut direct = Lesson::new(&bank, |p| target[usize::from(p)]);
                let pool = direct.quadratic_pool();
                let (choice, _) = direct.stage(pool, TOTAL_LIMIT, 0);
                let base = bank.examine(&target, choice, None, direct.counts);
                let mut control = Lesson::new(&bank, |p| target[usize::from(p)]);
                control.targeted = false;
                let (choice, _, counts) = control.choose();
                let initial = bank.examine(&target, choice, None, counts);
                fixed[0] += usize::from(matches!(initial.outcome, Outcome::Exact(_)));
                fixed[1] += usize::from(matches!(initial.outcome, Outcome::Refuted));
                fixed[2] += initial.counts.labels;
                let r = bank.learn_adaptive(&target).unwrap();
                totals[0] += usize::from(matches!(base.outcome, Outcome::Exact(_)));
                if let Outcome::Exact(skill) = r.result.outcome {
                    totals[1] += 1;
                    assert_eq!(skill.predicate().interactions(), [(low, high)]);
                } else {
                    println!(
                        "failure {g} {low} {high} {:?} {:?}",
                        r.trace, r.result.counts
                    );
                    totals[2] += 1;
                }
                totals[3] += base.counts.labels;
                totals[4] += r.result.counts.labels;
                worse += usize::from(base.counts.labels < r.result.counts.labels);
            }
        }
    }
    println!("guard sweep {totals:?} worse={worse} fixed={fixed:?}");
    assert_eq!(fixed, [1674, 6, 67986]);
    assert_eq!(totals, [1680, 1680, 0, 211146, 67865]);
    assert_eq!(worse, 0);
}

#[test]
#[ignore = "R7t opposite polarity and dense affine background"]
fn opposite_guard_and_dense_mask() {
    let bank = toy();
    let mut totals = [0usize; 4]; // exact, refuted, total labels, peak labels
    for g in 0..16 {
        let guard = 1u16 << g;
        for high in 1..16 {
            for low in 0..high {
                let pair = (1u16 << high) | (1u16 << low);
                if guard & pair != 0 {
                    continue;
                }
                let target = domain(|a, b| {
                    let p = u16::from_be_bytes([a, b]);
                    if p & guard == 0 {
                        1
                    } else {
                        let odd = (p & 0xa55a).count_ones() % 2 == 1;
                        2 + u8::from(odd ^ (p & pair == pair))
                    }
                });
                let r = bank.learn_adaptive(&target).unwrap();
                match r.result.outcome {
                    Outcome::Exact(skill) => {
                        totals[0] += 1;
                        assert_eq!(skill.predicate().mask(), 0xa55a & !guard);
                        assert_eq!(skill.predicate().interactions(), [(low, high)]);
                    }
                    Outcome::Refuted => totals[1] += 1,
                    _ => panic!("incomplete fit {g} {low} {high}"),
                }
                totals[2] += r.result.counts.labels;
                totals[3] = totals[3].max(r.result.counts.labels);
            }
        }
    }
    println!("opposite {totals:?}");
    assert_eq!(totals, [1680, 0, 67260, 50]);
}
