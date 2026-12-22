//! Read-only PDCA planning over independently adjudicated native NLI observations.
//!
//! A plan is a falsifiable curriculum proposal, not authority to execute, mutate,
//! promote a candidate, obtain data, or invoke a tool. Labels remain outside the
//! model; evaluation-family identities are never supplied to the inference path.
//! The existing Tutor supervisor, source admission and examiner remain separate.
use super::{
    domain::Domain,
    hash::{Canonical, Digest},
    posit_nli::Review,
};
use crate::posit::nli::{
    progressive::{Arm, Bank},
    Inference,
};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_OBSERVATIONS: usize = 100_000;
pub const MAX_REVIEW_ROWS: usize = 1_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Revision {
    /// Caller-pinned model checkpoint, not a digest inferred from its answer.
    pub checkpoint: Digest,
    pub bank_revision: Digest,
    /// Independently frozen inference configuration.
    pub inference_protocol: Digest,
}

impl Revision {
    fn valid(self) -> bool {
        [self.checkpoint, self.bank_revision, self.inference_protocol]
            .iter()
            .all(|d| *d != Digest::ZERO)
    }

    fn encode(self, c: &mut Canonical) {
        c.digest(&self.checkpoint)
            .digest(&self.bank_revision)
            .digest(&self.inference_protocol);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Verdict {
    Entailment,
    Indeterminate,
    Contradiction,
}
impl Verdict {
    fn parse(class: u8) -> Result<Self, &'static str> {
        match class {
            0 => Ok(Self::Entailment),
            1 => Ok(Self::Indeterminate),
            2 => Ok(Self::Contradiction),
            _ => Err("invalid NLI class"),
        }
    }
}

/// Digest the actual premise and hypothesis without storing either text.
pub fn case_id(premise: &str, hypothesis: &str) -> Digest {
    let mut c = Canonical::new("SML_AGENTIC_NLI_CASE_V1");
    c.str(premise).str(hypothesis);
    c.finish()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeObservation {
    revision: Revision,
    case: Digest,
    verdict: Verdict,
    page: u32,
    limit: usize,
    experts: Vec<u32>,
}

impl NativeObservation {
    /// Call the real frozen native G25 inference entry point. No label, family,
    /// or examiner receipt enters the model. The caller must independently bind
    /// checkpoint and inference protocol; this verifies the bank revision field.
    pub fn observe(
        model: &Inference,
        bank: &Bank,
        revision: Revision,
        premise: &str,
        hypothesis: &str,
        limit: usize,
    ) -> Result<Self, &'static str> {
        if !revision.valid() || bank.revision() != revision.bank_revision {
            return Err("unbound model revision");
        }
        let decision = model.predict_progressive(premise, hypothesis, bank, limit, Arm::Full)?;
        Ok(Self {
            revision,
            case: case_id(premise, hypothesis),
            verdict: Verdict::parse(decision.class)?,
            page: decision.page,
            limit,
            experts: decision.units.iter().map(|unit| unit.0).collect(),
        })
    }

    pub fn case(&self) -> Digest {
        self.case
    }

    pub fn verdict(&self) -> Verdict {
        self.verdict
    }

    fn encode(&self, c: &mut Canonical) {
        self.revision.encode(c);
        c.digest(&self.case)
            .u64(self.verdict as u64)
            .u64(u64::from(self.page))
            .u64(self.limit as u64)
            .u64(self.experts.len() as u64);
        for id in &self.experts {
            c.u64(u64::from(*id));
        }
    }
}

/// TEST and TESTTEST cannot supply steering labels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    Development,
    IndependentlyAdjudicatedLive,
    Training,
    Test,
    TestTest,
}

/// Presence/relevance is a trusted examiner declaration, not a model score.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Evidence {
    Insufficient,
    Present { retrieved: bool },
    Unknown,
}
#[derive(Clone, Debug)]
pub struct Feedback {
    pub observation: NativeObservation,
    pub family: Digest,
    pub language: Domain,
    pub origin: Origin,
    /// Independent label bound by caller to this case and source.
    pub gold: Option<Verdict>,
    pub adjudication: Digest,
    pub evidence: Evidence,
    /// Same verifier with the independently annotated passage supplied. An
    /// oracle-passage verdict is a diagnostic control, not an expected label.
    pub given: Option<Verdict>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Hypothesis {
    UnsupportedFirm,
    Retrieval,
    Interpretation,
    ContextInterference,
    Unresolved,
}

fn diagnose(r: &Feedback) -> Option<Hypothesis> {
    let Some(gold) = r.gold else {
        return Some(Hypothesis::Unresolved);
    };
    if gold == r.observation.verdict {
        return None;
    }
    match (r.evidence, r.given) {
        (Evidence::Insufficient, _) if gold == Verdict::Indeterminate => {
            Some(Hypothesis::UnsupportedFirm)
        }
        (Evidence::Present { retrieved: false }, Some(v)) if v == gold => {
            Some(Hypothesis::Retrieval)
        }
        (Evidence::Present { retrieved: true }, Some(v)) if v == gold => {
            Some(Hypothesis::ContextInterference)
        }
        (Evidence::Present { .. }, Some(_)) => Some(Hypothesis::Interpretation),
        _ => Some(Hypothesis::Unresolved),
    }
}

/// Limits are fixed by the caller, never increased by the proposed plan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub observations: usize,
    pub proposals: usize,
    pub min_families: usize,
    pub candidate_train_rows: usize,
}
impl Limits {
    fn valid(self) -> bool {
        (1..=MAX_OBSERVATIONS).contains(&self.observations)
            && (1..=5).contains(&self.proposals)
            && self.min_families > 0
            && self.min_families <= self.observations
            && (1..=MAX_REVIEW_ROWS).contains(&self.candidate_train_rows)
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Proposal {
    pub hypothesis: Hypothesis,
    pub distinct_families: usize,
    pub observations: usize,
    pub french: usize,
    pub english: usize,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    id: Digest,
    revision: Revision,
    /// Development evidence families are excluded from the later certification pool.
    seen_families: BTreeSet<Digest>,
    seen_cases: BTreeSet<Digest>,
    proposals: Vec<Proposal>,
    candidate_train_rows: usize,
    unverified: usize,
    pending_annotation_families: BTreeSet<Digest>,
}

impl Plan {
    pub fn id(&self) -> Digest {
        self.id
    }
    pub fn revision(&self) -> Revision {
        self.revision
    }
    pub fn proposals(&self) -> &[Proposal] {
        &self.proposals
    }
    pub fn candidate_train_rows(&self) -> usize {
        self.candidate_train_rows
    }
    pub fn unverified(&self) -> usize {
        self.unverified
    }

    /// A request for independent annotation, never a self-generated label.
    pub fn pending_annotation_families(&self) -> &BTreeSet<Digest> {
        &self.pending_annotation_families
    }
}

/// Pure deterministic PLAN phase. Unknown truth motivates independent
/// annotation; it must never bootstrap its own label or authorize a lesson.
pub fn plan(
    revision: Revision,
    feedback: &[Feedback],
    limits: Limits,
) -> Result<Plan, &'static str> {
    if !revision.valid() || !limits.valid() || feedback.len() > limits.observations {
        return Err("invalid or exceeded planning budget");
    }
    let mut seen = BTreeSet::new();
    let mut used = BTreeSet::new();
    let mut counts: BTreeMap<Hypothesis, (BTreeSet<Digest>, usize, usize)> = BTreeMap::new();
    let mut unverified = 0;
    let mut pending_annotation_families = BTreeSet::new();
    let mut records: Vec<_> = feedback.iter().collect();
    records.sort_by_key(|r| r.observation.case);
    let mut c = Canonical::new("SML_AGENTIC_NLI_PLAN_V1");
    revision.encode(&mut c);
    c.u64(limits.observations as u64)
        .u64(limits.proposals as u64)
        .u64(limits.min_families as u64)
        .u64(limits.candidate_train_rows as u64);
    for r in records {
        if r.observation.revision != revision
            || r.observation.case == Digest::ZERO
            || r.family == Digest::ZERO
            || !seen.insert(r.observation.case)
            || !matches!(
                r.origin,
                Origin::Development | Origin::IndependentlyAdjudicatedLive
            )
            || !matches!(r.language, Domain::French | Domain::English)
            || (r.gold.is_some() && r.adjudication == Digest::ZERO)
            || (r.gold.is_none() && r.adjudication != Digest::ZERO)
            || (matches!(r.evidence, Evidence::Insufficient)
                && r.gold.is_some_and(|x| x != Verdict::Indeterminate))
            || (matches!(r.evidence, Evidence::Present { .. })
                && r.gold == Some(Verdict::Indeterminate))
            || (r.given.is_some()
                && (!matches!(r.evidence, Evidence::Present { .. }) || r.gold.is_none()))
        {
            return Err("invalid, duplicate, or excluded observation");
        }
        used.insert(r.family);
        r.observation.encode(&mut c);
        c.digest(&r.family)
            .str(r.language.name())
            .u64(r.origin as u64)
            .digest(&r.adjudication)
            .u64(r.gold.map_or(3, |v| v as u64))
            .u64(match r.evidence {
                Evidence::Insufficient => 0,
                Evidence::Present { retrieved: false } => 1,
                Evidence::Present { retrieved: true } => 2,
                Evidence::Unknown => 3,
            })
            .u64(r.given.map_or(3, |v| v as u64));
        if r.gold.is_none() {
            unverified += 1;
            pending_annotation_families.insert(r.family);
            continue;
        }
        if let Some(h) = diagnose(r) {
            let (families, fr, en) = counts.entry(h).or_default();
            families.insert(r.family);
            if r.language == Domain::French {
                *fr += 1;
            } else {
                *en += 1;
            }
        }
    }
    let mut proposals: Vec<_> = counts
        .into_iter()
        .filter(|(_h, (families, _, _))| families.len() >= limits.min_families)
        .map(|(hypothesis, (families, french, english))| Proposal {
            hypothesis,
            distinct_families: families.len(),
            observations: french + english,
            french,
            english,
        })
        .collect();
    // Count distinct source families before repeated rows or translations.
    proposals.sort_by_key(|p| (std::cmp::Reverse(p.distinct_families), p.hypothesis));
    proposals.truncate(limits.proposals);
    Ok(Plan {
        id: c.finish(),
        revision,
        seen_families: used,
        seen_cases: seen,
        proposals,
        candidate_train_rows: limits.candidate_train_rows,
        unverified,
        pending_annotation_families,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HeldOutCase {
    pub case: Digest,
    pub family: Digest,
    pub language: Domain,
    pub label: Verdict,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HeldOutRow {
    pub case: HeldOutCase,
    pub reference: NativeObservation,
    pub candidate: NativeObservation,
}

fn cohort_pin(n: usize, cases: impl IntoIterator<Item = HeldOutCase>) -> Digest {
    let mut c = Canonical::new("SML_AGENTIC_NLI_HELD_OUT_V1");
    c.u64(n as u64);
    for r in cases {
        c.digest(&r.case)
            .digest(&r.family)
            .str(r.language.name())
            .u64(r.label as u64);
    }
    c.finish()
}

/// Freeze the independent cases/labels before model comparison. Publication
/// authority must pin the result separately from the learner.
pub fn held_out_pin(cases: &[HeldOutCase]) -> Digest {
    cohort_pin(cases.len(), cases.iter().copied())
}

#[derive(Debug, Eq, PartialEq)]
pub struct Assessment {
    pub french: Review,
    pub english: Review,
    pub recommended_for_independent_review: bool,
}

/// CHECK phase: consumes typed native observations, never feeds individual TEST
/// answers back into PLAN. Caller independently binds actual checkpoint artifact
/// digests; even a recommendation has no store or executor capability.
pub fn assess(
    plan: &Plan,
    expected_plan: Digest,
    candidate: Revision,
    training_families: &BTreeSet<Digest>,
    expected_holdout: Digest,
    rows: &[HeldOutRow],
) -> Result<Assessment, &'static str> {
    if expected_plan == Digest::ZERO
        || expected_plan != plan.id
        || !plan
            .proposals
            .iter()
            .any(|p| p.hypothesis != Hypothesis::Unresolved)
        || !candidate.valid()
        || candidate == plan.revision
        || candidate.inference_protocol != plan.revision.inference_protocol
        || expected_holdout == Digest::ZERO
        || rows.is_empty()
        || rows.len() > MAX_REVIEW_ROWS
        || training_families.is_empty()
        || training_families.len() > plan.candidate_train_rows
        || training_families.contains(&Digest::ZERO)
        || !training_families.is_disjoint(&plan.seen_families)
        || cohort_pin(rows.len(), rows.iter().map(|r| r.case)) != expected_holdout
    {
        return Err("unbound candidate or held-out cohort");
    }
    let mut seen = BTreeSet::new();
    let mut per_language: [(Vec<u8>, Vec<u8>, Vec<u8>); 2] = Default::default();
    for r in rows {
        let c = r.case;
        if c.case == Digest::ZERO
            || c.family == Digest::ZERO
            || !seen.insert(c.case)
            || plan.seen_families.contains(&c.family)
            || plan.seen_cases.contains(&c.case)
            || training_families.contains(&c.family)
            || r.reference.case != c.case
            || r.candidate.case != c.case
            || r.reference.revision != plan.revision
            || r.candidate.revision != candidate
            || r.reference.limit != r.candidate.limit
        {
            return Err("unpaired, duplicate, or contaminated held-out family");
        }
        let i = match c.language {
            Domain::French => 0,
            Domain::English => 1,
            _ => return Err("unsupported NLI language"),
        };
        let (gold, reference, candidate) = &mut per_language[i];
        gold.push(c.label as u8);
        reference.push(r.reference.verdict as u8);
        candidate.push(r.candidate.verdict as u8);
    }
    let evaluate = |(g, r, c): &(Vec<u8>, Vec<u8>, Vec<u8>)| {
        if (0..3).any(|label| !g.contains(&label)) {
            return Err("incomplete language/class cohort");
        }
        Review::examine(g, r, c)
    };
    let french = evaluate(&per_language[0])?;
    let english = evaluate(&per_language[1])?;
    let recommended_for_independent_review = french.check_retention().is_ok()
        && english.check_retention().is_ok()
        && (french.gains + english.gains > 0);
    Ok(Assessment {
        french,
        english,
        recommended_for_independent_review,
    })
}

pub mod connected;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::posit::{Posit256, DENSE_BYTES};

    fn d(x: u8) -> Digest {
        Digest::of(&[x])
    }
    fn rev() -> Revision {
        Revision {
            checkpoint: d(1),
            bank_revision: d(2),
            inference_protocol: d(3),
        }
    }
    fn feedback(
        id: u8,
        family: u8,
        gold: Verdict,
        verdict: Verdict,
        evidence: Evidence,
        given: Option<Verdict>,
    ) -> Feedback {
        Feedback {
            observation: NativeObservation {
                revision: rev(),
                case: d(id),
                verdict,
                page: 0,
                limit: 64,
                experts: vec![0],
            },
            family: d(family),
            language: Domain::French,
            origin: Origin::Development,
            gold: Some(gold),
            adjudication: d(255),
            evidence,
            given,
        }
    }
    fn limits() -> Limits {
        Limits {
            observations: 20,
            proposals: 5,
            min_families: 1,
            candidate_train_rows: 100,
        }
    }

    #[test]
    fn actual_native_model_observation_is_read_only() {
        let p = || Posit256::restore(&vec![0; DENSE_BYTES], DENSE_BYTES).unwrap();
        let model = Inference::new([0; 16], Some([p(), p()])).unwrap();
        // A 64-unit structural synthetic bank, not a trained or qualified G25 bank.
        let mut bytes = b"SMLCTX01".to_vec();
        bytes.extend([1; 32]);
        bytes.extend([0; 32]);
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(64u32.to_le_bytes());
        for i in 0..64u32 {
            bytes.extend(i.to_le_bytes());
            bytes.extend(50u32.to_le_bytes());
            for tag in [0, 1, 2] {
                bytes.extend(Digest::of(&[i as u8, tag]).0);
            }
            let key = format!(
                "p:{}{}",
                (b'a' + (i / 26) as u8) as char,
                (b'a' + (i % 26) as u8) as char
            );
            bytes.extend((key.len() as u16).to_le_bytes());
            bytes.extend(key.as_bytes());
            bytes.extend(8u16.to_le_bytes());
            for j in 0..8u16 {
                bytes.extend((256 * j).to_le_bytes());
                bytes.extend([85, 85, 85, 24]);
            }
        }
        let pin = Digest::of(&bytes);
        let bank = Bank::restore(&[bytes], pin).unwrap();
        let revision = Revision {
            bank_revision: bank.revision(),
            ..rev()
        };
        let premise = "The inspection found no crack.";
        let hypothesis = "The inspection detected a crack.";
        let before = model
            .predict_progressive(premise, hypothesis, &bank, 64, Arm::Full)
            .unwrap();
        let observation =
            NativeObservation::observe(&model, &bank, revision, premise, hypothesis, 64).unwrap();
        assert_eq!(observation.verdict(), Verdict::parse(before.class).unwrap());
        assert_eq!(observation.case(), case_id(premise, hypothesis));
        let input = Feedback {
            observation,
            family: d(44),
            language: Domain::English,
            origin: Origin::Development,
            gold: Some(Verdict::Contradiction),
            adjudication: d(55),
            evidence: Evidence::Present { retrieved: true },
            given: Some(Verdict::parse(before.class).unwrap()),
        };
        let _proposal = plan(revision, &[input], limits()).unwrap();
        let after = model
            .predict_progressive(premise, hypothesis, &bank, 64, Arm::Full)
            .unwrap();
        assert_eq!(before.class, after.class);
        assert_eq!(before.page, after.page);
        assert_eq!(before.units, after.units);
    }
    #[test]
    fn diagnosis_and_deduplication_by_family() {
        use Hypothesis::*;
        use Verdict::*;
        let rows = vec![
            feedback(
                10,
                30,
                Indeterminate,
                Contradiction,
                Evidence::Insufficient,
                None,
            ),
            feedback(
                11,
                30,
                Indeterminate,
                Entailment,
                Evidence::Insufficient,
                None,
            ),
            feedback(
                12,
                31,
                Contradiction,
                Entailment,
                Evidence::Present { retrieved: false },
                Some(Contradiction),
            ),
            feedback(
                13,
                32,
                Contradiction,
                Entailment,
                Evidence::Present { retrieved: true },
                Some(Entailment),
            ),
            feedback(
                14,
                33,
                Contradiction,
                Entailment,
                Evidence::Present { retrieved: true },
                Some(Contradiction),
            ),
            feedback(15, 34, Contradiction, Entailment, Evidence::Unknown, None),
        ];
        let p = plan(rev(), &rows, limits()).unwrap();
        assert_eq!(p.proposals.len(), 5);
        let unsupported = p
            .proposals
            .iter()
            .find(|p| p.hypothesis == UnsupportedFirm)
            .unwrap();
        assert_eq!(
            (unsupported.distinct_families, unsupported.observations),
            (1, 2)
        );
        for h in [Retrieval, Interpretation, ContextInterference, Unresolved] {
            assert!(p.proposals.iter().any(|p| p.hypothesis == h));
        }
        let mut reverse = rows.clone();
        reverse.reverse();
        assert_eq!(p, plan(rev(), &reverse, limits()).unwrap());
        let mut repeated = rows.clone();
        repeated.push(rows[0].clone());
        assert!(plan(rev(), &repeated, limits()).is_err());
    }

    #[test]
    fn protected_and_unadjudicated_cases_do_not_steer() {
        let mut row = feedback(
            10,
            30,
            Verdict::Indeterminate,
            Verdict::Entailment,
            Evidence::Insufficient,
            None,
        );
        for origin in [Origin::Test, Origin::TestTest, Origin::Training] {
            row.origin = origin;
            assert!(plan(rev(), std::slice::from_ref(&row), limits()).is_err());
        }
        row.origin = Origin::Development;
        row.adjudication = Digest::ZERO;
        assert!(plan(rev(), std::slice::from_ref(&row), limits()).is_err());
        row.gold = None;
        row.evidence = Evidence::Unknown;
        let p = plan(rev(), &[row], limits()).unwrap();
        assert!(p.proposals.is_empty());
        assert_eq!(p.unverified, 1);
        assert_eq!(p.pending_annotation_families().len(), 1);
    }

    #[test]
    fn retention_is_paired_and_no_test_family_can_reenter_plan() {
        use Verdict::*;
        let p = plan(
            rev(),
            &[feedback(
                10,
                30,
                Indeterminate,
                Entailment,
                Evidence::Insufficient,
                None,
            )],
            limits(),
        )
        .unwrap();
        let train = BTreeSet::from([d(31)]);
        let candidate = Revision {
            checkpoint: d(100),
            ..rev()
        };
        let mut rows = Vec::new();
        for (i, lang) in [Domain::French, Domain::English].into_iter().enumerate() {
            for (j, label) in [Entailment, Indeterminate, Contradiction]
                .into_iter()
                .enumerate()
            {
                let case = d(40 + (i * 3 + j) as u8);
                let reference = NativeObservation {
                    case,
                    revision: rev(),
                    verdict: if j == 1 { Entailment } else { label },
                    page: 0,
                    limit: 64,
                    experts: vec![],
                };
                let trial = NativeObservation {
                    case,
                    revision: candidate,
                    verdict: label,
                    page: 0,
                    limit: 64,
                    experts: vec![],
                };
                rows.push(HeldOutRow {
                    case: HeldOutCase {
                        case,
                        family: d(50 + i as u8),
                        language: lang,
                        label,
                    },
                    reference,
                    candidate: trial,
                });
            }
        }
        let pin_rows =
            |rows: &[HeldOutRow]| held_out_pin(&rows.iter().map(|r| r.case).collect::<Vec<_>>());
        let pin = pin_rows(&rows);
        let accepted = assess(&p, p.id, candidate, &train, pin, &rows).unwrap();
        assert!(accepted.recommended_for_independent_review);
        rows[0].candidate.verdict = Contradiction;
        assert!(
            !assess(&p, p.id, candidate, &train, pin, &rows)
                .unwrap()
                .recommended_for_independent_review
        );
        rows[0].candidate.case = d(99);
        assert!(assess(&p, p.id, candidate, &train, pin, &rows).is_err());
        rows[0].candidate.case = rows[0].case.case;
        rows[0].candidate.limit = 512;
        assert!(assess(&p, p.id, candidate, &train, pin, &rows).is_err());
        rows[0].candidate.limit = 64;
        rows[0].case.family = d(30);
        assert!(assess(&p, p.id, candidate, &train, pin_rows(&rows), &rows).is_err());
        rows[0].case.family = d(31);
        assert!(assess(&p, p.id, candidate, &train, pin_rows(&rows), &rows).is_err());
        assert!(assess(&p, p.id, candidate, &train, Digest::ZERO, &rows).is_err());
    }

    #[test]
    fn planning_budget_and_family_threshold_are_fail_closed() {
        let r = feedback(
            10,
            30,
            Verdict::Indeterminate,
            Verdict::Entailment,
            Evidence::Insufficient,
            None,
        );
        let p = plan(
            rev(),
            std::slice::from_ref(&r),
            Limits {
                min_families: 2,
                ..limits()
            },
        )
        .unwrap();
        assert!(p.proposals.is_empty());
        assert!(plan(
            rev(),
            std::slice::from_ref(&r),
            Limits {
                observations: 0,
                ..limits()
            }
        )
        .is_err());
        assert!(plan(
            rev(),
            &[r],
            Limits {
                candidate_train_rows: 0,
                ..limits()
            }
        )
        .is_err());
    }
}
