//! Original causal waveform preparation for the existing R9 28 prosody inputs.
//! The admitted AMI head used a 1.5 s trailing window. Each snapshot uses only
//! already observed mono f32 samples. Resampling is centered *inside that
//! window*, with zero padding at its two boundaries, never future input.
use std::fmt;

const FEATURE_RATE: usize = 8_000;
pub const PROSODY_FEATURES: usize = 28;
const FRAME: usize = 320;
const HOP: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaveError {
    SampleRate,
    NonFinite,
    Incomplete,
    Silent,
    ActiveSpeech,
    PitchCoverage,
}
impl fmt::Display for WaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "causal prosody refused: {self:?}")
    }
}
impl std::error::Error for WaveError {}

pub struct CausalProsody {
    rate: usize,
    ring: Vec<f32>,
    next: usize,
    retained: usize,
    filter: [f32; 41],
}

impl CausalProsody {
    /// This version deliberately admits only the native feature rate and
    /// the verified retained AMI mono rate. Do not silently reinterpret
    /// microphone formats or acquire future samples.
    pub fn new(rate: usize) -> Result<Self, WaveError> {
        if rate != 8_000 && rate != 16_000 {
            return Err(WaveError::SampleRate);
        }
        Ok(Self {
            rate,
            ring: vec![0.0; rate * 3 / 2],
            next: 0,
            retained: 0,
            filter: kaiser_halfband(),
        })
    }

    pub fn push(&mut self, mono: &[f32]) -> Result<(), WaveError> {
        // Validate before mutation: corruption cannot partially modify a window.
        if mono.iter().any(|x| !x.is_finite()) {
            return Err(WaveError::NonFinite);
        }
        let cap = self.ring.len();
        for &s in mono {
            self.ring[self.next] = s;
            self.next = (self.next + 1) % cap;
            self.retained = (self.retained + 1).min(cap);
        }
        Ok(())
    }

    pub fn retained_samples(&self) -> usize {
        self.retained
    }

    /// The R9 head is calibrated on complete 1.5 s windows. A live stream
    /// must warm up to that exact history before supplying its first feature.
    pub fn snapshot(&self) -> Result<[f32; PROSODY_FEATURES], WaveError> {
        if self.retained != self.ring.len() {
            return Err(WaveError::Incomplete);
        }
        let mut x = Vec::with_capacity(self.ring.len());
        x.extend_from_slice(&self.ring[self.next..]);
        x.extend_from_slice(&self.ring[..self.next]);
        let amp = x.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        if amp == 0.0 {
            return Err(WaveError::Silent);
        }
        for s in &mut x {
            *s /= amp;
        }
        if self.rate == 16_000 {
            x = downsample_two(&x, &self.filter);
        }
        features(&x)
    }
}

// Kaiser-windowed sinc, cutoff at half the Nyquist rate, distance 20 samples
// each side of the impulse center. Coefficients computed in f64 and normalized
// to unit DC gain before rounding to f32. This is the standard FIR
// construction for the historical ratio-two, beta-five resampling profile.
fn i0(x: f64) -> f64 {
    let a = x * x / 4.0;
    let mut term = 1.0;
    let mut total = 1.0;
    for k in 1..=64 {
        term *= a / ((k * k) as f64);
        total += term;
        if term <= total * f64::EPSILON {
            break;
        }
    }
    total
}

fn kaiser_halfband() -> [f32; 41] {
    let mut h = [0.0f64; 41];
    let norm = i0(5.0);
    for (i, v) in h.iter_mut().enumerate() {
        let n = i as f64 - 20.0;
        let z = n / 20.0;
        let window = i0(5.0 * (1.0 - z * z).max(0.0).sqrt()) / norm;
        let t = std::f64::consts::PI * 0.5 * n;
        let sinc = if n == 0.0 { 1.0 } else { t.sin() / t };
        *v = 0.5 * sinc * window;
    }
    let sum: f64 = h.iter().sum();
    std::array::from_fn(|i| (h[i] / sum) as f32)
}

fn downsample_two(x: &[f32], h: &[f32; 41]) -> Vec<f32> {
    (0..x.len().div_ceil(2))
        .map(|j| {
            let at = (2 * j) as isize;
            let mut y = 0.0f32;
            for (i, &v) in h.iter().enumerate() {
                let idx = at + i as isize - 20;
                if idx >= 0 && (idx as usize) < x.len() {
                    y += v * x[idx as usize];
                }
            }
            y
        })
        .collect()
}

fn mean(x: &[f32]) -> f32 {
    x.iter().copied().sum::<f32>() / x.len() as f32
}

fn stddev(x: &[f32]) -> f32 {
    let m = mean(x);
    (x.iter().map(|s| (s - m) * (s - m)).sum::<f32>() / x.len() as f32).sqrt()
}

fn median(x: &[f32]) -> f32 {
    let mut sorted = x.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 0 {
        (sorted[mid - 1] + sorted[mid]) * 0.5
    } else {
        sorted[mid]
    }
}

fn quantile(x: &[f32], q: f64) -> f64 {
    let mut sorted = x.to_vec();
    sorted.sort_by(f32::total_cmp);
    let position = (sorted.len() - 1) as f64 * q;
    let lo = position.floor() as usize;
    let hi = position.ceil() as usize;
    let f = position - lo as f64;
    (1.0 - f) * sorted[lo] as f64 + f * sorted[hi] as f64
}

fn pitch(frame: &[f32], hann: &[f32; FRAME]) -> Option<f32> {
    let m = mean(frame);
    // Direct finite autocorrelation, mathematically the same correlation
    // achieved by zero-padded FFT. Accumulate in f64; no future frame.
    let y: [f32; FRAME] = std::array::from_fn(|i| (frame[i] - m) * hann[i]);
    let ac0 = y
        .iter()
        .map(|&v| f64::from(v) * f64::from(v))
        .sum::<f64>()
        .max(1e-12);
    let mut values = [0.0f64; 114];
    for (i, out) in values.iter_mut().enumerate() {
        let lag = i + 20;
        *out = y[..FRAME - lag]
            .iter()
            .zip(&y[lag..])
            .map(|(&a, &b)| f64::from(a) * f64::from(b))
            .sum::<f64>()
            / ac0;
    }
    let is_peak = |i: usize| values[i] >= values[i - 1] && values[i] >= values[i + 1];
    let mx = (1..values.len() - 1)
        .filter(|&i| is_peak(i))
        .map(|i| values[i])
        .fold(-1.0f64, f64::max);
    let threshold = (0.9 * mx).max(0.35);
    (1..values.len() - 1)
        .find(|&i| is_peak(i) && values[i] >= threshold)
        .map(|i| (FEATURE_RATE as f64 / (i + 20) as f64) as f32)
}

fn features(x: &[f32]) -> Result<[f32; PROSODY_FEATURES], WaveError> {
    let frames: Vec<_> = x.windows(FRAME).step_by(HOP).collect();
    let rms: Vec<f32> = frames
        .iter()
        .map(|f| (f.iter().map(|s| s * s).sum::<f32>() / FRAME as f32).sqrt())
        .collect();
    let active_threshold = (0.04 * rms.iter().copied().fold(0.0f32, f32::max)).max(0.008);
    let active: Vec<bool> = rms.iter().map(|&r| r > active_threshold).collect();
    let inds: Vec<_> = active
        .iter()
        .enumerate()
        .filter_map(|(i, &a)| a.then_some(i))
        .collect();
    if inds.len() < 8 {
        return Err(WaveError::ActiveSpeech);
    }
    let hann: [f32; FRAME] = std::array::from_fn(|i| {
        ((1.0 - (2.0 * std::f64::consts::PI * i as f64 / (FRAME - 1) as f64).cos()) / 2.0) as f32
    });
    let mut p = vec![None; frames.len()];
    let mut loge: Vec<f32> = rms.iter().map(|&r| r.max(1e-8).ln()).collect();
    for &i in &inds {
        p[i] = pitch(frames[i], &hann).map(f32::log2);
    }
    let logp: Vec<f32> = p.iter().filter_map(|&v| v).collect();
    if logp.len() < 5 {
        return Err(WaveError::PitchCoverage);
    }
    let medp = median(&logp);
    p.iter_mut().flatten().for_each(|v| *v -= medp);
    let active_loge: Vec<_> = inds.iter().map(|&i| loge[i]).collect();
    let mede = median(&active_loge);
    loge.iter_mut().for_each(|v| *v -= mede);
    let ae: Vec<_> = inds.iter().map(|&i| loge[i]).collect();
    let first = inds[0];
    let last = *inds.last().expect("active frames are nonempty");
    let start = first.max(last.saturating_sub(119));
    let span = last - start + 1;
    let mut z = [[0.0f32; 3]; 3];
    let mut pos = start;
    for (k, out) in z.iter_mut().enumerate() {
        let n = span / 3 + usize::from(k < span % 3);
        // At least 8 active frames overall imply nonempty span and segments.
        let end = pos + n;
        let pv: Vec<_> = p[pos..end].iter().filter_map(|&v| v).collect();
        let ev: Vec<_> = (pos..end).filter(|&i| active[i]).map(|i| loge[i]).collect();
        out[0] = if pv.is_empty() { 0.0 } else { median(&pv) };
        out[1] = if ev.is_empty() { 0.0 } else { median(&ev) };
        out[2] = pv.len() as f32 / n as f32;
        pos = end;
    }
    let mut out = [0.0f32; PROSODY_FEATURES];
    out[..9].copy_from_slice(&[
        1.5,
        inds.len() as f32 / rms.len() as f32,
        (quantile(&ae, 0.9) - quantile(&ae, 0.1)) as f32,
        stddev(&ae),
        ((rms.len() - 1 - last) as f64 * 0.02) as f32,
        (first as f64 * 0.02) as f32,
        logp.len() as f32 / rms.len() as f32,
        stddev(&logp),
        (quantile(&logp, 0.9) - quantile(&logp, 0.1)) as f32,
    ]);
    for (i, row) in z.iter().enumerate() {
        out[9 + 3 * i..12 + 3 * i].copy_from_slice(row);
    }
    for i in 0..3 {
        out[18 + i] = z[1][i] - z[0][i];
        out[21 + i] = z[2][i] - z[1][i];
        out[24 + i] = z[2][i] - z[0][i];
    }
    let tail: Vec<_> = p[start..=last].iter().filter_map(|&v| v).collect();
    out[27] = if tail.len() > 1 {
        tail[tail.len() - 1] - tail[0]
    } else {
        0.0
    };
    if out.iter().any(|v| !v.is_finite()) {
        return Err(WaveError::NonFinite);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn signal(n: usize, rate: usize) -> Vec<f32> {
        (0..n)
            .map(|i| {
                let t = i as f32 / rate as f32;
                (t * std::f32::consts::TAU * 150.0).sin() * (0.6 + 0.2 * (t * 3.0).sin())
            })
            .collect()
    }
    #[test]
    fn causal_ring_and_chunks_are_exact() {
        let waveform = signal(30_000, 16_000);
        let mut a = CausalProsody::new(16_000).unwrap();
        let mut b = CausalProsody::new(16_000).unwrap();
        assert_eq!(a.snapshot(), Err(WaveError::Incomplete));
        a.push(&waveform[..24_000]).unwrap();
        for chunk in waveform[..24_000].chunks(317) {
            b.push(chunk).unwrap();
        }
        let prefix = a.snapshot().unwrap();
        assert_eq!(prefix, b.snapshot().unwrap());
        a.push(&waveform[24_000..]).unwrap();
        let mut c = CausalProsody::new(16_000).unwrap();
        c.push(&waveform[6_000..]).unwrap();
        assert_eq!(a.snapshot().unwrap(), c.snapshot().unwrap());
        assert_eq!(prefix, b.snapshot().unwrap()); // future cannot change past snapshot
        assert_eq!(a.retained_samples(), 24_000);
        let prev = a.snapshot().unwrap();
        assert_eq!(a.push(&[0.0, f32::NAN]), Err(WaveError::NonFinite));
        assert_eq!(prev, a.snapshot().unwrap()); // no partial mutation
    }
    #[test]
    fn rejects_nonadmitted_rate_and_silence() {
        assert!(matches!(
            CausalProsody::new(44_100),
            Err(WaveError::SampleRate)
        ));
        let mut m = CausalProsody::new(8_000).unwrap();
        m.push(&vec![0.0; 12_000]).unwrap();
        assert_eq!(m.snapshot(), Err(WaveError::Silent));
        m.push(&signal(12_000, 8_000)).unwrap();
        assert!(m.snapshot().unwrap().iter().all(|v| v.is_finite()));
    }
}
