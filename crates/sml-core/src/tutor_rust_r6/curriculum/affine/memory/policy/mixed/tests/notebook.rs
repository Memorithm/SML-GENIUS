use super::*;
use paged::notebook::{Notebook, Playback};

// Odd multiplication and rotation permute the 64-bit keys. These IDs
// are fixed by the lesson position before seeing the target or selector.
fn key(n: usize) -> u64 {
    (n as u64).wrapping_mul(0x9e3779b97f4a7c15).rotate_left(31)
}

fn matches_table(play: &Playback<'_>, expected: &[u8]) -> bool {
    expected.iter().enumerate().all(|(p, &y)| {
        let [a, b] = (p as u16).to_be_bytes();
        play.predict(a, b) == y
    })
}

fn roundtrip<'a>(book: Notebook<'a>, bank: &'a Bank) -> Notebook<'a> {
    let path = std::env::temp_dir().join(format!(
        "sml-r8a-{}-{}.bin",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let pin = book.save_new(&path).unwrap();
    drop(book);
    let restored = Notebook::load(bank, &path, pin).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(restored.snapshot().1, pin);
    restored
}

#[test]
#[ignore = "R8a named playback and four successive revisions with complete exams"]
fn named_replay() {
    let bank = verified_fixture();
    let mut book = Notebook::new(&bank);
    let mut originals = Vec::new();
    let mut stats = Stats::default();
    for (block, shift) in [1, 4, 9, 13, 2, 7, 11].into_iter().enumerate() {
        let lessons = panels(shift, block >= 4);
        for round in 0..36 {
            for j in 0..10 {
                let id = key(originals.len());
                let k = (j + round * 3 + block) % 10;
                let t = &lessons[k][(round * 17 + block * 5) % 36];
                stats.add(book.study(id, 0, t).unwrap());
                assert_eq!(book.revision(id), 1);
                originals.push(t.clone());
            }
        }
        book = roundtrip(book, &bank);
        println!("block {block} {stats:?} size {}", book.snapshot().0.len());
    }
    let initial = book.snapshot();
    anonymous(
        &book,
        &originals.iter().map(Vec::as_slice).collect::<Vec<_>>(),
    );
    let mut wrong = 0;
    for (n, t) in originals.iter().enumerate().rev() {
        assert!(matches_table(&book.latest(key(n)).unwrap(), t));
        wrong += usize::from(matches_table(
            &book.latest(key((n + 1) % originals.len())).unwrap(),
            t,
        ));
    }
    assert_eq!(stats.totals(), [68, 2452, 0, 0, 52437, 133, 56]);
    assert_eq!((wrong, book.rule_count(), initial.0.len()), (0, 68, 36546));
    assert_eq!(book.snapshot(), initial);
    println!(
        "initial {stats:?}, wrong key exact {wrong}, rules {}, size {}",
        book.rule_count(),
        initial.0.len()
    );

    let mut history: Vec<Vec<Vec<u8>>> = Vec::new();
    let schedule = [
        (2, 1175, 137),
        (6, 1290, 129),
        (10, 1186, 125),
        (14, 1205, 126),
    ];
    for (step, (shift, cost, peak)) in schedule.into_iter().enumerate() {
        let panels = panels(shift, false);
        let mut updates = Vec::new();
        let mut changes = Stats::default();
        for (n, original) in originals.iter().take(40).enumerate() {
            let id = key(n);
            let t = &panels[n % 10][(n / 10 * 17 + step * 5) % 36];
            let previous = history.last().map_or(original, |last| &last[n]);
            assert_ne!(previous, t);
            assert_eq!(book.revision(id), step + 1);
            let report = book.study(id, step + 1, t).unwrap();
            changes.add(report);
            assert_eq!(book.revision(id), step + 2);
            updates.push(t.clone());
        }
        println!(
            "step {step} {changes:?}, rules {}, revisions {}, size {}",
            book.rule_count(),
            book.revision_count(),
            book.snapshot().0.len()
        );
        assert_eq!(changes.totals(), [10, 30, 0, 0, cost, peak, 8]);
        assert_eq!(book.rule_count(), 68 + 10 * (step + 1));
        assert_eq!(book.revision_count(), 2520 + 40 * (step + 1));
        history.push(updates);
        book = roundtrip(book, &bank);
        let snapshot = book.snapshot();
        assert_eq!(snapshot.0.len(), 36546 + 1000 * (step + 1));
        for (n, original) in originals.iter().enumerate().rev() {
            assert!(matches_table(&book.at(key(n), 1).unwrap(), original));
            if n < 40 {
                for (i, version) in history.iter().enumerate() {
                    assert!(matches_table(&book.at(key(n), i + 2).unwrap(), &version[n]));
                }
                assert!(matches_table(
                    &book.latest(key(n)).unwrap(),
                    &history[step][n]
                ));
            } else {
                assert_eq!(book.revision(key(n)), 1);
            }
        }
        if step == 3 {
            let active: Vec<_> = history[step]
                .iter()
                .chain(&originals[40..])
                .map(Vec::as_slice)
                .collect();
            anonymous(&book, &active);
        }
        assert_eq!(book.snapshot(), snapshot);
    }
}

fn anonymous(book: &Notebook<'_>, targets: &[&[u8]]) {
    use paged::notebook::recognition::{Identification, Strategy};
    // [labels, maximum questions, predictions used to build the tree]
    let expected = match book.revision_count() {
        2520 => [[19780, 12, 143050], [16860, 9, 707602]],
        2680 => [[19803, 13, 142240], [16990, 9, 866809]],
        _ => panic!("unexpected generation"),
    };
    for (strategy, [labels, peak, work]) in [Strategy::FirstDisagreement, Strategy::Balanced]
        .into_iter()
        .zip(expected)
    {
        let index = book.recognizer(strategy);
        let mut totals = [0usize; 6];
        for &t in targets {
            let mut seen = std::collections::BTreeSet::new();
            let proposal = index.nominate(64, |a, b| {
                assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
                let p = u16::from_be_bytes([a, b]);
                assert!(seen.insert(p));
                t[usize::from(p)]
            });
            assert!(seen.len() <= 64);
            totals[0] += seen.len();
            totals[1] = totals[1].max(seen.len());
            match proposal {
                Identification::Proposed(play) if matches_table(play, t) => totals[2] += 1,
                Identification::Proposed(_) => totals[3] += 1,
                Identification::Outside => totals[4] += 1,
                Identification::Unresolved => totals[5] += 1,
            }
        }
        assert_eq!(index.binding_count(), 2448);
        assert_eq!(index.build_predictions(), work);
        assert_eq!(totals, [labels, peak, 2520, 0, 0, 0]);
        println!(
            "anonymous {} candidates {} predictions {} {totals:?}",
            book.revision_count(),
            index.binding_count(),
            index.build_predictions()
        );
    }
}
