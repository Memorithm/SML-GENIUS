//! R8l protocol: fixed distinct targets, one retained notebook per arm.
use super::*;
use std::collections::BTreeSet;
use std::fmt::Write;

const PROPOSALS: usize = 96;
const KEYS: usize = 8;

fn table(mut f: impl FnMut(u8, u8) -> u8) -> Vec<u8> {
    (0..=u16::MAX)
        .map(|p| {
            let [a, b] = p.to_be_bytes();
            f(a, b)
        })
        .collect()
}

fn digest(reference: &[u8]) -> String {
    let mut sha = Sha256::default();
    sha.update(reference);
    let mut hex = String::with_capacity(64);
    for byte in sha.finish() {
        write!(&mut hex, "{byte:02x}").unwrap();
    }
    hex
}

struct Target {
    op: u8,
    mask: u8,
    reference: Vec<u8>,
    digest: String,
}

fn schedule(seed: u32) -> Vec<Target> {
    let masks: Vec<_> = (1u8..64).filter(|m| m.count_ones() >= 3).collect();
    assert_eq!(masks.len(), 42);
    let mut pools: [Vec<u8>; 3] = std::array::from_fn(|_| masks.clone());
    let mut state = seed.wrapping_mul(0x9e3779b9);
    let targets: Vec<_> = (0..PROPOSALS)
        .map(|i| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let pool = &mut pools[i % 3];
            let mask = pool.swap_remove(state as usize % pool.len());
            let op = (i % 3 + 1) as u8;
            let reference = table(|a, b| {
                if b & 1 == 0 && a >> 6 == op - 1 && (a & mask).count_ones() % 2 == 1 {
                    op
                } else {
                    0
                }
            });
            Target {
                op,
                mask,
                digest: digest(&reference),
                reference,
            }
        })
        .collect();
    // Compare complete tables, so uniqueness does not depend on hashing.
    let unique: BTreeSet<_> = targets.iter().map(|t| &t.reference).collect();
    assert_eq!(unique.len(), PROPOSALS);
    targets
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    Historical,
    Balanced,
}

#[derive(Default, Debug)]
struct Totals {
    admitted: usize,
    known: usize,
    screen_unresolved: usize,
    study_unresolved: usize,
    outside: usize,
    full: usize,
    refuted: usize,
    labels: usize,
    peak_labels: usize,
    screening: usize,
    exams: usize,
    build_predictions: usize,
    prefix_stops: usize,
    automatic_comparisons: usize,
    triple_comparisons: usize,
    triples: usize,
    triple_limited: usize,
    freed: usize,
    replay_comparisons: usize,
    repeat_known: usize,
    repeat_unresolved: usize,
    repeat_labels: usize,
    repeat_exams: usize,
}

struct Saved {
    key: u64,
    revision: usize,
    target: usize,
}

fn observe<'a>(
    book: &mut Notebook<'a>,
    mode: Mode,
    key: u64,
    reference: &[u8],
) -> (Observation<'a>, consolidation::shared::Sharing) {
    let revision = book.revision(key);
    match mode {
        Mode::Historical => book.observe_sharing(key, revision, reference),
        Mode::Balanced => book.observe_sharing_balanced(key, revision, reference),
    }
    .unwrap()
}

fn checkpoint(book: &Notebook<'_>, targets: &[Target], saved: &[Saved]) -> usize {
    let mut revisions = [0; KEYS];
    for saved in saved {
        let reference = &targets[saved.target].reference;
        let play = book.at(saved.key, saved.revision).unwrap();
        for p in 0..=u16::MAX {
            let [a, b] = p.to_be_bytes();
            assert_eq!(
                play.predict(a, b),
                reference[usize::from(p)],
                "archived key {} revision {} input {p}",
                saved.key,
                saved.revision
            );
        }
        revisions[saved.key as usize] = saved.revision;
    }
    for (key, &revision) in revisions.iter().enumerate() {
        assert_eq!(book.revision(key as u64), revision);
        let Some(last) = saved.iter().rev().find(|s| s.key == key as u64) else {
            assert!(book.latest(key as u64).is_none());
            continue;
        };
        let latest = book.latest(key as u64).unwrap();
        for p in 0..=u16::MAX {
            let [a, b] = p.to_be_bytes();
            assert_eq!(
                latest.predict(a, b),
                targets[last.target].reference[usize::from(p)]
            );
        }
    }
    assert_eq!(book.revision_count(), saved.len());
    saved.len() * DOMAIN
}

fn run_arm(seed: u32, mode: Mode, bank: &Bank, targets: &[Target]) {
    let mut book = Notebook::new(bank);
    let mut saved = Vec::new();
    let mut total = Totals::default();
    for (i, target) in targets.iter().enumerate() {
        let key = (i % KEYS) as u64;
        let revision = book.revision(key);
        let before = book.snapshot();
        let (obs, work) = observe(&mut book, mode, key, &target.reference);
        let c = &obs.result.counts;
        assert!(obs.screening_labels <= c.labels && c.labels <= 192);
        assert!(c.exam_comparisons <= DOMAIN);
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
            // This panel is below capacity. A refusal must be byte-stable.
            assert_eq!(book.snapshot(), before);
        }
        println!(
            "R8L_PROPOSAL,{seed},{mode:?},{i},{key},{revision},{},{},{},{:?},{},{},{},{},{},{maintenance},{},{}",
            target.op, target.mask, target.digest, obs.route, c.labels,
            obs.screening_labels, c.exam_comparisons, obs.build_predictions,
            obs.prefix_budget_exhausted, book.revision_count(), book.rule_count()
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
            println!(
                "R8L_CHECKPOINT,{seed},{mode:?},{},{},{},{},{},{},{},{},{},{}",
                i + 1,
                saved.len(),
                work.freed,
                work.moved,
                work.comparisons,
                work.limited,
                book.rule_count(),
                bytes.len(),
                total.replay_comparisons,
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
            assert_eq!(work.maintenance.direct.comparisons, 0);
            assert!(work.maintenance.batch.is_none());
            assert_eq!(work.synthesis.comparisons, 0);
            total.repeat_labels += obs.result.counts.labels;
            total.repeat_exams += obs.result.counts.exam_comparisons;
            assert_eq!(book.snapshot(), frozen);
        }
    }
    assert!(book.latest(u64::MAX).is_none());
    println!(
        "R8L_TOTAL,{seed},{mode:?},{total:?},rules={},bytes={}",
        book.rule_count(),
        frozen.0.len()
    );
}

fn compare(seed: u32) {
    let bank = Bank {
        tables: (0u8..4)
            .map(|op| table(|a, _| if a >> 6 == op.wrapping_sub(1) { op } else { 0 }))
            .collect(),
    };
    let targets = schedule(seed);
    for mode in [Mode::Historical, Mode::Balanced] {
        run_arm(seed, mode, &bank, &targets);
    }
}

#[test]
fn r8l_continuous_distinct_stream_seed_145() {
    compare(145);
}

#[test]
fn r8l_continuous_distinct_stream_seed_146() {
    compare(146);
}

mod bank_aware;

mod dense_guarded;
