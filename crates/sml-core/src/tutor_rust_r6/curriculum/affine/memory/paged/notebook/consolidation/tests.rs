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
    assert_eq!(m.rule_count(), 128);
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
