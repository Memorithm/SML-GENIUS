//! R8n exposed recognition controls, including mutations of the adaptable
//! prefix. A changed target differs from the archive, not necessarily from
//! every function representable by the operation bank.
use super::*;
use crate::elastic_ngram_paged_sha::sha256;
use crate::tutor_rust_r6::curriculum::affine::tests::{domain, verified_fixture};
use crate::tutor_rust_r6::oracle;
use std::collections::BTreeSet;
use std::fmt::Write;

const GUARDED_BANK_LIMIT: usize = TASKS * (SCAN + 12);

#[derive(Clone, Copy, Debug)]
enum Mode {
    Legacy,
    BankAware,
    DenseGuarded,
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Exact,
    Novel,
    Refuted,
    Unresolved,
}

struct Checked {
    verdict: Verdict,
    questions: Vec<u16>,
    bank_values: usize,
    exam_comparisons: usize,
}

fn checked(index: &Recognizer<'_>, reference: &[u8], budget: usize, mode: Mode) -> Checked {
    let mut questions = Vec::new();
    let mut ask = |a, b| {
        assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
        let p = u16::from_be_bytes([a, b]);
        assert!(!questions.contains(&p), "duplicate teacher question {p}");
        questions.push(p);
        reference[usize::from(p)]
    };
    let (screen, bank_values) = match mode {
        Mode::Legacy => (index.screen(budget, &mut ask), 0),
        Mode::BankAware => {
            let report = index.screen_bank_aware(budget, &mut ask);
            (report.decision, report.bank_values)
        }
        Mode::DenseGuarded => {
            let report = index.screen_dense_guarded(budget, &mut ask);
            (report.decision, report.bank_values)
        }
    };
    let mut counts = Counts::default();
    let verdict = match screen {
        Screen::Novel => Verdict::Novel,
        Screen::Unresolved => Verdict::Unresolved,
        Screen::Compatible(play) => {
            match (Skill { ..play.0 }).examine(reference, None, &mut counts) {
                Outcome::Exact(_) => Verdict::Exact,
                Outcome::Refuted => Verdict::Refuted,
                _ => unreachable!("an exam cannot start selection"),
            }
        }
    };
    let bound = match mode {
        Mode::Legacy => 0,
        Mode::BankAware => TASKS * (SCAN + 34),
        Mode::DenseGuarded => GUARDED_BANK_LIMIT,
    };
    assert!(questions.len() <= budget.min(64));
    assert!(bank_values <= bound);
    assert_eq!(bank_values % TASKS, 0);
    assert!(counts.exam_comparisons <= DOMAIN);
    Checked {
        verdict,
        questions,
        bank_values,
        exam_comparisons: counts.exam_comparisons,
    }
}

// Archive fixtures have a complete independent exam before insertion.
// They do not depend on either selection policy learning their representation.
fn append_examined(
    book: &mut Notebook<'_>,
    guard: u16,
    weights: u16,
    leaves: [usize; 3],
    reference: &[u8],
) {
    let skill = Skill {
        bank: book.pages.first.bank,
        predicate: Predicate {
            guard: Guard {
                bit: guard,
                set: true,
            },
            weights: u128::from(weights),
            product: 0,
        },
        leaves,
    };
    let mut counts = Counts::default();
    let Outcome::Exact(skill) = skill.examine(reference, None, &mut counts) else {
        panic!("archive fixture failed its independent exam");
    };
    assert_eq!(counts.exam_comparisons, DOMAIN);
    let ordinal = book.rule_count();
    assert!(book.pages.first.remember(&skill).unwrap());
    assert!(book
        .history
        .insert(
            book.revisions as u64,
            vec![Binding::encode(ordinal, leaves)]
        )
        .is_none());
    book.revisions += 1;
}

fn restored(book: Notebook<'_>) -> Notebook<'_> {
    let (bytes, pin) = book.snapshot();
    let restored = Notebook::restore(book.pages.first.bank, &bytes, pin).unwrap();
    assert_eq!(restored.snapshot(), (bytes, pin));
    restored
}

fn archive<'a>(bank: &'a Bank, leaves: [usize; 3], reference: &[u8]) -> Notebook<'a> {
    let mut book = Notebook::new(bank);
    append_examined(&mut book, 1, 0x0700, leaves, reference);
    restored(book)
}

fn distinct_bank() -> Bank {
    Bank {
        tables: (0..TASKS).map(|op| vec![op as u8; DOMAIN]).collect(),
    }
}

fn distinct_reference(mask: u8) -> Vec<u8> {
    domain(|a, b| {
        if b & 1 != 0 {
            3
        } else {
            ((a & mask).count_ones() % 2) as u8
        }
    })
}

fn colliding_bank() -> Bank {
    Bank {
        tables: (0u8..4)
            .map(|op| domain(|a, _| if a >> 6 == op.wrapping_sub(1) { op } else { 0 }))
            .collect(),
    }
}

fn dense_positions(guard: u16) -> Vec<u16> {
    let mut unique = BTreeSet::new();
    let positions: Vec<_> = (0..=16)
        .rev()
        .flat_map(|i| {
            let p = if i == 16 { u16::MAX } else { !(1u16 << i) };
            [p, p & !guard]
        })
        .filter(|&p| unique.insert(p))
        .collect();
    assert_eq!(positions.len(), 32);
    positions
}

#[test]
fn dense_guarded_noncolliding_bank_preserves_historical_questions_and_outcomes() {
    let bank = distinct_bank();
    let known = distinct_reference(7);
    let book = archive(&bank, [0, 1, 3], &known);
    let before = book.snapshot();
    let index = book.archive_recognizer(Strategy::Balanced);
    let mut dense = known.clone();
    dense[usize::from(u16::MAX)] ^= 1;
    let mut hidden = known.clone();
    hidden[0] ^= 1;
    let outside = vec![255; DOMAIN];
    for reference in [&known, &dense, &hidden, &outside] {
        for budget in [0, 1, 12, 16, 48, 64, usize::MAX] {
            let old = checked(&index, reference, budget, Mode::Legacy);
            let new = checked(&index, reference, budget, Mode::DenseGuarded);
            assert_eq!(new.questions, old.questions);
            assert_eq!(new.verdict, old.verdict);
            assert_eq!(new.exam_comparisons, old.exam_comparisons);
            assert!(
                new.bank_values <= TASKS * 12,
                "no alternative search needed"
            );
            if budget == 0 {
                assert_eq!(new.bank_values, 0);
            }
        }
    }
    assert_eq!(book.snapshot(), before);
}

#[test]
fn dense_guarded_unanimous_bank_exhausts_one_scan_then_replays_old_order() {
    let bank = Bank {
        tables: vec![vec![0; DOMAIN]; TASKS],
    };
    let known = vec![0; DOMAIN];
    let book = archive(&bank, [0, 1, 3], &known);
    let before = book.snapshot();
    let index = book.archive_recognizer(Strategy::Balanced);
    let prefix = checked(&index, &known, 12, Mode::DenseGuarded);
    for budget in [0, 1, 12, 16, 48, 64, usize::MAX] {
        let old = checked(&index, &known, budget, Mode::Legacy);
        let new = checked(&index, &known, budget, Mode::DenseGuarded);
        assert_eq!(new.questions, old.questions);
        assert_eq!(new.questions.len(), budget.min(64));
        assert_eq!(new.verdict, Verdict::Exact);
        assert_eq!(new.exam_comparisons, DOMAIN);
        if budget == 0 {
            assert_eq!(new.bank_values, 0);
        } else {
            // Reserved, already asked and protected coordinates may skip a
            // four-value read; the bound also excludes a restarted scan.
            assert!(new.bank_values >= TASKS * (SCAN - TRAIN.len() - DEV.len() - 64 - 34));
        }
        if budget >= 12 {
            assert_eq!(new.bank_values, prefix.bank_values);
        }
    }
    let first = checked(&index, &known, 1, Mode::DenseGuarded);
    let mut changed = known.clone();
    changed[usize::from(first.questions[0])] ^= 1;
    let new = checked(&index, &changed, 48, Mode::DenseGuarded);
    assert_eq!(new.verdict, Verdict::Novel);
    assert_eq!(new.questions, first.questions);
    assert_eq!(new.bank_values, first.bank_values);
    assert_eq!(new.exam_comparisons, 0);
    changed = known.clone();
    changed[usize::from(u16::MAX)] ^= 1;
    let new = checked(&index, &changed, 48, Mode::DenseGuarded);
    assert_eq!(new.verdict, Verdict::Novel);
    assert_eq!(new.bank_values, prefix.bank_values);
    assert_eq!(new.exam_comparisons, 0);
    assert_eq!(book.snapshot(), before);
}

#[test]
fn dense_guarded_nomination_and_challenges_share_budget_and_exclusions() {
    let bank = distinct_bank();
    let first = distinct_reference(7);
    let second = distinct_reference(15);
    let mut book = archive(&bank, [0, 1, 3], &first);
    append_examined(&mut book, 1, 0x0f00, [0, 1, 3], &second);
    let book = restored(book);
    let before = book.snapshot();
    let index = book.archive_recognizer(Strategy::Balanced);
    assert_eq!(index.binding_count(), 2);
    let zero = index.screen_dense_guarded(0, |_, _| panic!("zero budget"));
    assert!(matches!(zero.decision, Screen::Unresolved));
    assert_eq!(zero.bank_values, 0);
    for reference in [&first, &second] {
        for budget in [1, 12, 16, 48, 64, usize::MAX] {
            let old = checked(&index, reference, budget, Mode::Legacy);
            let new = checked(&index, reference, budget, Mode::DenseGuarded);
            assert_eq!(new.verdict, Verdict::Exact);
            assert_eq!(new.questions.len(), budget.min(64));
            assert_eq!(new.questions, old.questions);
        }
    }
    let outside = checked(&index, &vec![255; DOMAIN], 48, Mode::DenseGuarded);
    assert_eq!(outside.verdict, Verdict::Novel);
    assert_eq!(outside.questions.len(), 1);
    assert_eq!((outside.bank_values, outside.exam_comparisons), (0, 0));
    assert_eq!(book.snapshot(), before);
}

#[test]
fn dense_guarded_preserves_dense_coordinates_and_question_ordinals_for_every_guard() {
    let bank = colliding_bank();
    for bit in 0..16 {
        let guard = 1u16 << bit;
        let weights: Vec<_> = [0x0100, 0x0200, 0x0400]
            .into_iter()
            .filter(|&mask| mask & guard == 0)
            .take(2)
            .collect();
        let references: Vec<_> = weights
            .iter()
            .map(|&mask| {
                domain(|a, b| {
                    let p = u16::from_be_bytes([a, b]);
                    let op = if p & guard != 0 {
                        3
                    } else {
                        ((p & mask).count_ones() % 2) as u8
                    };
                    if a >> 6 == op.wrapping_sub(1) {
                        op
                    } else {
                        0
                    }
                })
            })
            .collect();
        assert_ne!(references[0], references[1]);
        let mut book = Notebook::new(&bank);
        for (&mask, reference) in weights.iter().zip(&references) {
            append_examined(&mut book, guard, mask, [0, 1, 3], reference);
        }
        let book = restored(book);
        let before = book.snapshot();
        let index = book.archive_recognizer(Strategy::Balanced);
        assert_eq!(index.binding_count(), 2);
        let dense = dense_positions(guard);
        for reference in &references {
            for budget in [0, 1, 12, 16, 48, 64, usize::MAX] {
                let old = checked(&index, reference, budget, Mode::Legacy);
                let new = checked(&index, reference, budget, Mode::DenseGuarded);
                let dense_at = |run: &Checked| {
                    run.questions
                        .iter()
                        .copied()
                        .enumerate()
                        .filter(|(_, p)| dense.contains(p))
                        .collect::<Vec<_>>()
                };
                assert_eq!(dense_at(&new), dense_at(&old));
                assert_eq!(new.verdict, old.verdict);
                if budget >= 48 {
                    assert_eq!(new.verdict, Verdict::Exact);
                    assert_eq!(dense_at(&new).len(), dense.len());
                }
            }
        }
        assert_eq!(book.snapshot(), before);
    }
}

#[test]
fn dense_guarded_scan_cannot_consume_a_protected_dense_coordinate() {
    // At raw permutation index 1,746, 22933*n + 0x05a3 wraps to 0xffdd.
    // Clearing bit positions 5 and 1 protects it for guard mask 2 (bit index 1).
    let protected = 0xffddu16;
    assert_eq!(1746u16.wrapping_mul(22933).wrapping_add(0x05a3), protected);
    assert!(dense_positions(2).contains(&protected));
    let mut bank = Bank {
        tables: vec![vec![0; DOMAIN]; TASKS],
    };
    bank.tables[1][usize::from(protected)] = 1;
    let known = vec![0; DOMAIN];
    let mut book = Notebook::new(&bank);
    // The snapshot requires distinct first two leaf IDs. Operations 0, 2
    // and 3 remain identically zero; only the unused operation 1 differs.
    append_examined(&mut book, 2, 0x0700, [0, 2, 3], &known);
    let book = restored(book);
    let before = book.snapshot();
    let index = book.archive_recognizer(Strategy::Balanced);
    let old = checked(&index, &known, 48, Mode::Legacy);
    let new = checked(&index, &known, 48, Mode::DenseGuarded);
    assert_eq!(new.questions, old.questions);
    assert_eq!(new.verdict, Verdict::Exact);
    assert!(new.bank_values > TASKS * 12, "the alternative scan ran");
    assert_eq!(book.snapshot(), before);
}

fn digest(reference: &[u8]) -> String {
    let mut text = String::new();
    for byte in sha256(reference) {
        write!(&mut text, "{byte:02x}").unwrap();
    }
    text
}

fn scattered_positions() -> Vec<u16> {
    let positions: Vec<_> = (0..32u16)
        .map(|i| {
            let mut p = i.wrapping_mul(4057).wrapping_add(0x2468);
            loop {
                let [a, b] = p.to_be_bytes();
                if !TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)) {
                    return p;
                }
                p = p.wrapping_add(1);
            }
        })
        .collect();
    assert_eq!(positions.iter().collect::<BTreeSet<_>>().len(), 32);
    positions
}

fn control_panel(bank_name: &str, bank: &Bank, leaves: [usize; 3], known: &[u8]) {
    let book = archive(bank, leaves, known);
    let before = book.snapshot();
    let index = book.archive_recognizer(Strategy::Balanced);
    assert_eq!(index.binding_count(), 1);
    let withheld: Vec<_> = TRAIN
        .iter()
        .chain(&DEV)
        .map(|&(a, b)| u16::from_be_bytes([a, b]))
        .collect();
    assert_eq!(withheld.len(), 32);
    let prefix = (0..12u16)
        .map(|n| n.wrapping_mul(22933).wrapping_add(0x05a3))
        .collect();
    let mut cases = vec![("known", 0, None)];
    for (name, positions) in [
        ("dense", dense_positions(1)),
        ("prefix", prefix),
        ("scattered", scattered_positions()),
        ("hidden", withheld),
    ] {
        cases.extend(
            positions
                .into_iter()
                .enumerate()
                .map(|(i, p)| (name, i, Some(p))),
        );
    }
    assert_eq!(cases.len(), 109);
    for (name, case, position) in cases {
        let mut reference = known.to_vec();
        if let Some(p) = position {
            reference[usize::from(p)] ^= 1;
            assert_ne!(reference, known);
        }
        let target_digest = digest(&reference);
        let coordinate = position.map_or_else(String::new, |p| p.to_string());
        for budget in [48, 64] {
            for mode in [Mode::Legacy, Mode::BankAware, Mode::DenseGuarded] {
                let run = checked(&index, &reference, budget, mode);
                if let Some(p) = position {
                    if run.questions.contains(&p) {
                        assert_eq!(run.verdict, Verdict::Novel);
                        assert_eq!(run.exam_comparisons, 0);
                    } else {
                        assert_eq!(run.verdict, Verdict::Refuted);
                        assert_eq!(run.exam_comparisons, usize::from(p) + 1);
                    }
                    if name == "dense" && !matches!(mode, Mode::BankAware) {
                        assert_eq!(run.verdict, Verdict::Novel);
                    }
                    if name == "hidden" {
                        assert_eq!(run.verdict, Verdict::Refuted);
                    }
                } else {
                    assert_eq!(run.verdict, Verdict::Exact);
                    assert_eq!(run.exam_comparisons, DOMAIN);
                }
                println!(
                    "R8N_CONTROL,{bank_name},{name},{case},{coordinate},{mode:?},{budget},{:?},{},{},{},{target_digest}",
                    run.verdict, run.questions.len(), run.bank_values, run.exam_comparisons
                );
            }
        }
    }
    assert_eq!(book.snapshot(), before);
}

#[test]
fn dense_guarded_colliding_dense_prefix_scattered_and_hidden_controls() {
    let bank = colliding_bank();
    let known = domain(|a, b| u8::from(b & 1 == 0 && a >> 6 == 0 && (a & 7).count_ones() % 2 == 1));
    control_panel("Colliding", &bank, [0, 1, 0], &known);
}

#[test]
fn dense_guarded_verified_operations_dense_prefix_scattered_and_hidden_controls() {
    let bank = verified_fixture();
    let known = domain(|a, b| {
        let op = if b & 1 != 0 {
            3
        } else {
            (a & 7).count_ones() as usize % 2
        };
        oracle(op, a, b)
    });
    control_panel("VerifiedR6", &bank, [0, 1, 3], &known);
}
