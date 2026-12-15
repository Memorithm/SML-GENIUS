//! R8n prospective three-policy comparison; historical fixtures stay unchanged.
use super::*;

#[derive(Clone, Copy, Debug)]
enum Screening {
    Balanced,
    BankAware,
    DenseGuarded,
}

fn observe<'a>(
    book: &mut Notebook<'a>,
    mode: Screening,
    key: u64,
    reference: &[u8],
) -> (Observation<'a>, consolidation::shared::Sharing) {
    let revision = book.revision(key);
    match mode {
        Screening::Balanced => book.observe_sharing_balanced(key, revision, reference),
        Screening::BankAware => book.observe_sharing_bank_aware(key, revision, reference),
        Screening::DenseGuarded => book.observe_sharing_dense_guarded(key, revision, reference),
    }
    .unwrap()
}

fn check_bank_work(mode: Screening, values: usize) {
    let limit = match mode {
        Screening::Balanced => 0,
        Screening::BankAware => 16_520,
        Screening::DenseGuarded => 16_432,
    };
    assert!(values <= limit);
    assert_eq!(values % TASKS, 0);
}

fn run_arm(seed: u32, mode: Screening, bank: &Bank, targets: &[Target]) {
    let mut book = Notebook::new(bank);
    let mut saved = Vec::new();
    let mut total = Totals::default();
    let mut bank_values = 0;
    let mut latest_binding_comparisons = 0;
    let mut repeat_bank_values = 0;
    for (i, target) in targets.iter().enumerate() {
        let key = (i % KEYS) as u64;
        let revision = book.revision(key);
        let before = book.snapshot();
        let (obs, work) = observe(&mut book, mode, key, &target.reference);
        let c = &obs.result.counts;
        assert!(obs.screening_labels <= 48);
        assert!(obs.screening_labels <= c.labels && c.labels <= 192);
        assert!(c.exam_comparisons <= DOMAIN);
        check_bank_work(mode, obs.screening_bank_values);
        bank_values += obs.screening_bank_values;
        total.labels += c.labels;
        total.peak_labels = total.peak_labels.max(c.labels);
        total.screening += obs.screening_labels;
        total.exams += c.exam_comparisons;
        total.build_predictions += obs.build_predictions;
        total.prefix_stops += usize::from(obs.prefix_budget_exhausted);
        let maintenance = work.maintenance.direct.comparisons
            + work.maintenance.batch.as_ref().map_or(0, |b| b.comparisons)
            + work.synthesis.comparisons;
        total.automatic_comparisons += maintenance;
        let admitted = matches!(obs.route, Route::Study(Action::Learned | Action::Reused));
        match obs.route {
            Route::Study(Action::Learned | Action::Reused) => total.admitted += 1,
            Route::Known => total.known += 1,
            Route::Unresolved => total.screen_unresolved += 1,
            Route::Refuted | Route::Study(Action::Refuted) => total.refuted += 1,
            Route::Study(Action::Unresolved) => total.study_unresolved += 1,
            Route::Study(Action::Outside) => total.outside += 1,
            Route::Study(Action::Full) => total.full += 1,
        }
        if admitted {
            assert!(matches!(obs.result.outcome, Outcome::Exact(_)));
            assert_eq!(c.exam_comparisons, DOMAIN);
            assert_eq!(book.revision(key), revision + 1);
            saved.push(Saved {
                key,
                revision: revision + 1,
                target: i,
            });
        } else {
            // These streams never fill the 128 slots. Refusals are byte-stable.
            assert_eq!(book.snapshot(), before);
        }
        println!(
            "R8N_PROPOSAL,{seed},{mode:?},{i},{key},{revision},{},{},{},{:?},{},{},{},{},{},{},{maintenance},{},{}",
            target.op, target.mask, target.digest, obs.route, c.labels,
            obs.screening_labels, c.exam_comparisons, obs.build_predictions,
            obs.screening_bank_values, obs.prefix_budget_exhausted,
            book.revision_count(), book.rule_count()
        );
        if (i + 1) % KEYS == 0 {
            let before_rules = book.rule_count();
            let work = book.compact_three();
            assert!(work.comparisons <= 256 * DOMAIN);
            assert_eq!(before_rules - book.rule_count(), work.freed);
            total.triples += usize::from(work.freed > 0);
            total.triple_limited += usize::from(work.limited);
            total.freed += work.freed;
            total.triple_comparisons += work.comparisons;
            let (bytes, pin) = book.snapshot();
            book = Notebook::restore(bank, &bytes, pin).unwrap();
            assert_eq!(book.snapshot(), (bytes.clone(), pin));
            total.replay_comparisons += checkpoint(&book, targets, &saved);
            latest_binding_comparisons += (0..KEYS as u64)
                .filter(|&key| book.latest(key).is_some())
                .count()
                * DOMAIN;
            println!(
                "R8N_CHECKPOINT,{seed},{mode:?},{},{},{},{},{},{},{},{},{},{},{}",
                i + 1,
                saved.len(),
                work.freed,
                work.moved,
                work.comparisons,
                work.limited,
                book.rule_count(),
                bytes.len(),
                total.replay_comparisons,
                latest_binding_comparisons,
                digest(&bytes)
            );
        }
    }
    assert_eq!(
        total.admitted
            + total.known
            + total.screen_unresolved
            + total.study_unresolved
            + total.outside
            + total.full
            + total.refuted,
        PROPOSALS
    );
    assert!(total.admitted > 0, "empty retention denominator");
    let frozen = book.snapshot();
    for key in 0..KEYS as u64 {
        let Some(first) = saved.iter().find(|s| s.key == key) else {
            continue;
        };
        for destination in [key, u64::MAX] {
            let (obs, work) = observe(
                &mut book,
                mode,
                destination,
                &targets[first.target].reference,
            );
            match obs.route {
                Route::Known => total.repeat_known += 1,
                Route::Unresolved => total.repeat_unresolved += 1,
                _ => panic!("retained function was treated as {:?}", obs.route),
            }
            assert!(!obs.prefix_budget_exhausted);
            assert!(obs.result.counts.labels <= 48);
            assert!(obs.result.counts.exam_comparisons <= DOMAIN);
            check_bank_work(mode, obs.screening_bank_values);
            repeat_bank_values += obs.screening_bank_values;
            assert_eq!(work.maintenance.direct.comparisons, 0);
            assert!(work.maintenance.batch.is_none());
            assert_eq!(work.synthesis.comparisons, 0);
            total.repeat_labels += obs.result.counts.labels;
            total.repeat_exams += obs.result.counts.exam_comparisons;
            assert_eq!(book.snapshot(), frozen);
            println!(
                "R8N_REPEAT,{seed},{mode:?},{key},{destination},{},{:?},{},{},{}",
                targets[first.target].digest,
                obs.route,
                obs.result.counts.labels,
                obs.result.counts.exam_comparisons,
                obs.screening_bank_values
            );
        }
    }
    assert!(book.latest(u64::MAX).is_none());
    let fields = [
        total.admitted,
        total.known,
        total.screen_unresolved,
        total.study_unresolved,
        total.outside,
        total.full,
        total.refuted,
        total.labels,
        total.peak_labels,
        total.screening,
        total.exams,
        total.build_predictions,
        bank_values,
        total.prefix_stops,
        total.automatic_comparisons,
        total.triple_comparisons,
        total.triples,
        total.triple_limited,
        total.freed,
        total.replay_comparisons,
        latest_binding_comparisons,
        total.repeat_known,
        total.repeat_unresolved,
        total.repeat_labels,
        total.repeat_exams,
        repeat_bank_values,
        book.rule_count(),
        frozen.0.len(),
    ];
    let csv = fields.map(|n| n.to_string()).join(",");
    println!("R8N_TOTAL,{seed},{mode:?},{csv}");
}

fn compare(seed: u32) {
    let bank = Bank {
        tables: (0u8..4)
            .map(|op| table(|a, _| if a >> 6 == op.wrapping_sub(1) { op } else { 0 }))
            .collect(),
    };
    let targets = schedule(seed);
    for mode in [
        Screening::Balanced,
        Screening::BankAware,
        Screening::DenseGuarded,
    ] {
        run_arm(seed, mode, &bank, &targets);
    }
}

#[test]
fn r8n_continuous_distinct_stream_seed_149() {
    compare(149);
}

#[test]
fn r8n_continuous_distinct_stream_seed_150() {
    compare(150);
}
