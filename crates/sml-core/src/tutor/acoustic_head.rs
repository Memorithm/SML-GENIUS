//! Native candidate generator for acoustic conversation cues.
//! The features are numerical DSP observations, not identity/authenticity,
//! emotional-state, or deception signals. Boolean predicates and optional
//! conjunctions/XOR propose a cue; the signed vote is not a Witness proof.
use std::fmt;

const MAX_FEATURES: usize = 64;
const MAX_ROUNDS: usize = 64;
const QUANTILES: usize = 15;
const VOTE_SCALE: f64 = 4096.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Threshold {
    pub feature: u8,
    pub cutoff: f32,
}
impl Threshold {
    fn accepts(self, input: &[f32]) -> bool {
        input[self.feature as usize] > self.cutoff
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CueRule {
    Single(Threshold),
    And(Threshold, Threshold),
    Xor(Threshold, Threshold),
}
impl CueRule {
    fn accepts(self, input: &[f32]) -> bool {
        match self {
            Self::Single(a) => a.accepts(input),
            Self::And(a, b) => a.accepts(input) && b.accepts(input),
            Self::Xor(a, b) => a.accepts(input) ^ b.accepts(input),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vote {
    pub rule: CueRule,
    pub weight: i32,
}
#[derive(Clone, Debug)]
pub struct AcousticHead {
    width: usize,
    votes: Vec<Vote>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CueError {
    Width,
    Length,
    NonFinite,
    Classes,
    Budget,
    Unlearnable,
}
impl fmt::Display for CueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for CueError {}

#[derive(Clone, Debug)]
pub struct AcousticExample {
    pub samples: Vec<f32>,
    pub label: bool,
}
impl AcousticHead {
    pub fn votes(&self) -> &[Vote] {
        &self.votes
    }
    pub fn feature_width(&self) -> usize {
        self.width
    }
    pub fn score(&self, input: &[f32]) -> Result<i64, CueError> {
        if input.len() != self.width {
            return Err(CueError::Width);
        }
        if input.iter().any(|x| !x.is_finite()) {
            return Err(CueError::NonFinite);
        }
        Ok(self
            .votes
            .iter()
            .map(|vote| {
                let w = i64::from(vote.weight);
                if vote.rule.accepts(input) {
                    w
                } else {
                    -w
                }
            })
            .sum())
    }
    /// A cue is proposed only above a host-supplied threshold calibrated on
    /// held-out developmental observations. A low score is not a converse
    /// claim; no model, user policy, or reasoning evidence is modified.
    pub fn propose(&self, input: &[f32], threshold: i64) -> Result<Option<i64>, CueError> {
        let s = self.score(input)?;
        Ok((s > threshold).then_some(s))
    }
    pub fn train(
        examples: &[AcousticExample],
        rounds: usize,
        relations: bool,
    ) -> Result<Self, CueError> {
        if rounds == 0 || rounds > MAX_ROUNDS || examples.len() > 200_000 {
            return Err(CueError::Budget);
        }
        let width = examples.first().ok_or(CueError::Length)?.samples.len();
        if width == 0 || width > MAX_FEATURES {
            return Err(CueError::Width);
        }
        if examples.iter().any(|x| x.samples.len() != width) {
            return Err(CueError::Width);
        }
        if examples
            .iter()
            .flat_map(|x| &x.samples)
            .any(|x| !x.is_finite())
        {
            return Err(CueError::NonFinite);
        }
        let n = examples.len();
        let pos = examples.iter().filter(|x| x.label).count();
        if pos == 0 || pos == n {
            return Err(CueError::Classes);
        }
        let mut weights: Vec<_> = examples
            .iter()
            .map(|r| {
                if r.label {
                    0.5 / pos as f64
                } else {
                    0.5 / (n - pos) as f64
                }
            })
            .collect();
        let mut rules = Vec::new();
        // Quantiles fit solely on training observations. No TEST labels or
        // thresholds are available here. Repeated quantiles are deduplicated.
        for f in 0..width {
            let mut values: Vec<_> = examples.iter().map(|e| e.samples[f]).collect();
            values.sort_by(f32::total_cmp);
            let mut previous = None;
            for k in 1..=QUANTILES {
                let v = values[(n - 1) * k / (QUANTILES + 1)];
                if Some(v) == previous || v == values[n - 1] {
                    continue;
                }
                previous = Some(v);
                rules.push(CueRule::Single(Threshold {
                    feature: f as u8,
                    cutoff: v,
                }));
            }
        }
        if rules.is_empty() {
            return Err(CueError::Unlearnable);
        }
        // Relations are composed only from train-selected informative
        // predicates. Choose the top distinct feature predicates to bound
        // the search and avoid duplication of one variable's quantiles.
        if relations {
            let mut ordered: Vec<_> = rules
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let e = examples
                        .iter()
                        .zip(&weights)
                        .filter(|(x, _)| r.accepts(&x.samples) != x.label)
                        .map(|(_, w)| *w)
                        .sum::<f64>();
                    (e.min(1.0 - e), i)
                })
                .collect();
            ordered.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let mut top = Vec::<Threshold>::new();
            for (_, i) in ordered {
                if let CueRule::Single(t) = rules[i] {
                    if !top.iter().any(|o| o.feature == t.feature) {
                        top.push(t);
                    }
                }
                if top.len() == 8 {
                    break;
                }
            }
            for (i, &a) in top.iter().enumerate() {
                for &b in &top[i + 1..] {
                    rules.push(CueRule::And(a, b));
                    rules.push(CueRule::Xor(a, b));
                }
            }
        }
        // Cached bit predictions keep the search deterministic and small.
        let mut pred = Vec::with_capacity(rules.len());
        for r in &rules {
            pred.push(
                examples
                    .iter()
                    .map(|x| r.accepts(&x.samples))
                    .collect::<Vec<_>>(),
            );
        }
        let mut votes = Vec::new();
        for _ in 0..rounds {
            let mut best = (0.5, 0usize, 1i32);
            for (i, p) in pred.iter().enumerate() {
                let e = p
                    .iter()
                    .zip(examples)
                    .zip(&weights)
                    .filter(|((v, r), _)| **v != r.label)
                    .map(|(_, w)| *w)
                    .sum::<f64>();
                let (e, sign) = if e <= 0.5 { (e, 1) } else { (1.0 - e, -1) };
                if e < best.0 {
                    best = (e, i, sign);
                }
            }
            if best.0 >= 0.5 - 1e-12 {
                break;
            }
            let alpha = 0.5
                * ((1.0 - best.0.clamp(1e-9, 1.0 - 1e-9)) / best.0.clamp(1e-9, 1.0 - 1e-9)).ln();
            let q = (alpha * VOTE_SCALE).round() as i32 * best.2;
            if q == 0 {
                break;
            }
            votes.push(Vote {
                rule: rules[best.1],
                weight: q,
            });
            // Actual deployed quantized vote used in training update.
            let a = f64::from(q) / VOTE_SCALE;
            let mut z = 0.0;
            for ((w, &p), e) in weights.iter_mut().zip(&pred[best.1]).zip(examples) {
                let alignment = if p == e.label { 1.0 } else { -1.0 };
                *w *= (-a * alignment).exp();
                z += *w;
            }
            if !z.is_finite() || z <= 0.0 {
                return Err(CueError::Unlearnable);
            }
            for w in &mut weights {
                *w /= z;
            }
            if best.0 <= 1e-9 {
                break;
            }
        }
        if votes.is_empty() {
            return Err(CueError::Unlearnable);
        }
        Ok(Self { width, votes })
    }
}
/// The checkpoint discriminant is a contract, not interchangeable evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CueKind {
    TranscriptBoundaryProxy = 1,
    TranscriptQuestionProxy = 2,
    AnnotatedElicitation = 3,
    AnnotatedActEnd = 4,
    ObservedSpeakerTransfer = 5,
}
impl CueKind {
    fn parse(v: u8) -> Result<Self, CueError> {
        match v {
            1 => Ok(Self::TranscriptBoundaryProxy),
            2 => Ok(Self::TranscriptQuestionProxy),
            3 => Ok(Self::AnnotatedElicitation),
            4 => Ok(Self::AnnotatedActEnd),
            5 => Ok(Self::ObservedSpeakerTransfer),
            _ => Err(CueError::Width),
        }
    }
}
/// Feature layout version 1 corresponds to relative pitch/energy/voicing
/// observations, not the waveform or speaker embedding. Incorrect profiles
/// refuse. A different extractor requires its own calibrated schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FeatureProfile {
    Energy = 1,
    Prosody = 2,
    ProsodyGeometry = 3,
}
impl FeatureProfile {
    pub fn width(self) -> usize {
        match self {
            Self::Energy => 6,
            Self::Prosody => 28,
            Self::ProsodyGeometry => 34,
        }
    }
    fn parse(v: u8) -> Result<Self, CueError> {
        match v {
            1 => Ok(Self::Energy),
            2 => Ok(Self::Prosody),
            3 => Ok(Self::ProsodyGeometry),
            _ => Err(CueError::Width),
        }
    }
}
#[derive(Clone, Debug)]
pub struct AcousticCheckpoint {
    kind: CueKind,
    profile: FeatureProfile,
    threshold: i64,
    head: AcousticHead,
}
impl AcousticCheckpoint {
    pub fn new(
        kind: CueKind,
        profile: FeatureProfile,
        threshold: i64,
        head: AcousticHead,
    ) -> Result<Self, CueError> {
        if profile.width() != head.feature_width() {
            return Err(CueError::Width);
        }
        let bound: i64 = head.votes().iter().map(|v| i64::from(v.weight).abs()).sum();
        if threshold < -bound || threshold > bound {
            return Err(CueError::Budget);
        }
        Ok(Self {
            kind,
            profile,
            threshold,
            head,
        })
    }
    pub fn head(&self) -> &AcousticHead {
        &self.head
    }
    pub fn propose(
        &self,
        kind: CueKind,
        profile: FeatureProfile,
        features: &[f32],
    ) -> Result<Option<i64>, CueError> {
        if (kind, profile) != (self.kind, self.profile) {
            return Err(CueError::Width);
        }
        self.head.propose(features, self.threshold)
    }
    /// The host must authenticate the entire byte string with its approved
    /// checkpoint digest. This format alone does not grant authorization.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = b"SMLACU01".to_vec();
        out.push(self.kind as u8);
        out.push(self.profile as u8);
        out.extend_from_slice(&self.threshold.to_le_bytes());
        out.push(self.head.votes.len() as u8);
        fn push(out: &mut Vec<u8>, t: Threshold) {
            out.push(t.feature);
            out.extend_from_slice(&t.cutoff.to_bits().to_le_bytes());
        }
        for v in &self.head.votes {
            match v.rule {
                CueRule::Single(a) => {
                    out.push(1);
                    push(&mut out, a);
                }
                CueRule::And(a, b) => {
                    out.push(2);
                    push(&mut out, a);
                    push(&mut out, b);
                }
                CueRule::Xor(a, b) => {
                    out.push(3);
                    push(&mut out, a);
                    push(&mut out, b);
                }
            }
            out.extend_from_slice(&v.weight.to_le_bytes());
        }
        out
    }
    pub fn decode(mut bytes: &[u8]) -> Result<Self, CueError> {
        fn take<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8], CueError> {
            if s.len() < n {
                return Err(CueError::Length);
            }
            let (a, b) = s.split_at(n);
            *s = b;
            Ok(a)
        }
        fn threshold(s: &mut &[u8], width: usize) -> Result<Threshold, CueError> {
            let f = take(s, 1)?[0];
            let v = f32::from_bits(u32::from_le_bytes(
                take(s, 4)?.try_into().map_err(|_| CueError::Length)?,
            ));
            if f as usize >= width {
                return Err(CueError::Width);
            }
            if !v.is_finite() {
                return Err(CueError::NonFinite);
            }
            Ok(Threshold {
                feature: f,
                cutoff: v,
            })
        }
        if take(&mut bytes, 8)? != b"SMLACU01" {
            return Err(CueError::Length);
        }
        let kind = CueKind::parse(take(&mut bytes, 1)?[0])?;
        let profile = FeatureProfile::parse(take(&mut bytes, 1)?[0])?;
        let t = i64::from_le_bytes(
            take(&mut bytes, 8)?
                .try_into()
                .map_err(|_| CueError::Length)?,
        );
        let n = take(&mut bytes, 1)?[0] as usize;
        if n == 0 || n > MAX_ROUNDS {
            return Err(CueError::Budget);
        }
        let mut votes = Vec::with_capacity(n);
        for _ in 0..n {
            let tag = take(&mut bytes, 1)?[0];
            let a = threshold(&mut bytes, profile.width())?;
            let rule = match tag {
                1 => CueRule::Single(a),
                2 | 3 => {
                    let b = threshold(&mut bytes, profile.width())?;
                    if a.feature == b.feature {
                        return Err(CueError::Width);
                    }
                    if tag == 2 {
                        CueRule::And(a, b)
                    } else {
                        CueRule::Xor(a, b)
                    }
                }
                _ => return Err(CueError::Width),
            };
            let weight = i32::from_le_bytes(
                take(&mut bytes, 4)?
                    .try_into()
                    .map_err(|_| CueError::Length)?,
            );
            if weight == 0 || weight.unsigned_abs() > 100_000 {
                return Err(CueError::Budget);
            }
            votes.push(Vote { rule, weight });
        }
        if !bytes.is_empty() {
            return Err(CueError::Length);
        }
        Self::new(
            kind,
            profile,
            t,
            AcousticHead {
                width: profile.width(),
                votes,
            },
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separates_and_refuses_invalid_shape() {
        let data = [
            AcousticExample {
                samples: vec![0.],
                label: false,
            },
            AcousticExample {
                samples: vec![1.],
                label: true,
            },
        ];
        let h = AcousticHead::train(&data, 8, false).unwrap();
        assert!(h.score(&[1.]).unwrap() > h.score(&[0.]).unwrap());
        assert_eq!(h.score(&[]), Err(CueError::Width));
        assert_eq!(h.score(&[f32::NAN]), Err(CueError::NonFinite));
        assert_eq!(
            AcousticHead::train(&data, 0, false).unwrap_err(),
            CueError::Budget
        );
    }
    #[test]
    fn learns_exclusive_boolean_relation() {
        let data = (0..4)
            .map(|i| AcousticExample {
                samples: vec![(i & 1) as f32, ((i >> 1) & 1) as f32],
                label: i == 1 || i == 2,
            })
            .collect::<Vec<_>>();
        let h = AcousticHead::train(&data, 8, true).unwrap();
        for row in &data {
            assert_eq!(h.score(&row.samples).unwrap() > 0, row.label);
        }
    }
    #[test]
    fn typed_checkpoint_roundtrip_and_refusal() {
        let data = [
            AcousticExample {
                samples: vec![0.; 6],
                label: false,
            },
            AcousticExample {
                samples: vec![1.; 6],
                label: true,
            },
        ];
        let head = AcousticHead::train(&data, 8, false).unwrap();
        let checkpoint =
            AcousticCheckpoint::new(CueKind::AnnotatedActEnd, FeatureProfile::Energy, 0, head)
                .unwrap();
        let raw = checkpoint.encode();
        let restored = AcousticCheckpoint::decode(&raw).unwrap();
        assert_eq!(
            restored.propose(CueKind::AnnotatedActEnd, FeatureProfile::Energy, &[1.; 6]),
            checkpoint.propose(CueKind::AnnotatedActEnd, FeatureProfile::Energy, &[1.; 6])
        );
        assert!(restored
            .propose(
                CueKind::TranscriptQuestionProxy,
                FeatureProfile::Energy,
                &[1.; 6]
            )
            .is_err());
        let mut extra = raw.clone();
        extra.push(0);
        assert!(AcousticCheckpoint::decode(&extra).is_err());
        assert!(AcousticCheckpoint::decode(&raw[..raw.len() - 1]).is_err());
    }
}
