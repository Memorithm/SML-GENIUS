//! R7p. Probe different control regions after a unique provisional match.
//! Test only. No access to a target when choosing which label to request.
use super::super::{active_query_index, induce, Goal, DEV, TRAIN, TRAIN_MARKER};
use super::*;
use crate::{
    elastic_ngram_paged_sha::sha256, tutor_rust_r2 as r2, tutor_rust_r3 as r3, tutor_rust_r6 as r6,
};

fn region(p: usize) -> usize {
    2 * usize::from((p >> 8) < (p & 255)) + (p & 1)
}

fn query(viable: &[&[u8]], remaining: &[usize], visits: &[usize; 4]) -> usize {
    if viable.len() != 1 {
        return active_query_index(viable, remaining);
    }
    (0..remaining.len())
        .min_by_key(|&i| visits[region(remaining[i])])
        .unwrap()
}

#[test]
fn singleton_visits_an_unseen_region_and_breaks_ties_by_pool_order() {
    let candidate = [0; 65536];
    let pool = [0, 256, 1, 2, 257];
    assert_eq!(query(&[&candidate], &pool, &[2, 0, 0, 0]), 2);
    assert_eq!(query(&[&candidate], &pool, &[2, 1, 1, 1]), 2);
    assert_eq!(query(&[&candidate], &pool, &[2, 1, 1, 2]), 3);
    assert_eq!(query(&[&candidate], &pool, &[0; 4]), 0);
    assert_eq!(query(&[&candidate], &pool[..2], &[3, 0, 0, 0]), 0);
}

type Counts = [usize; 4]; // exact, wrong, ambiguous, unmatched
type Panels = [Counts; 5];

#[test]
fn contradiction_after_a_singleton_does_not_count_as_mastery() {
    // At coordinate 0 the second hypothesis is discarded. Only point 1
    // distinguishes the surviving hypothesis from the hidden reference.
    let mut second = vec![0; 32];
    second[0] = 2;
    let h = Tables::from([vec![0; 32], second]);
    let mut target = vec![0; 32];
    target[1] = 1;
    let targets = Tables::from([target]);
    let pool: Vec<_> = (0..32).step_by(2).chain((1..32).step_by(2)).collect();
    let a = score(&h, &targets, &pool, false);
    let b = score(&h, &targets, &pool, true);
    assert_eq!(a[0], [0, 1, 0, 0]);
    assert_eq!(a[3], [0, 1, 0, 0]);
    assert_eq!(b[1], [0, 0, 0, 1]);
    assert_eq!(a[4], b[4]);
}

fn score(h: &Tables, targets: &Tables, pool: &[usize], balanced: bool) -> Panels {
    let all: Vec<_> = h.iter().map(Vec::as_slice).collect();
    let first = active_query_index(&all, pool);
    let mut panels = [[0; 4]; 5];
    for target in targets {
        let mut viable = all.clone();
        let mut remaining = pool.to_vec();
        let mut visits = [0; 4];
        for step in 1..=pool.len() {
            let i = if step == 1 {
                first
            } else if balanced {
                query(&viable, &remaining, &visits)
            } else {
                active_query_index(&viable, &remaining)
            };
            let p = remaining.remove(i);
            visits[region(p)] += 1;
            let value = target[p];
            viable.retain(|t| t[p] == value);
            if let Some(n) = OBSERVATION_BUDGETS.iter().position(|&b| b == step) {
                let outcome = match viable.as_slice() {
                    [t] if *t == target.as_slice() => 0,
                    [_] => 1,
                    [] => 3,
                    _ => 2,
                };
                panels[n][outcome] += 1;
            }
        }
    }
    panels
}

fn pools() -> Vec<usize> {
    let excluded = observation_coordinates();
    let mut pts: Vec<_> = (0..=u16::MAX)
        .filter_map(|p| {
            let [a, b] = p.to_be_bytes();
            if TRAIN.contains(&(a, b))
                || DEV.contains(&(a, b))
                || excluded.contains(&usize::from(p))
            {
                return None;
            }
            let mut key = b"sml-tutor-r7o-robustness-v1\0".to_vec();
            key.extend([a, b]);
            Some((sha256(&key), usize::from(p)))
        })
        .collect();
    assert_eq!(pts.len(), 65472);
    pts.sort_unstable();
    pts.into_iter().map(|(_, p)| p).collect()
}

fn experiment() -> (Tables, Tables, Tables) {
    let r2 = r2::induce(&r2::fixture()).unwrap();
    let r3 = r3::induce(&r2, &r3::fixture()).unwrap();
    let r6 = r6::induce(&r2, &r3, &r6::fixture()).unwrap();
    let banks = Goal::ALL.map(|goal| {
        let mut train = format!("{TRAIN_MARKER}\n{}\n", goal.id());
        for (a, b) in TRAIN {
            train.push_str(&format!("0|{a}|{b}|{}\n", goal.expected(a, b)));
        }
        induce(goal, &r2, &r3, &r6, &train).unwrap()
    });
    let s = matched_search(&r2, &r3, &r6, banks.each_ref().map(String::as_str)).unwrap();
    let mut h: Tables = s.enriched.into_iter().flatten().collect();
    for state in [false, true] {
        h.extend(bindings(&s.tables, &s.costs, state));
    }
    let mut prior = quadruple_targets(&s.tables, &s.triples);
    prior.extend(s.triples);
    prior.extend(s.tables);
    let mut strict = Tables::new();
    for group in families() {
        for t in group.all.difference(&group.simple) {
            if !prior.contains(t) {
                assert!(strict.insert(t.clone()));
            }
        }
    }
    assert_eq!(
        (h.len(), strict.len(), h.intersection(&strict).count()),
        (497, 120, 80)
    );

    // Negative control: replace the inner comparison with bit 4 of a.
    // Keep distinct functions outside both the hypothesis set and old targets.
    let mut shift = Tables::new();
    for i in 0..TASKS {
        for j in 0..TASKS {
            for k in 0..TASKS {
                if i == j || j == k {
                    continue;
                }
                let t = domain(|a, b| {
                    let child = if b & 1 != 0 {
                        k
                    } else if a & 16 == 0 {
                        i
                    } else {
                        j
                    };
                    op(child, a, b)
                });
                if !prior.contains(&t) && !h.contains(&t) && !strict.contains(&t) {
                    shift.insert(t);
                }
            }
        }
    }
    (h, strict, shift)
}

fn compare(h: &Tables, targets: &Tables, coords: &[usize], reference: Option<&str>) -> [Panels; 2] {
    assert_eq!(coords.len() % 32, 0);
    let mut sums = [[[0; 4]; 5]; 2];
    let mut changes = [[0usize; 3]; 5];
    let mut rows = reference.map(|s| s.lines().skip(1));
    for (id, pool) in coords.chunks_exact(32).enumerate() {
        let a = score(h, targets, pool, false);
        let b = score(h, targets, pool, true);
        assert_eq!(a[4], b[4]);
        for n in 0..5 {
            if let Some(lines) = rows.as_mut() {
                let row: Vec<usize> = lines
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|x| x.parse().unwrap())
                    .collect();
                assert_eq!(row[..2], [id, OBSERVATION_BUDGETS[n]]);
                assert_eq!(row[6..], a[n]);
                let f = assess_selection(h, targets, &pool[..OBSERVATION_BUDGETS[n]]);
                assert_eq!(row[2..6], [f.exact, f.incorrect, f.ambiguous, f.no_match]);
            }
            assert_eq!(a[n][0], b[n][0]);
            assert_eq!(a[n][2], b[n][2]);
            let delta = if b[n][1] < a[n][1] {
                0
            } else if b[n][1] == a[n][1] {
                1
            } else {
                2
            };
            changes[n][delta] += 1;
            for (sum, c) in sums.iter_mut().zip([a[n], b[n]]) {
                assert_eq!(c.iter().sum::<usize>(), targets.len());
                for (s, v) in sum[n].iter_mut().zip(c) {
                    *s += v;
                }
            }
        }
    }
    if let Some(mut rows) = rows {
        assert_eq!(rows.next(), None);
    }
    println!(
        "targets={} pools={} old={:?} new={:?} fewer_equal_more={changes:?}",
        targets.len(),
        coords.len() / 32,
        sums[0],
        sums[1]
    );
    sums
}

// Partition the same 8,192 new coordinates twice. Rerank within each
// pool independently of construction: occurrence ranks drift by region.
fn paired_pools(points: &[usize]) -> (Vec<usize>, Vec<usize>) {
    const BLOCKS: usize = 256;
    let mut groups = vec![vec![]; BLOCKS];
    let mut counts = [0; 4];
    let mut mixed = Vec::new();
    for &p in points {
        let n = &mut counts[region(p)];
        if *n < BLOCKS * 8 {
            groups[*n / 8].push(p);
            mixed.push(p);
            *n += 1;
        }
    }
    assert_eq!(counts, [BLOCKS * 8; 4]);
    for g in &groups {
        let mut visits = [0; 4];
        for &p in g {
            visits[region(p)] += 1;
        }
        assert_eq!(visits, [8; 4]);
    }
    let rank = |p: &usize| {
        let mut key = b"sml-tutor-r7p-order-v1\0".to_vec();
        key.extend((*p as u16).to_be_bytes());
        sha256(&key)
    };
    for pool in mixed
        .chunks_exact_mut(32)
        .chain(groups.iter_mut().map(Vec::as_mut_slice))
    {
        pool.sort_by_cached_key(rank);
    }
    let balanced: Vec<_> = groups.into_iter().flatten().collect();
    let set = |x: &[usize]| x.iter().copied().collect::<BTreeSet<_>>();
    assert_eq!(set(&mixed).len(), BLOCKS * 32);
    assert_eq!(set(&mixed), set(&balanced));
    (mixed, balanced)
}

#[test]
#[ignore = "explicit R7p CPU replay on disjoint and paired pools"]
fn r7p_replay() {
    let (h, strict, shift) = experiment();
    let points = pools();
    let old = &points[..64 * 32];
    let fresh = &points[64 * 32..320 * 32];
    let csv =
        include_str!("../../../../../../docs/research/evidence/sml-tutor-r7-20261213/pools.csv");
    let a = compare(&h, &strict, old, Some(csv));
    assert_eq!(a[0][2], [5074, 155, 46, 2405]);
    assert_eq!(a[1][2], [5074, 11, 46, 2549]);
    let b = compare(&h, &strict, fresh, None);
    assert_eq!(b[0][2], [20411, 633, 70, 9606]);
    assert_eq!(b[1][2], [20411, 87, 70, 10152]);
    assert_eq!(b[1][4], [20411, 14, 69, 10226]);
    let c = compare(&h, &shift, fresh, None);
    assert_eq!(c[0][2], [0, 586, 0, 8630]);
    assert_eq!(c[1][2], [0, 287, 0, 8929]);
    let (mixed, balanced) = paired_pools(&points[320 * 32..]);
    let d = compare(&h, &strict, &mixed, None);
    let e = compare(&h, &strict, &balanced, None);
    assert_eq!(d[1][2], [20351, 91, 139, 10139]);
    assert_eq!(e[1][2], [20457, 69, 23, 10171]);
    assert_eq!(d[1][4], [20351, 27, 138, 10204]);
    assert_eq!(e[1][4], [20457, 0, 23, 10240]);
    let f = compare(&h, &shift, &mixed, None);
    let g = compare(&h, &shift, &balanced, None);
    assert_eq!(f[1][2], [0, 260, 0, 8956]);
    assert_eq!(g[1][2], [0, 354, 0, 8862]);
}
