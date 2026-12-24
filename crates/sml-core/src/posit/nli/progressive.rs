//! Experimental lexical G25 bank. Only model-side text and the selected MOR
//! language page enter routing. Neither corpus IDs nor target labels are inputs.
use super::{flag, polarity, quantifier, tokens, Encoding};
use crate::posit::{Vector, DENSE_BYTES};
use std::collections::BTreeSet;

pub(crate) type Features = [[u8; 2]; 8];
type Result<T> = std::result::Result<T, &'static str>;

// A mission is a lexical context on a particular side of the inference pair.
// Bound token lengths, and count a repeated cue only once in an example.
pub(crate) fn cues(p: &[String], h: &[String]) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for (side, words) in [("p", p), ("h", h)] {
        let eligible = |s: &str| s.len() <= 48 && s.chars().all(char::is_alphabetic);
        for w in words {
            if w.chars().count() > 2 && eligible(w) {
                keys.insert(format!("{side}:{w}"));
            }
        }
        for a in words.windows(2) {
            if a.iter().all(|w| eligible(w)) && a.iter().any(|w| w.chars().count() > 2) {
                keys.insert(format!("{side}:{} {}", a[0], a[1]));
            }
        }
    }
    keys
}

fn operator(words: &[String]) -> u8 {
    let alternatives: &[&[&str]] = &[
        &["unless", "sauf", "except"],
        &["if", "si", "provided", "condition"],
        &["because", "since", "car", "parce", "puisque"],
        &["therefore", "thus", "donc", "alors", "consequently"],
        &["before", "avant", "until"],
        &["after", "après", "ensuite"],
        &["although", "despite", "malgré", "quoique"],
    ];
    let Some((pos, kind)) = words.iter().enumerate().find_map(|(i, w)| {
        alternatives
            .iter()
            .position(|v| v.contains(&w.as_str()))
            .map(|k| (i, k))
    }) else {
        return 0;
    };
    1 + kind as u8 + 7 * u8::from(pos != 0)
}
fn scope(words: &[String]) -> u8 {
    let pos = words.iter().position(|w| polarity(std::slice::from_ref(w)));
    let position = match pos {
        None if !polarity(words) => 0,
        None => 1,
        Some(k) if k <= 1 => 2,
        Some(k) if 2 * k < words.len() => 3,
        Some(_) => 4,
    };
    position + 5 * u8::from(flag(words, &["or", "ou", "nor", "ni", "but", "mais"]))
}

// Approximate argument order. Use the same non-function anchors on either
// side of a shared predicate. Passive markers flip grammatical endpoints.
fn roles(p: &[String], h: &[String]) -> [u8; 2] {
    fn content(words: &[String]) -> Vec<&str> {
        words
            .iter()
            .map(String::as_str)
            .filter(|w| {
                ![
                    "the", "a", "an", "de", "un", "une", "du", "le", "la", "les", "des", "est",
                    "été", "par", "is", "was", "were", "are", "by", "ne", "pas", "not", "does",
                    "did", "do", "to", "of",
                ]
                .contains(w)
            })
            .collect()
    }
    fn passive(w: &[String]) -> bool {
        (flag(w, &["by"]) && flag(w, &["is", "are", "was", "were", "been"]))
            || (flag(w, &["par"]) && flag(w, &["est", "sont", "été", "était"]))
    }
    let (a, b) = (content(p), content(h));
    let (pa, pb) = (passive(p), passive(h));
    let signature = u8::from(pa) + 2 * u8::from(pb);
    if a.len() < 3 || b.len() < 3 {
        return [0, signature];
    }
    // Ignore repeated anchors rather than inventing an alignment.
    let mut unique = std::collections::BTreeMap::new();
    for (i, w) in a.iter().enumerate() {
        unique
            .entry(*w)
            .and_modify(|v| *v = None)
            .or_insert(Some(i));
    }
    let aligned: Vec<usize> = b
        .iter()
        .filter_map(|w| unique.get(w).copied().flatten())
        .collect();
    let mut dir = 0;
    if aligned.len() >= 2 {
        dir = if aligned.first() < aligned.last() {
            1
        } else {
            2
        };
        if pa != pb {
            dir = 3 - dir;
        }
    }
    let ordered = aligned.windows(2).all(|pair| pair[0] < pair[1]);
    let reversed = aligned.windows(2).all(|pair| pair[0] > pair[1]);
    let pivot = aligned.len() >= 3
        && aligned[1..aligned.len() - 1]
            .iter()
            .any(|&v| v > 0 && v + 1 < a.len());
    [
        dir + 3 * u8::from(pivot) + 6 * u8::from(a.len() == b.len()),
        signature
            + if aligned.len() < 2 {
                0
            } else if ordered {
                4
            } else if reversed {
                8
            } else {
                12
            },
    ]
}

pub(crate) fn describe(p: &str, h: &str, e: &Encoding) -> (Features, BTreeSet<String>) {
    let (p, h) = (tokens(p), tokens(h));
    let keys = cues(&p, &h);
    let alternative = |w: &[String]| {
        u8::from(flag(
            w,
            &[
                "never", "jamais", "no", "aucun", "aucune", "none", "nothing", "rien",
            ],
        ))
    };
    let polar = |w: &[String]| {
        u8::from(polarity(w))
            + 2 * alternative(w)
            + 4 * u8::from(flag(w, &["only", "seulement", "must", "doit"]))
            + 8 * u8::from(flag(w, &["and", "et", "or", "ou"]))
    };
    let quant = |w: &[String]| {
        quantifier(w) as u8 + 8 * u8::from(w.iter().any(|s| s.bytes().any(|b| b.is_ascii_digit())))
    };
    let op = [operator(&p), operator(&h)];
    let order = roles(&p, &h);
    (
        [
            [e.fields[0] as u8, e.fields[1] as u8],
            [e.fields[6] as u8, e.fields[7] as u8 + 8 * e.fields[2] as u8],
            order,
            [order[0], e.fields[0] as u8],
            [polar(&p), polar(&h)],
            [scope(&p), scope(&h)],
            [quant(&p), quant(&h)],
            op,
        ],
        keys,
    )
}

// Eight independent pairs of one-hot 16-way variables occupy 256 bits.
// Each of the 2048 legal quadratic terms writes four bytes in one lane.
// No constants or singleton terms. A compact row key is lane*256+i*16+j.
pub(crate) fn address(key: u16) -> usize {
    let k = key as usize;
    let left = (k / 256) * 32 + (k % 256) / 16;
    let right = (k / 256) * 32 + 16 + k % 16;
    257 + left * (511 - left) / 2 + right - left - 1
}
pub(crate) fn term(features: &Features, lane: usize) -> u16 {
    let [a, b] = features[lane];
    (lane as u16) * 256 + 16 * u16::from(a) + u16::from(b)
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Sparse(pub(crate) Vec<(u16, [u8; 4])>);
impl Sparse {
    pub(crate) fn from_dense(body: &[u8]) -> Result<Self> {
        if body.len() != DENSE_BYTES {
            return Err("dense width");
        }
        let mut rows = Vec::new();
        let mut check = vec![0u8; DENSE_BYTES];
        for k in 0..2048u16 {
            let at = address(k) * 32 + 4 * (k as usize / 256);
            let value: [u8; 4] = body[at..at + 4].try_into().unwrap();
            if value != [0; 4] {
                rows.push((k, value));
                check[at..at + 4].copy_from_slice(&value);
            }
        }
        if check != body || rows.is_empty() {
            return Err("unexpected quadratic support");
        }
        Ok(Self(rows))
    }
    pub(crate) fn vote(&self, x: &Features) -> Vector {
        let mut result = [0; 32];
        for lane in 0..8 {
            let k = term(x, lane);
            if let Ok(i) = self.0.binary_search_by_key(&k, |v| v.0) {
                result[4 * lane..4 * lane + 4].copy_from_slice(&self.0[i].1);
            }
        }
        result
    }
}

use super::{
    run_semantic_recurrent, Candidates, HaltingPolicy, Inference, MixtureOfRouters, Mode,
    MorDecision, MorPolicy, PageId, PositLoop, PreviousRoute, Receipt, RouterId, Source,
};
use crate::mor::{ExpertProposal, RouterInput, MOR_SCALE_PPM};
use crate::tutor::{hash::Digest, posit_nli::progressive::STAGES};
use std::collections::BTreeMap;
use std::io::Read;

struct Member {
    support: u32,
    dense: Digest,
    weights: Sparse,
}

/// A candidate generation only. No constructor can promote a bank or issue a certificate.
pub struct Bank {
    pin: Digest,
    revision: Digest,
    members: Vec<Member>,
    index: [BTreeMap<String, usize>; 2],
}
fn take<const N: usize>(r: &mut &[u8]) -> Result<[u8; N]> {
    let mut b = [0; N];
    r.read_exact(&mut b).map_err(|_| "short stage")?;
    Ok(b)
}
impl Bank {
    pub fn count(&self) -> usize {
        self.members.len()
    }
    pub fn revision(&self) -> Digest {
        self.revision
    }
    /// The caller pins the final pack. Every preceding pack is chained into it.
    pub fn restore(packs: &[Vec<u8>], pin: Digest) -> Result<Self> {
        if packs.is_empty() || packs.len() > STAGES.len() || pin == Digest::ZERO {
            return Err("stage count or pin");
        }
        let mut bank = Self {
            pin,
            revision: Digest::ZERO,
            members: Vec::new(),
            index: Default::default(),
        };
        let mut previous = Digest::ZERO;
        let mut bodies = BTreeSet::new();
        let mut lessons = BTreeSet::new();
        for (stage, pack) in packs.iter().enumerate() {
            let mut r = pack.as_slice();
            if take::<8>(&mut r)? != *b"SMLCTX01" {
                return Err("magic");
            }
            let revision = Digest(take(&mut r)?);
            if revision == Digest::ZERO
                || (stage != 0 && bank.revision != revision)
                || Digest(take(&mut r)?) != previous
            {
                return Err("generation chain");
            }
            bank.revision = revision;
            let start = u32::from_le_bytes(take(&mut r)?) as usize;
            let end = u32::from_le_bytes(take(&mut r)?) as usize;
            if start != bank.count() || end != STAGES[stage] {
                return Err("not a complete stage");
            }
            for id in start..end {
                let unit = u32::from_le_bytes(take(&mut r)?) as usize;
                let support = u32::from_le_bytes(take(&mut r)?);
                let lesson = Digest(take(&mut r)?);
                let dense = Digest(take(&mut r)?);
                let evidence = Digest(take(&mut r)?);
                if unit != id
                    || !(24..=100_000).contains(&support)
                    || [lesson, dense, evidence].contains(&Digest::ZERO)
                    || !bodies.insert(dense)
                    || !lessons.insert(lesson)
                {
                    return Err("invalid or duplicate member");
                }
                let len = u16::from_le_bytes(take(&mut r)?) as usize;
                if !(3..=99).contains(&len) || r.len() < len {
                    return Err("key length");
                }
                let key = std::str::from_utf8(&r[..len]).map_err(|_| "key")?;
                r = &r[len..];
                if !(key.starts_with("p:") || key.starts_with("h:"))
                    || !key[2..].chars().all(|c| c == ' ' || c.is_alphabetic())
                    || bank.index[id % 2].insert(key.into(), id).is_some()
                {
                    return Err("invalid mission");
                }
                let n = u16::from_le_bytes(take(&mut r)?) as usize;
                if !(8..=2048).contains(&n) {
                    return Err("sparse width");
                }
                let mut entries = Vec::with_capacity(n);
                let mut lanes = 0u8;
                for _ in 0..n {
                    let k = u16::from_le_bytes(take(&mut r)?);
                    let value = take::<4>(&mut r)?;
                    if k >= 2048
                        || entries.last().is_some_and(|(prev, _)| *prev >= k)
                        || value[3] == 0
                        || !(253..=255).contains(&value[..3].iter().map(|x| *x as u16).sum::<u16>())
                    {
                        return Err("invalid sparse term");
                    }
                    lanes |= 1 << (k / 256);
                    entries.push((k, value));
                }
                if lanes != 255 {
                    return Err("missing vote group");
                }
                bank.members.push(Member {
                    support,
                    dense,
                    weights: Sparse(entries),
                });
            }
            if !r.is_empty() {
                return Err("trailing data");
            }
            previous = Digest::of(pack);
        }
        if previous != pin {
            return Err("unbound generation");
        }
        Ok(bank)
    }
    /// Reconstruct and verify every canonical byte after saving a new stage.
    pub fn audit_from(&self, start: usize) -> Result<()> {
        self.audit_from_with(start, || false)
    }
    /// Same exhaustive dense digest audit with an operator stop between units.
    pub fn audit_from_with(&self, start: usize, cancelled: impl Fn() -> bool) -> Result<()> {
        if start >= self.count() {
            return Err("empty audit");
        }
        let mut dense = vec![0; DENSE_BYTES];
        for member in &self.members[start..] {
            if cancelled() {
                return Err("audit cancelled");
            }
            dense.fill(0);
            for &(k, v) in &member.weights.0 {
                let at = address(k) * 32 + 4 * (k as usize / 256);
                dense[at..at + 4].copy_from_slice(&v);
            }
            if Digest::of(&dense) != member.dense {
                return Err("restored object digest");
            }
        }
        Ok(())
    }
    fn route(&self, language: usize, keys: &BTreeSet<String>, limit: usize) -> Result<Vec<PageId>> {
        self.route_with(language, keys, limit, |_, score| score)
    }
    fn route_with(
        &self,
        language: usize,
        keys: &BTreeSet<String>,
        limit: usize,
        rank: impl Fn(usize, u32) -> u32,
    ) -> Result<Vec<PageId>> {
        let mut proposals = Vec::new();
        for key in keys {
            let Some(&id) = self.index[language].get(key) else {
                continue;
            };
            if id >= limit {
                continue;
            }
            // Prefer a more specific cue. Frequency is TRAIN-only. No label,
            // accuracy, corpus row or caller-provided page can affect routing.
            let score_ppm = 600_000
                + 170_000 * u32::from(key.starts_with("h:"))
                + 75_000 * u32::from(key.contains(' '))
                + 100_000
                - self.members[id].support;
            proposals.push(ExpertProposal {
                page_id: PageId(id as u32),
                score_ppm: rank(id, score_ppm),
            });
        }
        if proposals.is_empty() {
            return Ok(vec![]);
        }
        let router = RouterInput {
            router_id: RouterId(language as u32),
            affinity_ppm: MOR_SCALE_PPM,
            reliability_ppm: MOR_SCALE_PPM,
            confidence_ppm: MOR_SCALE_PPM,
            balance_bias_ppm: 0,
            proposals,
        };
        let policy = MorPolicy {
            max_experts: 4,
            base_expert_mass_threshold_ppm: MOR_SCALE_PPM,
            ..MorPolicy::default()
        };
        let decision = MixtureOfRouters::new(policy)
            .map_err(|_| "policy")?
            .route(&[router], &[], &PreviousRoute::default())
            .map_err(|_| "context routing")?;
        Ok(decision.selected_experts)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Arm {
    Observe,
    Lexical,
    Roles,
    Full,
    /// Experimental ablation. Still routes and evaluates the named member.
    Without(u32),
    Guarded,
}

#[derive(Clone)]
struct Routed {
    page: u32,
    value: Vector,
    selected: Vec<PageId>,
}
impl Receipt for Routed {
    fn outputs(&self) -> impl Iterator<Item = (u32, Vector)> {
        std::iter::once((self.page, self.value))
    }
}
struct Session<'a> {
    anchors: &'a Candidates,
    bank: &'a Bank,
    limit: usize,
    keys: BTreeSet<String>,
    x: Features,
    arm: Arm,
    admitted: Option<&'a [bool]>,
}
fn winner(v: [u16; 3]) -> usize {
    (0..3).max_by_key(|&c| (v[c], 3 - c)).unwrap()
}
impl Source for Session<'_> {
    type Receipt = Routed;
    type Error = &'static str;
    fn evaluate(&self, decision: &MorDecision, input: Vector) -> Result<Routed> {
        let prior = self.anchors.evaluate(decision, input)?;
        let selected = self
            .bank
            .route(prior.page as usize, &self.keys, self.limit)?;
        let value = self.aggregate(prior.value, &selected)?;
        Ok(Routed {
            page: prior.page,
            value,
            selected,
        })
    }
}
impl Session<'_> {
    fn aggregate(&self, mut value: Vector, selected: &[PageId]) -> Result<Vector> {
        if let Arm::Without(id) = self.arm {
            if !selected.contains(&PageId(id)) {
                return Err("unselected ablation");
            }
        }
        let mut votes = [[0u32; 3]; 8];
        let mut support = [0u32; 8];
        let mut agreement = [0u32; 3];
        for id in selected {
            let page = self.bank.members.get(id.0 as usize).ok_or("selection")?;
            let proof = page.weights.vote(&self.x);
            if self.arm == Arm::Without(id.0)
                || self.admitted.is_some_and(|mask| !mask[id.0 as usize])
            {
                std::hint::black_box(proof);
                continue;
            }
            let mut local = [0u16; 3];
            for (lane, row) in proof.chunks_exact(4).enumerate() {
                let n = u32::from(row[3]).min(32);
                support[lane] += n;
                for c in 0..3 {
                    votes[lane][c] += n * u32::from(row[c]);
                    local[c] += u16::from(row[c]);
                }
            }
            if local != [0; 3] && local.iter().filter(|&&v| v == local[winner(local)]).count() == 1
            {
                agreement[winner(local)] += 1;
            }
        }
        // All arms evaluate the same routed weights. Ablate only the readout.
        let prior_votes: [u16; 3] =
            std::array::from_fn(|c| (0..5).map(|g| u16::from(value[3 * g + c])).sum());
        let pool = |n: usize| -> [u16; 3] {
            std::array::from_fn(|c| {
                (0..n)
                    .map(|lane| (votes[lane][c] + 8 * 85) / (support[lane] + 8))
                    .sum::<u32>() as u16
                    / 4
            })
        };
        let lexical = pool(2);
        let roles = pool(4);
        let full = pool(8);
        let combined = std::array::from_fn(|c| prior_votes[c] + full[c]);
        let best = winner(combined);
        let strong = selected.len() >= 2
            && agreement[best] as usize == selected.len()
            && (0..3).all(|c| c == best || combined[best] >= combined[c] + 24);
        let extra = match self.arm {
            Arm::Observe => [0; 3],
            // Do not write a smoothed uniform prior when the filter removed
            // the entire route. Preserve the observe readout byte for byte.
            Arm::Full
                if self
                    .admitted
                    .is_some_and(|mask| !selected.iter().any(|id| mask[id.0 as usize])) =>
            {
                [0; 3]
            }
            Arm::Lexical => lexical,
            Arm::Roles => roles,
            Arm::Full | Arm::Without(_) => full,
            Arm::Guarded if strong => full,
            Arm::Guarded => [0; 3],
        };
        for (i, v) in extra.iter().enumerate() {
            value[15 + 2 * i..17 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
        Ok(value)
    }
}

pub mod coverage;
pub mod gpu;
pub mod qualification;
pub mod relations;
pub mod trial;

pub struct Decision {
    pub class: u8,
    pub page: u32,
    pub units: Vec<PageId>,
}
impl Inference {
    /// Optional context path after native language selection, before Delta-KV.
    /// The original predict() and the reference weights remain untouched.
    pub fn predict_progressive(
        &self,
        p: &str,
        h: &str,
        bank: &Bank,
        limit: usize,
        arm: Arm,
    ) -> Result<Decision> {
        self.predict_masked(p, h, bank, limit, arm, None)
    }
    fn predict_masked(
        &self,
        p: &str,
        h: &str,
        bank: &Bank,
        limit: usize,
        arm: Arm,
        admitted: Option<&[bool]>,
    ) -> Result<Decision> {
        if admitted.is_some_and(|v| v.len() != limit) {
            return Err("unbound routing mask");
        }
        if !STAGES.contains(&limit) || limit > bank.count() {
            return Err("unavailable stage");
        }
        let anchors = self.candidates.as_ref().ok_or("missing bilingual anchor")?;
        let e = Encoding::from_text(p, h)?;
        let (x, keys) = describe(p, h, &e);
        let session = Session {
            anchors,
            bank,
            limit,
            keys,
            x,
            arm,
            admitted,
        };
        let mut k =
            PositLoop::new(self.template.clone(), &session, Mode::Apply).map_err(|_| "binding")?;
        let end = run_semantic_recurrent(
            e.state(),
            &mut k,
            HaltingPolicy {
                min_depth: 1,
                max_depth: 1,
                stable_hamming_threshold: 0,
            },
        )
        .map_err(|_| "recurrence")?;
        let receipt = k.last().ok_or("missing receipt")?;
        let byte = |i: usize| ((end.state.value.words()[i / 8] >> (8 * (i % 8))) & 255) as u16;
        let scores = std::array::from_fn(|c| {
            let base: u16 = (0..5).map(|g| byte(3 * g + c)).sum();
            base + byte(15 + 2 * c) + 256 * byte(16 + 2 * c)
        });
        Ok(Decision {
            class: winner(scores) as u8,
            page: receipt.page,
            units: receipt.selected.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::posit::{Posit256, ROWS};
    use crate::tutor::g25::query;
    fn features(p: &str, h: &str) -> Features {
        describe(p, h, &Encoding::from_text(p, h).unwrap()).0
    }

    #[test]
    fn distinguishes_roles_polarity_scope_quantifiers_and_operators() {
        for (p, reverse, negative) in [
            (
                "The crane moves the crate",
                "The crate moves the crane",
                "The crane does not move the crate",
            ),
            (
                "La grue déplace la caisse",
                "La caisse déplace la grue",
                "La grue ne déplace pas la caisse",
            ),
        ] {
            assert_ne!(features(p, p)[2], features(p, reverse)[2]);
            assert_ne!(features(p, p)[5], features(p, negative)[5]);
        }
        let p = "The pump feeds the tank";
        assert_ne!(
            features(p, "The tank is fed by the pump")[2],
            features(p, p)[2]
        );
        assert_ne!(
            features(p, "If the valve opens the pump runs")[7],
            features(p, "The valve opens because the pump runs")[7]
        );
        assert_ne!(
            features(p, "Si le moteur tourne")[7],
            features(p, "Le moteur tourne donc le contact est mis")[7]
        );
        assert_ne!(
            features(p, "Every pump runs")[6],
            features(p, "Some pumps run")[6]
        );
        assert_ne!(
            features(p, "Tous les capteurs")[6],
            features(p, "Quelques capteurs")[6]
        );
        assert_ne!(
            features(p, "La vanne ouvre avant le départ")[7],
            features(p, "La vanne ouvre après le départ")[7]
        );
    }
    #[test]
    fn sparse_exactly_matches_native_on_joint_inputs() {
        let mut bytes = vec![0; DENSE_BYTES];
        for k in 0..2048u16 {
            let i = address(k);
            let mut mask = [0; 32];
            let j = 4 * (k as usize / 256);
            mask[j + (k as usize % 256 / 16) / 8] |= 1 << ((k / 16) % 8);
            mask[j + 2 + (k as usize % 16) / 8] |= 1 << (k % 8);
            assert_eq!(query(i as u32).unwrap(), mask);
            bytes[32 * i + j..32 * i + j + 4].copy_from_slice(&[k as u8, (k / 256) as u8, 1, 1]);
        }
        let native = Posit256::restore(&bytes, DENSE_BYTES).unwrap();
        let compressed = Sparse::from_dense(&bytes).unwrap();
        for seed in 0..256 {
            let mut x = [0; 32];
            let fields = std::array::from_fn(|i| {
                let a = (seed + 3 * i) % 16;
                let b = (seed / 16 + i) % 16;
                x[4 * i + a / 8] |= 1 << (a % 8);
                x[4 * i + 2 + b / 8] |= 1 << (b % 8);
                [a as u8, b as u8]
            });
            assert_eq!(
                compressed.vote(&fields),
                native.evaluate(x, ROWS as usize).unwrap()
            );
        }
        bytes[0] = 1;
        assert!(Sparse::from_dense(&bytes).is_err());
    }
    fn fixture() -> Vec<u8> {
        let mut b = b"SMLCTX01".to_vec();
        b.extend([1; 32]);
        b.extend([0; 32]);
        b.extend(0u32.to_le_bytes());
        b.extend(64u32.to_le_bytes());
        for i in 0..64u32 {
            b.extend(i.to_le_bytes());
            b.extend(50u32.to_le_bytes());
            for tag in [0, 1, 2] {
                b.extend(Digest::of(&[i as u8, tag]).0);
            }
            let key = format!(
                "p:{}{}",
                (b'a' + (i / 26) as u8) as char,
                (b'a' + (i % 26) as u8) as char
            );
            b.extend((key.len() as u16).to_le_bytes());
            b.extend(key.as_bytes());
            b.extend(8u16.to_le_bytes());
            for j in 0..8u16 {
                b.extend((256 * j).to_le_bytes());
                b.extend([85, 85, 85, 24]);
            }
        }
        b
    }
    #[test]
    fn corrupt_chain_missing_evidence_aliases_and_duplicate_bodies_refused() {
        let b = fixture();
        let pin = Digest::of(&b);
        let load = |data: &[u8]| Bank::restore(&[data.to_vec()], Digest::of(data));
        let sample = load(&b).unwrap();
        assert_eq!(sample.count(), 64);
        // A structural load alone cannot attest dense digests.
        assert!(sample.audit_from(0).is_err());
        assert!(Bank::restore(std::slice::from_ref(&b), Digest::ZERO).is_err());
        assert!(Bank::restore(std::slice::from_ref(&b), Digest::of(b"wrong")).is_err());
        assert!(Bank::restore(&[b.clone(), b.clone()], pin).is_err());
        assert!(load(&b[..b.len() - 1]).is_err());
        let mut t = b.clone();
        t.push(0);
        assert!(load(&t).is_err());
        for at in [8, 40, 72, 76, 80, 84, 88, 120, 152] {
            let mut bad = b.clone();
            if [8, 88, 120, 152].contains(&at) {
                bad[at..at + 32].fill(0)
            } else if at == 84 {
                bad[at] = 0;
            } else {
                bad[at] ^= 127;
            }
            assert!(load(&bad).is_err());
        }
        let stride = (b.len() - 80) / 64;
        for at in [88, 120] {
            let mut bad = b.clone();
            bad.copy_within(at..at + 32, at + stride);
            assert!(load(&bad).is_err());
        }
    }

    #[test]
    fn only_a_selected_member_changes_the_native_readout() {
        let prior = || Posit256::restore(&vec![0; DENSE_BYTES], DENSE_BYTES).unwrap();
        let model = Inference::new([0; 16], Some([prior(), prior()])).unwrap();
        let p = "The crane lifts the crate";
        let h = "The crate lifts the crane";
        let x = features(p, h);
        let mut b = Bank::restore(&[fixture()], Digest::of(&fixture())).unwrap();
        b.index = Default::default();
        b.members[0].weights = Sparse((0..8).map(|k| (term(&x, k), [0, 255, 0, 40])).collect());
        b.index[0].insert("p:absent".into(), 0);
        let run = |bank: &Bank, arm| model.predict_progressive(p, h, bank, 64, arm).unwrap();
        let absent = run(&b, Arm::Full);
        assert!(absent.units.is_empty());
        assert_eq!(absent.class, 0);
        b.index[0].insert("p:crane".into(), 0);
        let shadow = run(&b, Arm::Observe);
        let used = run(&b, Arm::Full);
        assert_eq!(used.units, vec![PageId(0)]);
        assert_eq!(used.units, shadow.units);
        assert_eq!(shadow.class, 0);
        assert_eq!(used.class, 1);
        let masked = run(&b, Arm::Without(0));
        assert_eq!(masked.units, used.units);
        assert_eq!(masked.class, shadow.class);
        let mut allow = [false; 64];
        let filtered = |mask: &[bool]| model.predict_masked(p, h, &b, 64, Arm::Full, Some(mask));
        let none = filtered(&allow).unwrap();
        assert_eq!((none.class, &none.units), (shadow.class, &used.units));
        allow[1] = true;
        assert_eq!(filtered(&allow).unwrap().class, shadow.class);
        allow[0] = true;
        let both = filtered(&allow).unwrap();
        assert_eq!((both.class, &both.units), (used.class, &used.units));
        assert!(filtered(&allow[1..]).is_err());
        use crate::tutor::agentic_learning::{case_id, connected::ExamRow, HeldOutCase, Verdict};
        let row = ExamRow {
            premise: p,
            hypothesis: h,
            case: HeldOutCase {
                case: case_id(p, h),
                family: Digest::of(b"independent synthetic family"),
                language: crate::tutor::domain::Domain::English,
                label: Verdict::Indeterminate,
            },
        };
        let source = coverage::SourceRow {
            premise: p,
            hypothesis: h,
            identity: coverage::Identity {
                case: case_id(p, h),
                family: Digest::of(b"source family"),
                language: crate::tutor::domain::Domain::English,
            },
        };
        let cover = coverage::select_panel(&model, &b, 64, &[source], &|| false).unwrap();
        assert_eq!(cover.selected, vec![source.identity]);
        assert_eq!(cover.families[0], 1);
        assert!(cover.families[1..].iter().all(|&f| f == 0));
        let panel = qualification::evaluate_panel(&model, &b, 64, &[row], &|| false).unwrap();
        assert_eq!(
            panel.languages[0],
            qualification::Language {
                rows: 1,
                full: 1,
                gains: 1,
                ..Default::default()
            }
        );
        assert_eq!(panel.languages[1], qualification::Language::default());
        assert_eq!(
            panel.effects[0],
            qualification::Effect {
                routed: 1,
                families: 1,
                gains: 1,
                losses: 0
            }
        );
        assert!(panel.effects[1..]
            .iter()
            .all(|e| *e == qualification::Effect::default()));
        assert!(model
            .predict_progressive(p, h, &b, 64, Arm::Without(1))
            .is_err());
        assert_eq!(run(&b, Arm::Guarded).class, 0);
        assert!(model.predict_progressive(p, h, &b, 512, Arm::Full).is_err());
    }
}
