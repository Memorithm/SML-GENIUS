//! Position-independent, paired field binding for the frozen R3 prior.
//! The operator verifies a literal field, not arbitrary entailment. Both
//! axes must be varied in TRAIN. Missing or ambiguous evidence has no vote.
use crate::{
    anf::{AnfMonomial, AnfPolynomial},
    byte_factorization::ByteFactorization,
    r3_context_residual::{MsbPrior, Result},
    ExecutionCounters,
};
use std::ops::Range;

pub const MAX_DOCUMENT: usize = 65536;
const RADII: [usize; 12] = [
    64,
    128,
    256,
    512,
    1024,
    1152,
    2048,
    4096,
    8192,
    16384,
    32768,
    MAX_DOCUMENT,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// Explicit single-byte columns, even when followed by arbitrary bytes.
    AsciiColumn,
    /// Full token delimited by whitespace. Never accepts a token prefix.
    Word,
    /// A complete, period-terminated field in a sentence.
    Sentence,
}
#[derive(Debug, Clone)]
pub struct Evidence<'a> {
    pub value: &'a str,
    pub span: Range<usize>,
    /// Smallest suffix tier covering the anchor. The uniqueness check still
    /// inspects the whole bounded record, including the part outside this tier.
    pub radius: usize,
}

fn symbol(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
}

/// Locate an anchored field exactly once. No truncation, last-match rule
/// or early success that could hide contradictory evidence.
pub fn locate<'a>(doc: &'a str, anchor: &str, field: Field) -> Option<Evidence<'a>> {
    if doc.len() > MAX_DOCUMENT
        || !(2..=128).contains(&anchor.len())
        || !anchor.ends_with(' ')
        || !anchor.chars().any(char::is_alphanumeric)
    {
        return None;
    }
    let mut found = None;
    let mut upper = doc.len();
    // Disjoint candidate-start intervals with enough lookahead for a cue
    // straddling a tier. Decode a field only on a hit. Scan older tiers
    // for duplicate cues even after a successful read.
    for radius in RADII {
        let mut from = doc.len().saturating_sub(radius);
        while !doc.is_char_boundary(from) {
            from += 1;
        }
        let lower = from;
        let mut end = (upper + anchor.len() - 1).min(doc.len());
        while !doc.is_char_boundary(end) {
            end -= 1;
        }
        while from < upper {
            let Some(delta) = doc[from..end].find(anchor) else {
                break;
            };
            let start = from + delta;
            from = start + anchor.chars().next()?.len_utf8();
            if doc[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-')
            {
                continue;
            }
            let offset = start + anchor.len();
            let tail = &doc[offset..];
            let value = match field {
                Field::AsciiColumn => tail.get(..1)?,
                Field::Word => tail.split(char::is_whitespace).next()?,
                Field::Sentence => tail.split(char::is_whitespace).next()?.strip_suffix('.')?,
            };
            if !symbol(value) || found.is_some() {
                return None;
            }

            found = Some(Evidence {
                value,
                span: start..offset + value.len(),
                radius,
            });
        }
        upper = lower;
        if upper == 0 {
            break;
        }
    }
    found
}

#[derive(Debug, Clone)]
pub struct Relation {
    gates: AnfPolynomial,
    counts: [u32; 2],
    // Each closed question is balanced by construction in every TRAIN quartet.
    // Bind both log probabilities, not just their difference.
    baselines: Vec<Baseline>,
}
#[derive(Debug, Clone, Copy)]
struct Baseline {
    tail: [u8; 2],
    answers: [u8; 2],
    logp: [f64; 2],
}

#[derive(Debug, Clone, Copy)]
pub struct Score {
    /// Uncorrected lexical log odds, also available in centered mode.
    pub prior_bits: f64,
    pub posterior_bits: f64,
    /// A disagreement with the evidence always abstains.
    pub decision: Option<bool>,
    pub monomials: u64,
}

fn log_probability(p: &mut impl MsbPrior, tail: [u8; 2], target: u8) -> Result<f64> {
    let mut total = 0.;
    for (h, bit) in ByteFactorization::MsbTree.decisions(target) {
        let v = p.p1(tail[0], tail[1], h)?;
        if !v.is_finite() || v <= 0. || v >= 1. {
            return Err("invalid R3 probability".into());
        }
        total += if bit { v.log2() } else { (1. - v).log2() };
    }
    Ok(total)
}

/// Each TRAIN contrast is a Cartesian product of two distinct fact values
/// and two distinct query values, in row-major order. Learn a permutation-
/// invariant relation on the two one-hot encodings, never a lag or a label
/// attached to a value. Accept only a consistent, complete truth table.
pub struct Contrast<'a> {
    pub facts: [&'a str; 2],
    pub queries: [&'a str; 2],
    pub targets: [bool; 4],
}
impl Relation {
    pub fn fit(train: &[Contrast<'_>]) -> Result<Self> {
        if train.is_empty() || train.len() > 4096 {
            return Err("R3 contrast budget".into());
        }
        let mut outcomes = [None; 2];
        let mut counts = [0; 2];
        for t in train {
            if t.facts[0] == t.facts[1]
                || t.queries[0] == t.queries[1]
                || !t.facts.iter().all(|a| symbol(a) && t.queries.contains(a))
            {
                return Err("unpaired R3 values".into());
            }
            for (i, &y) in t.targets.iter().enumerate() {
                let k = usize::from(t.facts[i / 2] == t.queries[i % 2]);
                if outcomes[k].replace(y).is_some_and(|a| a != y) {
                    return Err("conflicting R3 lessons".into());
                }
                counts[k] += 1;
            }
        }
        if outcomes[0] == outcomes[1] {
            return Err("non-discriminating R3 lesson".into());
        }
        // One monomial per positive cell. At inference canonicalize the
        // variable names, so the resulting ANF also covers unseen words.
        let mut terms = Vec::new();
        for f in 0..2u16 {
            for q in 0..2u16 {
                if outcomes[usize::from(f == q)] == Some(true) {
                    terms.push(AnfMonomial::new(vec![f, q + 2])?);
                }
            }
        }
        Ok(Self {
            gates: AnfPolynomial::new(4, false, terms)?,
            counts,
            baselines: Vec::new(),
        })
    }

    /// Freeze the label-only log odds for a balanced TRAIN schema before DEV.
    /// No observed answers, test labels or thresholds enter this operation.
    /// The two-byte parent sees the same delimiter for every cell of a
    /// crossed quartet. Its constant preference is the null reference.
    pub fn center_on_delimiter(
        &mut self,
        p: &mut impl MsbPrior,
        tail: [u8; 2],
        answers: [u8; 2],
    ) -> Result<()> {
        if self.counts[0] != self.counts[1]
            || self.counts[0] == 0
            || answers[0] == answers[1]
            || self.baselines.len() >= 2
            || self
                .baselines
                .iter()
                .any(|b| b.tail == tail && b.answers == answers)
        {
            return Err("invalid or duplicate R3 label reference".into());
        }
        let logp = [
            log_probability(p, tail, answers[0])?,
            log_probability(p, tail, answers[1])?,
        ];
        self.baselines.push(Baseline {
            tail,
            answers,
            logp,
        });
        Ok(())
    }

    /// Smoothed empirical likelihood ratio at the two answer bytes.
    /// No Q4 writes, no token generation and no decision without a field.
    pub fn score(
        &self,
        p: &mut impl MsbPrior,
        tail: [u8; 2],
        answers: [u8; 2],
        fact: &str,
        request: &str,
    ) -> Result<Score> {
        if !symbol(fact) || !symbol(request) || answers[0] == answers[1] {
            return Err("invalid R3 binding inputs".into());
        }
        let first = fact.min(request);
        let x = [
            fact == first,
            fact != first,
            request == first,
            request != first,
        ];
        let mut c = ExecutionCounters::default();
        let y = self.gates.evaluate(&x, &mut c)?;
        let logp = [
            log_probability(p, tail, answers[0])?,
            log_probability(p, tail, answers[1])?,
        ];
        let prior_bits = logp[0] - logp[1];
        let correction = if self.baselines.is_empty() {
            0.0
        } else {
            let b = self
                .baselines
                .iter()
                .find(|b| b.tail == tail && b.answers == answers)
                .ok_or("R3 label reference unavailable")?;
            if b.logp.map(f64::to_bits) != logp.map(f64::to_bits) {
                return Err("R3 label reference changed".into());
            }
            b.logp[0] - b.logp[1]
        };
        let odds = (1. + f64::from(self.counts[usize::from(fact == request)])).log2();
        let posterior_bits = (prior_bits - correction) + if y { odds } else { -odds };
        let decision = ((if y { posterior_bits } else { -posterior_bits }) > 1e-10).then_some(y);
        Ok(Score {
            prior_bits,
            posterior_bits,
            decision,
            monomials: c.anf_monomials,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::r3_context_residual::UniformMsbPrior;

    fn examples() -> Contrast<'static> {
        Contrast {
            facts: ["cedar", "birch"],
            queries: ["birch", "cedar"],
            targets: [false, true, true, false],
        }
    }
    #[test]
    fn both_axes_transfer_and_reverse_without_lag_or_value_lookup() {
        for flip in [false, true] {
            let mut t = examples();
            t.targets = t.targets.map(|a| a ^ flip);
            let m = Relation::fit(&[t]).unwrap();
            for a in ["été", "2026"] {
                for b in ["été", "2026"] {
                    let z = m.score(&mut UniformMsbPrior, *b"> ", *b"YN", a, b).unwrap();
                    assert_eq!(z.decision, Some((a == b) ^ flip));
                    assert_eq!(z.monomials, 2);
                }
            }
        }
    }
    #[test]
    fn incomplete_constant_or_inconsistent_lessons_refused() {
        assert!(Relation::fit(&[]).is_err());
        let mut x = examples();
        x.queries[0] = "oak";
        assert!(Relation::fit(&[x]).is_err());
        for v in [
            [true; 4],
            [true, false, true, false],
            [true, false, false, true],
        ] {
            let mut bad = examples();
            bad.targets = v;
            assert!(Relation::fit(&[examples(), bad]).is_err());
        }
    }
    #[test]
    fn distant_conflict_and_incomplete_word_never_disappear() {
        let a = "résultat ";
        for n in [3, 67, 513, 1152, 5133, 60000] {
            let s = format!("résultat 5120 {} B", "B".repeat(n));
            let hit = locate(&s, a, Field::Word).unwrap();
            assert_eq!(hit.value, "5120");
            assert!(hit.radius >= s.len());
            assert!(locate(&(s + " résultat 512"), a, Field::Word).is_none());
        }
        for d in [
            "",
            "prérésultat 512",
            "résultat ",
            "résultat 51.2",
            "résultat 5 résultat 5",
        ] {
            assert!(locate(d, a, Field::Word).is_none());
        }
        assert!(locate(&("x".repeat(MAX_DOCUMENT) + " résultat 3"), a, Field::Word).is_none());
    }
    #[test]
    fn centered_schema_refuses_a_mismatched_label_delimiter_or_prior() {
        let mut m = Relation::fit(&[examples()]).unwrap();
        m.center_on_delimiter(&mut UniformMsbPrior, *b": ", *b"YN")
            .unwrap();
        assert!(m
            .center_on_delimiter(&mut UniformMsbPrior, *b": ", *b"YN")
            .is_err());
        assert!(m
            .score(&mut UniformMsbPrior, *b"> ", *b"YN", "a", "b")
            .is_err());
        assert!(m
            .score(&mut UniformMsbPrior, *b": ", *b"NY", "a", "b")
            .is_err());
        struct Drift(f64);
        impl MsbPrior for Drift {
            fn p1(&mut self, _: u8, _: u8, _: usize) -> Result<f64> {
                Ok(self.0)
            }
        }
        for prob in [0.51, 0.0, 1.0, f64::NAN] {
            assert!(m.score(&mut Drift(prob), *b": ", *b"YN", "a", "b").is_err());
        }
        assert!(m
            .center_on_delimiter(&mut Drift(1.0), *b": ", *b"ON")
            .is_err());
        m.center_on_delimiter(&mut UniformMsbPrior, *b": ", *b"ON")
            .unwrap();
        assert!(m
            .center_on_delimiter(&mut UniformMsbPrior, *b"! ", *b"YN")
            .is_err());
    }

    #[test]
    fn prior_can_veto_but_cannot_reverse_a_supported_claim() {
        struct Skeptic;
        impl MsbPrior for Skeptic {
            fn p1(&mut self, _: u8, _: u8, h: usize) -> Result<f64> {
                Ok(
                    if ByteFactorization::MsbTree
                        .decisions(b'N')
                        .into_iter()
                        .any(|(i, b)| i == h && b)
                    {
                        0.99
                    } else {
                        0.01
                    },
                )
            }
        }
        let m = Relation::fit(&[examples()]).unwrap();
        let s = m.score(&mut Skeptic, *b"> ", *b"YN", "red", "red").unwrap();
        assert!(s.prior_bits < 0.);
        assert_eq!(s.decision, None);
        let mut balanced = m;
        balanced
            .center_on_delimiter(&mut Skeptic, *b"> ", *b"YN")
            .unwrap();
        for (requested, expected) in [("red", true), ("green", false)] {
            let t = balanced
                .score(&mut Skeptic, *b"> ", *b"YN", "red", requested)
                .unwrap();
            assert_eq!(t.prior_bits.to_bits(), s.prior_bits.to_bits());
            assert_eq!(t.decision, Some(expected));
            assert_eq!(t.monomials, 2);
        }
    }
}
