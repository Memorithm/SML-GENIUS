use super::super::super::super::super::tests::domain;
use super::*;

fn lesson(mask: u8) -> Vec<u8> {
    domain(|a, b| {
        if b & 1 != 0 {
            3
        } else {
            u8::from(a & mask == mask)
        }
    })
}

fn incoming(mask: u8) -> Vec<u8> {
    domain(|a, b| {
        if a & 1 == 0 {
            2
        } else {
            u8::from(a & mask == mask && b & 1 != 0)
        }
    })
}

fn replay(m: &Notebook<'_>, saved: &[Vec<u8>]) {
    assert_eq!(m.revision_count(), saved.len());
    for (i, t) in saved.iter().enumerate() {
        let play = m.at(0, i + 1).unwrap();
        for p in 0..=u16::MAX {
            let [a, b] = p.to_be_bytes();
            assert_eq!(play.predict(a, b), t[usize::from(p)]);
        }
    }
}

#[test]
fn saturation() {
    let bank = Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    };
    let mut m = Notebook::new(&bank);
    let mut saved = Vec::new();
    let mut fillers = (12u8..=254).filter(|m| m.count_ones() >= 3);
    for mask in [7, 11] {
        // Two distinct functions plus a repeated version per page.
        for y in [1, 3, 1] {
            let t = domain(|a, b| if a & mask == mask && b & 1 != 0 { y } else { 0 });
            let r = m.study(0, saved.len(), &t).unwrap();
            assert!(matches!(
                r.decision.action,
                Action::Learned | Action::Reused
            ));
            saved.push(t);
        }
        for _ in 1..CAPACITY {
            let t = lesson(fillers.next().unwrap());
            assert_eq!(
                m.study(0, saved.len(), &t).unwrap().decision.action,
                Action::Learned
            );
            saved.push(t);
        }
    }
    // A different key with an incompatible binding blocks replacement
    // even though all three earlier revisions can migrate.
    let (data, pin) = m.snapshot();
    let mut blocked = Notebook::restore(&bank, &data, pin).unwrap();
    let extra = domain(|a, b| {
        if b & 1 == 0 {
            2
        } else {
            3 * u8::from(a & 7 == 7)
        }
    });
    assert_eq!(
        blocked.study(42, 0, &extra).unwrap().decision.action,
        Action::Reused
    );
    let unchanged = blocked.snapshot();
    let (r, s) = blocked
        .observe_consolidating(0, saved.len(), &incoming(7))
        .unwrap();
    assert_eq!(r.route, Route::Study(Action::Full));
    assert_eq!(s.moved, 0);
    assert!(s.comparisons >= 2 * DOMAIN);
    assert_eq!(blocked.snapshot(), unchanged);

    for mask in [7, 11] {
        let next = incoming(mask);
        let before = m.snapshot();
        let control = m.observe(0, saved.len(), &next).unwrap();
        assert_eq!(control.route, Route::Study(Action::Full));
        assert_eq!(before, m.snapshot());
        let (r, s) = m.observe_consolidating(0, saved.len(), &next).unwrap();
        println!(
            "mask={mask} labels={} moved={} comparisons={}",
            r.result.counts.labels, s.moved, s.comparisons
        );
        assert_eq!(r.route, Route::Study(Action::Learned));
        assert_eq!(r.result.counts.labels, control.result.counts.labels);
        assert_eq!(r.result.counts.exam_comparisons, DOMAIN);
        assert_eq!(s.moved, 3);
        assert!(s.comparisons >= 2 * DOMAIN);
        saved.push(next);
        let (bytes, pin) = m.snapshot();
        m = Notebook::restore(&bank, &bytes, pin).unwrap();
        assert_eq!(m.snapshot(), (bytes, pin));
        assert_eq!(m.rule_count(), 128);
        replay(&m, &saved);
    }
    let frozen = m.snapshot();
    let (r, s) = m
        .observe_consolidating(0, saved.len(), &lesson(255))
        .unwrap();
    assert_eq!(r.route, Route::Study(Action::Full));
    assert_eq!(s.moved, 0);
    assert_eq!(m.snapshot(), frozen);
}

#[test]
fn batch_replay() {
    let bank = Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    };
    let mut m = Notebook::new(&bank);
    let mut saved = Vec::new();
    let mut fillers = (8u8..=254).filter(|m| m.count_ones() >= 3);
    for mask in (7u8..=255)
        .filter(|m| m & 1 != 0 && m.count_ones() >= 3)
        .take(32)
    {
        let old = domain(|a, b| u8::from(a & mask == mask && b & 1 != 0));
        for t in [
            old,
            incoming(mask),
            lesson(fillers.next().unwrap()),
            lesson(fillers.next().unwrap()),
        ] {
            assert_eq!(
                m.study(0, saved.len(), &t).unwrap().decision.action,
                Action::Learned,
                "mask {mask} revision {}",
                saved.len()
            );
            saved.push(t);
        }
    }
    let before = m.snapshot();
    let control = lesson(fillers.clone().next().unwrap());
    assert_eq!(
        m.study(0, saved.len(), &control).unwrap().decision.action,
        Action::Full
    );
    assert_eq!(m.snapshot(), before);
    let stats = m.compact();
    println!("{stats:?}");
    assert_eq!(stats.freed, 32);
    assert_eq!(stats.moved, 32);
    assert!(!stats.limited);
    assert_eq!(m.rule_count(), 96);
    let (data, pin) = m.snapshot();
    assert_eq!(before.0.len() - data.len(), 32 * ENTRY);
    m = Notebook::restore(&bank, &data, pin).unwrap();
    replay(&m, &saved);
    assert_eq!(m.compact().freed, 0);
    assert_eq!(m.snapshot(), (data, pin));
    for _ in 0..32 {
        let t = lesson(fillers.next().unwrap());
        assert_eq!(
            m.study(0, saved.len(), &t).unwrap().decision.action,
            Action::Learned
        );
        saved.push(t);
    }
    let (data, pin) = m.snapshot();
    m = Notebook::restore(&bank, &data, pin).unwrap();
    assert_eq!(m.rule_count(), 128);
    replay(&m, &saved);
}

#[test]
fn batch_budget_respects_all_keys() {
    let bank = Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    };
    let mut m = Notebook::new(&bank);
    for key in [1u8, 3] {
        let t = domain(|a, b| if a & 7 == 7 && b & 1 != 0 { key } else { 0 });
        m.study(u64::from(key), 0, &t).unwrap();
    }
    m.study(2, 0, &incoming(7)).unwrap();
    assert_eq!(m.rule_count(), 2);
    let before = m.snapshot();
    let partial = m.compact_with_budget(DOMAIN);
    assert!(partial.limited);
    assert_eq!(
        (partial.comparisons, partial.freed, partial.moved),
        (DOMAIN, 0, 0)
    );
    assert_eq!(m.snapshot(), before);
    let full = m.compact();
    assert_eq!((full.freed, full.moved, m.rule_count()), (1, 2, 1));
    let (data, pin) = m.snapshot();
    let restored = Notebook::restore(&bank, &data, pin).unwrap();
    for key in [1u8, 3] {
        let play = restored.latest(u64::from(key)).unwrap();
        for p in 0..=u16::MAX {
            let [a, b] = p.to_be_bytes();
            assert_eq!(
                play.predict(a, b),
                if a & 7 == 7 && b & 1 != 0 { key } else { 0 }
            );
        }
    }
}

#[test]
fn partial_batch_publishes_only_completed_transfers() {
    let bank = Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    };
    let mut m = Notebook::new(&bank);
    let old = |mask| domain(|a, b| u8::from(a & mask == mask && b & 1 != 0));
    let saved = vec![old(7), incoming(7), old(11)];
    for (revision, reference) in saved.iter().enumerate() {
        assert_eq!(
            m.study(0, revision, reference).unwrap().decision.action,
            Action::Learned
        );
    }
    assert_eq!(m.rule_count(), 3);
    let before = m.snapshot();
    let last = &m.pages.first.entries[2];
    let untouched = (last.predicate, last.leaves, last.digest);

    // The first complete proof uses the entire budget. A later source
    // cannot start another proof, but the verified first transfer commits.
    let stats = m.compact_with_budget(DOMAIN);
    assert!(stats.limited);
    assert_eq!(
        (stats.freed, stats.moved, stats.comparisons),
        (1, 1, DOMAIN)
    );
    assert_eq!((m.rule_count(), m.revision_count()), (2, saved.len()));
    let last = &m.pages.first.entries[1];
    assert_eq!((last.predicate, last.leaves, last.digest), untouched);
    let (data, pin) = m.snapshot();
    assert_eq!(before.0.len() - data.len(), ENTRY);
    assert_ne!(before.1, pin);
    let restored = Notebook::restore(&bank, &data, pin).unwrap();
    replay(&restored, &saved);
}

#[test]
fn continuous_cycles() {
    let bank = Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    };
    let mut m = Notebook::new(&bank);
    let mut saved = Vec::new();
    let mut fillers = (8u8..=254).filter(|m| m.count_ones() >= 3);
    let mut masks = (7u8..=255).filter(|m| m & 1 != 0 && m.count_ones() >= 3);
    for pairs in [32, 15, 7, 3, 1, 0] {
        for mask in masks.by_ref().take(pairs) {
            let old = domain(|a, b| u8::from(a & mask == mask && b & 1 != 0));
            for t in [old, incoming(mask)] {
                assert_eq!(
                    m.study(0, saved.len(), &t).unwrap().decision.action,
                    Action::Learned
                );
                saved.push(t);
            }
        }
        while m.rule_count() < 128 {
            let t = lesson(fillers.next().unwrap());
            assert_eq!(
                m.study(0, saved.len(), &t).unwrap().decision.action,
                Action::Learned
            );
            saved.push(t);
        }
        let before = m.snapshot();
        let (known, work) = m.observe_continuous(0, saved.len(), &saved[0]).unwrap();
        assert_eq!(known.route, Route::Known);
        assert!(work.batch.is_none());
        assert_eq!(m.snapshot(), before);
        let next = lesson(fillers.next().unwrap());
        let control = m.observe(0, saved.len(), &next).unwrap();
        assert_eq!(control.route, Route::Study(Action::Full));
        let (r, work) = m.observe_continuous(0, saved.len(), &next).unwrap();
        let batch = work.batch.unwrap();
        println!(
            "revisions={} freed={} labels={} checks={}",
            saved.len(),
            batch.freed,
            r.result.counts.labels,
            batch.comparisons
        );
        assert_eq!(batch.freed, pairs);
        assert!(!batch.limited);
        assert_eq!(r.result.counts.exam_comparisons, DOMAIN);
        assert_eq!(r.result.counts.labels, control.result.counts.labels);
        if pairs == 0 {
            assert_eq!(r.route, Route::Study(Action::Full));
            assert_eq!(m.snapshot(), before);
        } else {
            assert_eq!(r.route, Route::Study(Action::Learned));
            assert_eq!(m.rule_count(), 129 - pairs);
            saved.push(next);
        }
        let (data, pin) = m.snapshot();
        m = Notebook::restore(&bank, &data, pin).unwrap();
        replay(&m, &saved);
    }
    assert_eq!(saved.len(), 186);
}

#[test]
fn shared_route() {
    let bank = Bank {
        tables: vec![
            vec![0; DOMAIN],
            domain(|a, _| u8::from(a < 128)),
            domain(|a, _| 2 * u8::from(a >= 128)),
            vec![3; DOMAIN],
        ],
    };
    let mut m = Notebook::new(&bank);
    let left = domain(|a, b| {
        if b & 1 != 0 {
            3
        } else {
            u8::from(a < 128 && (a & 7).count_ones() % 2 == 1)
        }
    });
    let right = domain(|a, b| {
        if b & 1 != 0 {
            3
        } else {
            2 * u8::from(a >= 128 && (a & 28).count_ones() % 2 == 1)
        }
    });
    let mut saved = vec![left.clone(), left];
    for mask in (7u8..=255).filter(|m| m.count_ones() >= 3).take(127) {
        saved.push(domain(
            |a, b| if b & 1 != 0 || a & mask == mask { 3 } else { 0 },
        ));
    }
    for (rev, t) in saved.iter().enumerate() {
        let r = m.study(0, rev, t).unwrap();
        assert!(
            matches!(r.decision.action, Action::Learned | Action::Reused),
            "{rev} {:?}",
            r.decision.action
        );
    }
    assert_eq!(m.rule_count(), 128);
    let before = m.snapshot();
    let (control, _) = m.observe_continuous(0, saved.len(), &right).unwrap();
    assert_eq!(control.route, Route::Study(Action::Full));
    assert_eq!(m.snapshot(), before);
    // Another key needs the original parity on both halves.
    let mut blocked = Notebook::restore(&bank, &before.0, before.1).unwrap();
    let strict = domain(|a, b| {
        if b & 1 != 0 || (a & 7).count_ones() % 2 == 1 {
            3
        } else {
            0
        }
    });
    assert_eq!(
        blocked.study(42, 0, &strict).unwrap().decision.action,
        Action::Reused
    );
    let frozen = blocked.snapshot();
    let (refused, attempt) = blocked.observe_sharing(0, saved.len(), &right).unwrap();
    assert_eq!(refused.route, Route::Study(Action::Full));
    assert!(attempt.synthesis.comparisons > 0 && !attempt.limited);
    assert_eq!(blocked.snapshot(), frozen);
    let (obs, work) = m.observe_sharing(0, saved.len(), &right).unwrap();
    println!("{work:?}");
    assert_eq!(obs.route, Route::Study(Action::Learned));
    assert_eq!(obs.result.counts.labels, control.result.counts.labels);
    assert_eq!(obs.result.counts.exam_comparisons, DOMAIN);
    assert_eq!(work.synthesis.moved, 2);
    assert!(!work.limited);
    saved.push(right);
    let (data, pin) = m.snapshot();
    let restored = Notebook::restore(&bank, &data, pin).unwrap();
    assert_eq!(restored.rule_count(), 128);
    assert_eq!(
        restored.pages.first.entries[0]
            .predicate
            .interactions()
            .len(),
        4
    );
    replay(&restored, &saved);
}

#[test]
fn triple_streams() {
    let bank = Bank {
        tables: (0u8..4)
            .map(|op| domain(|a, _| if a >> 6 == op.wrapping_sub(1) { op } else { 0 }))
            .collect(),
    };
    for masks in [[7, 14, 28], [11, 22, 44], [13, 26, 52]] {
        let mut m = Notebook::new(&bank);
        let mut saved = Vec::new();
        for (i, mask) in masks.into_iter().enumerate() {
            let t = domain(|a, b| {
                if b & 1 == 0 && usize::from(a >> 6) == i && (a & mask).count_ones() % 2 == 1 {
                    i as u8 + 1
                } else {
                    0
                }
            });
            let r = m.study(0, saved.len(), &t).unwrap();
            if masks[0] == 7 && i == 2 {
                assert_eq!(r.decision.action, Action::Refuted);
                continue;
            }
            assert_eq!(r.decision.action, Action::Learned);
            saved.push(t);
        }
        let before = m.snapshot();
        assert_eq!(m.compact().freed, 0);
        assert_eq!(m.snapshot(), before);
        if saved.len() == 2 {
            assert_eq!(m.compact_three().freed, 0);
            assert_eq!(m.snapshot(), before);
            replay(&m, &saved);
            continue;
        }
        let cut = m.triple_search(DOMAIN);
        assert!(cut.limited);
        assert_eq!(m.snapshot(), before);
        let stats = m.compact_three();
        println!("{masks:?} {stats:?}");
        assert_eq!((stats.freed, stats.moved, m.rule_count()), (2, 3, 1));
        let (data, pin) = m.snapshot();
        assert_eq!(before.0.len() - data.len(), 2 * ENTRY);
        let loaded = Notebook::restore(&bank, &data, pin).unwrap();
        replay(&loaded, &saved);
    }
}

#[test]
fn triple_streams_independent_parities() {
    let bank = Bank {
        tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
    };
    let mut m = Notebook::new(&bank);
    for mask in [7, 14, 28] {
        let t = domain(|a, b| {
            if b & 1 != 0 {
                3
            } else {
                ((a & mask).count_ones() % 2) as u8
            }
        });
        assert_eq!(
            m.study(0, m.revision(0), &t).unwrap().decision.action,
            Action::Learned
        );
    }
    let before = m.snapshot();
    let stats = m.compact_three();
    assert!(!stats.limited);
    assert_eq!(stats.freed, 0);
    assert_eq!(before, m.snapshot());
}

#[test]
fn triple_streams_seeded() {
    for (seeds, baseline, improved) in [
        (1u32..=16, (36, 7), (48, 16)),
        (17..=80, (151, 29), (188, 60)),
    ] {
        assert_eq!(stream_outcomes(seeds.clone(), StudyMode::Mixed), baseline);
        let (retained, merged) = stream_outcomes(seeds, StudyMode::Discriminating);
        assert!(retained >= improved.0 && merged >= improved.1);
    }
}

#[test]
fn balanced_streams() {
    // The final range was fixed before measuring this policy. It uses the
    // same generator and bank, not an independent real-world distribution.
    for (seeds, expected) in [
        (1..=16, (48, 16)),
        (17..=80, (192, 64)),
        (81..=144, (192, 64)),
    ] {
        assert_eq!(stream_outcomes(seeds, StudyMode::Balanced), expected);
    }
}

fn stream_outcomes(seeds: std::ops::RangeInclusive<u32>, mode: StudyMode) -> (usize, usize) {
    let mut labels = 0;
    let mut peak = 0;
    let mut handoffs = 0;
    let bank = Bank {
        tables: (0u8..4)
            .map(|op| domain(|a, _| if a >> 6 == op.wrapping_sub(1) { op } else { 0 }))
            .collect(),
    };
    let masks: Vec<_> = (1u8..64).filter(|v| v.count_ones() >= 3).collect();
    let mut complete = 0;
    let mut merged = 0;
    let mut retained = 0;
    for seed in seeds {
        let mut state = seed.wrapping_mul(0x9e3779b9);
        let mut pool = masks.clone();
        let mut m = Notebook::new(&bank);
        let mut saved = Vec::new();
        for op in 1..=3u8 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let mask = pool.swap_remove(state as usize % pool.len());
            let t = domain(|a, b| {
                if b & 1 == 0 && a >> 6 == op - 1 && (a & mask).count_ones() % 2 == 1 {
                    op
                } else {
                    0
                }
            });
            let r = match mode {
                StudyMode::Mixed => m.study(0, saved.len(), &t),
                StudyMode::Discriminating => m.study_discriminating(0, saved.len(), &t),
                StudyMode::Balanced => m.study_balanced(0, saved.len(), &t),
            }
            .unwrap();
            let counts = &r.decision.result.counts;
            labels += counts.labels;
            peak = peak.max(counts.labels);
            handoffs += usize::from(r.prefix_budget_exhausted);
            assert!(counts.labels <= 192);
            if matches!(r.decision.action, Action::Learned | Action::Reused) {
                assert_eq!(counts.exam_comparisons, DOMAIN);
                saved.push(t);
            } else if !matches!(mode, StudyMode::Mixed) {
                println!(
                    "seed={seed} op={op} mask={mask} action={:?} labels={} prefix={} trace={:?}",
                    r.decision.action, counts.labels, r.prefix_labels, r.expansion
                );
            }
        }
        let before = m.snapshot();
        if m.rule_count() == 3 {
            complete += 1;
        }
        let stats = m.compact_three();
        if stats.freed == 2 {
            merged += 1;
        } else {
            assert_eq!(m.snapshot(), before);
        }
        let (data, pin) = m.snapshot();
        let loaded = Notebook::restore(&bank, &data, pin).unwrap();
        replay(&loaded, &saved);
        retained += saved.len();
    }
    println!("complete={complete} merged={merged} retained={retained}");
    println!("mode={mode:?} labels={labels} peak={peak} handoffs={handoffs}");
    (retained, merged)
}
