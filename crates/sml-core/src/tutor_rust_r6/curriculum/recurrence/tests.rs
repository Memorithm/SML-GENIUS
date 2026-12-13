use super::super::{induce, prior_oracle as op, Goal, Temp, TRAIN, TRAIN_MARKER};
use super::*;
use crate::{tutor_rust_r2 as r2, tutor_rust_r3 as r3, tutor_rust_r6 as r6};
use std::collections::BTreeSet;
use std::fs;

fn domain(f: impl Fn(u8, u8) -> u8) -> Vec<u8> {
    (0..=u16::MAX)
        .map(|p| {
            let [a, b] = p.to_be_bytes();
            f(a, b)
        })
        .collect()
}

// Direct expansion independent of Rule::apply and the native tables.
fn target(i: usize, a: u8, b: u8) -> u8 {
    let x = op(i, a, b);
    if x < b {
        return x;
    }
    let y = op(i, x, b);
    if y < b {
        y
    } else {
        op(i, y, b)
    }
}

fn memory() -> LoopMemory {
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
    assert!(LoopMemory::new(&r2, &r3, &r6, [banks[1], banks[0], banks[2]]).is_err());
    LoopMemory::new(&r2, &r3, &r6, banks).unwrap()
}

fn check_report(report: Report<'_>, t: &[u8], totals: &mut Counts) {
    let skill = report.skill.expect("expected exact recovery");
    assert_eq!(domain(|a, b| skill.predict(a, b)), t);
    let c = report.counts;
    assert!(c.exam_comparisons >= DOMAIN);
    totals.candidates += c.candidates;
    totals.labels += c.labels;
    totals.selection_predictions += c.selection_predictions;
    totals.exam_comparisons += c.exam_comparisons;
}

#[test]
fn disk_roundtrip_then_transfer_to_all_ordered_suffixes() {
    let targets: Vec<_> = (0..TASKS).map(|i| domain(|a, b| target(i, a, b))).collect();
    let references: Vec<_> = targets.iter().map(Vec::as_slice).collect();
    let temp = Temp::new().unwrap();
    let path = temp.0.join("rules.bin");
    let mut learning = Counts::default();
    {
        let mut m = memory();
        for (i, t) in targets.iter().enumerate() {
            let r = m.learn(t).unwrap();
            assert_eq!(
                r.skill.as_ref().unwrap().program.rule.bytes(),
                [i as u8, 3, 1]
            );
            check_report(r, t, &mut learning);
        }
        let bytes = m.snapshot();
        assert_eq!(bytes.len(), 16);
        assert!(m.learn(&targets[0]).unwrap().skill.is_some());
        assert!(m.learn(&domain(|a, b| op(0, a, b))).is_err());
        assert_eq!(m.snapshot(), bytes);
        fs::write(&path, bytes).unwrap();
    }

    let mut m = memory();
    let bytes = fs::read(path).unwrap();
    let mut swapped = references.clone();
    swapped.swap(2, 3);
    assert!(m.reload(&bytes, &swapped).is_err());
    assert!(m.recall(0).is_none());
    m.reload(&bytes, &references).unwrap();
    assert!(m.reload(MAGIC, &[]).is_err());
    assert_eq!(m.snapshot(), bytes);
    assert!(m.recall(TASKS).is_none());

    let mut cold = Counts::default();
    let mut warm = Counts::default();
    let mut fallback = Counts::default();
    let mut seen: BTreeSet<_> = targets.iter().cloned().collect();
    let mut direct = 0;
    for i in 0..TASKS {
        // Omit exactly the required loop. Reuse the immutable verified
        // tables, then restore and validate the other three records.
        let mut partial = LoopMemory {
            tables: m.tables.clone(),
            saved: vec![],
        };
        let mut reduced = bytes.clone();
        reduced.drain(4 + 3 * i..7 + 3 * i);
        let mut refs = references.clone();
        refs.remove(i);
        partial.reload(&reduced, &refs).unwrap();
        for j in 0..TASKS {
            let t = domain(|a, b| op(j, target(i, a, b), b));
            assert!(seen.insert(t.clone()));
            check_report(m.transfer_from_scratch(&t).unwrap(), &t, &mut cold);
            check_report(m.transfer(&t).unwrap(), &t, &mut warm);
            assert!(partial.transfer_saved_only(&t).unwrap().skill.is_none());
            check_report(partial.transfer(&t).unwrap(), &t, &mut fallback);
            let bare = rules().map(|rule| Program { rule, then: None }).collect();
            direct += usize::from(search(&m.tables, bare, &t).unwrap().skill.is_some());
        }
        assert_eq!(partial.snapshot(), reduced);
    }
    for (i, t) in targets.iter().enumerate() {
        let skill = m.recall(i).unwrap();
        assert_eq!(&domain(|a, b| skill.predict(a, b)), t);
    }
    assert_eq!(m.snapshot(), bytes);
    assert_eq!(seen.len(), 20);
    println!(
        "learning={learning:?} cold={cold:?} warm={warm:?} fallback={fallback:?} direct={direct}"
    );
    assert_eq!(direct, 0);
    let panel = |c: Counts| {
        [
            c.candidates,
            c.labels,
            c.selection_predictions,
            c.exam_comparisons,
        ]
    };
    assert_eq!(panel(learning), [1024, 60, 1549, 262_156]);
    assert_eq!(panel(cold), [16_384, 330, 21_766, 1_048_584]);
    assert_eq!(panel(warm), [256, 26, 284, 1_048_576]);
    assert_eq!(panel(fallback), [16_384, 330, 21_760, 1_048_592]);

    // R7q's other unsolved family remains a negative control. Even the
    // broader composition search must abstain on these 36 references.
    let mut negatives = BTreeSet::new();
    for i in 0..TASKS {
        for j in 0..TASKS {
            for k in 0..TASKS {
                if i == j || j == k {
                    continue;
                }
                let t = domain(|a, b| {
                    let child = if b & 1 != 0 {
                        k
                    } else if (a & 7).count_ones() % 2 == 1 {
                        i
                    } else {
                        j
                    };
                    op(child, a, b)
                });
                assert!(m.learn(&t).unwrap().skill.is_none());
                assert!(m.transfer(&t).unwrap().skill.is_none());
                assert!(negatives.insert(t));
            }
        }
    }
    assert_eq!(negatives.len(), 36);
    assert!(negatives.is_disjoint(&seen));
    assert_eq!(m.snapshot(), bytes);
}

fn toy() -> LoopMemory {
    LoopMemory {
        tables: vec![
            domain(|x, _| x.wrapping_add(1)),
            domain(|x, _| x.wrapping_sub(1)),
            domain(|x, _| x ^ 8),
            domain(|x, _| x.rotate_left(1)),
        ],
        saved: vec![],
    }
}

#[test]
fn malformed_or_wrong_records_do_not_partly_install() {
    let mut m = toy();
    let first = domain(|a, _| a.wrapping_add(1));
    let second = domain(|a, _| a.wrapping_sub(1));
    let good = b"R7r1\x00\x01\x00\x01\x01\x00";
    for i in 0..good.len() {
        let mut bad = *good;
        bad[i] = 255;
        assert!(m.reload(&bad, &[&first, &second]).is_err());
        assert!(m.reload(&good[..i], &[&first, &second]).is_err());
        assert_eq!(m.snapshot(), MAGIC);
    }
    assert!(m.reload(good, &[&first, &second[1..]]).is_err());
    assert!(m.reload(good, &[&first]).is_err());
    let mut wrong = second.clone();
    wrong[DOMAIN - 1] ^= 1;
    assert!(m.reload(good, &[&first, &wrong]).is_err());
    assert!(m.learn(&wrong).unwrap().skill.is_none());
    assert!(m.transfer_saved_only(&first).unwrap().skill.is_none());
    assert_eq!(
        m.transfer(&first).unwrap().counts,
        m.transfer_from_scratch(&first).unwrap().counts
    );
    assert!(m.transfer_from_scratch(&first[1..]).is_err());
    assert!(m.learn(&[0; 32]).is_err());
    assert_eq!(m.snapshot(), MAGIC);
    m.reload(good, &[&first, &second]).unwrap();
    assert_eq!(m.snapshot(), good);
}

#[test]
fn aliases_cannot_consume_two_slots_after_reload() {
    let mut m = toy();
    // Applying XOR 8 once and applying it three times agree everywhere.
    let t = domain(|a, _| a ^ 8);
    let alias = b"R7r1\x02\x03\x00";
    let both = b"R7r1\x02\x03\x00\x02\x01\x00";
    assert!(m.reload(both, &[&t, &t]).is_err());
    m.reload(alias, &[&t]).unwrap();
    assert!(m.learn(&t).unwrap().skill.is_some());
    assert_eq!(m.snapshot(), alias);
}

#[test]
fn bit_polarity_equality_and_nonstandard_cap_are_learnable() {
    let mut m = toy();
    for target in [
        domain(|a, b| {
            let mut x = a;
            for _ in 0..4 {
                x = x.wrapping_add(1);
                if x == b {
                    break;
                }
            }
            x
        }),
        domain(|a, _| {
            let x = a.wrapping_sub(1);
            if x & 128 == 0 {
                x
            } else {
                x.wrapping_sub(1)
            }
        }),
        domain(|a, _| {
            let x = a.wrapping_add(1);
            if x & 8 != 0 {
                x
            } else {
                x.wrapping_add(1)
            }
        }),
    ] {
        check_report(m.learn(&target).unwrap(), &target, &mut Counts::default());
    }
    assert_eq!(m.saved.len(), 3);
}
