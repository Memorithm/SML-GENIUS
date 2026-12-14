use super::*;
use paged::notebook::{automatic::Route, Notebook};

#[test]
#[ignore = "R8d interleaved learning, replays and reloads"]
fn stream() {
    for short in [true, false] {
        scenario(short);
    }
}
fn scenario(short: bool) {
    let bank = verified_fixture();
    let mut m = Notebook::new(&bank);
    let mut saved = Vec::new();
    let mut distinct = std::collections::BTreeSet::new();
    let expected: &[[usize; 5]] = if short {
        &[
            [10, 44, 6, 1559, 134],
            [10, 46, 4, 1516, 124],
            [9, 45, 6, 1528, 125],
            [10, 45, 5, 1567, 123],
        ]
    } else {
        &[
            [10, 50, 0, 1653, 134],
            [10, 50, 0, 1606, 124],
            [10, 50, 0, 1696, 125],
            [10, 50, 0, 1660, 125],
            [9, 51, 0, 1602, 126],
            [10, 50, 0, 1571, 125],
        ]
    };
    for (block, shift) in [1, 4, 9, 13, 2, 7]
        .into_iter()
        .take(if short { 4 } else { 6 })
        .enumerate()
    {
        let panel = panels(shift, block >= 4);
        let mut stats = [0usize; 10];
        for i in 0..60 {
            let t = &panel[(i + block) % 10][(i / 10 * 17 + block * 5) % 36];
            assert!(distinct.insert(crate::elastic_ngram_paged_sha::sha256(t)));
            let key = (block * 60 + i) as u64;
            let before = m.snapshot();
            let r = if short {
                m.short_control(key, t)
            } else {
                m.observe(key, 0, t)
            }
            .unwrap();
            let c = r.result.counts;
            assert!(r.screening_labels <= 48 && r.screening_labels <= c.labels && c.labels <= 192);
            stats[6] += c.labels;
            stats[7] = stats[7].max(c.labels);
            stats[8] += r.build_predictions;
            match r.route {
                Route::Study(Action::Learned) => stats[0] += 1,
                Route::Study(Action::Reused) => stats[1] += 1,
                Route::Known => stats[2] += 1,
                Route::Refuted => stats[3] += 1,
                Route::Study(Action::Refuted) => stats[4] += 1,
                _ => stats[5] += 1,
            }
            if m.revision(key) == 1 {
                assert_eq!(c.exam_comparisons, DOMAIN);
                saved.push((key, t.clone()));
            } else {
                assert_eq!(m.snapshot(), before);
            }
            if i % 5 == 4 {
                let (id, old) = &saved[(i * 13 + block) % saved.len()];
                let frozen = m.snapshot();
                let r = m.observe(*id, 1, old).unwrap();
                assert_eq!(r.route, Route::Known);
                stats[9] += r.result.counts.labels;
                assert_eq!(m.snapshot(), frozen);
            }
        }
        let [learned, reused, misses, labels, peak] = expected[block];
        assert_eq!(stats[..8], [learned, reused, 0, misses, 0, 0, labels, peak]);
        assert_eq!(stats[9], 576);
        assert_eq!(m.revision_count(), saved.len());
        let (data, pin) = m.snapshot();
        m = Notebook::restore(&bank, &data, pin).unwrap();
        for (key, t) in &saved {
            let play = m.latest(*key).unwrap();
            for p in 0..=u16::MAX {
                let [a, b] = p.to_be_bytes();
                assert_eq!(play.predict(a, b), t[usize::from(p)]);
            }
        }
        println!(
            "block {block} stats {stats:?} rules {} retained {} bytes {}",
            m.rule_count(),
            saved.len(),
            data.len()
        );
    }
}
