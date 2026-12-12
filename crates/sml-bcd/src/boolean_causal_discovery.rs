//! SML-BCD/0: exact functional support of a bounded Boolean transition.
//!
//! Observational fitting alone is not causal identification. A complete,
//! consistent table identifies a function on its declared inputs, not an
//! intervention model of the world. Witnesses are algebraic counterfactuals;
//! physical interventions require independent replay from identical state.
//! This reference is offline and never changes the inference topology.

use core::fmt;
use sml_core::boolean_fourier::{mobius_gf2_in_place, uniform_walsh_spectrum, MAX_EXACT_VARIABLES};

/// Hard bound on the exponential reference table (4096 addresses).
pub const MAX_INPUTS: usize = 12;

// Every fitted table is a valid input of the exact spectral reference.
const _: () = assert!(MAX_INPUTS <= MAX_EXACT_VARIABLES as usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BcdError {
    Width,
    Address { address: usize },
    Conflict { address: usize },
    Missing { address: usize },
    Variable { variable: usize },
    DuplicateVariable,
}

impl fmt::Display for BcdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for BcdError {}

/// A complete deterministic transition table. Bit i of an address is input i.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BooleanTransition {
    width: usize,
    outputs: Vec<bool>,
}

/// Exact influence on the uniform Boolean cube, not a population effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Influence {
    pub changed_pairs: usize,
    pub total_pairs: usize,
    /// Lowest address with the selected input bit cleared that changes output.
    pub first_witness: Option<usize>,
}

impl BooleanTransition {
    /// Fit from TRAIN only. Unobserved and contradictory addresses fail closed.
    pub fn fit(
        width: usize,
        rows: impl IntoIterator<Item = (usize, bool)>,
    ) -> Result<Self, BcdError> {
        if width == 0 || width > MAX_INPUTS {
            return Err(BcdError::Width);
        }
        let mut table = vec![None; 1 << width];
        for (address, value) in rows {
            let slot = table
                .get_mut(address)
                .ok_or(BcdError::Address { address })?;
            if slot.is_some_and(|prior| prior != value) {
                return Err(BcdError::Conflict { address });
            }
            *slot = Some(value);
        }
        let outputs = table
            .into_iter()
            .enumerate()
            .map(|(address, value)| value.ok_or(BcdError::Missing { address }))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { width, outputs })
    }

    /// Check a separate complete panel without modifying the learned function.
    /// Caller owns panel provenance and split isolation.
    pub fn confirm(&self, rows: impl IntoIterator<Item = (usize, bool)>) -> Result<bool, BcdError> {
        Ok(*self == Self::fit(self.width, rows)?)
    }

    pub fn evaluate(&self, address: usize) -> Result<bool, BcdError> {
        self.outputs
            .get(address)
            .copied()
            .ok_or(BcdError::Address { address })
    }

    fn variable_bit(&self, variable: usize) -> Result<usize, BcdError> {
        if variable >= self.width {
            return Err(BcdError::Variable { variable });
        }
        Ok(1 << variable)
    }

    /// Count all changed-output pairs when only the selected bit is flipped.
    /// Zero pairs is an exact irrelevance certificate for this fitted table.
    pub fn influence(&self, variable: usize) -> Result<Influence, BcdError> {
        let bit = self.variable_bit(variable)?;
        let mut changed_pairs = 0;
        let mut first_witness = None;
        for address in 0..self.outputs.len() {
            if address & bit == 0 && self.outputs[address] != self.outputs[address | bit] {
                changed_pairs += 1;
                if first_witness.is_none() {
                    first_witness = Some(address);
                }
            }
        }
        Ok(Influence {
            changed_pairs,
            total_pairs: self.outputs.len() / 2,
            first_witness,
        })
    }

    /// Exact mixed Boolean derivative, XOR over all corners of the subcube.
    /// Distinct variables only; empty list returns the original function.
    pub fn derivative(&self, address: usize, variables: &[usize]) -> Result<bool, BcdError> {
        self.evaluate(address)?;
        let mut mask = 0;
        for &variable in variables {
            let bit = self.variable_bit(variable)?;
            if mask & bit != 0 {
                return Err(BcdError::DuplicateVariable);
            }
            mask |= bit;
        }
        let mut value = false;
        let mut subset = mask;
        loop {
            value ^= self.outputs[address ^ subset];
            if subset == 0 {
                break;
            }
            subset = (subset - 1) & mask;
        }
        Ok(value)
    }

    /// Exact uniform Fourier–Walsh spectrum of (-1)^f, indexed by parity mask
    /// (see [`sml_core::boolean_fourier::uniform_walsh_spectrum`]).
    #[must_use]
    pub fn walsh_spectrum(&self) -> Vec<f64> {
        uniform_walsh_spectrum(&self.outputs)
            .expect("fitted BCD table is a bounded power-of-two truth table")
    }

    /// Spectral form of [`Self::influence`]: the sum of squared Fourier
    /// coefficients over every parity mask that contains `variable`. On the
    /// uniform cube it equals `changed_pairs / total_pairs` exactly (up to
    /// floating-point rounding), and is an independent check of it.
    pub fn spectral_influence(&self, variable: usize) -> Result<f64, BcdError> {
        let bit = self.variable_bit(variable)?;
        Ok(self
            .walsh_spectrum()
            .iter()
            .enumerate()
            .filter(|(mask, _)| mask & bit != 0)
            .map(|(_, c)| c * c)
            .sum())
    }

    /// Canonical ANF monomial masks in ascending numeric order, including
    /// mask zero iff the constant coefficient is one. Exact GF(2) transform.
    #[must_use]
    pub fn anf_masks(&self) -> Vec<usize> {
        let mut coefficients = self.outputs.clone();
        // Shared exact GF(2) Möbius reference; a fitted table always has
        // 2^width entries with 1 <= width <= MAX_INPUTS <= MAX_EXACT_VARIABLES.
        mobius_gf2_in_place(&mut coefficients)
            .expect("fitted BCD table is a bounded power-of-two truth table");
        coefficients
            .into_iter()
            .enumerate()
            .filter_map(|(mask, value)| value.then_some(mask))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_support_without_marginal_signal() {
        let rows = (0_usize..8).map(|a| (a, (a & 1 != 0) ^ (a & 2 != 0)));
        let table = BooleanTransition::fit(3, rows).unwrap();
        assert_eq!(table.anf_masks(), vec![1, 2]);
        for variable in 0..2 {
            let bit = 1 << variable;
            for value in [0, bit] {
                let positives = (0..8)
                    .filter(|&a| a & bit == value && table.evaluate(a).unwrap())
                    .count();
                assert_eq!(positives, 2);
            }
            assert_eq!(table.influence(variable).unwrap().changed_pairs, 4);
        }
        assert_eq!(table.influence(2).unwrap().first_witness, None);
        assert!(!table.derivative(0, &[0, 1]).unwrap());
    }

    #[test]
    fn nonlinear_support_and_mixed_derivative() {
        let rows = (0..8).map(|a| (a, (a & 3 == 3) ^ (a & 4 != 0)));
        let table = BooleanTransition::fit(3, rows).unwrap();
        assert_eq!(table.anf_masks(), vec![3, 4]);
        assert_eq!(table.influence(0).unwrap().changed_pairs, 2);
        assert_eq!(table.influence(0).unwrap().first_witness, Some(2));
        for address in 0..8 {
            assert!(table.derivative(address, &[0, 1]).unwrap());
            assert!(!table.derivative(address, &[0, 2]).unwrap());
        }
    }

    #[test]
    fn rejects_incomplete_conflicting_and_invalid_evidence() {
        assert_eq!(BooleanTransition::fit(0, []), Err(BcdError::Width));
        assert_eq!(
            BooleanTransition::fit(MAX_INPUTS + 1, []),
            Err(BcdError::Width)
        );
        assert_eq!(
            BooleanTransition::fit(2, [(0, false)]),
            Err(BcdError::Missing { address: 1 })
        );
        assert_eq!(
            BooleanTransition::fit(1, [(0, false), (0, true)]),
            Err(BcdError::Conflict { address: 0 })
        );
        assert_eq!(
            BooleanTransition::fit(1, [(2, false)]),
            Err(BcdError::Address { address: 2 })
        );
        let table = BooleanTransition::fit(1, [(0, false), (1, true)]).unwrap();
        assert!(table.confirm([(1, true), (0, false), (1, true)]).unwrap());
        assert!(!table.confirm([(0, false), (1, false)]).unwrap());
        assert!(table.confirm([(0, false)]).is_err());
        assert_eq!(
            table.derivative(0, &[0, 0]),
            Err(BcdError::DuplicateVariable)
        );
        assert_eq!(table.influence(1), Err(BcdError::Variable { variable: 1 }));
        assert_eq!(table.evaluate(2), Err(BcdError::Address { address: 2 }));
    }

    #[test]
    fn exhaustive_three_input_influence_matches_fourier_spectrum() {
        for truth in 0_u16..256 {
            let rows = (0_usize..8).map(|a| (a, truth >> a & 1 != 0));
            let table = BooleanTransition::fit(3, rows).unwrap();
            let spectrum = table.walsh_spectrum();
            let energy: f64 = spectrum.iter().map(|c| c * c).sum();
            assert!((energy - 1.0).abs() < 1e-12, "Parseval, truth {truth}");
            for variable in 0..3 {
                let combinatorial = table.influence(variable).unwrap();
                let exact = combinatorial.changed_pairs as f64 / combinatorial.total_pairs as f64;
                let spectral = table.spectral_influence(variable).unwrap();
                assert!(
                    (exact - spectral).abs() < 1e-12,
                    "truth {truth} var {variable}"
                );
                assert_eq!(combinatorial.changed_pairs == 0, spectral < 1e-12);
            }
            assert!(table.spectral_influence(3).is_err());
        }
    }

    #[test]
    fn exhaustive_three_input_functions_match_independent_anf_oracle() {
        for truth in 0_u16..256 {
            let rows = (0..8).map(|a| (a, truth & (1 << a) != 0));
            let table = BooleanTransition::fit(3, rows).unwrap();
            let masks = table.anf_masks();
            for address in 0..8 {
                let reconstructed = masks.iter().filter(|&&m| address & m == m).count() % 2 == 1;
                assert_eq!(reconstructed, truth & (1 << address) != 0);
            }
            for variable in 0..3 {
                let bit = 1 << variable;
                let active = masks.iter().any(|&m| m & bit != 0);
                assert_eq!(
                    table.influence(variable).unwrap().changed_pairs != 0,
                    active
                );
            }
        }
    }
}
