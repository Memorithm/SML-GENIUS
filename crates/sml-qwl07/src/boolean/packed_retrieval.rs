//! QWL-07.3L: exact packed binary retrieval, independent of reconstruction.
//! Fixed 2048-bit signatures, canonical little-endian wire bytes.
//! This module accepts caller-provided paired rows; it does not attest
//! corpus provenance, execute Qwen4 or edit any model state.

pub const WIDTH: usize = 2048;
pub const WORDS: usize = WIDTH / 64;
pub const SIGNATURE_BYTES: usize = WIDTH / 8;
const MAX_PAIRS: usize = 128;
const TIE_TOL: f64 = 1e-12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetrievalError {
    Geometry,
    NonFinite,
    ZeroInput,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackedSignature([u64; WORDS]);

fn checked_row(row: &[f32]) -> Result<(), RetrievalError> {
    if row.len() != WIDTH {
        return Err(RetrievalError::Geometry);
    }
    if row.iter().any(|v| !v.is_finite()) {
        return Err(RetrievalError::NonFinite);
    }
    Ok(())
}

impl PackedSignature {
    /// Identical polarity to ProjectionFamily::Sign, including signed zero.
    pub fn sign(row: &[f32]) -> Result<Self, RetrievalError> {
        checked_row(row)?;
        Ok(Self::from_predicate(|i| row[i] > 0.0))
    }

    /// Median threshold signature; no reconstruction scale stored.
    pub fn adaptive(row: &[f32], thresholds: &[f32]) -> Result<Self, RetrievalError> {
        checked_row(row)?;
        checked_row(thresholds)?;
        Ok(Self::from_predicate(|i| row[i] - thresholds[i] > 0.0))
    }

    fn from_predicate(mut bit: impl FnMut(usize) -> bool) -> Self {
        let mut words = [0; WORDS];
        for i in 0..WIDTH {
            if bit(i) {
                words[i / 64] |= 1_u64 << (i % 64);
            }
        }
        Self(words)
    }

    #[must_use]
    pub fn hamming(&self, other: &Self) -> u32 {
        self.0
            .iter()
            .zip(&other.0)
            .map(|(a, b)| (a ^ b).count_ones())
            .sum()
    }

    /// Exactly equal to scalar cosine of two dense +/-1 signatures.
    #[must_use]
    pub fn similarity(&self, other: &Self) -> f64 {
        (WIDTH as f64 - 2.0 * f64::from(self.hamming(other))) / WIDTH as f64
    }

    #[must_use]
    pub fn to_bytes(&self) -> [u8; SIGNATURE_BYTES] {
        let mut bytes = [0; SIGNATURE_BYTES];
        for (dst, word) in bytes.chunks_exact_mut(8).zip(self.0) {
            dst.copy_from_slice(&word.to_le_bytes());
        }
        bytes
    }

    #[must_use]
    pub fn from_bytes(bytes: &[u8; SIGNATURE_BYTES]) -> Self {
        let mut words = [0; WORDS];
        for (dst, src) in words.iter_mut().zip(bytes.chunks_exact(8)) {
            let mut word = [0; 8];
            word.copy_from_slice(src);
            *dst = u64::from_le_bytes(word);
        }
        Self(words)
    }
}

/// Fit exclusively on caller-designated development vectors. Upper median
/// matches the existing native SML adaptive projection (even sample count).
fn fit(dev: &[Vec<f32>]) -> ([f64; WIDTH], [f32; WIDTH]) {
    let mut mean = [0.0; WIDTH];
    let mut median = [0.0; WIDTH];
    let mut col = Vec::with_capacity(dev.len());
    for i in 0..WIDTH {
        col.clear();
        for row in dev {
            col.push(row[i]);
            mean[i] += f64::from(row[i]);
        }
        mean[i] /= dev.len() as f64;
        col.sort_by(f32::total_cmp);
        median[i] = col[col.len() / 2];
    }
    (mean, median)
}

fn cosine(a: &[f32], b: &[f32], mean: Option<&[f64; WIDTH]>) -> f64 {
    let (mut dot, mut na, mut nb) = (0.0, 0.0, 0.0);
    for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
        let center = mean.map_or(0.0, |m| m[i]);
        let x = f64::from(x) - center;
        let y = f64::from(y) - center;
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    // A centered row can be exactly zero. Define zero similarity rather
    // than inventing a winner; all-zero scores will be counted as a tie.
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb).sqrt()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Correct,
    Wrong,
    Tie,
}

fn ranks(pairs: usize, score: impl Fn(usize, usize) -> f64) -> [Vec<Outcome>; 2] {
    std::array::from_fn(|lang| {
        let mut scores = vec![0.0; pairs];
        (0..pairs)
            .map(|i| {
                for (j, s) in scores.iter_mut().enumerate() {
                    *s = score(2 * i + lang, 2 * j + 1 - lang);
                }
                let best = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let mut winners = scores
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| (best - **s).abs() <= TIE_TOL);
                let first = winners.next().map(|(j, _)| j);
                if winners.next().is_some() || first.is_none() {
                    Outcome::Tie
                } else if first == Some(i) {
                    Outcome::Correct
                } else {
                    Outcome::Wrong
                }
            })
            .collect()
    })
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub correct: usize,
    pub wrong: usize,
    pub ties: usize,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PairedCounts {
    pub gains: usize,
    pub losses: usize,
    pub both_correct: usize,
    pub both_not_correct: usize,
}

fn counts(rows: &[Outcome]) -> Counts {
    let mut c = Counts::default();
    for row in rows {
        match row {
            Outcome::Correct => c.correct += 1,
            Outcome::Wrong => c.wrong += 1,
            Outcome::Tie => c.ties += 1,
        }
    }
    c
}

fn paired(candidate: &[Outcome], control: &[Outcome]) -> PairedCounts {
    let mut p = PairedCounts::default();
    for (a, b) in candidate.iter().zip(control) {
        match (*a == Outcome::Correct, *b == Outcome::Correct) {
            (true, false) => p.gains += 1,
            (false, true) => p.losses += 1,
            (true, true) => p.both_correct += 1,
            (false, false) => p.both_not_correct += 1,
        }
    }
    p
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateReport {
    pub directions: [Counts; 2],
    pub versus_raw: [PairedCounts; 2],
    pub versus_centered: [PairedCounts; 2],
    /// Count of translation pairs retrieved correctly in both directions.
    pub mutual_correct: usize,
    pub wire_signature_bytes: usize,
    pub shared_threshold_bytes: usize,
}

fn candidate_report(
    out: &[Vec<Outcome>; 2],
    raw: &[Vec<Outcome>; 2],
    centered: &[Vec<Outcome>; 2],
    threshold_bytes: usize,
) -> CandidateReport {
    CandidateReport {
        directions: std::array::from_fn(|d| counts(&out[d])),
        versus_raw: std::array::from_fn(|d| paired(&out[d], &raw[d])),
        versus_centered: std::array::from_fn(|d| paired(&out[d], &centered[d])),
        mutual_correct: out[0]
            .iter()
            .zip(&out[1])
            .filter(|(a, b)| **a == Outcome::Correct && **b == Outcome::Correct)
            .count(),
        wire_signature_bytes: 2 * out[0].len() * SIGNATURE_BYTES,
        shared_threshold_bytes: threshold_bytes,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetrievalReport {
    pub dev_rows: usize,
    pub test_pairs: usize,
    /// Order is direction 0 -> 1, then direction 1 -> 0.
    pub raw_float: [Counts; 2],
    pub centered_float: [Counts; 2],
    pub sign: CandidateReport,
    pub adaptive: CandidateReport,
    pub raw_float_bytes: usize,
    pub shared_center_bytes: usize,
}

/// Evaluate fixed translation pairs, interleaved as [A0,B0,A1,B1,...].
/// Development and test must be independently sourced by the caller.
/// Each query ranks all opposite-language test candidates, including hard
/// negatives. No test row participates in fitting. Ties are failures.
/// This report intentionally contains no activations, signatures or IDs.
pub fn evaluate(dev: &[Vec<f32>], test: &[Vec<f32>]) -> Result<RetrievalReport, RetrievalError> {
    if dev.len() < 2
        || dev.len() > 2 * MAX_PAIRS
        || dev.len() % 2 != 0
        || test.len() < 4
        || test.len() > 2 * MAX_PAIRS
        || test.len() % 2 != 0
    {
        return Err(RetrievalError::Geometry);
    }
    for row in dev.iter().chain(test) {
        checked_row(row)?;
        if row.iter().all(|v| *v == 0.0) {
            return Err(RetrievalError::ZeroInput);
        }
    }
    let pairs = test.len() / 2;
    let (mean, median) = fit(dev);
    let raw = ranks(pairs, |a, b| cosine(&test[a], &test[b], None));
    let centered = ranks(pairs, |a, b| cosine(&test[a], &test[b], Some(&mean)));
    let sign = test
        .iter()
        .map(|row| PackedSignature::sign(row))
        .collect::<Result<Vec<_>, _>>()?;
    let adaptive = test
        .iter()
        .map(|row| PackedSignature::adaptive(row, &median))
        .collect::<Result<Vec<_>, _>>()?;
    let sign_out = ranks(pairs, |a, b| sign[a].similarity(&sign[b]));
    let adaptive_out = ranks(pairs, |a, b| adaptive[a].similarity(&adaptive[b]));
    Ok(RetrievalReport {
        dev_rows: dev.len(),
        test_pairs: pairs,
        raw_float: std::array::from_fn(|d| counts(&raw[d])),
        centered_float: std::array::from_fn(|d| counts(&centered[d])),
        sign: candidate_report(&sign_out, &raw, &centered, 0),
        adaptive: candidate_report(&adaptive_out, &raw, &centered, WIDTH * 4),
        raw_float_bytes: test.len() * WIDTH * 4,
        shared_center_bytes: WIDTH * 8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean::projection::{signature_similarity, Projection, ProjectionFamily};

    fn row(seed: usize) -> Vec<f32> {
        (0..WIDTH)
            .map(|i| ((i * 37 + seed * 101 + i * seed * 3) % 97) as f32 - 48.0)
            .collect()
    }

    #[test]
    fn exact_all_hamming_distances_and_wire_roundtrip() {
        let base = PackedSignature::sign(&vec![-1.0; WIDTH]).unwrap();
        let mut other = vec![-1.0; WIDTH];
        for h in 0..=WIDTH {
            let packed = PackedSignature::sign(&other).unwrap();
            assert_eq!(base.hamming(&packed), h as u32);
            assert_eq!(
                base.similarity(&packed),
                (WIDTH as f64 - 2.0 * h as f64) / WIDTH as f64
            );
            assert_eq!(PackedSignature::from_bytes(&packed.to_bytes()), packed);
            if h < WIDTH {
                other[h] = 1.0;
            }
        }
        let mut boundary = vec![0.0; WIDTH];
        for i in [0, 7, 8, 63, 64, 2047] {
            boundary[i] = 1.0;
        }
        let bytes = PackedSignature::sign(&boundary).unwrap().to_bytes();
        assert_eq!(
            (bytes[0], bytes[1], bytes[7], bytes[8], bytes[255]),
            (129, 1, 128, 1, 128)
        );
        assert_eq!(bytes.iter().map(|b| b.count_ones()).sum::<u32>(), 6);
        assert_eq!(std::mem::size_of::<PackedSignature>(), 256);
    }

    #[test]
    fn exact_native_sml_scalar_similarity_and_ranking() {
        let dev: Vec<_> = (0..16).map(row).collect();
        let test: Vec<_> = (20..36).map(row).collect();
        let (_, med) = fit(&dev);
        for family in [ProjectionFamily::Sign, ProjectionFamily::AdaptiveThreshold] {
            let mut p = Projection::new(family, WIDTH, 7301).unwrap();
            if family.needs_fit() {
                p.fit(&dev, 7301).unwrap();
            }
            let dense: Vec<_> = test
                .iter()
                .map(|r| p.encode(r).unwrap().signature)
                .collect();
            let packed: Vec<_> = test
                .iter()
                .map(|r| match family {
                    ProjectionFamily::Sign => PackedSignature::sign(r).unwrap(),
                    _ => PackedSignature::adaptive(r, &med).unwrap(),
                })
                .collect();
            for a in 0..test.len() {
                for b in 0..test.len() {
                    assert_eq!(
                        packed[a].similarity(&packed[b]),
                        signature_similarity(&dense[a], &dense[b])
                    );
                }
            }
            assert_eq!(
                ranks(test.len() / 2, |a, b| packed[a].similarity(&packed[b])),
                ranks(test.len() / 2, |a, b| signature_similarity(
                    &dense[a], &dense[b]
                ))
            );
        }
    }

    #[test]
    fn paired_outcomes_count_gains_losses_and_ties() {
        use Outcome::{Correct as C, Tie as T, Wrong as W};
        let candidate = [C, W, C, T, W, T];
        let control = [W, C, C, C, T, T];
        assert_eq!(
            counts(&candidate),
            Counts {
                correct: 2,
                wrong: 2,
                ties: 2
            }
        );
        assert_eq!(
            paired(&candidate, &control),
            PairedCounts {
                gains: 1,
                losses: 2,
                both_correct: 1,
                both_not_correct: 2
            }
        );
        assert_eq!(ranks(4, |_, _| 0.0), [vec![T; 4], vec![T; 4]]);
    }

    #[test]
    fn synthetic_pairs_and_budget_accounting() {
        let dev: Vec<_> = (0..32).map(row).collect();
        let test: Vec<_> = (32..40).flat_map(|i| [row(i), row(i)]).collect();
        let r = evaluate(&dev, &test).unwrap();
        assert_eq!(
            r.sign.directions,
            [Counts {
                correct: 8,
                wrong: 0,
                ties: 0
            }; 2]
        );
        assert_eq!(r.raw_float, r.sign.directions);
        assert_eq!(r.centered_float, r.sign.directions);
        assert_eq!(r.sign.mutual_correct, 8);
        assert_eq!(r.sign.wire_signature_bytes, 16 * 256);
        assert_eq!(r.adaptive.shared_threshold_bytes, 8192);
        assert_eq!(r.raw_float_bytes, 16 * 8192);
        assert_eq!(r.shared_center_bytes, 16384);
        // All identical nonzero vectors must yield ties, never arbitrary hits.
        let identical = vec![row(99); 8];
        let t = evaluate(&dev, &identical).unwrap();
        assert_eq!(
            t.sign.directions,
            [Counts {
                correct: 0,
                wrong: 0,
                ties: 4
            }; 2]
        );
        assert_eq!(t.raw_float, t.sign.directions);
        assert_eq!(t.centered_float, t.sign.directions);
    }

    #[test]
    fn reject_invalid_inputs_and_preserve_zero_polarity() {
        let dev = vec![row(1), row(2)];
        let test = vec![row(3), row(3), row(4), row(4)];
        assert_eq!(evaluate(&[], &test), Err(RetrievalError::Geometry));
        assert_eq!(evaluate(&dev, &test[..3]), Err(RetrievalError::Geometry));
        assert_eq!(
            evaluate(&dev, &vec![row(5); 258]),
            Err(RetrievalError::Geometry)
        );
        let mut bad = test.clone();
        bad[0][0] = f32::NAN;
        assert_eq!(evaluate(&dev, &bad), Err(RetrievalError::NonFinite));
        bad[0] = vec![0.0; WIDTH];
        assert_eq!(evaluate(&dev, &bad), Err(RetrievalError::ZeroInput));
        assert_eq!(PackedSignature::sign(&[1.0]), Err(RetrievalError::Geometry));
        assert_eq!(
            PackedSignature::sign(&vec![-0.0; WIDTH])
                .unwrap()
                .to_bytes(),
            [0; 256]
        );
        assert_eq!(
            PackedSignature::adaptive(&vec![1.0; WIDTH], &vec![1.0; WIDTH])
                .unwrap()
                .to_bytes(),
            [0; 256]
        );
    }
}
