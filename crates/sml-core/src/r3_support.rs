//! Position-independent, paired evidence support residual for the frozen R3
//! prior. This is a *veto* organ; a lexical score cannot establish a fact,
//! replace a typed decision, or turn an abstention into an answer.
use crate::r3_context_residual::MsbPrior;
use std::collections::{BTreeMap, BTreeSet};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAGIC: &[u8] = b"SML_R3_EVIDENCE_SUPPORT_V1\0";
const SCALE: i64 = 256;
/// Allocation guards only; the useful context length and feature count are
/// configured by the fit, not inferred from a fixed lag or silently clipped.
pub const MAX_CASE_BYTES: usize = 8 << 20;
pub const MAX_FEATURES: usize = 1 << 20;
pub const MAX_MODEL_BYTES: usize = 64 << 20;
pub const LANES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Fr,
    En,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Answer,
    Follows,
    Open,
    Contradicts,
}
pub fn support_lane(language: Language, decision: Decision) -> usize {
    language as usize * 4 + decision as usize
}
fn lane(language: Language, decision: Decision) -> usize {
    support_lane(language, decision)
}

/// Only evidence actually supplied to the authoritative reader belongs here.
/// An NLI case binds the authoritative class, not a lexical class candidate.
#[derive(Clone, Copy)]
pub struct Case<'a> {
    pub language: Language,
    pub decision: Decision,
    pub query: &'a str,
    pub answer: &'a str,
    pub evidence: &'a [&'a str],
}
#[derive(Clone, Copy)]
pub struct Pair<'a> {
    pub support: Case<'a>,
    pub nonsupport: Case<'a>,
}
impl Pair<'_> {
    fn check(&self) -> Result<()> {
        let a = self.support;
        let b = self.nonsupport;
        if a.language != b.language
            || a.decision != b.decision
            || a.query != b.query
            || a.answer != b.answer
            || a.evidence == b.evidence
        {
            return Err("unmatched support contrast".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub case_bytes: usize,
    pub features: usize,
    pub pairs: u64,
}
impl Limits {
    pub fn check(self) -> Result<Self> {
        if !(1..=MAX_CASE_BYTES).contains(&self.case_bytes)
            || !(1..=MAX_FEATURES).contains(&self.features)
            || self.pairs == 0
        {
            return Err("support resource limits".into());
        }
        Ok(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub image: String,
    pub lessons: String,
    pub prior: String,
    pub train: String,
}
fn pin(p: &str) -> bool {
    p.len() == 64
        && p.bytes().any(|b| b != b'0')
        && p.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl Binding {
    pub fn check(&self) -> Result<()> {
        if [&self.image, &self.lessons, &self.prior, &self.train]
            .into_iter()
            .all(|p| pin(p))
        {
            Ok(())
        } else {
            Err("support binding pins".into())
        }
    }
}

type Features = BTreeMap<String, i64>;
fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        } else if !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}
#[derive(Clone, Copy)]
struct Bounds {
    first: usize,
    last: usize,
}
fn index(evidence: &[&str]) -> BTreeMap<String, Bounds> {
    let mut index: BTreeMap<String, Bounds> = BTreeMap::new();
    let mut position = 0;
    for text in evidence {
        for token in tokens(text) {
            index
                .entry(token)
                .and_modify(|b| b.last = position)
                .or_insert(Bounds {
                    first: position,
                    last: position,
                });
            position += 1;
        }
    }
    index
}
#[derive(Clone, Copy)]
enum Order {
    Before,
    After,
    Ambiguous,
    Missing,
}
fn order(index: &BTreeMap<String, Bounds>, a: &str, b: &str) -> Order {
    match (index.get(a), index.get(b)) {
        (Some(a), Some(b)) if a.last < b.first => Order::Before,
        (Some(a), Some(b)) if b.last < a.first => Order::After,
        (Some(_), Some(_)) => Order::Ambiguous,
        _ => Order::Missing,
    }
}
const ORDER_NAMES: [&str; 4] = ["before", "after", "ambiguous", "missing"];
fn ratio(n: usize, total: usize) -> i64 {
    if total == 0 {
        0
    } else {
        (n as u64 * SCALE as u64 / total as u64) as i64
    }
}
fn add(features: &mut Features, key: String, value: i64) {
    if value != 0 {
        features.insert(key, value);
    }
}
fn view(features: &mut Features, tag: &str, text: &str, index: &BTreeMap<String, Bounds>) {
    let words = tokens(text);
    let unique: BTreeSet<_> = words.iter().collect();
    let mut found = 0;
    for token in &unique {
        let present = index.contains_key(*token);
        found += usize::from(present);
        add(
            features,
            format!("{tag}:word:{token}:{}", u8::from(present)),
            SCALE,
        );
    }
    add(
        features,
        format!("{tag}:coverage"),
        ratio(found, unique.len()),
    );
    let mut counts = [0usize; 4];
    // Relative order of all occurrences, not a hand-chosen byte distance.
    // Repeated or conflicting orders are explicit ambiguity, never collapsed
    // to whichever occurrence happens to be nearest the final byte.
    let pairs: BTreeSet<_> = words.windows(2).map(|p| (&p[0], &p[1])).collect();
    for (a, b) in &pairs {
        let state = order(index, a, b) as usize;
        counts[state] += 1;
        add(
            features,
            format!("{tag}:pair:{a}:{b}:{}", ORDER_NAMES[state]),
            SCALE,
        );
    }
    for (name, count) in ORDER_NAMES.into_iter().zip(counts) {
        add(
            features,
            format!("{tag}:order:{name}"),
            ratio(count, pairs.len()),
        );
    }
}

/// Actual frozen-parent bit likelihood over every eligible byte, separately
/// per cited statement. No cross-statement lexical context is manufactured.
fn loss(prior: &mut dyn MsbPrior, texts: &[&str]) -> Result<Option<i64>> {
    let mut sum = 0.0;
    let mut bytes = 0u64;
    for text in texts {
        for w in text.as_bytes().windows(3) {
            let mut head = 1usize;
            for shift in (0..8).rev() {
                let one = (w[2] >> shift) & 1;
                let p = prior.p1(w[0], w[1], head)?;
                if !(0.0 < p && p < 1.0) {
                    return Err("invalid support prior probability".into());
                }
                sum -= if one == 1 { p.log2() } else { (1.0 - p).log2() };
                head = head * 2 + usize::from(one);
            }
            bytes = bytes.checked_add(1).ok_or("support byte accounting")?;
        }
    }
    if bytes == 0 {
        return Ok(None);
    }
    let mean = sum / bytes as f64;
    if !mean.is_finite() || mean < 0.0 {
        return Err("invalid support prior loss".into());
    }
    // Monotone bounded transform: no assumption about the useful range
    // of R3 surprise, no hard cutoff selected from evaluation data.
    Ok(Some((SCALE as f64 * mean / (1.0 + mean)).round() as i64))
}

fn extract(case: Case<'_>, limits: Limits, prior: Option<&mut dyn MsbPrior>) -> Result<Features> {
    if case.query.trim().is_empty()
        || case.evidence.is_empty()
        || case.evidence.iter().any(|s| s.trim().is_empty())
        || (case.decision == Decision::Answer && case.answer.trim().is_empty())
        || (case.decision != Decision::Answer && !case.answer.is_empty())
    {
        return Err("incomplete support case".into());
    }
    let total = case.evidence.iter().try_fold(
        case.query
            .len()
            .checked_add(case.answer.len())
            .ok_or("support size")?,
        |n, s| n.checked_add(s.len()).ok_or("support size"),
    )?;
    if total > limits.case_bytes {
        return Err("support case budget".into());
    }
    let index = index(case.evidence);
    if index.is_empty() {
        return Err("support requires actual lexical evidence".into());
    }
    let mut features = Features::new();
    view(&mut features, "q", case.query, &index);
    if case.decision == Decision::Answer {
        view(&mut features, "a", case.answer, &index);
    }
    if let Some(prior) = prior {
        let evidence = loss(prior, case.evidence)?;
        if let (Some(q), Some(e)) = (loss(prior, &[case.query])?, evidence) {
            add(&mut features, "r3:q_to_e".into(), q - e);
        }
        if case.decision == Decision::Answer {
            if let (Some(a), Some(e)) = (loss(prior, &[case.answer])?, evidence) {
                add(&mut features, "r3:a_to_e".into(), a - e);
            }
        }
        // The raw lexical-cost control is a separate learnable feature.
        if let Some(e) = evidence {
            add(&mut features, "r3:evidence".into(), e);
        }
    }
    if features.len() > limits.features {
        return Err("support evidence feature budget".into());
    }
    Ok(features)
}

type Weights = BTreeMap<(u8, String), i64>;
fn score(weights: &Weights, lane: usize, features: &Features) -> Result<Option<i64>> {
    let mut used = false;
    let mut sum = 0i64;
    for (key, &value) in features {
        if let Some(&weight) = weights.get(&(lane as u8, key.clone())) {
            if weight != 0 {
                used = true;
            }
            sum = sum
                .checked_add(weight.checked_mul(value).ok_or("support score overflow")?)
                .ok_or("support score overflow")?;
        }
    }
    Ok(used.then_some(sum))
}
fn features_pair(
    pair: Pair<'_>,
    limits: Limits,
    mut prior: Option<&mut dyn MsbPrior>,
) -> Result<(Features, Features, usize)> {
    pair.check()?;
    let (a, b) = if let Some(prior) = prior.as_mut() {
        (
            extract(pair.support, limits, Some(&mut **prior))?,
            extract(pair.nonsupport, limits, Some(&mut **prior))?,
        )
    } else {
        (
            extract(pair.support, limits, None)?,
            extract(pair.nonsupport, limits, None)?,
        )
    };
    Ok((a, b, lane(pair.support.language, pair.support.decision)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub binding: Binding,
    pub limits: Limits,
    pub parent_features: bool,
    pub pairs: u64,
    pub updates: u64,
    weights: Weights,
    thresholds: [Option<i64>; LANES],
}
pub struct Fit {
    model: Model,
}
impl Fit {
    pub fn new(binding: Binding, limits: Limits, parent_features: bool) -> Result<Self> {
        binding.check()?;
        Ok(Self {
            model: Model {
                binding,
                limits: limits.check()?,
                parent_features,
                pairs: 0,
                updates: 0,
                weights: Weights::new(),
                thresholds: [None; LANES],
            },
        })
    }

    /// Online paired perceptron. The update is exact and transactional. Fit
    /// order, passes and budgets are frozen by the caller before seeing DEV.
    pub fn observe(&mut self, pair: Pair<'_>, prior: Option<&mut dyn MsbPrior>) -> Result<()> {
        if self.model.pairs == self.model.limits.pairs
            || prior.is_some() != self.model.parent_features
        {
            return Err("support fit accounting/prior".into());
        }
        let (a, b, lane) = features_pair(pair, self.model.limits, prior)?;
        let score_a = score(&self.model.weights, lane, &a)?.unwrap_or(0);
        let score_b = score(&self.model.weights, lane, &b)?.unwrap_or(0);
        if score_a <= score_b {
            let keys: BTreeSet<_> = a.keys().chain(b.keys()).collect();
            let mut pending = Vec::new();
            for key in keys {
                let delta = a.get(key).copied().unwrap_or(0) - b.get(key).copied().unwrap_or(0);
                if delta == 0 {
                    continue;
                }
                let index = (lane as u8, key.clone());
                let current = self.model.weights.get(&index).copied().unwrap_or(0);
                let next = current
                    .checked_add(delta)
                    .ok_or("support weight overflow")?;
                pending.push((index, next));
            }
            let mut count = self.model.weights.len();
            for (key, value) in &pending {
                match (self.model.weights.contains_key(key), *value == 0) {
                    (true, true) => count -= 1,
                    (false, false) => count += 1,
                    _ => {}
                }
            }
            if count > self.model.limits.features {
                return Err("support learned feature budget".into());
            }
            for (key, value) in pending {
                if value == 0 {
                    self.model.weights.remove(&key);
                } else {
                    self.model.weights.insert(key, value);
                }
            }
            self.model.updates += 1;
        }
        self.model.pairs += 1;
        Ok(())
    }

    pub fn freeze(self) -> Calibration {
        Calibration {
            model: self.model,
            calibration_counts: [0; LANES],
            maximum_negative: [None; LANES],
            invalid_lanes: [false; LANES],
        }
    }
}

pub struct Calibration {
    model: Model,
    calibration_counts: [u64; LANES],
    maximum_negative: [Option<i64>; LANES],
    invalid_lanes: [bool; LANES],
}
impl Calibration {
    /// Re-read *TRAIN* pairs after the final update. A separable lane's
    /// threshold lies midway between the observed positive/negative
    /// envelopes. Otherwise the minimum positive score is a conservative
    /// veto bound. No DEV tuning and no arbitrary confidence threshold.
    pub fn observe(&mut self, pair: Pair<'_>, mut prior: Option<&mut dyn MsbPrior>) -> Result<()> {
        pair.check()?;
        let lane = lane(pair.support.language, pair.support.decision);
        let (a, b) = if let Some(prior) = prior.as_mut() {
            (
                self.model.score_case(pair.support, Some(&mut **prior))?,
                self.model.score_case(pair.nonsupport, Some(&mut **prior))?,
            )
        } else {
            (
                self.model.score_case(pair.support, None)?,
                self.model.score_case(pair.nonsupport, None)?,
            )
        };
        let n = self.calibration_counts[lane]
            .checked_add(1)
            .ok_or("support calibration rows")?;
        if n > self.model.pairs {
            return Err("support calibration budget".into());
        }
        self.calibration_counts[lane] = n;
        if let (Some(a), Some(b)) = (a, b) {
            self.model.thresholds[lane] = Some(self.model.thresholds[lane].map_or(a, |v| v.min(a)));
            self.maximum_negative[lane] = Some(self.maximum_negative[lane].map_or(b, |v| v.max(b)));
        } else {
            self.invalid_lanes[lane] = true;
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<Model> {
        if self.model.pairs == 0 || !self.calibration_counts.iter().any(|&n| n != 0) {
            return Err("empty support fit/calibration".into());
        }
        for lane in 0..LANES {
            if self.invalid_lanes[lane] || self.calibration_counts[lane] == 0 {
                self.model.thresholds[lane] = None;
            } else if let (Some(pos), Some(neg)) =
                (self.model.thresholds[lane], self.maximum_negative[lane])
            {
                if neg < pos {
                    let distance = i128::from(pos) - i128::from(neg);
                    // Round upward so the strict veto includes the largest
                    // negative even when the margin is one integer unit.
                    self.model.thresholds[lane] =
                        Some((i128::from(neg) + (distance + 1) / 2) as i64);
                }
            }
        }
        Ok(self.model)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecisionSignal {
    Keep,
    Veto,
    Unscored,
}
impl Model {
    pub fn learned_features(&self) -> usize {
        self.weights.len()
    }
    pub fn trained_lane(&self, language: Language, decision: Decision) -> bool {
        self.thresholds[lane(language, decision)].is_some()
    }
    fn score_case(&self, case: Case<'_>, prior: Option<&mut dyn MsbPrior>) -> Result<Option<i64>> {
        if prior.is_some() != self.parent_features {
            return Err("support prior arm mismatch".into());
        }
        let features = extract(case, self.limits, prior)?;
        score(&self.weights, lane(case.language, case.decision), &features)
    }
    pub fn signal(
        &self,
        case: Case<'_>,
        prior: Option<&mut dyn MsbPrior>,
    ) -> Result<DecisionSignal> {
        let Some(threshold) = self.thresholds[lane(case.language, case.decision)] else {
            return Ok(DecisionSignal::Unscored);
        };
        Ok(match self.score_case(case, prior)? {
            Some(score) if score < threshold => DecisionSignal::Veto,
            Some(_) => DecisionSignal::Keep,
            None => DecisionSignal::Unscored,
        })
    }

    /// Canonical bounded checkpoint; exact feature keys, no hash collisions.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.binding.check()?;
        self.limits.check()?;
        let mut b = MAGIC.to_vec();
        for p in [
            &self.binding.image,
            &self.binding.lessons,
            &self.binding.prior,
            &self.binding.train,
        ] {
            b.extend_from_slice(p.as_bytes());
        }
        b.push(u8::from(self.parent_features));
        for n in [
            self.limits.case_bytes as u64,
            self.limits.features as u64,
            self.limits.pairs,
            self.pairs,
            self.updates,
            self.weights.len() as u64,
        ] {
            b.extend_from_slice(&n.to_le_bytes());
        }
        for value in self.thresholds {
            b.push(u8::from(value.is_some()));
            b.extend_from_slice(&value.unwrap_or(0).to_le_bytes());
        }
        for ((lane, key), weight) in &self.weights {
            b.push(*lane);
            let len = u32::try_from(key.len())?;
            if b.len()
                .checked_add(13 + key.len())
                .is_none_or(|n| n > MAX_MODEL_BYTES)
            {
                return Err("support checkpoint budget".into());
            }
            b.extend_from_slice(&len.to_le_bytes());
            b.extend_from_slice(key.as_bytes());
            b.extend_from_slice(&weight.to_le_bytes());
        }
        Ok(b)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_MODEL_BYTES {
            return Err("support checkpoint budget".into());
        }
        let mut r = bytes
            .strip_prefix(MAGIC)
            .ok_or("support checkpoint magic")?;
        fn take<'a>(r: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
            let (a, b) = r
                .split_at_checked(n)
                .ok_or("truncated support checkpoint")?;
            *r = b;
            Ok(a)
        }
        fn u64r(r: &mut &[u8]) -> Result<u64> {
            Ok(u64::from_le_bytes(take(r, 8)?.try_into()?))
        }
        fn i64r(r: &mut &[u8]) -> Result<i64> {
            Ok(i64::from_le_bytes(take(r, 8)?.try_into()?))
        }
        fn pinr(r: &mut &[u8]) -> Result<String> {
            Ok(std::str::from_utf8(take(r, 64)?)?.to_owned())
        }
        let binding = Binding {
            image: pinr(&mut r)?,
            lessons: pinr(&mut r)?,
            prior: pinr(&mut r)?,
            train: pinr(&mut r)?,
        };
        binding.check()?;
        let parent_features = match take(&mut r, 1)?[0] {
            0 => false,
            1 => true,
            _ => return Err("support parent arm".into()),
        };
        let limits = Limits {
            case_bytes: usize::try_from(u64r(&mut r)?)?,
            features: usize::try_from(u64r(&mut r)?)?,
            pairs: u64r(&mut r)?,
        }
        .check()?;
        let pairs = u64r(&mut r)?;
        let updates = u64r(&mut r)?;
        let count = usize::try_from(u64r(&mut r)?)?;
        if pairs == 0 || pairs > limits.pairs || updates > pairs || count > limits.features {
            return Err("support checkpoint accounting".into());
        }
        let mut thresholds = [None; LANES];
        for value in &mut thresholds {
            let present = take(&mut r, 1)?[0];
            let n = i64r(&mut r)?;
            *value = match present {
                0 if n == 0 => None,
                1 => Some(n),
                _ => return Err("support threshold encoding".into()),
            };
        }
        let mut keys = Weights::new();
        for _ in 0..count {
            let lane = take(&mut r, 1)?[0];
            let len = u32::from_le_bytes(take(&mut r, 4)?.try_into()?) as usize;
            let key = std::str::from_utf8(take(&mut r, len)?)?.to_owned();
            let weight = i64r(&mut r)?;
            let index = (lane, key);
            if lane as usize >= LANES
                || len == 0
                || weight == 0
                || keys.last_key_value().is_some_and(|(k, _)| k >= &index)
            {
                return Err("support feature encoding/order".into());
            }
            keys.insert(index, weight);
        }
        if !r.is_empty() {
            return Err("trailing support checkpoint".into());
        }
        Ok(Self {
            binding,
            limits,
            parent_features,
            pairs,
            updates,
            weights: keys,
            thresholds,
        })
    }
}

/// Each lane is qualified separately; an aggregate improvement cannot hide
/// a correct response lost in French QA or one of the NLI classes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    pub pairs: u64,
    pub correct_veto: u64,
    pub wrong_veto: u64,
    pub correct_unscored: u64,
    pub wrong_unscored: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Examination {
    pub lanes: [Panel; LANES],
}
impl Examination {
    pub fn observe(
        &mut self,
        model: &Model,
        pair: Pair<'_>,
        mut prior: Option<&mut dyn MsbPrior>,
    ) -> Result<(DecisionSignal, DecisionSignal)> {
        pair.check()?;
        let (a, b) = if let Some(prior) = prior.as_mut() {
            (
                model.signal(pair.support, Some(&mut **prior))?,
                model.signal(pair.nonsupport, Some(&mut **prior))?,
            )
        } else {
            (
                model.signal(pair.support, None)?,
                model.signal(pair.nonsupport, None)?,
            )
        };
        let p = &mut self.lanes[lane(pair.support.language, pair.support.decision)];
        p.pairs = p
            .pairs
            .checked_add(1)
            .ok_or("support examination accounting")?;
        p.correct_veto += u64::from(a == DecisionSignal::Veto);
        p.wrong_veto += u64::from(b == DecisionSignal::Veto);
        p.correct_unscored += u64::from(a == DecisionSignal::Unscored);
        p.wrong_unscored += u64::from(b == DecisionSignal::Unscored);
        Ok((a, b))
    }
}
/// Same independent pairs must be provided to both models. R3 can only
/// qualify its *increment* over a separately fitted structural R3-off arm.
/// No admission from a uniform or lexical-only parent/control comparison.
pub fn qualified_lanes(on: &Examination, off: &Examination) -> Result<u8> {
    let mut mask = 0;
    for (lane, (a, b)) in on.lanes.iter().zip(&off.lanes).enumerate() {
        if a.pairs != b.pairs
            || [a, b].into_iter().any(|p| {
                p.correct_veto > p.pairs
                    || p.wrong_veto > p.pairs
                    || p.correct_unscored > p.pairs
                    || p.wrong_unscored > p.pairs
                    || p.correct_veto
                        .checked_add(p.correct_unscored)
                        .is_none_or(|n| n > p.pairs)
                    || p.wrong_veto
                        .checked_add(p.wrong_unscored)
                        .is_none_or(|n| n > p.pairs)
            })
        {
            return Err("unmatched support examinations".into());
        }
        if a.pairs != 0
            && a.correct_veto == 0
            && a.wrong_veto > b.wrong_veto
            && a.correct_unscored == 0
        {
            mask |= 1 << lane;
        }
    }
    Ok(mask)
}
/// At least two disjoint examiner families must individually contribute a
/// wrong-answer veto that the structural control did not make. Total row
/// count cannot substitute for independent confirmations.
pub fn admitted_lanes(
    on: &Examination,
    off: &Examination,
    incremental_families: &[u64; LANES],
) -> Result<u8> {
    let candidate = qualified_lanes(on, off)?;
    let mut admitted = 0u8;
    for (lane, &families) in incremental_families.iter().enumerate() {
        if families > on.lanes[lane].wrong_veto {
            return Err("support incremental family accounting".into());
        }
        if families >= 2 && candidate & (1 << lane) != 0 {
            admitted |= 1 << lane;
        }
    }
    Ok(admitted)
}

/// A session may only veto a lane admitted on the independent comparison.
/// A missing lane or any unscored result retains the baseline answer.
pub fn admits(mask: u8, language: Language, decision: Decision, signal: DecisionSignal) -> bool {
    mask & (1 << lane(language, decision)) != 0 && signal == DecisionSignal::Veto
}

/// A DEV receipt is a pinned observation, not a signature or data-rights
/// certification. The operator must independently authorize these exact bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub model: String,
    pub control: String,
    pub dev: String,
    pub groups: usize,
    pub binding: Binding,
    pub mask: u8,
    pub incremental_families: [u64; LANES],
    pub on: Examination,
    pub off: Examination,
}
impl Receipt {
    pub fn check(&self) -> Result<()> {
        self.binding.check()?;
        let rows = self.on.lanes.iter().try_fold(0u64, |n, p| {
            n.checked_add(p.pairs).ok_or("support receipt row overflow")
        })?;
        if rows == 0 || self.groups as u64 > rows {
            return Err("empty or inconsistent support DEV groups".into());
        }
        if ![&self.model, &self.control, &self.dev]
            .into_iter()
            .all(|p| pin(p))
            || self.model == self.control
            || self.dev == self.binding.train
            || self.groups == 0
            || self
                .incremental_families
                .iter()
                .any(|&n| n > self.groups as u64)
            || self.mask != admitted_lanes(&self.on, &self.off, &self.incremental_families)?
        {
            return Err("invalid support DEV receipt".into());
        }
        Ok(())
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.check()?;
        let mut out = format!(
            "SML_R3_SUPPORT_DEV_V1\n{}\t{}\t{}\t{}\t{}\n{}\t{}\t{}\t{}\n",
            self.model,
            self.control,
            self.dev,
            self.mask,
            self.groups,
            self.binding.image,
            self.binding.lessons,
            self.binding.prior,
            self.binding.train
        );
        out.push_str(
            &self
                .incremental_families
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join("\t"),
        );
        out.push('\n');
        for p in self.on.lanes.iter().chain(&self.off.lanes) {
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\n",
                p.pairs, p.correct_veto, p.wrong_veto, p.correct_unscored, p.wrong_unscored
            ));
        }
        Ok(out.into_bytes())
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > 4096 {
            return Err("support receipt bounds".into());
        }
        let text = std::str::from_utf8(bytes)?;
        let mut rows = text.lines();
        if rows.next() != Some("SML_R3_SUPPORT_DEV_V1") {
            return Err("support receipt schema".into());
        }
        let header: Vec<_> = rows
            .next()
            .ok_or("support receipt header")?
            .split('\t')
            .collect();
        let [model, control, dev, mask, groups] = header.as_slice() else {
            return Err("support receipt header".into());
        };
        let binding: Vec<_> = rows
            .next()
            .ok_or("support receipt binding")?
            .split('\t')
            .collect();
        let [image, lessons, prior, train] = binding.as_slice() else {
            return Err("support receipt binding".into());
        };
        let families: Vec<u64> = rows
            .next()
            .ok_or("support receipt families")?
            .split('\t')
            .map(str::parse)
            .collect::<std::result::Result<_, _>>()?;
        let incremental_families: [u64; LANES] =
            families.try_into().map_err(|_| "support family shape")?;
        let mut on = Examination::default();
        let mut off = Examination::default();
        for p in on.lanes.iter_mut().chain(&mut off.lanes) {
            let row: Vec<_> = rows
                .next()
                .ok_or("support receipt row")?
                .split('\t')
                .collect();
            let [pairs, correct, wrong, correct_unknown, wrong_unknown] = row.as_slice() else {
                return Err("support receipt row".into());
            };
            *p = Panel {
                pairs: pairs.parse()?,
                correct_veto: correct.parse()?,
                wrong_veto: wrong.parse()?,
                correct_unscored: correct_unknown.parse()?,
                wrong_unscored: wrong_unknown.parse()?,
            };
        }
        let value = Self {
            model: (*model).to_owned(),
            control: (*control).to_owned(),
            dev: (*dev).to_owned(),
            groups: groups.parse()?,
            mask: mask.parse()?,
            binding: Binding {
                image: (*image).to_owned(),
                lessons: (*lessons).to_owned(),
                prior: (*prior).to_owned(),
                train: (*train).to_owned(),
            },
            incremental_families,
            on,
            off,
        };
        if rows.next().is_some() || value.encode()? != bytes {
            return Err("noncanonical support receipt".into());
        }
        Ok(value)
    }
    pub fn binds(&self, model: &Model, model_pin: &str) -> bool {
        self.check().is_ok()
            && model.parent_features
            && self.model == model_pin
            && self.binding == model.binding
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn binding() -> Binding {
        Binding {
            image: "1".repeat(64),
            lessons: "2".repeat(64),
            prior: "3".repeat(64),
            train: "4".repeat(64),
        }
    }
    fn limits() -> Limits {
        Limits {
            case_bytes: 4096,
            features: 16_384,
            pairs: 1000,
        }
    }
    fn pair<'a>(
        lang: Language,
        kind: Decision,
        query: &'a str,
        answer: &'a str,
        a: &'a [&'a str],
        b: &'a [&'a str],
    ) -> Pair<'a> {
        Pair {
            support: Case {
                language: lang,
                decision: kind,
                query,
                answer,
                evidence: a,
            },
            nonsupport: Case {
                language: lang,
                decision: kind,
                query,
                answer,
                evidence: b,
            },
        }
    }
    #[test]
    fn exact_order_features_survive_long_distance_and_expose_ambiguity() {
        let q = "Alice porte la valise";
        let shifted = format!("{} Alice porte la valise.", "préambule ".repeat(110));
        let p = [shifted.as_str()];
        let n = ["La valise porte Alice."];
        let a = pair(Language::Fr, Decision::Follows, q, "", &p, &n);
        let (yes, no, _) = features_pair(a, limits(), None).unwrap();
        assert_eq!(yes["q:order:before"], SCALE);
        assert!(no["q:order:after"] > 0);
        let ambiguous = ["Alice porte la valise. La valise porte Alice."];
        let ambiguous = extract(
            Case {
                evidence: &ambiguous,
                ..a.support
            },
            limits(),
            None,
        )
        .unwrap();
        assert!(ambiguous["q:order:ambiguous"] > 0);
        assert_eq!(yes["q:coverage"], no["q:coverage"]);
    }
    #[test]
    fn training_roundtrip_and_paired_unseen_names_without_fixed_lags() {
        let a1 = ["Alice trusts Bob."];
        let b1 = ["Bob trusts Alice."];
        let a2 = ["Mina trusts Hugo."];
        let b2 = ["Hugo trusts Mina."];
        let pairs = [
            pair(
                Language::En,
                Decision::Follows,
                "Alice trusts Bob",
                "",
                &a1,
                &b1,
            ),
            pair(
                Language::En,
                Decision::Follows,
                "Mina trusts Hugo",
                "",
                &a2,
                &b2,
            ),
        ];
        let mut fit = Fit::new(binding(), limits(), false).unwrap();
        for p in pairs {
            fit.observe(p, None).unwrap();
        }
        let mut cal = fit.freeze();
        for p in pairs {
            cal.observe(p, None).unwrap();
        }
        let model = cal.finish().unwrap();
        assert_eq!(Model::decode(&model.encode().unwrap()).unwrap(), model);
        let long = format!(
            "{} Zora trusts Ivan.",
            "earlier unrelated sentence. ".repeat(70)
        );
        let good = [long.as_str()];
        let bad = ["Ivan trusts Zora."];
        let q = pair(
            Language::En,
            Decision::Follows,
            "Zora trusts Ivan",
            "",
            &good,
            &bad,
        );
        let mut exam = Examination::default();
        exam.observe(&model, q, None).unwrap();
        let p = exam.lanes[lane(Language::En, Decision::Follows)];
        assert_eq!(p.pairs, 1);
        assert_eq!(p.correct_veto, 0);
        assert_eq!(p.wrong_veto, 1);
        let mut tampered = model.encode().unwrap();
        tampered.push(0);
        assert!(Model::decode(&tampered).is_err());
    }
    struct OraclePrior {
        calls: usize,
    }
    impl MsbPrior for OraclePrior {
        fn p1(&mut self, a: u8, b: u8, head: usize) -> crate::r3_context_residual::Result<f64> {
            self.calls += 1;
            assert!((1..=255).contains(&head));
            Ok(if a == b { 0.8 } else { 0.35 })
        }
    }
    #[test]
    fn actual_prior_calls_cover_the_whole_cited_text_and_are_separate_arm() {
        let q = "Which valve is open?";
        let long = format!("{} valve blue is open.", "xx ".repeat(250));
        let p = [long.as_str()];
        let n = ["Valve red is open."];
        let candidate = pair(Language::En, Decision::Answer, q, "blue", &p, &n);
        let mut prior = OraclePrior { calls: 0 };
        let (a, b, _) = features_pair(candidate, limits(), Some(&mut prior)).unwrap();
        assert!(a.keys().any(|k| k.starts_with("r3:")));
        assert!(b.keys().any(|k| k.starts_with("r3:")));
        let expected = 8 * (p[0].len() - 2 + n[0].len() - 2 + 2 * (q.len() - 2 + "blue".len() - 2));
        assert_eq!(prior.calls, expected);
        let (a_off, b_off, _) = features_pair(candidate, limits(), None).unwrap();
        assert!(!a_off
            .keys()
            .chain(b_off.keys())
            .any(|k| k.starts_with("r3:")));
        let mut fit = Fit::new(binding(), limits(), true).unwrap();
        assert!(fit.observe(candidate, None).is_err());
        assert_eq!(fit.model.pairs, 0);
    }
    #[test]
    fn budgets_refuse_transactionally_and_admission_requires_increment() {
        let p = ["Alice trusts Bob."];
        let n = ["Bob trusts Alice."];
        let a = pair(
            Language::En,
            Decision::Follows,
            "Alice trusts Bob",
            "",
            &p,
            &n,
        );
        let mut fit = Fit::new(
            binding(),
            Limits {
                features: 1,
                ..limits()
            },
            false,
        )
        .unwrap();
        assert!(fit.observe(a, None).is_err());
        assert_eq!(fit.model.pairs, 0);
        assert!(fit.model.weights.is_empty());
        let mut on = Examination::default();
        let mut off = Examination::default();
        let lane = lane(Language::En, Decision::Follows);
        on.lanes[lane] = Panel {
            pairs: 20,
            wrong_veto: 5,
            ..Panel::default()
        };
        off.lanes[lane] = Panel {
            pairs: 20,
            wrong_veto: 5,
            ..Panel::default()
        };
        assert_eq!(qualified_lanes(&on, &off).unwrap(), 0);
        on.lanes[lane].wrong_veto = 6;
        let mask = qualified_lanes(&on, &off).unwrap();
        assert!(admits(
            mask,
            Language::En,
            Decision::Follows,
            DecisionSignal::Veto
        ));
        assert!(!admits(
            mask,
            Language::Fr,
            Decision::Follows,
            DecisionSignal::Veto
        ));
        assert!(!admits(
            mask,
            Language::En,
            Decision::Follows,
            DecisionSignal::Unscored
        ));
        let mut families = [0; LANES];
        families[lane] = 1;
        assert_eq!(admitted_lanes(&on, &off, &families).unwrap(), 0);
        families[lane] = 2;
        assert_eq!(admitted_lanes(&on, &off, &families).unwrap(), mask);
        on.lanes[lane].correct_veto = 1;
        assert_eq!(qualified_lanes(&on, &off).unwrap(), 0);
    }
}
