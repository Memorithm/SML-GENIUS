//! Opt-in, read-only evidence deliberation for native NLI. This does not
//! retrieve sources, prove language claims, alter weights, or call tools.
//! A trusted caller supplies the complete cited roster, provenance families
//! and its expected pin. A conclusion describes model votes, not proof.
use std::collections::BTreeSet;

use super::{
    hash::{Canonical, Digest},
    posit_nli::restore,
};
use crate::posit::{
    coupled::Mode,
    nli::{
        progressive::{Arm, Bank},
        Inference,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_steps: usize,
    /// Sum of document bytes, counting each supplied span's document once.
    pub max_document_bytes: usize,
    pub min_families: usize,
}

#[derive(Clone, Copy)]
pub struct Span<'a> {
    /// Stable source identity, not generated from the model's vote.
    pub source: Digest,
    /// Aliases and revisions of the same source belong to the same family.
    pub family: Digest,
    pub document: &'a str,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Vote {
    Support,
    Neutral,
    Refute,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Support,
    Refute,
    AbstainInsufficient,
    AbstainConflicting,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Step {
    pub source: Digest,
    pub family: Digest,
    pub document: Digest,
    pub start: usize,
    pub end: usize,
    pub vote: Vote,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Route {
    pub bank: Digest,
    pub limit: usize,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Receipt {
    pub checkpoint: Digest,
    pub progressive_route: Option<Route>,
    pub request: Digest,
    pub outcome: Outcome,
    pub supporting_families: usize,
    pub refuting_families: usize,
    pub steps: Vec<Step>,
}

struct Checked<'a> {
    span: Span<'a>,
    passage: &'a str,
    document: Digest,
}

fn check<'a>(
    claim: &str,
    spans: &[Span<'a>],
    limits: Limits,
) -> Result<(Digest, Vec<Checked<'a>>), &'static str> {
    if claim.trim().is_empty()
        || claim.len() > 8192
        || !(1..=64).contains(&limits.max_steps)
        || !(1..=2 * 1024 * 1024).contains(&limits.max_document_bytes)
        || !(1..=limits.max_steps).contains(&limits.min_families)
        || spans.len() > limits.max_steps
    {
        return Err("invalid or exceeded deliberation budget");
    }
    let mut total_bytes = 0usize;
    for s in spans {
        total_bytes = total_bytes
            .checked_add(s.document.len())
            .ok_or("document budget")?;
    }
    if total_bytes > limits.max_document_bytes {
        return Err("document budget");
    }

    let mut seen = BTreeSet::new();
    let mut sources = std::collections::BTreeMap::new();
    // Byte-identical documents may have different host source IDs or spans,
    // but their exact content cannot count as independently sourced families.
    let mut document_families = std::collections::BTreeMap::new();
    let mut checked = Vec::with_capacity(spans.len());
    let mut pin = Canonical::new("SML_NLI_EVIDENCE_ROSTER_V1");
    pin.str(claim)
        .u64(limits.max_steps as u64)
        .u64(limits.max_document_bytes as u64)
        .u64(limits.min_families as u64)
        .u64(spans.len() as u64);
    for &s in spans {
        let passage = s
            .document
            .get(s.start..s.end)
            .filter(|p| !p.trim().is_empty() && p.len() <= 8192)
            .ok_or("invalid evidence span")?;
        let document = Digest::of(s.document.as_bytes());
        if s.source == Digest::ZERO
            || s.family == Digest::ZERO
            || !seen.insert(Digest::of(passage.trim().as_bytes()))
            || sources
                .insert(s.source, (s.family, document))
                .is_some_and(|p| p != (s.family, document))
            || document_families
                .insert(document, s.family)
                .is_some_and(|family| family != s.family)
        {
            return Err("invalid, duplicate, or inconsistent evidence provenance");
        }
        pin.digest(&s.source)
            .digest(&s.family)
            .digest(&document)
            .u64(s.start as u64)
            .u64(s.end as u64);
        checked.push(Checked {
            span: s,
            passage,
            document,
        });
    }
    Ok((pin.finish(), checked))
}

/// A caller with authority over source admission freezes these exact inputs.
/// Computing a pin does not authenticate the documents or their families.
pub fn roster_pin(claim: &str, spans: &[Span<'_>], limits: Limits) -> Result<Digest, &'static str> {
    Ok(check(claim, spans, limits)?.0)
}

pub struct Deliberator<'a> {
    checkpoint: Digest,
    model: Inference,
    mode: Option<Mode>,
    progressive: Option<(&'a Bank, Route)>,
}

impl<'a> Deliberator<'a> {
    /// Open an exact existing POSIT NLI checkpoint; opt in to its paired
    /// candidates only when the caller supplied a full experimental checkpoint.
    pub fn open(bytes: &[u8], checkpoint: Digest) -> Result<Self, &'static str> {
        Ok(Self {
            checkpoint,
            model: restore(bytes, checkpoint)?,
            mode: (bytes.len() == super::posit_nli::TRIAL_BYTES).then_some(Mode::Apply),
            progressive: None,
        })
    }

    /// Evaluate citations through the actual frozen G25 route, with the
    /// exact bank revision and stage pinned by the caller.
    pub fn open_progressive(
        bytes: &[u8],
        checkpoint: Digest,
        bank: &'a Bank,
        expected_bank: Digest,
        limit: usize,
    ) -> Result<Self, &'static str> {
        if bytes.len() != super::posit_nli::TRIAL_BYTES
            || expected_bank == Digest::ZERO
            || bank.revision() != expected_bank
            || !super::posit_nli::progressive::STAGES.contains(&limit)
            || limit > bank.count()
        {
            return Err("unbound progressive evidence route");
        }
        let mut d = Self::open(bytes, checkpoint)?;
        d.progressive = Some((
            bank,
            Route {
                bank: expected_bank,
                limit,
            },
        ));
        Ok(d)
    }

    pub fn checkpoint(&self) -> Digest {
        self.checkpoint
    }

    /// Check all roster rows, even after several votes agree. A single opposite
    /// vote blocks a conclusion; neither plurality nor retrieval rank overrides it.
    pub fn evaluate(
        &self,
        expected_roster: Digest,
        claim: &str,
        spans: &[Span<'_>],
        limits: Limits,
    ) -> Result<Receipt, &'static str> {
        let (actual, rows) = check(claim, spans, limits)?;
        if actual != expected_roster || expected_roster == Digest::ZERO {
            return Err("unbound evidence roster");
        }
        let mut support = BTreeSet::new();
        let mut refute = BTreeSet::new();
        let mut steps = Vec::with_capacity(rows.len());
        for row in rows {
            let class = match &self.progressive {
                Some((bank, route)) => {
                    self.model
                        .predict_progressive(row.passage, claim, bank, route.limit, Arm::Full)?
                        .class
                }
                None => self.model.predict(row.passage, claim, self.mode)?.class,
            };
            let s = row.span;
            let vote = match class {
                0 => {
                    support.insert(s.family);
                    Vote::Support
                }
                1 => Vote::Neutral,
                2 => {
                    refute.insert(s.family);
                    Vote::Refute
                }
                _ => return Err("invalid native prediction"),
            };
            steps.push(Step {
                source: s.source,
                family: s.family,
                document: row.document,
                start: s.start,
                end: s.end,
                vote,
            });
        }
        let outcome = match (support.len(), refute.len()) {
            (s, r) if s != 0 && r != 0 => Outcome::AbstainConflicting,
            (s, 0) if s >= limits.min_families => Outcome::Support,
            (0, r) if r >= limits.min_families => Outcome::Refute,
            _ => Outcome::AbstainInsufficient,
        };
        Ok(Receipt {
            checkpoint: self.checkpoint,
            progressive_route: self.progressive.as_ref().map(|(_, r)| Route {
                bank: r.bank,
                limit: r.limit,
            }),
            request: actual,
            outcome,
            supporting_families: support.len(),
            refuting_families: refute.len(),
            steps,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::posit::nli::Encoding;

    const CLAIM: &str = "The crane lifts the crate.";
    const SUPPORT: &str = "The crane lifts the crate.";
    const REFUTE: &str = "Galaxies evaporate.";
    const LIMITS: Limits = Limits {
        max_steps: 4,
        max_document_bytes: 4096,
        min_families: 1,
    };

    // Synthetic classifier. Assign distinct overlap buckets deliberately;
    // these tests prove receipt/abstention semantics, not NLI accuracy.
    fn demo() -> Deliberator<'static> {
        let bucket = |p| Encoding::from_text(p, CLAIM).unwrap().overlap();
        assert_ne!(bucket(SUPPORT), bucket(REFUTE));
        let mut bytes = [1; 16];
        bytes[bucket(SUPPORT)] = 0;
        bytes[bucket(REFUTE)] = 2;
        Deliberator::open(&bytes, Digest::of(&bytes)).unwrap()
    }

    fn span(source: u8, family: u8, text: &str) -> Span<'_> {
        Span {
            source: Digest::of(&[source]),
            family: Digest::of(&[family]),
            document: text,
            start: 0,
            end: text.len(),
        }
    }

    fn run(d: &Deliberator, rows: &[Span<'_>], limits: Limits) -> Receipt {
        let pin = roster_pin(CLAIM, rows, limits).unwrap();
        d.evaluate(pin, CLAIM, rows, limits).unwrap()
    }

    #[test]
    fn native_votes_are_cited_and_a_late_conflict_forces_abstention() {
        let d = demo();
        let one = span(1, 1, SUPPORT);
        let two = span(2, 2, REFUTE);
        let support = run(&d, &[one], LIMITS);
        assert_eq!(support.outcome, Outcome::Support);
        assert_eq!(support.steps[0].vote, Vote::Support);
        assert_eq!(support.steps[0].document, Digest::of(SUPPORT.as_bytes()));
        assert_eq!(run(&d, &[two], LIMITS).outcome, Outcome::Refute);
        let conflict = run(&d, &[one, two], LIMITS);
        assert_eq!(conflict.outcome, Outcome::AbstainConflicting);
        assert_eq!(
            (conflict.supporting_families, conflict.refuting_families),
            (1, 1)
        );
        assert_eq!(run(&d, &[two, one], LIMITS).outcome, conflict.outcome);
    }

    #[test]
    fn absent_neutral_and_same_family_evidence_do_not_force_a_conclusion() {
        let d = demo();
        assert_eq!(run(&d, &[], LIMITS).outcome, Outcome::AbstainInsufficient);
        let neutral_checkpoint = [1; 16];
        let neutral =
            Deliberator::open(&neutral_checkpoint, Digest::of(&neutral_checkpoint)).unwrap();
        assert_eq!(
            run(&neutral, &[span(1, 1, SUPPORT)], LIMITS).steps[0].vote,
            Vote::Neutral
        );

        let stronger = Limits {
            min_families: 2,
            ..LIMITS
        };
        let a = span(1, 7, SUPPORT);
        let alias = "The crane lifts the crate!";
        let b = span(2, 7, alias);
        let same_family = run(&d, &[a, b], stronger);
        assert_eq!(same_family.supporting_families, 1);
        assert_eq!(same_family.outcome, Outcome::AbstainInsufficient);
        assert_eq!(
            run(&d, &[a, span(2, 8, alias)], stronger).outcome,
            Outcome::Support
        );
    }

    #[test]
    fn one_exact_document_cannot_mint_independent_families_with_distinct_spans() {
        let doc = format!("{SUPPORT} {REFUTE}");
        let a = Span {
            source: Digest::of(b"alias-a"),
            family: Digest::of(b"family-a"),
            document: &doc,
            start: 0,
            end: SUPPORT.len(),
        };
        let b = Span {
            source: Digest::of(b"alias-b"),
            family: Digest::of(b"family-b"),
            document: &doc,
            start: SUPPORT.len() + 1,
            end: doc.len(),
        };
        let limits = Limits {
            min_families: 2,
            ..LIMITS
        };
        assert_eq!(
            roster_pin(CLAIM, &[a, b], limits),
            Err("invalid, duplicate, or inconsistent evidence provenance")
        );
        assert_eq!(
            roster_pin(CLAIM, &[b, a], limits),
            Err("invalid, duplicate, or inconsistent evidence provenance")
        );
        let same_family = Span {
            family: a.family,
            ..b
        };
        // Distinct useful citations from the same document are still allowed,
        // but conflicting votes are never hidden by a shared family.
        assert!(roster_pin(CLAIM, &[a, same_family], limits).is_ok());
        let d = demo();
        assert_eq!(
            run(&d, &[a, same_family], limits).outcome,
            Outcome::AbstainConflicting
        );
        let same_claim_two_docs = span(3, 8, "The crane lifts the crate!");
        assert!(roster_pin(CLAIM, &[a, same_claim_two_docs], limits).is_ok());
        assert_eq!(
            run(&d, &[a, same_claim_two_docs], limits).outcome,
            Outcome::Support
        );
    }

    #[test]
    fn pin_bounds_provenance_and_the_exact_utf8_citation() {
        let d = demo();
        let a = span(1, 7, SUPPORT);
        let pin = roster_pin(CLAIM, &[a], LIMITS).unwrap();
        assert!(d
            .evaluate(pin, CLAIM, &[span(2, 7, SUPPORT)], LIMITS)
            .is_err());
        assert!(d
            .evaluate(
                pin,
                CLAIM,
                &[a],
                Limits {
                    min_families: 2,
                    ..LIMITS
                }
            )
            .is_err());
        assert!(d.evaluate(pin, "Another claim.", &[a], LIMITS).is_err());
        assert!(roster_pin(CLAIM, &[a, span(2, 8, SUPPORT)], LIMITS).is_err());
        assert!(roster_pin(CLAIM, &[a, span(1, 7, REFUTE)], LIMITS).is_err());
        assert!(roster_pin(
            CLAIM,
            &[a],
            Limits {
                max_document_bytes: 1,
                ..LIMITS
            }
        )
        .is_err());
        assert!(roster_pin(
            CLAIM,
            &[a, span(2, 8, REFUTE)],
            Limits {
                max_steps: 1,
                ..LIMITS
            }
        )
        .is_err());
        let utf8 = Span {
            start: 1,
            ..span(3, 7, "Été")
        };
        assert!(roster_pin(CLAIM, &[utf8], LIMITS).is_err());
        assert!(Deliberator::open(&[0; 16], d.checkpoint).is_err());
    }

    #[test]
    fn exact_progressive_route_receipt_matches_native_g25_votes() {
        let mut bank_bytes = b"SMLCTX01".to_vec();
        bank_bytes.extend([1; 32]);
        bank_bytes.extend([0; 32]);
        bank_bytes.extend(0u32.to_le_bytes());
        bank_bytes.extend(64u32.to_le_bytes());
        for i in 0..64u32 {
            bank_bytes.extend(i.to_le_bytes());
            bank_bytes.extend(50u32.to_le_bytes());
            for tag in [0, 1, 2] {
                bank_bytes.extend(Digest::of(&[i as u8, tag]).0);
            }
            let key = format!(
                "p:{}{}",
                (b'a' + (i / 26) as u8) as char,
                (b'a' + (i % 26) as u8) as char
            );
            bank_bytes.extend((key.len() as u16).to_le_bytes());
            bank_bytes.extend(key.as_bytes());
            bank_bytes.extend(8u16.to_le_bytes());
            for j in 0..8u16 {
                bank_bytes.extend((256 * j).to_le_bytes());
                bank_bytes.extend([85, 85, 85, 24]);
            }
        }
        let bank_pin = Digest::of(&bank_bytes);
        let bank = Bank::restore(&[bank_bytes], bank_pin).unwrap();
        let mut trainer = Inference::initial_training();
        for (language, rows) in [
            [
                ("A dog runs.", "A dog runs.", 0),
                ("A boat floats.", "A light is lit.", 1),
                ("A key turns.", "No key turns.", 2),
            ],
            [
                ("Un chat dort.", "Un chat dort.", 2),
                ("Le ballon tombe.", "Un arbre pousse.", 0),
                ("La porte ferme.", "La porte ne ferme pas.", 1),
            ],
        ]
        .into_iter()
        .enumerate()
        {
            for (p, h, y) in rows {
                trainer.teach(language, p, h, y).unwrap();
            }
        }
        let bytes = trainer.freeze().unwrap();
        let checkpoint = Digest::of(&bytes);
        assert!(
            Deliberator::open_progressive(&bytes, checkpoint, &bank, Digest::ZERO, 64).is_err()
        );
        assert!(
            Deliberator::open_progressive(&bytes, checkpoint, &bank, bank.revision(), 512).is_err()
        );
        let d =
            Deliberator::open_progressive(&bytes, checkpoint, &bank, bank.revision(), 64).unwrap();
        let spans = [span(8, 9, SUPPORT), span(10, 11, REFUTE)];
        let pin = roster_pin(CLAIM, &spans, LIMITS).unwrap();
        let receipt = d.evaluate(pin, CLAIM, &spans, LIMITS).unwrap();
        assert_eq!(
            receipt.progressive_route,
            Some(Route {
                bank: bank.revision(),
                limit: 64
            })
        );
        let native = restore(&bytes, checkpoint).unwrap();
        for (step, span) in receipt.steps.iter().zip(spans) {
            let prediction = native
                .predict_progressive(span.document, CLAIM, &bank, 64, Arm::Full)
                .unwrap();
            assert_eq!(
                step.vote,
                match prediction.class {
                    0 => Vote::Support,
                    1 => Vote::Neutral,
                    2 => Vote::Refute,
                    _ => panic!("invalid native verdict"),
                }
            );
        }
        assert_eq!(checkpoint, Digest::of(&bytes));
    }
}
