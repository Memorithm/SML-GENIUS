use super::*;

fn table(mut f: impl FnMut(u8, u8) -> u8) -> Vec<u8> {
    (0..=u16::MAX)
        .map(|p| {
            let [a, b] = p.to_be_bytes();
            f(a, b)
        })
        .collect()
}

fn colliding_bank() -> Bank {
    Bank {
        tables: (0u8..4)
            .map(|op| table(|a, _| if a >> 6 == op.wrapping_sub(1) { op } else { 0 }))
            .collect(),
    }
}

fn parity(op: u8, mask: u8) -> Vec<u8> {
    table(|a, b| {
        if b & 1 == 0 && a >> 6 == op - 1 && (a & mask).count_ones() % 2 == 1 {
            op
        } else {
            0
        }
    })
}

fn warmup(bank: &Bank) -> (Memory<'_>, Memory<'_>) {
    let mut memory = Memory::new(bank);
    let mut overflow = Memory::new(bank);
    assert_eq!(
        memory
            .study_discriminating(&mut overflow, &parity(1, 28))
            .unwrap()
            .decision
            .action,
        Action::Learned
    );
    (memory, overflow)
}

fn collect<'a>(
    memory: &Memory<'a>,
    overflow: &Memory<'a>,
    reference: &[u8],
    hints: Hints,
) -> (Proposal, std::collections::BTreeSet<u16>) {
    let mut seen = std::collections::BTreeSet::new();
    let proposal = memory.propose_mixed(
        &[],
        Some(overflow),
        |p| {
            let [a, b] = p.to_be_bytes();
            assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
            assert!(seen.insert(p));
            reference[usize::from(p)]
        },
        Probing { hints, ..DEFAULT },
    );
    assert_eq!(proposal.counts.labels, seen.len());
    assert!(seen.len() <= adaptive::TOTAL_LIMIT);
    assert_eq!(proposal.counts.exam_comparisons, 0);
    (proposal, seen)
}

#[test]
fn balanced_queries_replay_once_within_the_original_total_budget() {
    let bank = colliding_bank();
    let (mut memory, mut overflow) = warmup(&bank);
    let target = parity(2, 27);
    // This is the second lesson of seed 36 from the original R8j stream.
    let (legacy, old_seen) = collect(&memory, &overflow, &target, Hints::Affine);
    assert!(matches!(legacy.choice, Selection::Unresolved));
    assert_eq!(legacy.counts.labels, 192);
    assert!(legacy.expansion.is_none());
    let history = old_seen
        .into_iter()
        .map(|p| (p, target[usize::from(p)]))
        .collect();
    // Recomputing on those same 192 labels does not fill the missing
    // equations. This diagnostic is forbidden from asking another label.
    let (recomputed, _, counts) = adaptive::resume(
        &bank,
        |_| panic!("the exhausted transcript has no remaining query budget"),
        history,
        legacy.counts,
    );
    assert!(matches!(recomputed, Selection::Unresolved));
    assert_eq!((counts.labels, counts.exam_comparisons), (192, 0));

    let (proposal, seen) = collect(&memory, &overflow, &target, Hints::Balanced);
    assert!(proposal.prefix_budget_exhausted);
    assert_eq!(proposal.prefix_labels, 104);
    assert!(matches!(proposal.choice, Selection::Nominated(_)));
    let expansion = proposal.expansion.as_ref().unwrap();
    let added: usize = [
        Some(&expansion.affine),
        expansion.single.as_ref(),
        expansion.full.as_ref(),
    ]
    .into_iter()
    .flatten()
    .map(|stage| stage.selection_labels + stage.challenge_labels)
    .sum();
    assert_eq!(proposal.prefix_labels + added, seen.len());
    assert!(added > 0);

    let report = memory
        .complete_mixed(Some(&mut overflow), &target, proposal)
        .unwrap();
    assert_eq!(report.decision.action, Action::Learned);
    assert_eq!(report.decision.result.counts.labels, seen.len());
    assert_eq!(report.decision.result.counts.exam_comparisons, DOMAIN);
}

#[test]
fn balanced_failed_exam_keeps_memory_and_does_not_retry() {
    let bank = colliding_bank();
    let (mut memory, mut overflow) = warmup(&bank);
    let target = parity(2, 27);
    let (proposal, seen) = collect(&memory, &overflow, &target, Hints::Balanced);
    assert!(proposal.prefix_budget_exhausted);
    assert!(matches!(proposal.choice, Selection::Nominated(_)));
    assert!(!seen.contains(&0));
    let before = (memory.snapshot(), overflow.snapshot());
    let mut corrupt = target;
    corrupt[0] = 255;
    // The nominee receives exactly one independent exam. Its failure
    // must not produce another teacher request or an unverified insertion.
    let report = memory
        .complete_mixed(Some(&mut overflow), &corrupt, proposal)
        .unwrap();
    assert_eq!(report.decision.action, Action::Refuted);
    assert_eq!(report.decision.result.counts.labels, seen.len());
    assert_eq!(report.decision.result.counts.exam_comparisons, 1);
    assert_eq!((memory.snapshot(), overflow.snapshot()), before);
}

#[test]
fn balanced_hidden_ambiguity_does_not_open_another_search() {
    assert!(TRAIN.contains(&(0, 0)) || DEV.contains(&(0, 0)));
    let mut bank = Bank {
        tables: vec![vec![0; DOMAIN]; TASKS],
    };
    bank.tables[1][0] = 1;
    let mut memory = Memory::new(&bank);
    let mut overflow = Memory::new(&bank);
    let before = (memory.snapshot(), overflow.snapshot());
    let reference = vec![0; DOMAIN];
    let (proposal, seen) = collect(&memory, &overflow, &reference, Hints::Balanced);
    assert!(seen.is_empty());
    assert!(matches!(proposal.choice, Selection::Unresolved));
    assert!(!proposal.prefix_budget_exhausted);
    assert!(proposal.expansion.is_none());
    let report = memory
        .complete_mixed(Some(&mut overflow), &reference, proposal)
        .unwrap();
    assert_eq!(report.decision.action, Action::Unresolved);
    assert_eq!(report.decision.result.counts.exam_comparisons, 0);
    assert_eq!((memory.snapshot(), overflow.snapshot()), before);
}

#[test]
fn balanced_no_fit_after_handoff_preserves_the_unresolved_prefix() {
    let bank = colliding_bank();
    let (mut memory, mut overflow) = warmup(&bank);
    let before = (memory.snapshot(), overflow.snapshot());
    let mut reference = parity(2, 27);
    let mut seen = std::collections::BTreeSet::new();
    let mut changed = None;
    let proposal = memory.propose_mixed(
        &[],
        Some(&overflow),
        |p| {
            let [a, b] = p.to_be_bytes();
            assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
            assert!(seen.insert(p));
            if seen.len() == 105 {
                // A hostile teacher supplies an unavailable leaf output
                // on the first new request after the 104-label handoff.
                changed = Some(p);
                255
            } else {
                reference[usize::from(p)]
            }
        },
        Probing {
            hints: Hints::Balanced,
            ..DEFAULT
        },
    );
    reference[usize::from(changed.expect("the affine stage needs fresh evidence"))] = 255;
    assert_eq!(proposal.counts.labels, seen.len());
    assert!(seen.len() <= 192);
    assert_eq!(proposal.prefix_labels, 104);
    assert!(proposal.prefix_budget_exhausted);
    assert_eq!(
        proposal.expansion.as_ref().unwrap().affine.decision,
        adaptive::Decision::NoFit
    );
    assert!(matches!(proposal.choice, Selection::Unresolved));
    // The conjunction search stopped early rather than proving NoFit.
    // Keep that distinction even when the new adaptive branch is rejected.
    let report = memory
        .complete_mixed(Some(&mut overflow), &reference, proposal)
        .unwrap();
    assert_eq!(report.decision.action, Action::Unresolved);
    assert_eq!(report.decision.result.counts.exam_comparisons, 0);
    assert_eq!((memory.snapshot(), overflow.snapshot()), before);
}
