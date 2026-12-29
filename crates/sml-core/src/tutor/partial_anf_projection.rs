//! Bounded exact local projection over a declared binary feature basis.
//! A local result is conditional on the supplied examples, not semantic truth.
//! The verifier works by direct parity and never reruns elimination.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalVerdict {
    Entailed {
        value: bool,
        multipliers: u128,
        model: u128,
    },
    Opposed {
        first: u128,
        second: u128,
    },
    Inconsistent {
        multipliers: u128,
    },
    Incomplete,
}
#[derive(Clone, Copy)]
struct Row {
    bits: u128,
    label: bool,
    proof: u128,
}
fn mask(n: usize) -> u128 {
    if n == 128 {
        u128::MAX
    } else {
        (1u128 << n) - 1
    }
}
fn parity(x: u128) -> bool {
    x.count_ones() & 1 == 1
}
fn valid(cols: usize, data: &[(u128, bool)], query: u128) -> bool {
    (1..=128).contains(&cols)
        && data.len() <= 128
        && query & !mask(cols) == 0
        && data.iter().all(|(r, _)| r & !mask(cols) == 0)
}
fn consume(budget: &mut usize) -> bool {
    if *budget == 0 {
        false
    } else {
        *budget -= 1;
        true
    }
}
fn model(rows: &[Option<Row>], free: u128, homogeneous: bool, budget: &mut usize) -> Option<u128> {
    let mut x = free;
    for (i, p) in rows.iter().enumerate().rev() {
        if let Some(p) = p {
            if !consume(budget) {
                return None;
            }
            if parity(p.bits & x) != (!homogeneous && p.label) {
                x ^= 1u128 << i;
            }
        }
    }
    Some(x)
}
/// Bounded by 128 declared features and 128 examples. Budget counts row
/// insertion, elimination, back substitution and query steps; not wall time.
#[must_use]
pub fn predict(cols: usize, data: &[(u128, bool)], query: u128, mut budget: usize) -> LocalVerdict {
    use LocalVerdict::*;
    if !valid(cols, data, query) || budget == 0 {
        return Incomplete;
    }
    let mut rows = vec![None::<Row>; cols];
    for (i, &(bits, label)) in data.iter().enumerate() {
        if !consume(&mut budget) {
            return Incomplete;
        }
        let mut r = Row {
            bits,
            label,
            proof: 1u128 << i,
        };
        while r.bits != 0 {
            if !consume(&mut budget) {
                return Incomplete;
            }
            let j = r.bits.trailing_zeros() as usize;
            if let Some(p) = rows[j] {
                r.bits ^= p.bits;
                r.label ^= p.label;
                r.proof ^= p.proof;
            } else {
                rows[j] = Some(r);
                break;
            }
        }
        if r.bits == 0 && r.label {
            return Inconsistent {
                multipliers: r.proof,
            };
        }
    }
    let Some(theta) = model(&rows, 0, false, &mut budget) else {
        return Incomplete;
    };
    let mut residue = query;
    let mut proof = 0;
    let mut value = false;
    while residue != 0 {
        if !consume(&mut budget) {
            return Incomplete;
        }
        let j = residue.trailing_zeros() as usize;
        let Some(p) = rows[j] else {
            // Reduce the rest of the query as well: choose a free coordinate
            // from the resulting residual, not the original query.
            let mut reduced = residue;
            for (k, row) in rows.iter().enumerate().skip(j + 1) {
                if reduced & (1u128 << k) != 0 {
                    if !consume(&mut budget) {
                        return Incomplete;
                    }
                    if let Some(p) = row {
                        reduced ^= p.bits;
                    }
                }
            }
            let bit = reduced.trailing_zeros() as usize;
            let Some(d) = model(&rows, 1u128 << bit, true, &mut budget) else {
                return Incomplete;
            };
            return Opposed {
                first: theta,
                second: theta ^ d,
            };
        };
        residue ^= p.bits;
        proof ^= p.proof;
        value ^= p.label;
    }
    Entailed {
        value,
        multipliers: proof,
        model: theta,
    }
}
/// Direct verification against the *same declared feature basis and rows*
/// supplied by the caller. Unknown never constitutes a proof.
#[must_use]
pub fn verify(cols: usize, data: &[(u128, bool)], query: u128, result: LocalVerdict) -> bool {
    if !valid(cols, data, query) {
        return false;
    }
    let fits = |x: u128| x & !mask(cols) == 0 && data.iter().all(|&(a, y)| parity(a & x) == y);
    let combination = |m: u128| -> Option<(u128, bool)> {
        if m & !mask(data.len()) != 0 {
            return None;
        }
        let mut a = 0;
        let mut y = false;
        for (i, &(r, b)) in data.iter().enumerate() {
            if m & (1u128 << i) != 0 {
                a ^= r;
                y ^= b;
            }
        }
        Some((a, y))
    };
    match result {
        LocalVerdict::Entailed {
            value,
            multipliers,
            model,
        } => fits(model) && combination(multipliers) == Some((query, value)),
        LocalVerdict::Opposed { first, second } => {
            fits(first) && fits(second) && parity(query & first) != parity(query & second)
        }
        LocalVerdict::Inconsistent { multipliers } => combination(multipliers) == Some((0, true)),
        LocalVerdict::Incomplete => false,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn phi(x: u128) -> u128 {
        1 | (x << 1)
    }
    #[test]
    fn astra_partial_three_input_affine() {
        let pairs = [(phi(0), false), (phi(1), true), (phi(2), true)];
        let v = predict(4, &pairs, phi(3), 1000);
        assert!(matches!(v, LocalVerdict::Entailed { value: false, .. }));
        assert!(verify(4, &pairs, phi(3), v));
        let v = predict(4, &pairs, phi(4), 1000);
        assert!(matches!(v, LocalVerdict::Opposed { .. }));
        assert!(verify(4, &pairs, phi(4), v));
    }
    #[test]
    fn exhaustive_against_enumerated_affine_hypotheses() {
        let mut checked = 0;
        let mut entailed = 0;
        let mut opposed = 0;
        for theta in 0..16u128 {
            for subset in 0..256u128 {
                let pairs: Vec<_> = (0..8u128)
                    .filter(|x| subset & (1 << x) != 0)
                    .map(|x| (phi(x), parity(phi(x) & theta)))
                    .collect();
                let fits: Vec<_> = (0..16u128)
                    .filter(|m| pairs.iter().all(|&(a, y)| parity(a & m) == y))
                    .collect();
                for query in 0..8u128 {
                    let v = predict(4, &pairs, phi(query), 10000);
                    assert!(verify(4, &pairs, phi(query), v));
                    let a = parity(phi(query) & fits[0]);
                    let determined = fits.iter().all(|m| parity(phi(query) & m) == a);
                    match v {
                        LocalVerdict::Entailed { value, .. } => {
                            assert!(determined);
                            assert_eq!(value, a);
                            entailed += 1;
                        }
                        LocalVerdict::Opposed { .. } => {
                            assert!(!determined);
                            opposed += 1;
                        }
                        _ => panic!("consistent bounded data failed"),
                    };
                    checked += 1;
                }
            }
        }
        println!(
            "independent exhaustive verdicts: {checked}, entailed {entailed}, opposed {opposed}"
        );
        assert_eq!(checked, 32768);
    }
    #[test]
    fn non_affine_feature_matrices_against_complete_models() {
        let mut state = 0x391bf2a48c16a087u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut count = 0;
        // General finite binary systems: arbitrary feature rows and noisy labels,
        // not just the affine 3-input function family.
        for cols in 1..=8 {
            for _ in 0..256 {
                let m = mask(cols);
                let rows = (next() % 12) as usize;
                let data: Vec<_> = (0..rows)
                    .map(|_| (u128::from(next()) & m, next() & 1 == 1))
                    .collect();
                let expected: Vec<_> = (0..=m)
                    .filter(|x| data.iter().all(|&(a, y)| parity(a & x) == y))
                    .collect();
                let query = u128::from(next()) & m;
                let v = predict(cols, &data, query, 100000);
                assert!(verify(cols, &data, query, v));
                match v {
                    LocalVerdict::Inconsistent { .. } => assert!(expected.is_empty()),
                    LocalVerdict::Entailed { value, .. } => assert!(
                        !expected.is_empty() && expected.iter().all(|x| parity(x & query) == value)
                    ),
                    LocalVerdict::Opposed { .. } => assert!(
                        expected.iter().any(|x| parity(x & query))
                            && expected.iter().any(|x| !parity(x & query))
                    ),
                    LocalVerdict::Incomplete => panic!("bounded oracle not matched"),
                }
                count += 1;
            }
        }
        println!("general matrix cases {count}");
        assert_eq!(count, 2048);
    }
    #[test]
    fn boundaries_and_bad_budgets_are_fail_closed() {
        let data: Vec<_> = (0..128).map(|j| (1u128 << j, j % 2 == 0)).collect();
        let v = predict(128, &data, u128::MAX, 10000);
        assert!(matches!(v, LocalVerdict::Entailed { value: false, .. }));
        assert!(verify(128, &data, u128::MAX, v));
        for budget in 0..256 {
            assert_eq!(
                predict(128, &data, u128::MAX, budget),
                LocalVerdict::Incomplete
            );
        }
        assert_eq!(predict(129, &data, 1, 10000), LocalVerdict::Incomplete);
    }
    #[test]
    fn rejects_forged_proofs_and_reports_incompleteness() {
        let pairs = [(1, false), (1, true)];
        let v = predict(1, &pairs, 1, 100);
        assert!(matches!(v, LocalVerdict::Inconsistent { .. }));
        assert!(verify(1, &pairs, 1, v));
        assert!(!verify(
            1,
            &pairs,
            1,
            LocalVerdict::Inconsistent { multipliers: 1 }
        ));
        assert_eq!(predict(1, &pairs, 1, 0), LocalVerdict::Incomplete);
        assert_eq!(predict(0, &pairs, 1, 100), LocalVerdict::Incomplete);
    }
}
