//! Surrogate hidden states and the capture-file format for real ones.
//!
//! No Qwen4 activation is available to this software phase (exporting raw
//! internal states outside the authorised infrastructure is forbidden). The
//! surrogate reproduces only *documented generic* statistics of transformer
//! residual streams — a low-rank shared structure, heavy-tailed noise and a
//! few "massive activation" outlier coordinates — and is labelled as such in
//! every report. It is not a model of qwen4exp.
//!
//! Real states can later be captured on Thor (eval-callback on
//! `result_norm`, `l_last` or `ffn_out`) into [`ActivationFile`] format and
//! processed by the same binaries on Thor itself.

use std::io::{self, Read, Write};

use crate::codec::SplitMix64;

/// Parameters of the surrogate distribution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurrogateSpec {
    pub dim: usize,
    /// Number of latent classes (discrimination targets).
    pub classes: usize,
    /// Rank of the shared low-rank structure.
    pub rank: usize,
    /// Number of outlier coordinates with large constant offsets.
    pub outliers: usize,
    /// Outlier magnitude relative to the typical coordinate scale.
    pub outlier_scale: f64,
    /// Within-class noise scale relative to the class-mean scale.
    pub noise: f64,
    /// Student-t degrees of freedom of the noise (heavy tails).
    pub noise_dof: u32,
    /// Per-sample jitter of the class code (latent within-class spread).
    pub class_jitter: f64,
}

impl SurrogateSpec {
    /// Default 2 048-wide surrogate (Qwen4 internal width).
    #[must_use]
    pub const fn qwen4_width() -> Self {
        Self {
            dim: 2048,
            classes: 32,
            rank: 64,
            outliers: 6,
            outlier_scale: 160.0,
            noise: 0.6,
            noise_dof: 5,
            class_jitter: 0.35,
        }
    }
}

/// Deterministic surrogate generator.
#[derive(Debug, Clone)]
pub struct Surrogate {
    spec: SurrogateSpec,
    basis: Vec<f64>,
    class_codes: Vec<Vec<f64>>,
    outlier_dims: Vec<usize>,
    outlier_signs: Vec<f64>,
}

impl Surrogate {
    /// The *distribution* is fixed by `world_seed`; samples are drawn with a
    /// separate sample seed, so dev and qual share a distribution but no sample.
    #[must_use]
    pub fn new(spec: SurrogateSpec, world_seed: u64) -> Self {
        let mut rng = SplitMix64::new(world_seed);
        let scale = 1.0 / (spec.rank as f64).sqrt();
        let basis = (0..spec.rank * spec.dim)
            .map(|_| rng.normal() * scale)
            .collect();
        let class_codes = (0..spec.classes)
            .map(|_| (0..spec.rank).map(|_| rng.normal()).collect())
            .collect();
        let mut outlier_dims = Vec::new();
        while outlier_dims.len() < spec.outliers.min(spec.dim) {
            let d = rng.below(spec.dim as u64) as usize;
            if !outlier_dims.contains(&d) {
                outlier_dims.push(d);
            }
        }
        let outlier_signs = outlier_dims
            .iter()
            .map(|_| if rng.coin() { 1.0 } else { -1.0 })
            .collect();
        Self {
            spec,
            basis,
            class_codes,
            outlier_dims,
            outlier_signs,
        }
    }

    #[must_use]
    pub const fn spec(&self) -> &SurrogateSpec {
        &self.spec
    }

    fn student_t(rng: &mut SplitMix64, dof: u32) -> f64 {
        let z = rng.normal();
        let chi2: f64 = (0..dof).map(|_| rng.normal().powi(2)).sum();
        z / (chi2 / f64::from(dof)).sqrt().max(1e-9)
    }

    /// One sample of `class` (perturbed class code projected by the basis).
    pub fn sample(&self, class: usize, rng: &mut SplitMix64) -> Vec<f32> {
        let spec = &self.spec;
        let code: Vec<f64> = self.class_codes[class % spec.classes]
            .iter()
            .map(|c| c + spec.class_jitter * rng.normal())
            .collect();
        let mut x = vec![0.0_f64; spec.dim];
        for (r, c) in code.iter().enumerate() {
            let row = &self.basis[r * spec.dim..(r + 1) * spec.dim];
            for (xi, b) in x.iter_mut().zip(row) {
                *xi += c * b;
            }
        }
        for xi in &mut x {
            *xi += spec.noise * Self::student_t(rng, spec.noise_dof) / (spec.rank as f64).sqrt();
        }
        for (d, s) in self.outlier_dims.iter().zip(&self.outlier_signs) {
            x[*d] +=
                s * spec.outlier_scale / (spec.rank as f64).sqrt() * (1.0 + 0.1 * rng.normal());
        }
        x.into_iter().map(|v| v as f32).collect()
    }

    /// `count` labelled samples, classes in round-robin order.
    #[must_use]
    pub fn batch(&self, count: usize, sample_seed: u64) -> (Vec<Vec<f32>>, Vec<usize>) {
        let mut rng = SplitMix64::new(sample_seed);
        let labels: Vec<usize> = (0..count).map(|i| i % self.spec.classes).collect();
        let xs = labels.iter().map(|&c| self.sample(c, &mut rng)).collect();
        (xs, labels)
    }

    #[must_use]
    pub fn outlier_dims(&self) -> &[usize] {
        &self.outlier_dims
    }
}

/// Raw capture format: magic `QWL7ACT1`, u32 dim, u32 count, then
/// `count * dim` little-endian f32. Kept on the capture host.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivationFile {
    pub dim: usize,
    pub rows: Vec<Vec<f32>>,
}

const MAGIC: &[u8; 8] = b"QWL7ACT1";

impl ActivationFile {
    pub fn write_to(&self, mut w: impl Write) -> io::Result<()> {
        w.write_all(MAGIC)?;
        w.write_all(
            &u32::try_from(self.dim)
                .map_err(io::Error::other)?
                .to_le_bytes(),
        )?;
        w.write_all(
            &u32::try_from(self.rows.len())
                .map_err(io::Error::other)?
                .to_le_bytes(),
        )?;
        for row in &self.rows {
            if row.len() != self.dim {
                return Err(io::Error::other("row width"));
            }
            for v in row {
                w.write_all(&v.to_le_bytes())?;
            }
        }
        Ok(())
    }

    /// Reads and validates a capture; rejects non-finite values.
    pub fn read_from(mut r: impl Read, max_rows: usize) -> io::Result<Self> {
        let mut magic = [0_u8; 8];
        r.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(io::Error::other("bad magic"));
        }
        let mut word = [0_u8; 4];
        r.read_exact(&mut word)?;
        let dim = u32::from_le_bytes(word) as usize;
        r.read_exact(&mut word)?;
        let count = u32::from_le_bytes(word) as usize;
        if dim == 0 || dim > 1 << 16 || count > max_rows {
            return Err(io::Error::other("geometry outside bounds"));
        }
        let mut rows = Vec::with_capacity(count);
        let mut buf = vec![0_u8; dim * 4];
        for _ in 0..count {
            r.read_exact(&mut buf)?;
            let row: Vec<f32> = buf
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            if row.iter().any(|v| !v.is_finite()) {
                return Err(io::Error::other("non-finite value"));
            }
            rows.push(row);
        }
        Ok(Self { dim, rows })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surrogate_is_deterministic_and_has_outliers() {
        let spec = SurrogateSpec {
            dim: 256,
            ..SurrogateSpec::qwen4_width()
        };
        let s = Surrogate::new(spec, 1);
        let (a, la) = s.batch(8, 2);
        let (b, _) = s.batch(8, 2);
        assert_eq!(a, b);
        assert_eq!(la, vec![0, 1, 2, 3, 4, 5, 6, 7]);
        let mean_abs = |d: usize| a.iter().map(|x| f64::from(x[d].abs())).sum::<f64>() / 8.0;
        let typical = (0..256).map(mean_abs).sum::<f64>() / 256.0;
        for &d in s.outlier_dims() {
            assert!(mean_abs(d) > 10.0 * typical);
        }
    }

    #[test]
    fn activation_file_roundtrip_and_validation() {
        let f = ActivationFile {
            dim: 3,
            rows: vec![vec![1.0, -2.0, 0.5], vec![0.0, 0.0, 3.0]],
        };
        let mut buf = Vec::new();
        f.write_to(&mut buf).unwrap();
        assert_eq!(ActivationFile::read_from(buf.as_slice(), 10).unwrap(), f);
        assert!(ActivationFile::read_from(buf.as_slice(), 1).is_err());
        let mut bad = buf.clone();
        bad[0] = b'X';
        assert!(ActivationFile::read_from(bad.as_slice(), 10).is_err());
        let mut nan = buf;
        let at = 16;
        nan[at..at + 4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(ActivationFile::read_from(nan.as_slice(), 10).is_err());
    }
}
