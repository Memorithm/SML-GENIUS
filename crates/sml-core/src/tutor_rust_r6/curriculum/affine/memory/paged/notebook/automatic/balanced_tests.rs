use super::*;
use std::collections::BTreeSet;

fn table(mut f: impl FnMut(u8, u8) -> u8) -> Vec<u8> {
    (0..=u16::MAX)
        .map(|p| {
            let [a, b] = p.to_be_bytes();
            f(a, b)
        })
        .collect()
}

fn constant_bank() -> Bank {
    Bank {
        tables: (0..TASKS).map(|op| vec![op as u8; DOMAIN]).collect(),
    }
}

fn lesson(mask: u8) -> Vec<u8> {
    table(|a, b| {
        if b & 1 != 0 {
            3
        } else {
            u8::from(a & mask == mask)
        }
    })
}

fn counted<'a>(
    book: &mut Notebook<'a>,
    key: u64,
    revision: usize,
    reference: &[u8],
) -> Observation<'a> {
    let mut seen = BTreeSet::new();
    let report = book
        .run(
            key,
            revision,
            reference,
            48,
            ObservationMode::Balanced,
            |p| {
                let [a, b] = p.to_be_bytes();
                assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
                assert!(seen.insert(p), "repeated teacher request {p}");
                reference[usize::from(p)]
            },
        )
        .unwrap();
    assert_eq!(report.result.counts.labels, seen.len());
    assert!(report.screening_labels <= seen.len() && seen.len() <= 192);
    assert!(report.result.counts.exam_comparisons <= DOMAIN);
    report
}

fn replay(book: &Notebook<'_>, key: u64, saved: &[Vec<u8>]) {
    assert_eq!(book.revision(key), saved.len());
    for (revision, reference) in saved.iter().enumerate() {
        let play = book.at(key, revision + 1).unwrap();
        for p in 0..=u16::MAX {
            let [a, b] = p.to_be_bytes();
            assert_eq!(
                play.predict(a, b),
                reference[usize::from(p)],
                "revision {} input {p}",
                revision + 1
            );
        }
    }
}

#[test]
fn balanced_screening_and_study_share_unique_teacher_requests() {
    let bank = constant_bank();
    let mut book = Notebook::new(&bank);
    let first = lesson(7);
    let next = lesson(15);
    book.study(41, 0, &first).unwrap();
    let report = counted(&mut book, 41, 1, &next);
    assert_eq!(report.route, Route::Study(Action::Learned));
    assert!(report.screening_labels > 0);
    assert!(report.screening_labels < report.result.counts.labels);
    assert_eq!(report.result.counts.exam_comparisons, DOMAIN);
    assert_eq!(book.revision_count(), 2);
    replay(&book, 41, &[first, next]);
}

#[test]
fn balanced_automatic_adapter_reaches_the_prefix_handoff() {
    let bank = Bank {
        tables: (0u8..4)
            .map(|op| table(|a, _| if a >> 6 == op.wrapping_sub(1) { op } else { 0 }))
            .collect(),
    };
    let parity = |op: u8, mask: u8| {
        table(|a, b| {
            if b & 1 == 0 && a >> 6 == op - 1 && (a & mask).count_ones() % 2 == 1 {
                op
            } else {
                0
            }
        })
    };
    let mut source = Notebook::new(&bank);
    assert_eq!(
        source
            .study_balanced(0, 0, &parity(1, 28))
            .unwrap()
            .decision
            .action,
        Action::Learned
    );
    // Importing verified pages preserves their witnesses, not old lesson
    // identities. The empty archive reports novelty without a teacher query.
    let mut book = Notebook::from(source.pages);
    let before = book.snapshot();
    let mut legacy = Notebook::restore(&bank, &before.0, before.1).unwrap();
    let target = parity(2, 27);
    let control = legacy.observe(8, 0, &target).unwrap();
    assert_eq!(control.route, Route::Study(Action::Unresolved));
    assert_eq!(control.result.counts.labels, 192);
    assert_eq!(control.result.counts.exam_comparisons, 0);
    assert_eq!(legacy.snapshot(), before);

    let report = counted(&mut book, 8, 0, &target);
    assert_eq!(report.route, Route::Study(Action::Learned));
    assert_eq!(report.screening_labels, 0);
    assert!(report.prefix_budget_exhausted);
    assert_eq!(report.result.counts.exam_comparisons, DOMAIN);
    let (data, pin) = book.snapshot();
    let restored = Notebook::restore(&bank, &data, pin).unwrap();
    assert_eq!(restored.rule_count(), 2);
    replay(&restored, 8, &[target]);
}

#[test]
fn balanced_known_history_never_rolls_back_or_creates_an_alias() {
    let bank = constant_bank();
    let mut book = Notebook::new(&bank);
    let first = lesson(7);
    let next = lesson(15);
    book.study(41, 0, &first).unwrap();
    book.study(41, 1, &next).unwrap();
    let before = book.snapshot();
    let known = counted(&mut book, 41, 2, &first);
    assert_eq!(known.route, Route::Known);
    assert!(!known.prefix_budget_exhausted);
    let (known, maintenance) = book.observe_continuous_balanced(7, 0, &first).unwrap();
    assert_eq!(known.route, Route::Known);
    assert!(!known.prefix_budget_exhausted);
    assert_eq!(
        (maintenance.direct.moved, maintenance.direct.comparisons),
        (0, 0)
    );
    assert!(maintenance.batch.is_none());
    let (known, sharing) = book.observe_sharing_balanced(7, 0, &first).unwrap();
    assert_eq!(known.route, Route::Known);
    assert!(!known.prefix_budget_exhausted);
    assert!(sharing.maintenance.batch.is_none());
    assert_eq!(
        (sharing.synthesis.moved, sharing.synthesis.comparisons),
        (0, 0)
    );
    assert!(!sharing.limited);
    assert_eq!((book.revision(41), book.revision(7)), (2, 0));
    assert!(book.latest(7).is_none());
    assert!(book
        .run(41, 0, &first, 48, ObservationMode::Balanced, |_| panic!(
            "stale revision must fail before asking the teacher"
        ))
        .is_err());
    assert!(book.observe_balanced(41, 2, &first[..4]).is_err());
    assert_eq!(book.snapshot(), before);
    replay(&book, 41, &[first, next]);
}

#[test]
fn balanced_exam_failures_preserve_the_snapshot_without_retry() {
    let bank = constant_bank();
    let mut book = Notebook::new(&bank);
    let first = lesson(7);
    book.study(41, 0, &first).unwrap();
    let before = book.snapshot();
    assert!(TRAIN.contains(&(0, 0)) || DEV.contains(&(0, 0)));
    let mut hidden = first.clone();
    hidden[0] = 255;
    let rejected = counted(&mut book, 41, 1, &hidden);
    assert_eq!(rejected.route, Route::Refuted);
    assert!(!rejected.prefix_budget_exhausted);
    assert_eq!(rejected.result.counts.exam_comparisons, 1);
    assert_eq!(book.snapshot(), before);

    let mut novel = table(|a, b| if b & 1 != 0 { 2 } else { u8::from(a & 7 == 7) });
    novel[0] = 255;
    let rejected = counted(&mut book, 41, 1, &novel);
    assert_eq!(rejected.route, Route::Study(Action::Refuted));
    assert_eq!(rejected.result.counts.exam_comparisons, 1);
    assert_eq!(book.snapshot(), before);
    replay(&book, 41, &[first]);
}

#[test]
fn balanced_hidden_archive_ambiguity_does_not_start_study() {
    let mut bank = constant_bank();
    bank.tables[2] = bank.tables[3].clone();
    bank.tables[2][0] = 42;
    let mut book = Notebook::new(&bank);
    // Two valid archived bindings differ only at a withheld coordinate.
    // This is the same finite-domain ambiguity as the recognition control.
    let skill = Skill {
        bank: &bank,
        predicate: Predicate {
            guard: Guard { bit: 1, set: false },
            weights: 2,
            product: 0,
        },
        leaves: [0, 1, 2],
    };
    book.pages.first.remember(&skill).unwrap();
    for outer in [2, 3] {
        book.history
            .insert(outer as u64, vec![Binding::encode(0, [0, 1, outer])]);
        book.revisions += 1;
    }
    let reference = table(|a, b| book.at(2, 1).unwrap().predict(a, b));
    let before = book.snapshot();
    let report = book
        .run(2, 1, &reference, 48, ObservationMode::Balanced, |_| {
            panic!("no permitted teacher query separates these bindings")
        })
        .unwrap();
    assert_eq!(report.route, Route::Unresolved);
    assert!(!report.prefix_budget_exhausted);
    assert_eq!(
        (
            report.result.counts.labels,
            report.result.counts.exam_comparisons
        ),
        (0, 0)
    );
    assert_eq!(book.snapshot(), before);
}

#[test]
fn balanced_continuous_saturation_preserves_every_archived_version() {
    let bank = constant_bank();
    let mut book = Notebook::new(&bank);
    let old = table(|a, b| u8::from(a & 7 == 7 && b & 1 != 0));
    let compatible = table(|a, b| {
        if a & 1 == 0 {
            2
        } else {
            u8::from(a & 7 == 7 && b & 1 != 0)
        }
    });
    let mut saved = Vec::new();
    for reference in [old, compatible] {
        assert_eq!(
            book.study(0, saved.len(), &reference)
                .unwrap()
                .decision
                .action,
            Action::Learned
        );
        saved.push(reference);
    }
    let mut fillers = (8u8..=254).filter(|mask| mask.count_ones() >= 3);
    while book.rule_count() < 2 * CAPACITY {
        let reference = lesson(fillers.next().unwrap());
        assert_eq!(
            book.study(0, saved.len(), &reference)
                .unwrap()
                .decision
                .action,
            Action::Learned
        );
        saved.push(reference);
    }
    let before = book.snapshot();
    let target = lesson(fillers.next().unwrap());
    let control = book.observe_balanced(0, saved.len(), &target).unwrap();
    assert_eq!(control.route, Route::Study(Action::Full));
    assert_eq!(book.snapshot(), before);
    let (report, maintenance) = book
        .observe_continuous_balanced(0, saved.len(), &target)
        .unwrap();
    assert_eq!(report.route, Route::Study(Action::Learned));
    assert_eq!(report.result.counts.labels, control.result.counts.labels);
    assert_eq!(report.screening_labels, control.screening_labels);
    assert_eq!(report.result.counts.exam_comparisons, DOMAIN);
    assert!(report.result.counts.labels <= 192);
    assert_eq!(maintenance.direct.moved, 0);
    let batch = maintenance
        .batch
        .expect("the incoming rule needs a freed slot");
    assert!(batch.freed > 0 && batch.moved > 0);
    assert_eq!(book.rule_count(), 2 * CAPACITY + 1 - batch.freed);
    saved.push(target);
    let (data, pin) = book.snapshot();
    let restored = Notebook::restore(&bank, &data, pin).unwrap();
    assert_eq!(restored.revision_count(), saved.len());
    replay(&restored, 0, &saved);
}
