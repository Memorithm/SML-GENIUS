//! Canonical, bounded persistence of a fitted memory. No fit or teacher at reload.
//! QWLDBP01 stores the selected candidate-family IDs, not arbitrary ANF code.
//! Integrity is checked against an independently supplied SHA-256 and binding.
//! This is an experimental patch format, not a Tutor mastery certificate.

use std::collections::{BTreeMap, BTreeSet};

use sml_core::elastic_ngram_paged_sha::sha256;

use super::{
    candidate, DenseMemory, MAX_EPISODES, MAX_INTERACTIONS, MAX_TOKENS, ROUTE_BITS, WIDTH,
};
use crate::boolean::selector::MechanismSelector;

const MAGIC: &[u8; 8] = b"QWLDBP01";
const MAX_BYTES: usize = 32 * 1024;
const MAX_BUCKETS: usize = 1 << ROUTE_BITS;
const MAX_VOTES: u64 = (MAX_EPISODES * (MAX_TOKENS - 1)) as u64;
const ALPHAS: [f64; 4] = [0.0, 0.125, 0.25, 0.5];

/// Pins the base model, runtime, native learner and the two fitting corpora.
/// A trusted caller supplies these identities; this format cannot attest them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub model: [u8; 32],
    pub runtime: [u8; 20],
    pub learner: [u8; 20],
    pub train: [u8; 32],
    pub route_cal: [u8; 32],
}

impl Binding {
    fn valid(self) -> bool {
        self.model != [0; 32]
            && self.runtime != [0; 20]
            && self.learner != [0; 20]
            && self.train != [0; 32]
            && self.route_cal != [0; 32]
            && self.train != self.route_cal
    }

    fn append(self, bytes: &mut Vec<u8>) {
        bytes.extend(self.model);
        bytes.extend(self.runtime);
        bytes.extend(self.learner);
        bytes.extend(self.train);
        bytes.extend(self.route_cal);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckpointError {
    Bounds,
    Digest,
    Binding,
    Header,
    Geometry,
    NonFinite,
    Rule,
    Calibration,
    Truncated,
    Trailing,
    NonCanonical,
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], CheckpointError> {
    let (a, b) = input
        .split_at_checked(n)
        .ok_or(CheckpointError::Truncated)?;
    *input = b;
    Ok(a)
}

fn array<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], CheckpointError> {
    Ok(take(input, N)?.try_into().expect("fixed length"))
}

fn word(input: &mut &[u8]) -> Result<u32, CheckpointError> {
    Ok(u32::from_le_bytes(array(input)?))
}

fn push_word(bytes: &mut Vec<u8>, v: usize) {
    bytes.extend((v as u32).to_le_bytes());
}

fn valid_capacity(n: usize) -> bool {
    (64..=MAX_INTERACTIONS).contains(&n) && n % 64 == 0
}

impl<const N: usize> DenseMemory<N> {
    /// Serialize only fitted parameters, never activations, teacher values,
    /// mutable inference state or arbitrary executable code.
    pub fn checkpoint(&self, binding: Binding) -> Result<Vec<u8>, CheckpointError> {
        if !binding.valid() {
            return Err(CheckpointError::Binding);
        }
        if !valid_capacity(N)
            || self.thresholds.len() != WIDTH
            || self.bands.len() != WIDTH
            || self.rules.len() != N
            || !(2..=2 * MAX_EPISODES).contains(&self.fit_ids.len())
        {
            return Err(CheckpointError::Geometry);
        }
        let alpha = ALPHAS
            .iter()
            .position(|v| v.to_bits() == self.interaction_weight.to_bits())
            .ok_or(CheckpointError::Geometry)?;
        let mut bytes = MAGIC.to_vec();
        push_word(&mut bytes, WIDTH);
        push_word(&mut bytes, N);
        binding.append(&mut bytes);
        bytes.push(alpha as u8);
        for &v in &self.thresholds {
            if !v.is_finite() {
                return Err(CheckpointError::NonFinite);
            }
            bytes.extend(v.to_le_bytes());
        }
        for &v in &self.bands {
            if !v.is_finite() || v.is_sign_negative() {
                return Err(CheckpointError::NonFinite);
            }
            bytes.extend(v.to_le_bytes());
        }
        for rule in &self.rules {
            if rule.kind >= 8 {
                return Err(CheckpointError::Rule);
            }
            bytes.push(rule.kind);
        }
        push_word(&mut bytes, self.fit_ids.len());
        for &id in &self.fit_ids {
            bytes.extend(id.to_le_bytes());
        }
        let table = self.router.calibration_table();
        if table.is_empty() || table.len() > MAX_BUCKETS {
            return Err(CheckpointError::Calibration);
        }
        push_word(&mut bytes, table.len());
        let mut total = 0_u64;
        for (&bucket, counts) in table {
            if usize::from(bucket) >= MAX_BUCKETS || counts.len() != 4 {
                return Err(CheckpointError::Calibration);
            }
            let votes = counts.iter().map(|&v| u64::from(v)).sum::<u64>();
            if votes == 0 {
                return Err(CheckpointError::Calibration);
            }
            total += votes;
            bytes.extend(bucket.to_le_bytes());
            for &count in counts {
                bytes.extend(count.to_le_bytes());
            }
        }
        if total > MAX_VOTES || bytes.len() > MAX_BYTES {
            return Err(CheckpointError::Bounds);
        }
        Ok(bytes)
    }

    /// Rebuild the native WideAnfGate and MOR objects from canonical data.
    /// No teacher or fitting corpus is read. Inference history starts empty.
    pub fn reload_checkpoint(
        bytes: &[u8],
        expected_sha: [u8; 32],
        expected_binding: Binding,
    ) -> Result<Self, CheckpointError> {
        if !valid_capacity(N) || bytes.len() > MAX_BYTES {
            return Err(CheckpointError::Bounds);
        }
        if sha256(bytes) != expected_sha {
            return Err(CheckpointError::Digest);
        }
        let mut input = bytes;
        if take(&mut input, 8)? != MAGIC
            || word(&mut input)? as usize != WIDTH
            || word(&mut input)? as usize != N
        {
            return Err(CheckpointError::Header);
        }
        let binding = Binding {
            model: array(&mut input)?,
            runtime: array(&mut input)?,
            learner: array(&mut input)?,
            train: array(&mut input)?,
            route_cal: array(&mut input)?,
        };
        if !binding.valid() || binding != expected_binding {
            return Err(CheckpointError::Binding);
        }
        let alpha = usize::from(take(&mut input, 1)?[0]);
        let interaction_weight = *ALPHAS.get(alpha).ok_or(CheckpointError::Geometry)?;
        let mut thresholds = Vec::with_capacity(WIDTH);
        for _ in 0..WIDTH {
            let v = f32::from_le_bytes(array(&mut input)?);
            if !v.is_finite() {
                return Err(CheckpointError::NonFinite);
            }
            thresholds.push(v);
        }
        let mut bands = Vec::with_capacity(WIDTH);
        for _ in 0..WIDTH {
            let v = f64::from_le_bytes(array(&mut input)?);
            if !v.is_finite() || v.is_sign_negative() {
                return Err(CheckpointError::NonFinite);
            }
            bands.push(v);
        }
        let mut rules = Vec::with_capacity(N);
        for (j, &kind) in take(&mut input, N)?.iter().enumerate() {
            if kind >= 8 {
                return Err(CheckpointError::Rule);
            }
            rules.push(candidate(j, usize::from(kind)).map_err(|_| CheckpointError::Rule)?);
        }
        let count = word(&mut input)? as usize;
        if !(2..=2 * MAX_EPISODES).contains(&count) {
            return Err(CheckpointError::Geometry);
        }
        let mut fit_ids = BTreeSet::new();
        for _ in 0..count {
            let id = u64::from_le_bytes(array(&mut input)?);
            if fit_ids.last().is_some_and(|&last| last >= id) {
                return Err(CheckpointError::NonCanonical);
            }
            fit_ids.insert(id);
        }
        let count = word(&mut input)? as usize;
        if !(1..=MAX_BUCKETS).contains(&count) {
            return Err(CheckpointError::Calibration);
        }
        let mut table = BTreeMap::new();
        let mut total = 0_u64;
        for _ in 0..count {
            let bucket = u16::from_le_bytes(array(&mut input)?);
            if usize::from(bucket) >= MAX_BUCKETS
                || table
                    .last_key_value()
                    .is_some_and(|(&last, _)| last >= bucket)
            {
                return Err(CheckpointError::Calibration);
            }
            let counts = (0..4)
                .map(|_| word(&mut input))
                .collect::<Result<Vec<_>, _>>()?;
            let votes = counts.iter().map(|&v| u64::from(v)).sum::<u64>();
            if votes == 0 {
                return Err(CheckpointError::Calibration);
            }
            total += votes;
            if total > MAX_VOTES {
                return Err(CheckpointError::Calibration);
            }
            table.insert(bucket, counts);
        }
        if !input.is_empty() {
            return Err(CheckpointError::Trailing);
        }
        let router = MechanismSelector::restore_calibration(3, ROUTE_BITS, table)
            .map_err(|_| CheckpointError::Calibration)?;
        let model = Self {
            thresholds,
            bands,
            rules,
            interaction_weight,
            router,
            fit_ids,
        };
        if model.checkpoint(binding)?.as_slice() != bytes {
            return Err(CheckpointError::NonCanonical);
        }
        Ok(model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean::dense_memory::{Arm, Episode, MemoryError};

    fn binding() -> Binding {
        Binding {
            model: [1; 32],
            runtime: [2; 20],
            learner: [3; 20],
            train: [4; 32],
            route_cal: [5; 32],
        }
    }

    fn episode(id: u64) -> Episode {
        Episode {
            id,
            rows: (0..6)
                .map(|t| {
                    (0..WIDTH)
                        .map(|i| ((i * (t + 3) + id as usize * 7) % 31) as f32 / 8.0 - 2.0)
                        .collect()
                })
                .collect(),
        }
    }

    fn roundtrip<const N: usize>() {
        let model = DenseMemory::<N>::fit(&[episode(1)], &[episode(2)]).unwrap();
        let bytes = model.checkpoint(binding()).unwrap();
        let copy = DenseMemory::<N>::reload_checkpoint(&bytes, sha256(&bytes), binding()).unwrap();
        assert_eq!(copy.checkpoint(binding()).unwrap(), bytes);
        for arm in [Arm::Off, Arm::Sign, Arm::Sbg, Arm::AnfSbg, Arm::Mor] {
            let a = model.infer(&episode(3), arm).unwrap();
            let b = copy.infer(&episode(3), arm).unwrap();
            for (x, y) in a.iter().zip(&b) {
                assert_eq!(x.selected, y.selected);
                assert_eq!(x.weights, y.weights);
                assert_eq!(
                    x.output.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                    y.output.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
                );
            }
        }
        assert_eq!(
            copy.evaluate(&[episode(1)], Arm::Mor).unwrap_err(),
            MemoryError::DuplicateEpisode
        );
        println!("QWL_DBP_ROUNDTRIP capacity={N} bytes={}", bytes.len());
    }

    #[test]
    fn exact_reconstruction_at_all_four_capacities() {
        roundtrip::<64>();
        roundtrip::<256>();
        roundtrip::<1024>();
        roundtrip::<2048>();
    }

    #[test]
    fn rejects_tampering_binding_and_semantic_corruption() {
        type M = DenseMemory<64>;
        let bytes = M::fit(&[episode(1)], &[episode(2)])
            .unwrap()
            .checkpoint(binding())
            .unwrap();
        let digest = sha256(&bytes);
        let mut wrong = binding();
        wrong.model[0] ^= 1;
        assert_eq!(
            M::reload_checkpoint(&bytes, digest, wrong).unwrap_err(),
            CheckpointError::Binding
        );
        assert_eq!(
            DenseMemory::<256>::reload_checkpoint(&bytes, digest, binding()).unwrap_err(),
            CheckpointError::Header
        );
        let mut bad = bytes.clone();
        bad[16] ^= 1;
        assert_eq!(
            M::reload_checkpoint(&bad, digest, binding()).unwrap_err(),
            CheckpointError::Digest
        );
        let check = |data: &[u8]| M::reload_checkpoint(data, sha256(data), binding());
        assert_eq!(
            check(&bytes[..bytes.len() - 1]).unwrap_err(),
            CheckpointError::Truncated
        );
        bad = bytes.clone();
        bad.push(0);
        assert_eq!(check(&bad).unwrap_err(), CheckpointError::Trailing);
        let first = 16 + 32 + 20 + 20 + 32 + 32 + 1;
        bad = bytes.clone();
        bad[first..first + 4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(check(&bad).unwrap_err(), CheckpointError::NonFinite);
        bad = bytes.clone();
        bad[first + WIDTH * 12] = 8;
        assert_eq!(check(&bad).unwrap_err(), CheckpointError::Rule);
        bad = bytes.clone();
        let last = bad.len() - 4;
        bad[last..].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(check(&bad).unwrap_err(), CheckpointError::Calibration);
    }
}
