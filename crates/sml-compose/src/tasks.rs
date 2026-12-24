//! Target functions with direct, independent oracles.
//!
//! Each oracle evaluates the definition arithmetically (popcounts and table
//! look-ups). No oracle builds or reads a [`crate::net::Net`], so a learned
//! circuit is always checked against a computation it did not produce.

use crate::data::Rng;

/// Affine form over `n` inputs: bit `i < n` selects `x_i`, bit `n` is the
/// constant term.
pub type Form = u128;

/// A target Boolean function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task {
    /// XOR of the selected inputs.
    Parity { mask: u64 },
    /// XOR of monomials (each a mask of inputs).
    SparseAnf { monos: Vec<u64> },
    /// XOR over terms of the AND of affine forms in each term.
    SumOfProducts { n: u8, terms: Vec<Vec<Form>> },
    /// Majority of an odd number of affine forms.
    MajorityOfForms { n: u8, forms: Vec<Form> },
    /// Arbitrary table over a small support (bit `b` of the cell index is
    /// input `support[b]`).
    Junta { support: Vec<u8>, table: Vec<u64> },
}

fn form(n: u8, v: Form, x: u64) -> bool {
    let lin = (x & (v as u64 & mask(n))).count_ones() & 1 == 1;
    lin ^ (v >> n & 1 == 1)
}

const fn mask(n: u8) -> u64 {
    if n >= 64 {
        u64::MAX
    } else {
        (1u64 << n) - 1
    }
}

impl Task {
    /// Direct oracle value.
    #[must_use]
    pub fn label(&self, x: u64) -> bool {
        match self {
            Self::Parity { mask } => (x & mask).count_ones() & 1 == 1,
            Self::SparseAnf { monos } => monos.iter().filter(|&&m| x & m == m).count() & 1 == 1,
            Self::SumOfProducts { n, terms } => {
                terms
                    .iter()
                    .filter(|t| t.iter().all(|&v| form(*n, v, x)))
                    .count()
                    & 1
                    == 1
            }
            Self::MajorityOfForms { n, forms } => {
                2 * forms.iter().filter(|&&v| form(*n, v, x)).count() > forms.len()
            }
            Self::Junta { support, table } => {
                let cell = support
                    .iter()
                    .enumerate()
                    .fold(0usize, |a, (b, &v)| a | ((x >> v & 1) as usize) << b);
                table[cell / 64] >> (cell % 64) & 1 == 1
            }
        }
    }
}

/// Random distinct variables not yet in `avoid`.
///
/// # Panics
/// If fewer than `k` unused inputs remain (the request cannot be met, and
/// rejection sampling would otherwise never terminate).
fn pick(rng: &mut Rng, n: u8, k: usize, avoid: &mut u64) -> Vec<u8> {
    let free = (0..n).filter(|&v| *avoid >> v & 1 == 0).count();
    assert!(
        k <= free,
        "task needs {k} more distinct inputs but only {free} of {n} remain"
    );
    let mut out = Vec::with_capacity(k);
    while out.len() < k {
        let v = rng.below(u64::from(n)) as u8;
        if *avoid >> v & 1 == 0 {
            *avoid |= 1u64 << v;
            out.push(v);
        }
    }
    out
}

fn form_of(vars: &[u8], constant: bool, n: u8) -> Form {
    vars.iter()
        .fold(Form::from(constant) << n, |a, &v| a | 1 << v)
}

/// Product of `m` parities on disjoint groups of `w` inputs (random
/// constants). Its flat ANF has `w^m` monomials of degree `m`.
#[must_use]
pub fn product_of_parities(n: u8, m: usize, w: usize, seed: u64) -> Task {
    let mut rng = Rng::new(seed);
    let mut used = 0u64;
    let forms = (0..m)
        .map(|_| {
            let vars = pick(&mut rng, n, w, &mut used);
            form_of(&vars, rng.next_u64() & 1 == 1, n)
        })
        .collect();
    Task::SumOfProducts {
        n,
        terms: vec![forms],
    }
}

/// Inner product on `pairs` disjoint pairs XOR a parity of `w` other inputs:
/// a bent component whose low-order Walsh spectrum is masked.
#[must_use]
pub fn masked_inner_product(n: u8, pairs: usize, w: usize, seed: u64) -> Task {
    let mut rng = Rng::new(seed);
    let mut used = 0u64;
    let mut terms: Vec<Vec<Form>> = (0..pairs)
        .map(|_| {
            let v = pick(&mut rng, n, 2, &mut used);
            vec![form_of(&v[..1], false, n), form_of(&v[1..], false, n)]
        })
        .collect();
    let p = pick(&mut rng, n, w, &mut used);
    terms.push(vec![form_of(&p, false, n)]);
    Task::SumOfProducts { n, terms }
}

/// XOR of two products of parities sharing no inputs.
#[must_use]
pub fn sum_of_two_products(n: u8, seed: u64) -> Task {
    let mut rng = Rng::new(seed);
    let mut used = 0u64;
    let mut term = |k: usize, w: usize| -> Vec<Form> {
        (0..k)
            .map(|_| form_of(&pick(&mut rng, n, w, &mut used), false, n))
            .collect()
    };
    let a = term(2, 2);
    let b = term(3, 2);
    Task::SumOfProducts {
        n,
        terms: vec![a, b],
    }
}

/// Majority of three parities of width `w` on disjoint inputs.
#[must_use]
pub fn majority_of_parities(n: u8, w: usize, seed: u64) -> Task {
    let mut rng = Rng::new(seed);
    let mut used = 0u64;
    let forms = (0..3)
        .map(|_| form_of(&pick(&mut rng, n, w, &mut used), false, n))
        .collect();
    Task::MajorityOfForms { n, forms }
}

/// Random parity of `k` inputs.
#[must_use]
pub fn random_parity(n: u8, k: usize, seed: u64) -> Task {
    let mut rng = Rng::new(seed);
    let mut used = 0u64;
    pick(&mut rng, n, k, &mut used);
    Task::Parity { mask: used }
}

/// `t` random monomials of degree `2..=d`.
#[must_use]
pub fn random_sparse_anf(n: u8, t: usize, d: usize, seed: u64) -> Task {
    let mut rng = Rng::new(seed);
    let monos = (0..t)
        .map(|_| {
            let k = 2 + rng.below((d - 1) as u64) as usize;
            let mut m = 0u64;
            pick(&mut rng, n, k, &mut m);
            m
        })
        .collect();
    Task::SparseAnf { monos }
}

/// Uniformly random table over `k` random inputs (no structure).
#[must_use]
pub fn random_junta(n: u8, k: usize, seed: u64) -> Task {
    let mut rng = Rng::new(seed);
    let mut used = 0u64;
    let support = pick(&mut rng, n, k, &mut used);
    let cells = 1usize << k;
    let mut table: Vec<u64> = (0..cells.div_ceil(64)).map(|_| rng.next_u64()).collect();
    if cells < 64 {
        table[0] &= (1u64 << cells) - 1;
    }
    Task::Junta { support, table }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "distinct inputs")]
    fn generators_reject_requests_larger_than_the_input_space() {
        let _ = product_of_parities(8, 3, 3, 1);
    }

    #[test]
    fn oracles_match_hand_computed_values() {
        let p = Task::Parity { mask: 0b1011 };
        assert!(p.label(0b0001) && !p.label(0b0011) && p.label(0b1011));
        let s = Task::SparseAnf {
            monos: vec![0b11, 0b100],
        };
        assert!(s.label(0b011) && s.label(0b100) && !s.label(0b111));
        // (x0 ^ x1) & (x2 ^ 1)
        let q = Task::SumOfProducts {
            n: 3,
            terms: vec![vec![0b011, 0b1100]],
        };
        assert!(q.label(0b001) && !q.label(0b101) && !q.label(0b011));
        let m = Task::MajorityOfForms {
            n: 3,
            forms: vec![0b001, 0b010, 0b100],
        };
        assert!(m.label(0b011) && !m.label(0b100));
        let t = product_of_parities(12, 3, 3, 1);
        let Task::SumOfProducts { terms, .. } = &t else {
            panic!()
        };
        assert_eq!(terms[0].len(), 3);
        let j = random_junta(10, 3, 2);
        let Task::Junta { support, table } = &j else {
            panic!()
        };
        for x in 0..1024u64 {
            let cell = (0..3).fold(0, |a, b| a | ((x >> support[b] & 1) as usize) << b);
            assert_eq!(j.label(x), table[0] >> cell & 1 == 1);
        }
    }
}
