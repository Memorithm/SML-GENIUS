//! AL2: an explicit, bounded training/examination bridge to the native
//! bilingual POSIT anchor trainer. Neither this module nor the caller-side
//! supervisor adapter has a production checkpoint writer. The G25 bank stays
//! frozen. TRAIN and independent examination receipts are distinct inputs.
use super::*;
use crate::tutor::posit_nli::{restore, TRIAL_BYTES};

const MAX_TOTAL_TEXT_BYTES: usize = 128 * 1024 * 1024;
const MAX_PAIR_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct TrainRow<'a> {
    pub premise: &'a str,
    pub hypothesis: &'a str,
    pub family: Digest,
    pub language: Domain,
    pub label: Verdict,
    /// Independently reviewed label/provenance receipt.
    pub adjudication: Digest,
    /// None is admitted replay. Some targets an observed AL1 diagnosis.
    pub target: Option<Hypothesis>,
}

#[derive(Clone, Copy, Debug)]
pub struct ExamRow<'a> {
    pub premise: &'a str,
    pub hypothesis: &'a str,
    pub case: HeldOutCase,
}

/// Independently approved exact TRAIN roster, in fit order. No exam labels.
pub fn training_pin(rows: &[TrainRow<'_>]) -> Digest {
    let mut c = Canonical::new("SML_AGENTIC_NLI_TRAIN_V1");
    c.u64(rows.len() as u64);
    for r in rows {
        c.digest(&case_id(r.premise, r.hypothesis))
            .digest(&r.family)
            .str(r.language.name())
            .u64(r.label as u64)
            .digest(&r.adjudication)
            .u64(r.target.map_or(5, |v| v as u64));
    }
    c.finish()
}

#[derive(Clone)]
struct Roster {
    families: BTreeSet<Digest>,
    cases: BTreeSet<Digest>,
}

fn text_budget<'a>(
    pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<(), &'static str> {
    let mut bytes = 0usize;
    for (p, h) in pairs {
        let n = p.len().checked_add(h.len()).ok_or("text budget")?;
        if p.trim().is_empty() || h.trim().is_empty() || n > MAX_PAIR_BYTES {
            return Err("invalid or oversized pair");
        }
        bytes = bytes.checked_add(n).ok_or("text budget")?;
        if bytes > MAX_TOTAL_TEXT_BYTES {
            return Err("text budget");
        }
    }
    Ok(())
}

fn train_roster(
    plan: &Plan,
    expected: Digest,
    rows: &[TrainRow<'_>],
) -> Result<Roster, &'static str> {
    if rows.is_empty() || rows.len() > plan.candidate_train_rows {
        return Err("training row budget");
    }
    text_budget(rows.iter().map(|r| (r.premise, r.hypothesis)))?;
    if expected == Digest::ZERO || training_pin(rows) != expected {
        return Err("training roster pin");
    }
    let mut roster = Roster {
        families: BTreeSet::new(),
        cases: BTreeSet::new(),
    };
    let mut classes = [[false; 3]; 2];
    let mut targeted = false;
    for r in rows {
        let case = case_id(r.premise, r.hypothesis);
        if r.family == Digest::ZERO
            || r.adjudication == Digest::ZERO
            || plan.seen_families.contains(&r.family)
            || plan.seen_cases.contains(&case)
            || !roster.cases.insert(case)
        {
            return Err("duplicate, unadmitted or contaminated training case");
        }
        roster.families.insert(r.family);
        let lang = language(r.language)?;
        classes[lang][r.label as usize] = true;
        if let Some(target) = r.target {
            if target == Hypothesis::Unresolved
                || !plan.proposals.iter().any(|p| p.hypothesis == target)
            {
                return Err("unplanned diagnosis target");
            }
            targeted = true;
        }
    }
    if !targeted || !classes.iter().flatten().all(|v| *v) {
        return Err("missing targeted or bilingual class coverage");
    }
    Ok(roster)
}

fn language(d: Domain) -> Result<usize, &'static str> {
    match d {
        Domain::English => Ok(0),
        Domain::French => Ok(1),
        _ => Err("unsupported training language"),
    }
}

fn exam_roster(
    plan: &Plan,
    train: &Roster,
    expected: Digest,
    rows: &[ExamRow<'_>],
) -> Result<(), &'static str> {
    if rows.is_empty() || rows.len() > MAX_REVIEW_ROWS {
        return Err("examination row budget");
    }
    text_budget(rows.iter().map(|r| (r.premise, r.hypothesis)))?;
    if expected == Digest::ZERO || cohort_pin(rows.len(), rows.iter().map(|r| r.case)) != expected {
        return Err("examination roster pin");
    }
    let mut seen = BTreeSet::new();
    let mut classes = [[false; 3]; 2];
    for r in rows {
        let c = r.case;
        if c.family == Digest::ZERO
            || c.case != case_id(r.premise, r.hypothesis)
            || !seen.insert(c.case)
            || plan.seen_families.contains(&c.family)
            || plan.seen_cases.contains(&c.case)
            || train.families.contains(&c.family)
            || train.cases.contains(&c.case)
        {
            return Err("unpaired or contaminated examination");
        }
        classes[language(c.language)?][c.label as usize] = true;
    }
    if !classes.iter().flatten().all(|v| *v) {
        return Err("incomplete examination cohort");
    }
    Ok(())
}

/// Preflight split separation before any fitting. Pins are supplied by the
/// trusted operator/examiner, not generated by the model to authorize itself.
/// Family completeness and prior historical exposure still require external review.
pub fn preflight(
    plan: &Plan,
    expected_plan: Digest,
    train_pin: Digest,
    train: &[TrainRow<'_>],
    exam_pin: Digest,
    exam: &[ExamRow<'_>],
) -> Result<(), &'static str> {
    if expected_plan == Digest::ZERO || expected_plan != plan.id {
        return Err("plan pin");
    }
    let roster = train_roster(plan, train_pin, train)?;
    exam_roster(plan, &roster, exam_pin, exam)
}

/// Ephemeral candidate, not an accepted model, certificate or store transaction.
pub struct Fitted {
    plan: Digest,
    training: Digest,
    roster: Roster,
    revision: Revision,
    bytes: Vec<u8>,
}
impl Fitted {
    pub fn revision(&self) -> Revision {
        self.revision
    }
    pub fn checkpoint(&self) -> &[u8] {
        &self.bytes
    }
    pub fn training(&self) -> Digest {
        self.training
    }
}

/// Actual native anchor training (not an imitation or a G25 bank update).
/// This function has no access to examination texts or labels.
pub fn fit_candidate(
    plan: &Plan,
    expected_plan: Digest,
    reference: &[u8],
    bank: &Bank,
    expected_train: Digest,
    rows: &[TrainRow<'_>],
    cancelled: impl Fn() -> bool,
) -> Result<Fitted, &'static str> {
    if cancelled()
        || expected_plan == Digest::ZERO
        || plan.id != expected_plan
        || reference.len() != TRIAL_BYTES
        || Digest::of(reference) != plan.revision.checkpoint
        || bank.revision() != plan.revision.bank_revision
    {
        return Err("cancelled or unbound frozen reference");
    }
    let roster = train_roster(plan, expected_train, rows)?;
    let parent = restore(reference, plan.revision.checkpoint)?;
    let mut tutor = parent.tutor();
    for row in rows {
        if cancelled() {
            return Err("cancelled");
        }
        tutor.teach(
            language(row.language)?,
            row.premise,
            row.hypothesis,
            row.label as usize,
        )?;
    }
    if cancelled() {
        return Err("cancelled");
    }
    let bytes = tutor.freeze()?;
    let pin = Digest::of(&bytes);
    if cancelled() || pin == plan.revision.checkpoint {
        return Err("cancelled or unchanged candidate");
    }
    let _reload = restore(&bytes, pin)?;
    Ok(Fitted {
        plan: plan.id,
        training: expected_train,
        roster,
        revision: Revision {
            checkpoint: pin,
            ..plan.revision
        },
        bytes,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct ExamAdmission {
    pub pin: Digest,
    pub limit: usize,
}

/// Run the same real progressive model on the same independent texts with
/// the frozen reference and candidate anchors, identical G25 bank/limit.
/// Never exports per-case examination labels to the planner or learner.
pub fn examine_candidate(
    plan: &Plan,
    reference: &[u8],
    bank: &Bank,
    fitted: &Fitted,
    admission: ExamAdmission,
    rows: &[ExamRow<'_>],
    cancelled: impl Fn() -> bool,
) -> Result<Assessment, &'static str> {
    if cancelled()
        || fitted.plan != plan.id
        || Digest::of(reference) != plan.revision.checkpoint
        || bank.revision() != plan.revision.bank_revision
    {
        return Err("cancelled or unbound examination reference");
    }
    exam_roster(plan, &fitted.roster, admission.pin, rows)?;
    let parent = restore(reference, plan.revision.checkpoint)?;
    let candidate = restore(&fitted.bytes, fitted.revision.checkpoint)?;
    let mut observations = Vec::with_capacity(rows.len());
    for r in rows {
        if cancelled() {
            return Err("cancelled");
        }
        observations.push(HeldOutRow {
            case: r.case,
            reference: NativeObservation::observe(
                &parent,
                bank,
                plan.revision,
                r.premise,
                r.hypothesis,
                admission.limit,
            )?,
            candidate: NativeObservation::observe(
                &candidate,
                bank,
                fitted.revision,
                r.premise,
                r.hypothesis,
                admission.limit,
            )?,
        });
    }
    if cancelled() {
        return Err("cancelled");
    }
    assess(
        plan,
        plan.id,
        fitted.revision,
        &fitted.roster.families,
        admission.pin,
        &observations,
    )
}
