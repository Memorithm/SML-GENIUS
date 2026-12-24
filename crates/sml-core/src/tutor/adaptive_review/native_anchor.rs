//! AL4 native anchor adapter: real AL2 fits and four-arm native POSIT
//! inference. Host-owned, isolated candidate only; the expert bank is frozen.
use super::{cohort_pin, Admission, Case, Change, Decision, Lineage, Observation, Snapshot, Trial};
use crate::{
    posit::nli::progressive::{Arm, Bank},
    tutor::{
        agentic_learning::{
            case_id,
            connected::{fit_candidate, preflight, ExamRow, Fitted, TrainRow},
            Plan,
        },
        domain::Domain,
        hash::{Canonical, Digest},
        posit_nli::{progressive::STAGES, restore},
    },
};
use std::collections::{BTreeMap, BTreeSet};

/// Trusted host supplies the exact independent training and exam receipts.
/// `exposed_*` includes prior examinations, not merely current TRAIN.
pub struct NativeAdmission<'a> {
    pub plan: Digest,
    pub candidate_train: Digest,
    pub control_train: Digest,
    pub examination: Digest,
    pub limit: usize,
    pub exposed_families: &'a BTreeSet<Digest>,
    /// Native AL1 case identities, not arbitrary serialized input hashes.
    pub exposed_cases: &'a BTreeSet<Digest>,
}

pub struct NativeResult {
    pub decision: Decision,
    /// Only accepted experimental bytes, not a certificate or serving writer.
    pub candidate: Option<Fitted>,
    pub training_rows_per_arm: usize,
}

pub struct NativeTrial<'a> {
    pub plan: &'a Plan,
    pub reference: &'a [u8],
    pub bank: &'a Bank,
    pub train: &'a [TrainRow<'a>],
    pub control: &'a [TrainRow<'a>],
    pub exam: &'a [ExamRow<'a>],
    pub admission: NativeAdmission<'a>,
}

/// Freeze the same route budget and native inference protocol in all arms.
/// The operation proxy is selected expert count, not FLOPs or wall time.
pub fn fit_and_qualify(
    lineage: &mut Lineage,
    trial: NativeTrial<'_>,
    cancelled: impl Fn() -> bool,
) -> Result<NativeResult, &'static str> {
    let NativeTrial {
        plan,
        reference,
        bank,
        train,
        control,
        exam,
        admission,
    } = trial;
    let parent = Snapshot {
        weights: reference,
        links: &[],
    };
    if cancelled()
        || parent.identity(lineage.limits)? != lineage.current()
        || lineage.rounds >= lineage.limits.rounds
        || !STAGES.contains(&admission.limit)
        || admission.limit > bank.count()
        || admission.limit as u64 > lineage.limits.operations_per_case
        || exam.len() > lineage.limits.rows
        || train.len() != control.len()
    {
        return Err("unbound native trial or budget");
    }
    preflight(
        plan,
        admission.plan,
        admission.candidate_train,
        train,
        admission.examination,
        exam,
    )?;
    preflight(
        plan,
        admission.plan,
        admission.control_train,
        control,
        admission.examination,
        exam,
    )?;
    let train_cases: BTreeSet<_> = train
        .iter()
        .map(|r| case_id(r.premise, r.hypothesis))
        .collect();
    let train_families: BTreeSet<_> = train.iter().map(|r| r.family).collect();
    let profile = |rows: &[TrainRow<'_>]| {
        let mut counts = [0usize; 6];
        for row in rows {
            let language = usize::from(row.language == Domain::French);
            counts[3 * language + row.label as usize] += 1;
        }
        counts
    };
    if profile(train) != profile(control)
        || control.iter().any(|r| {
            train_families.contains(&r.family)
                || train_cases.contains(&case_id(r.premise, r.hypothesis))
        })
    {
        return Err("unmatched or overlapping training control");
    }
    // A previous independent exam is not an acquisition set.
    if train.iter().chain(control).any(|r| {
        lineage.seen_families.contains(&r.family)
            || lineage
                .seen_cases
                .contains(&Digest::of(&case_id(r.premise, r.hypothesis).0))
    }) {
        return Err("training overlaps a consumed examination");
    }
    let inputs: Vec<_> = exam.iter().map(|r| r.case.case.0).collect();
    let cases: Vec<_> = exam
        .iter()
        .zip(&inputs)
        .map(|(r, id)| Case {
            input: id,
            family: r.case.family,
            language: u8::from(r.case.language == Domain::English),
            expected: r.case.label as u8,
        })
        .collect();
    let exposed_cases: BTreeSet<_> = admission
        .exposed_cases
        .iter()
        .map(|r| Digest::of(&r.0))
        .collect();
    if cases.iter().any(|r| {
        let id = Digest::of(r.input);
        exposed_cases.contains(&id)
            || lineage.seen_cases.contains(&id)
            || admission.exposed_families.contains(&r.family)
            || lineage.seen_families.contains(&r.family)
    }) {
        return Err("previously exposed independent examination");
    }
    let fitted = fit_candidate(
        plan,
        admission.plan,
        reference,
        bank,
        admission.candidate_train,
        train,
        &cancelled,
    )?;
    let comparator = fit_candidate(
        plan,
        admission.plan,
        reference,
        bank,
        admission.control_train,
        control,
        &cancelled,
    )?;
    let native_candidate = Snapshot {
        weights: fitted.checkpoint(),
        links: &[],
    };
    let native_control = Snapshot {
        weights: comparator.checkpoint(),
        links: &[],
    };
    let pins = [
        parent.identity(lineage.limits)?,
        native_candidate.identity(lineage.limits)?,
        native_control.identity(lineage.limits)?,
        parent.identity(lineage.limits)?,
    ];
    let models = [
        restore(reference, pins[0].weights)?,
        restore(fitted.checkpoint(), pins[1].weights)?,
        restore(comparator.checkpoint(), pins[2].weights)?,
        restore(reference, pins[3].weights)?,
    ];
    let mut evaluator = Canonical::new("SML_AL4_NATIVE_ANCHOR_V1");
    evaluator
        .digest(&plan.revision().inference_protocol)
        .digest(&bank.revision())
        .u64(admission.limit as u64);
    let evaluator = evaluator.finish();
    let roster: BTreeMap<_, _> = exam.iter().map(|r| (r.case.case.0, r)).collect();
    let mut arm = 0usize;
    let decision = lineage.qualify_inner(
        Trial {
            parent,
            candidate: native_candidate,
            control: native_control,
            change: Change::Weights,
            admission: Admission {
                parent: pins[0],
                exam: cohort_pin(&cases),
                evaluator,
                independent_control: pins[2],
                exposed_families: admission.exposed_families,
                exposed_cases: &exposed_cases,
            },
        },
        &cases,
        |_, input| {
            let id: [u8; 32] = input.try_into().map_err(|_| "native input identity")?;
            let row = roster.get(&id).ok_or("unbound native exam row")?;
            let i = arm % 4;
            arm += 1;
            let prediction = models[i].predict_progressive(
                row.premise,
                row.hypothesis,
                bank,
                admission.limit,
                Arm::Full,
            )?;
            Ok(Observation {
                snapshot: pins[i],
                evaluator,
                case: Digest::of(input),
                prediction: prediction.class,
                operations: prediction.units.len() as u64,
            })
        },
        cancelled,
        true,
    )?;
    Ok(NativeResult {
        candidate: decision.accepted_in_sandbox.then_some(fitted),
        decision,
        training_rows_per_arm: train.len(),
    })
}
