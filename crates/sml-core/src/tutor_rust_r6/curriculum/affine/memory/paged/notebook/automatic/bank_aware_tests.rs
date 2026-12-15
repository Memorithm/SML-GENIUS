use super::super::super::super::super::tests::domain;
use super::*;
use std::collections::BTreeSet;

fn constant_bank() -> Bank {
    Bank {
        tables: (0..TASKS).map(|op| vec![op as u8; DOMAIN]).collect(),
    }
}

fn lesson(mask: u8) -> Vec<u8> {
    domain(|a, b| {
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
    counted_trace(book, key, revision, reference).0
}

fn counted_trace<'a>(
    book: &mut Notebook<'a>,
    key: u64,
    revision: usize,
    reference: &[u8],
) -> (Observation<'a>, Vec<u16>) {
    let mut seen = BTreeSet::new();
    let mut trace = Vec::new();
    let report = book
        .run(
            key,
            revision,
            reference,
            48,
            ObservationMode::BankAware,
            |p| {
                let [a, b] = p.to_be_bytes();
                assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
                assert!(seen.insert(p), "repeated teacher request {p}");
                trace.push(p);
                reference[usize::from(p)]
            },
        )
        .unwrap();
    assert_eq!(report.result.counts.labels, seen.len());
    assert!(report.screening_labels <= 48 && report.screening_labels <= seen.len());
    assert!(seen.len() <= 192);
    assert!(report.screening_bank_values <= 16_520);
    assert!(report.result.counts.exam_comparisons <= DOMAIN);
    (report, trace)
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
fn bank_aware_screening_and_study_share_unique_teacher_requests() {
    let bank = constant_bank();
    let mut book = Notebook::new(&bank);
    let first = lesson(7);
    let next = lesson(15);
    let initial = counted(&mut book, 41, 0, &first);
    assert_eq!(initial.route, Route::Study(Action::Learned));
    assert_eq!(
        (initial.screening_labels, initial.screening_bank_values),
        (0, 0)
    );
    assert_eq!(initial.result.counts.exam_comparisons, DOMAIN);
    let report = counted(&mut book, 41, 1, &next);
    assert_eq!(report.route, Route::Study(Action::Learned));
    assert!(report.screening_labels > 0);
    assert!(report.screening_labels < report.result.counts.labels);
    assert_eq!(report.result.counts.exam_comparisons, DOMAIN);
    assert_eq!(book.revision_count(), 2);
    let (data, pin) = book.snapshot();
    replay(
        &Notebook::restore(&bank, &data, pin).unwrap(),
        41,
        &[first, next],
    );
}

#[test]
fn bank_aware_replaced_challenges_share_the_learning_transcript() {
    let bank = Bank {
        tables: (0u8..4)
            .map(|op| domain(|a, _| if op != 0 && a >> 6 == op - 1 { op } else { 0 }))
            .collect(),
    };
    let parity = |mask: u8| {
        domain(|a, b| u8::from(b & 1 == 0 && a >> 6 == 0 && (a & mask).count_ones() % 2 == 1))
    };
    let first = parity(7);
    let fixture = Skill {
        bank: &bank,
        predicate: Predicate {
            guard: Guard { bit: 1, set: true },
            weights: 7 << 8,
            product: 0,
        },
        leaves: [0, 1, 0],
    };
    let mut proof = Counts::default();
    let Outcome::Exact(skill) = fixture.examine(&first, None, &mut proof) else {
        panic!("the fixed archive must match its independent complete table")
    };
    assert_eq!(proof.exam_comparisons, DOMAIN);
    let mut source = Notebook::new(&bank);
    source.pages.first.remember(&skill).unwrap();
    source
        .history
        .insert(41, vec![Binding::encode(0, skill.leaves)]);
    source.revisions = 1;
    let before = source.snapshot();
    let legacy = source.archive_recognizer(Strategy::Balanced);
    // Exhaust the fixed development family from an identical archive for
    // every target. No seed, threshold or winning mask is selected here.
    let masks: Vec<_> = (1u8..64).filter(|mask| mask.count_ones() >= 3).collect();
    assert_eq!(masks.len(), 42);
    let mut studied_after_bank_work = 0;
    let mut changed_screen_then_study = 0;
    for mask in masks {
        let target = parity(mask);
        let mut baseline_trace = Vec::new();
        legacy.screen(48, |a, b| {
            let p = u16::from_be_bytes([a, b]);
            baseline_trace.push(p);
            target[usize::from(p)]
        });
        let mut book = Notebook::restore(&bank, &before.0, before.1).unwrap();
        let (report, trace) = counted_trace(&mut book, 42, 0, &target);
        if report.screening_bank_values > 0 && matches!(&report.route, Route::Study(_)) {
            studied_after_bank_work += 1;
            changed_screen_then_study +=
                usize::from(trace[..report.screening_labels] != baseline_trace[..]);
        }
        let admitted = matches!(
            &report.route,
            Route::Study(Action::Learned | Action::Reused)
        );
        if !admitted {
            assert_eq!(book.snapshot(), before, "refused mask {mask}");
        }
        let (data, pin) = book.snapshot();
        let restored = Notebook::restore(&bank, &data, pin).unwrap();
        replay(&restored, 41, std::slice::from_ref(&first));
        if admitted {
            replay(&restored, 42, &[target]);
        }
    }
    println!(
        "R8M_BANK_TRANSCRIPT masks=42 bank_studies={studied_after_bank_work} changed_screens={changed_screen_then_study}"
    );
    // The first frozen run found no such transition in these 42 cases.
    // Keep that negative result; it did not cover replacement-to-study.
    assert_eq!(studied_after_bank_work, 0);
    assert_eq!(changed_screen_then_study, 0);

    // Added after that failed coverage assertion, without changing the
    // policy: inject one fault at the first new question in the known
    // archive's trace. This is an exposed causal control, not a held-out
    // admission result or a selection of a winning parity mask.
    let mut baseline_trace = Vec::new();
    assert!(matches!(
        legacy.screen(48, |a, b| {
            let p = u16::from_be_bytes([a, b]);
            baseline_trace.push(p);
            first[usize::from(p)]
        }),
        Screen::Compatible(_)
    ));
    let mut known_book = Notebook::restore(&bank, &before.0, before.1).unwrap();
    let (known, known_trace) = counted_trace(&mut known_book, 42, 0, &first);
    assert_eq!(known.route, Route::Known);
    assert!(known.screening_bank_values > 0);
    assert_eq!(known.screening_labels, known_trace.len());
    assert_eq!(known_book.snapshot(), before);
    let fault = known_trace
        .iter()
        .copied()
        .find(|p| !baseline_trace.contains(p))
        .expect("bank-aware screening must ask a genuinely new question");
    let mut corrupted = first.clone();
    corrupted[usize::from(fault)] ^= 1;

    let mut control = Notebook::restore(&bank, &before.0, before.1).unwrap();
    let old = control.observe_balanced(42, 0, &corrupted).unwrap();
    assert_eq!(old.route, Route::Refuted);
    assert_eq!(old.result.counts.exam_comparisons, usize::from(fault) + 1);
    assert_eq!(control.snapshot(), before);
    let mut candidate = Notebook::restore(&bank, &before.0, before.1).unwrap();
    let (report, trace) = counted_trace(&mut candidate, 42, 0, &corrupted);
    assert!(matches!(
        &report.route,
        Route::Study(Action::Outside | Action::Unresolved | Action::Refuted)
    ));
    assert!(report.screening_bank_values > 0);
    assert!(trace[..report.screening_labels].contains(&fault));
    assert_eq!(candidate.snapshot(), before);
    let (data, pin) = candidate.snapshot();
    replay(
        &Notebook::restore(&bank, &data, pin).unwrap(),
        41,
        std::slice::from_ref(&first),
    );
    println!(
        "R8M_BANK_TRANSCRIPT_CAUSAL point={fault} old={:?} new={:?} screening={} labels={} bank_values={} exams={}",
        old.route,
        report.route,
        report.screening_labels,
        report.result.counts.labels,
        report.screening_bank_values,
        report.result.counts.exam_comparisons
    );
}

#[test]
fn bank_aware_known_history_never_rolls_back_or_creates_an_alias() {
    let bank = constant_bank();
    let mut book = Notebook::new(&bank);
    let first = lesson(7);
    let next = lesson(15);
    book.study(41, 0, &first).unwrap();
    book.study(41, 1, &next).unwrap();
    let before = book.snapshot();
    let known = book.observe_bank_aware(41, 2, &first).unwrap();
    let (continuous, maintenance) = book.observe_continuous_bank_aware(7, 0, &first).unwrap();
    let (sharing, work) = book.observe_sharing_bank_aware(7, 0, &first).unwrap();
    for report in [known, continuous, sharing] {
        assert_eq!(report.route, Route::Known);
        assert!(!report.prefix_budget_exhausted);
        assert_eq!(report.result.counts.labels, report.screening_labels);
        assert!(report.screening_labels <= 48);
        assert!(report.screening_bank_values > 0);
        assert!(report.screening_bank_values <= 16_520);
        assert_eq!(report.result.counts.exam_comparisons, DOMAIN);
    }
    for stats in [maintenance, work.maintenance] {
        assert_eq!((stats.direct.moved, stats.direct.comparisons), (0, 0));
        assert!(stats.batch.is_none());
    }
    assert_eq!((work.synthesis.moved, work.synthesis.comparisons), (0, 0));
    assert!(!work.limited);
    assert_eq!((book.revision(41), book.revision(7)), (2, 0));
    assert!(book.latest(7).is_none());
    assert_eq!(book.snapshot(), before);
    replay(&book, 41, &[first, next]);
}

#[test]
fn bank_aware_invalid_reference_and_stale_revision_never_query() {
    let bank = constant_bank();
    let mut book = Notebook::new(&bank);
    let first = lesson(7);
    book.study(41, 0, &first).unwrap();
    let before = book.snapshot();
    for (revision, reference) in [(0, first.as_slice()), (1, &first[..4])] {
        assert!(book
            .run(
                41,
                revision,
                reference,
                48,
                ObservationMode::BankAware,
                |_| { panic!("invalid observation must fail before asking the teacher") }
            )
            .is_err());
        assert!(book.observe_bank_aware(41, revision, reference).is_err());
        assert!(book
            .observe_continuous_bank_aware(41, revision, reference)
            .is_err());
        assert!(book
            .observe_sharing_bank_aware(41, revision, reference)
            .is_err());
        assert_eq!(book.snapshot(), before);
    }
}

#[test]
fn bank_aware_hidden_exam_failures_preserve_snapshot_without_retry() {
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

    let mut novel = domain(|a, b| if b & 1 != 0 { 2 } else { u8::from(a & 7 == 7) });
    novel[0] = 255;
    let rejected = counted(&mut book, 41, 1, &novel);
    assert_eq!(rejected.route, Route::Study(Action::Refuted));
    assert_eq!(rejected.result.counts.exam_comparisons, 1);
    assert_eq!(book.snapshot(), before);
    replay(&book, 41, &[first]);
}

#[test]
fn bank_aware_continuous_saturation_preserves_all_129_versions() {
    let bank = constant_bank();
    let mut book = Notebook::new(&bank);
    // This pair has an exact common representation. The other rules fill
    // both pages, forcing certified batch maintenance for the next lesson.
    let old = domain(|a, b| u8::from(a & 7 == 7 && b & 1 != 0));
    let compatible = domain(|a, b| {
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
    assert_eq!(saved.len(), 128);
    let before = book.snapshot();
    let target = lesson(fillers.next().unwrap());
    let control = book.observe_bank_aware(0, saved.len(), &target).unwrap();
    assert_eq!(control.route, Route::Study(Action::Full));
    assert_eq!(control.result.counts.exam_comparisons, DOMAIN);
    assert_eq!(book.snapshot(), before);
    let (report, maintenance) = book
        .observe_continuous_bank_aware(0, saved.len(), &target)
        .unwrap();
    assert_eq!(report.route, Route::Study(Action::Learned));
    assert_eq!(report.result.counts.labels, control.result.counts.labels);
    assert_eq!(report.screening_labels, control.screening_labels);
    assert_eq!(report.screening_bank_values, control.screening_bank_values);
    assert!(report.screening_labels <= 48 && report.result.counts.labels <= 192);
    assert!(report.screening_bank_values <= 16_520);
    assert_eq!(report.result.counts.exam_comparisons, DOMAIN);
    assert_eq!(maintenance.direct.moved, 0);
    let batch = maintenance
        .batch
        .expect("the incoming rule needs a freed slot");
    assert!(batch.freed > 0 && batch.moved > 0);
    assert_eq!(book.rule_count(), 2 * CAPACITY + 1 - batch.freed);
    saved.push(target);
    let (data, pin) = book.snapshot();
    let restored = Notebook::restore(&bank, &data, pin).unwrap();
    assert_eq!(restored.revision_count(), 129);
    replay(&restored, 0, &saved);
}
