//! Exact GF(2) linear algebra over sample rows.
//!
//! [`solve`] finds a XOR combination of feature columns equal to the label on
//! the selected rows (Gauss-Jordan elimination, free coefficients set to 0).
//! [`affine_hull_forms`] returns the affine forms `a.x + c` that vanish on every
//! selected point: the exact algebraic certificate behind factor discovery.

use crate::bits::Col;

/// Result of a GF(2) linear fit on a set of rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Solution {
    /// True when some XOR combination of the features reproduces every label.
    pub consistent: bool,
    /// Canonical coefficients (free coefficients are 0). Meaningful only when
    /// `consistent`.
    pub coeffs: Vec<bool>,
    /// Rank of the feature matrix on the rows.
    pub rank: usize,
    /// Number of rows used.
    pub rows: usize,
}

/// Solves `XOR_j c_j F_j(r) = y(r)` for every row `r` set in `mask`.
#[must_use]
pub fn solve(features: &[&Col], y: &Col, mask: &Col) -> Solution {
    let rows: Vec<usize> = mask.iter_ones().collect();
    solve_rows(features, y, &rows)
}

/// Same as [`solve`] on an explicit list of row indices.
#[must_use]
pub fn solve_rows(features: &[&Col], y: &Col, rows: &[usize]) -> Solution {
    let k = features.len();
    let width = (k + 1).div_ceil(64);
    let label = k;
    let m = rows.len();
    let mut mat = vec![0u64; m * width];
    for (i, &r) in rows.iter().enumerate() {
        let row = &mut mat[i * width..(i + 1) * width];
        for (j, f) in features.iter().enumerate() {
            if f.get(r) {
                row[j / 64] |= 1u64 << (j % 64);
            }
        }
        if y.get(r) {
            row[label / 64] |= 1u64 << (label % 64);
        }
    }
    let mut rank = 0usize;
    let mut pivots = Vec::new();
    let mut buf = vec![0u64; width];
    for col in 0..k {
        let w = col / 64;
        let bit = 1u64 << (col % 64);
        let Some(p) = (rank..m).find(|&i| mat[i * width + w] & bit != 0) else {
            continue;
        };
        if p != rank {
            for t in 0..width {
                mat.swap(p * width + t, rank * width + t);
            }
        }
        buf.copy_from_slice(&mat[rank * width..(rank + 1) * width]);
        for i in 0..m {
            if i != rank && mat[i * width + w] & bit != 0 {
                for t in w..width {
                    mat[i * width + t] ^= buf[t];
                }
            }
        }
        pivots.push(col);
        rank += 1;
    }
    let lw = label / 64;
    let lb = 1u64 << (label % 64);
    let consistent = !(rank..m).any(|i| mat[i * width + lw] & lb != 0);
    let mut coeffs = vec![false; k];
    if consistent {
        for (i, &col) in pivots.iter().enumerate() {
            coeffs[col] = mat[i * width + lw] & lb != 0;
        }
    }
    Solution {
        consistent,
        coeffs,
        rank,
        rows: m,
    }
}

/// Packs an input row `x` (n <= 64 variables) with a constant-1 coordinate at
/// bit `n`, so that an affine form is one `u128` dot product.
#[must_use]
pub fn lift(x: u64, n: u8) -> u128 {
    u128::from(x) | (1u128 << n)
}

/// Value of the affine form `v` (bit `n` = constant term) at `x`.
#[must_use]
pub fn form_eval(v: u128, x: u64, n: u8) -> bool {
    (v & lift(x, n)).count_ones() & 1 == 1
}

/// Rank of the lifted points.
#[must_use]
pub fn lifted_rank(points: &[u64], n: u8) -> usize {
    echelon(points.iter().map(|&x| lift(x, n))).len()
}

/// Echelon basis keyed by highest set bit.
fn echelon(vectors: impl IntoIterator<Item = u128>) -> Vec<u128> {
    let mut basis: Vec<u128> = Vec::new();
    for mut v in vectors {
        for &b in &basis {
            let top = 127 - b.leading_zeros();
            if v >> top & 1 == 1 {
                v ^= b;
            }
        }
        if v != 0 {
            let top = 127 - v.leading_zeros();
            for b in &mut basis {
                if *b >> top & 1 == 1 {
                    *b ^= v;
                }
            }
            basis.push(v);
            basis.sort_unstable_by(|a, b| b.cmp(a));
        }
    }
    basis
}

/// Basis of all affine forms vanishing on every point (the orthogonal of the
/// lifted span), in a canonical reduced form.
#[must_use]
pub fn null_forms(points: &[u64], n: u8) -> Vec<u128> {
    let width = u32::from(n) + 1;
    let rows = echelon(points.iter().map(|&x| lift(x, n)));
    let pivot_cols: Vec<u32> = rows.iter().map(|r| 127 - r.leading_zeros()).collect();
    let mut out = Vec::new();
    for f in 0..width {
        if pivot_cols.contains(&f) {
            continue;
        }
        let mut v = 1u128 << f;
        for (r, &p) in rows.iter().zip(&pivot_cols) {
            if r >> f & 1 == 1 {
                v |= 1u128 << p;
            }
        }
        out.push(v);
    }
    echelon(out)
}

/// Affine forms vanishing on `points` but not on the whole `region`, reduced
/// modulo the forms that already vanish on `region`. The product of
/// `1 + L` over the result is the indicator of the affine hull of `points`
/// inside the affine hull of `region`.
#[must_use]
pub fn affine_hull_forms(points: &[u64], region: &[u64], n: u8) -> Vec<u128> {
    let region_forms = null_forms(region, n);
    let mut reduced = Vec::new();
    for mut v in null_forms(points, n) {
        for &b in &region_forms {
            let top = 127 - b.leading_zeros();
            if v >> top & 1 == 1 {
                v ^= b;
            }
        }
        if v != 0 {
            reduced.push(v);
        }
    }
    echelon(reduced)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solve_recovers_parity_and_detects_inconsistency() {
        let n = 6usize;
        let len = 64;
        let vars: Vec<Col> = (0..n)
            .map(|i| Col::from_fn(len, |r| (r >> i) & 1 == 1))
            .collect();
        let y = Col::from_fn(len, |r| ((r & 0b101101).count_ones() & 1) == 1);
        let refs: Vec<&Col> = vars.iter().collect();
        let s = solve(&refs, &y, &Col::ones(len));
        assert!(s.consistent);
        assert_eq!(s.rank, n);
        assert_eq!(s.coeffs, vec![true, false, true, true, false, true]);
        let and = Col::from_fn(len, |r| r & 3 == 3);
        assert!(!solve(&refs, &and, &Col::ones(len)).consistent);
    }

    #[test]
    fn hull_of_product_of_parities_is_exact() {
        // f = (x0 ^ x1) & (x2 ^ x3 ^ 1) on 5 variables.
        let n = 5u8;
        let pos: Vec<u64> = (0..32u64)
            .filter(|x| (x & 1) ^ (x >> 1 & 1) == 1 && (x >> 2 & 1) ^ (x >> 3 & 1) == 0)
            .collect();
        let all: Vec<u64> = (0..32).collect();
        let forms = affine_hull_forms(&pos, &all, n);
        assert_eq!(forms.len(), 2);
        for x in 0..32u64 {
            let ind = forms.iter().all(|&v| !form_eval(v, x, n));
            assert_eq!(ind, pos.contains(&x));
        }
        assert!(affine_hull_forms(&all, &all, n).is_empty());
        assert_eq!(lifted_rank(&all, n), 6);
    }
}
