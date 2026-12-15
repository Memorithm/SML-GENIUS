//! R8n integration controls; historical R8m fixtures stay unchanged.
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
            ObservationMode::DenseGuarded,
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
    assert!(report.screening_bank_values <= 16_432);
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
fn dense_guarded_screening_and_study_share_unique_teacher_requests() {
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
fn dense_guarded_replaced_prefix_shares_the_learning_transcript() {
    fn archive_zero<'a>(bank: &'a Bank, reference: &[u8]) -> Notebook<'a> {
        let fixture = Skill {
            bank,
            predicate: Predicate {
                guard: Guard { bit: 1, set: true },
                weights: 0,
                product: 0,
            },
            // Distinct leaf IDs satisfy the existing snapshot contract;
            // all three selected operations still return zero everywhere.
            leaves: [0, 2, 3],
        };
        let mut proof = Counts::default();
        let Outcome::Exact(skill) = fixture.examine(reference, None, &mut proof) else {
            panic!("the constant archive must match the independent zero table")
        };
        assert_eq!(proof.exam_comparisons, DOMAIN);
        let mut source = Notebook::new(bank);
        source.pages.first.remember(&skill).unwrap();
        source
            .history
            .insert(41, vec![Binding::encode(0, skill.leaves)]);
        source.revisions = 1;
        source
    }

    // Freeze a structural fixture, not a stream target chosen for a gain.
    // Legacy has no bank-dependent selection with this single zero archive.
    let zero = vec![0; DOMAIN];
    let zero_bank = Bank {
        tables: vec![zero.clone(); TASKS],
    };
    let zero_source = archive_zero(&zero_bank, &zero);
    let index = zero_source.archive_recognizer(Strategy::Balanced);
    let mut legacy_trace = Vec::new();
    assert!(matches!(
        index.screen(48, |a, b| {
            let p = u16::from_be_bytes([a, b]);
            legacy_trace.push(p);
            zero[usize::from(p)]
        }),
        Screen::Compatible(_)
    ));
    let dense: BTreeSet<_> = (0..=16)
        .rev()
        .flat_map(|i| {
            let p = if i == 16 { u16::MAX } else { !(1u16 << i) };
            [p, p & !1]
        })
        .collect();
    let (position, probe) = (128u16..4_108)
        .map(|n| (n, n.wrapping_mul(22_933).wrapping_add(0x05a3)))
        .find(|&(_, p)| {
            let [a, b] = p.to_be_bytes();
            !TRAIN.contains(&(a, b))
                && !DEV.contains(&(a, b))
                && !dense.contains(&p)
                && !legacy_trace.contains(&p)
        })
        .expect("a fixed eligible probe must exist within the bounded search window");
    let mut bank = Bank {
        tables: vec![zero.clone(); TASKS],
    };
    bank.tables[1][usize::from(probe)] = 1;
    let source = archive_zero(&bank, &zero);
    let before = source.snapshot();
    let legacy = source.archive_recognizer(Strategy::Balanced);
    let mut final_legacy_trace = Vec::new();
    assert!(matches!(
        legacy.screen(48, |a, b| {
            let p = u16::from_be_bytes([a, b]);
            final_legacy_trace.push(p);
            zero[usize::from(p)]
        }),
        Screen::Compatible(_)
    ));
    assert_eq!(final_legacy_trace, legacy_trace);

    let mut known_book = Notebook::restore(&bank, &before.0, before.1).unwrap();
    let (known, known_trace) = counted_trace(&mut known_book, 42, 0, &zero);
    assert_eq!(known.route, Route::Known);
    assert_eq!(known.result.counts.exam_comparisons, DOMAIN);
    assert!(known.screening_bank_values > 0);
    assert_eq!(known.screening_labels, known_trace.len());
    assert_eq!(known_book.snapshot(), before);
    let newly_asked = known_trace
        .iter()
        .copied()
        .find(|p| !legacy_trace.contains(p))
        .expect("the fixed bank disagreement must introduce a new question");
    assert_eq!(newly_asked, probe);
    let mut corrupted = zero.clone();
    corrupted[usize::from(probe)] ^= 1;

    let mut control = Notebook::restore(&bank, &before.0, before.1).unwrap();
    let old = control.observe_balanced(42, 0, &corrupted).unwrap();
    assert_eq!(old.route, Route::Refuted);
    assert_eq!(old.result.counts.exam_comparisons, usize::from(probe) + 1);
    assert_eq!(control.snapshot(), before);
    let mut candidate = Notebook::restore(&bank, &before.0, before.1).unwrap();
    let (report, trace) = counted_trace(&mut candidate, 42, 0, &corrupted);
    assert!(matches!(&report.route, Route::Study(_)));
    assert!(report.screening_bank_values > 0);
    assert!(trace[..report.screening_labels].contains(&probe));
    let admitted = matches!(
        &report.route,
        Route::Study(Action::Learned | Action::Reused)
    );
    if admitted {
        assert!(matches!(report.result.outcome, Outcome::Exact(_)));
        assert_eq!(report.result.counts.exam_comparisons, DOMAIN);
        assert_eq!(candidate.revision(42), 1);
    } else {
        assert_eq!(candidate.snapshot(), before);
    }
    let (data, pin) = candidate.snapshot();
    let restored = Notebook::restore(&bank, &data, pin).unwrap();
    replay(&restored, 41, &[zero]);
    if admitted {
        replay(&restored, 42, &[corrupted]);
    }
    println!(
        "R8N_DENSE_TRANSCRIPT_CAUSAL position={position} point={probe} old={:?} new={:?} screening={} labels={} bank_values={} exams={} admitted={admitted}",
        old.route,
        report.route,
        report.screening_labels,
        report.result.counts.labels,
        report.screening_bank_values,
        report.result.counts.exam_comparisons
    );
}

#[test]
fn dense_guarded_known_history_never_rolls_back_or_creates_an_alias() {
    let bank = constant_bank();
    let mut book = Notebook::new(&bank);
    let first = lesson(7);
    let next = lesson(15);
    book.study(41, 0, &first).unwrap();
    book.study(41, 1, &next).unwrap();
    let before = book.snapshot();
    let known = book.observe_dense_guarded(41, 2, &first).unwrap();
    let (continuous, maintenance) = book.observe_continuous_dense_guarded(7, 0, &first).unwrap();
    let (sharing, work) = book.observe_sharing_dense_guarded(7, 0, &first).unwrap();
    for report in [known, continuous, sharing] {
        assert_eq!(report.route, Route::Known);
        assert!(!report.prefix_budget_exhausted);
        assert_eq!(report.result.counts.labels, report.screening_labels);
        assert!(report.screening_labels <= 48);
        assert!(report.screening_bank_values > 0);
        assert!(report.screening_bank_values <= 16_432);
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
fn dense_guarded_invalid_reference_and_stale_revision_never_query() {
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
                ObservationMode::DenseGuarded,
                |_| { panic!("invalid observation must fail before asking the teacher") }
            )
            .is_err());
        assert!(book.observe_dense_guarded(41, revision, reference).is_err());
        assert!(book
            .observe_continuous_dense_guarded(41, revision, reference)
            .is_err());
        assert!(book
            .observe_sharing_dense_guarded(41, revision, reference)
            .is_err());
        assert_eq!(book.snapshot(), before);
    }
}

#[test]
fn dense_guarded_hidden_exam_failures_preserve_snapshot_without_retry() {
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
fn dense_guarded_continuous_saturation_preserves_all_129_versions() {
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
    let control = book.observe_dense_guarded(0, saved.len(), &target).unwrap();
    assert_eq!(control.route, Route::Study(Action::Full));
    assert_eq!(control.result.counts.exam_comparisons, DOMAIN);
    assert_eq!(book.snapshot(), before);
    let (report, maintenance) = book
        .observe_continuous_dense_guarded(0, saved.len(), &target)
        .unwrap();
    assert_eq!(report.route, Route::Study(Action::Learned));
    assert_eq!(report.result.counts.labels, control.result.counts.labels);
    assert_eq!(report.screening_labels, control.screening_labels);
    assert_eq!(report.screening_bank_values, control.screening_bank_values);
    assert!(report.screening_labels <= 48 && report.result.counts.labels <= 192);
    assert!(report.screening_bank_values <= 16_432);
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
