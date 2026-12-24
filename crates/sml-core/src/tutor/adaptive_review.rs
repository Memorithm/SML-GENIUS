//! AL4 contract: bounded automatic selection of a sandbox checkpoint or one
//! expert connection. The trusted examiner owns labels, runner and cohort;
//! this module never grants a capability or mutates a serving model.
use crate::tutor::hash::{Canonical, Digest};
use std::collections::BTreeSet;

pub mod native_anchor;

const UNITS: u32 = 25_000;
const MAX_ROWS: usize = 100_000;
const MAX_LINKS: usize = 1_000_000;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Link {
    pub from: u32,
    pub to: u32,
}
impl Link {
    fn valid(self) -> bool {
        self.from < UNITS && self.to < UNITS && self.from != self.to
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub weights: Digest,
    pub graph: Digest,
}

#[derive(Clone, Copy)]
pub struct Snapshot<'a> {
    pub weights: &'a [u8],
    pub links: &'a [Link],
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub rounds: usize,
    pub rows: usize,
    pub weight_bytes: usize,
    pub changed_bytes: usize,
    pub links: usize,
    pub operations_per_case: u64,
    pub min_gain: usize,
    pub min_families_per_language: usize,
}
impl Limits {
    fn valid(self) -> bool {
        (1..=64).contains(&self.rounds)
            && (1..=MAX_ROWS).contains(&self.rows)
            && self.weight_bytes > 0
            && (1..=self.weight_bytes).contains(&self.changed_bytes)
            && (1..=MAX_LINKS).contains(&self.links)
            && self.operations_per_case > 0
            && (1..=self.rows).contains(&self.min_gain)
            && (1..=self.rows).contains(&self.min_families_per_language)
    }
}

impl Snapshot<'_> {
    fn identity(self, limits: Limits) -> Result<Identity, &'static str> {
        if self.weights.is_empty()
            || self.weights.len() > limits.weight_bytes
            || self.links.len() > limits.links
            || self.links.iter().any(|e| !e.valid())
            || self.links.windows(2).any(|p| p[0] >= p[1])
        {
            return Err("invalid snapshot or budget");
        }
        let mut c = Canonical::new("SML_AL4_GRAPH_V1");
        c.u64(self.links.len() as u64);
        for e in self.links {
            c.u64(e.from.into()).u64(e.to.into());
        }
        Ok(Identity {
            weights: Digest::of(self.weights),
            graph: c.finish(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Weights,
    Link(Link),
}

fn plus_one(base: &[Link], candidate: &[Link]) -> Option<Link> {
    if candidate.len() != base.len().checked_add(1)? {
        return None;
    }
    let mut i = 0;
    let mut added = None;
    for e in candidate {
        if base.get(i) == Some(e) {
            i += 1;
        } else if added.replace(*e).is_some() {
            return None;
        }
    }
    if i == base.len() {
        added
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Case<'a> {
    pub input: &'a [u8],
    pub family: Digest,
    pub language: u8, // 0 French, 1 English
    pub expected: u8, // independently adjudicated class
}

pub fn cohort_pin(cases: &[Case<'_>]) -> Digest {
    let mut c = Canonical::new("SML_AL4_HELDOUT_V1");
    c.u64(cases.len() as u64);
    for r in cases {
        c.digest(&Digest::of(r.input))
            .digest(&r.family)
            .u64(r.language.into())
            .u64(r.expected.into());
    }
    c.finish()
}

#[derive(Clone, Copy, Debug)]
pub struct Admission<'a> {
    // All pins and family exclusions originate from the trusted examiner,
    // not from the candidate or any model-authored tool output.
    pub parent: Identity,
    pub exam: Digest,
    pub evaluator: Digest,
    pub independent_control: Identity,
    pub exposed_families: &'a BTreeSet<Digest>,
    pub exposed_cases: &'a BTreeSet<Digest>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Observation {
    pub snapshot: Identity,
    pub evaluator: Digest,
    pub case: Digest,
    pub prediction: u8,
    pub operations: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Decision {
    pub accepted_in_sandbox: bool,
    pub parent: Identity,
    pub candidate: Identity,
    pub gains: [usize; 2],
    pub losses: [usize; 2],
    pub control_gains: [usize; 2],
    pub control_losses: [usize; 2],
    pub changed_bytes: usize,
    pub control_changed_bytes: usize,
}

// Owns a bounded experimental lineage, not serving weights. The caller must
// persist the consumed cohort and family receipts before starting a new
// process. A digest is identity, not authentication.
pub struct Lineage {
    current: Identity,
    limits: Limits,
    rounds: usize,
    seen_exams: BTreeSet<Digest>,
    seen_families: BTreeSet<Digest>,
    seen_cases: BTreeSet<Digest>,
}

impl Lineage {
    pub fn new(parent: Snapshot<'_>, limits: Limits) -> Result<Self, &'static str> {
        if !limits.valid() {
            return Err("invalid limits");
        }
        Ok(Self {
            current: parent.identity(limits)?,
            limits,
            rounds: 0,
            seen_exams: BTreeSet::new(),
            seen_families: BTreeSet::new(),
            seen_cases: BTreeSet::new(),
        })
    }
    pub fn current(&self) -> Identity {
        self.current
    }

    /// The caller loads and restores actual native artifacts, executes the
    /// frozen model entry point, and reports bounded measurements. It is not
    /// legitimate to let the learner implement this callback or read labels.
    /// No label is passed as an evaluator input.
    pub fn qualify(
        &mut self,
        trial: Trial<'_>,
        cases: &[Case<'_>],
        mut evaluate: impl FnMut(Snapshot<'_>, &[u8]) -> Result<Observation, &'static str>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Decision, &'static str> {
        self.qualify_inner(trial, cases, &mut evaluate, cancelled, false)
    }

    // Only the native fitter adapter can attest equal training work rather
    // than forcing unrelated learned checkpoints to change the same bytes.
    fn qualify_inner(
        &mut self,
        trial: Trial<'_>,
        cases: &[Case<'_>],
        mut evaluate: impl FnMut(Snapshot<'_>, &[u8]) -> Result<Observation, &'static str>,
        cancelled: impl Fn() -> bool,
        matched_training: bool,
    ) -> Result<Decision, &'static str> {
        let Trial {
            parent,
            candidate,
            control,
            change,
            admission,
        } = trial;
        let l = self.limits;
        let par = parent.identity(l)?;
        let cand = candidate.identity(l)?;
        let ctrl = control.identity(l)?;
        if cancelled()
            || self.rounds >= l.rounds
            || par != self.current
            || par != admission.parent
            || ctrl != admission.independent_control
            || admission.evaluator == Digest::ZERO
            || admission.exam == Digest::ZERO
            || self.seen_exams.contains(&admission.exam)
            || cases.is_empty()
            || cases.len() > l.rows
        {
            return Err("unadmitted trial");
        }
        let (changed_bytes, control_changed_bytes) = match change {
            Change::Weights => {
                if parent.links != candidate.links
                    || parent.links != control.links
                    || parent.weights.len() != candidate.weights.len()
                    || parent.weights.len() != control.weights.len()
                {
                    return Err("mixed mutation");
                }
                let changes =
                    |x: &[u8]| parent.weights.iter().zip(x).filter(|(a, b)| a != b).count();
                let n = changes(candidate.weights);
                let control_n = changes(control.weights);
                if n == 0
                    || n > l.changed_bytes
                    || control_n == 0
                    || control_n > l.changed_bytes
                    || (!matched_training && control_n != n)
                    || ctrl == cand
                {
                    return Err("unmatched weight change");
                }
                (n, control_n)
            }
            Change::Link(edge) => {
                if par.weights != cand.weights
                    || par.weights != ctrl.weights
                    || plus_one(parent.links, candidate.links) != Some(edge)
                    || plus_one(parent.links, control.links).is_none()
                    || ctrl == cand
                {
                    return Err("unmatched graph change");
                }
                (0, 0)
            }
        };
        let mut seen = BTreeSet::new();
        let mut groups = [BTreeSet::new(), BTreeSet::new()];
        for r in cases {
            let id = Digest::of(r.input);
            if r.input.is_empty()
                || r.input.len() > 16 * 1024
                || r.language > 1
                || r.expected > 2
                || r.family == Digest::ZERO
                || !seen.insert(id)
                || admission.exposed_cases.contains(&id)
                || self.seen_cases.contains(&id)
                || admission.exposed_families.contains(&r.family)
                || self.seen_families.contains(&r.family)
            {
                return Err("contaminated or malformed heldout");
            }
            groups[r.language as usize].insert(r.family);
        }
        if groups.iter().any(|g| g.len() < l.min_families_per_language)
            || cohort_pin(cases) != admission.exam
        {
            return Err("unbound cohort or insufficient independent families");
        }
        // Consume an independent cohort even if execution fails or is cancelled.
        self.rounds += 1;
        self.seen_exams.insert(admission.exam);
        self.seen_cases.extend(seen);
        for group in groups {
            self.seen_families.extend(group);
        }
        let mut decision = Decision {
            accepted_in_sandbox: false,
            parent: par,
            candidate: cand,
            gains: [0; 2],
            losses: [0; 2],
            control_gains: [0; 2],
            control_losses: [0; 2],
            changed_bytes,
            control_changed_bytes,
        };
        for r in cases {
            let id = Digest::of(r.input);
            let mut prediction = [0; 4];
            // Fourth arm restores the exact parent (ablation/rollback).
            for (i, (snap, pin)) in [
                (parent, par),
                (candidate, cand),
                (control, ctrl),
                (parent, par),
            ]
            .into_iter()
            .enumerate()
            {
                if cancelled() {
                    return Err("cancelled");
                }
                let o = evaluate(snap, r.input)?;
                if o.snapshot != pin
                    || o.evaluator != admission.evaluator
                    || o.case != id
                    || o.prediction > 2
                    || o.operations > l.operations_per_case
                {
                    return Err("unbound or overbudget observation");
                }
                prediction[i] = o.prediction;
            }
            if prediction[0] != prediction[3] {
                return Err("parent ablation mismatch");
            }
            let j = r.language as usize;
            let good = prediction.map(|p| p == r.expected);
            decision.gains[j] += usize::from(!good[0] && good[1]);
            decision.losses[j] += usize::from(good[0] && !good[1]);
            decision.control_gains[j] += usize::from(!good[2] && good[1]);
            decision.control_losses[j] += usize::from(good[2] && !good[1]);
        }
        if cancelled() {
            return Err("cancelled");
        }
        if decision.losses == [0; 2]
            && decision.control_losses == [0; 2]
            && decision.gains.iter().sum::<usize>() >= l.min_gain
            && decision.control_gains.iter().sum::<usize>() >= l.min_gain
        {
            decision.accepted_in_sandbox = true;
            self.current = cand;
        }
        Ok(decision)
    }
}

pub struct Trial<'a> {
    pub parent: Snapshot<'a>,
    pub candidate: Snapshot<'a>,
    pub control: Snapshot<'a>,
    pub change: Change,
    pub admission: Admission<'a>,
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: [u8; 3] = [1, 2, 3];
    const CAND: [u8; 3] = [1, 9, 3];
    const CTRL: [u8; 3] = [1, 8, 3];
    const GRAPH: [Link; 1] = [Link { from: 0, to: 1 }];
    const CAND_GRAPH: [Link; 2] = [GRAPH[0], Link { from: 1, to: 2 }];
    const CTRL_GRAPH: [Link; 2] = [GRAPH[0], Link { from: 1, to: 3 }];
    fn limits() -> Limits {
        Limits {
            rounds: 2,
            rows: 8,
            weight_bytes: 32,
            changed_bytes: 1,
            links: 4,
            operations_per_case: 10,
            min_gain: 1,
            min_families_per_language: 1,
        }
    }
    fn snap<'a>(weights: &'a [u8], links: &'a [Link]) -> Snapshot<'a> {
        Snapshot { weights, links }
    }
    fn cases() -> [Case<'static>; 4] {
        [
            Case {
                input: b"fr gain",
                family: Digest::of(b"family-fr-a"),
                language: 0,
                expected: 0,
            },
            Case {
                input: b"en stable",
                family: Digest::of(b"family-en"),
                language: 1,
                expected: 1,
            },
            Case {
                input: b"fr stable",
                family: Digest::of(b"family-fr-b"),
                language: 0,
                expected: 2,
            },
            Case {
                input: b"en gain",
                family: Digest::of(b"family-en-b"),
                language: 1,
                expected: 0,
            },
        ]
    }
    fn trial<'a>(
        parent: Snapshot<'a>,
        candidate: Snapshot<'a>,
        control: Snapshot<'a>,
        change: Change,
        data: &[Case<'_>],
        exposed: &'a BTreeSet<Digest>,
    ) -> Trial<'a> {
        Trial {
            parent,
            candidate,
            control,
            change,
            admission: Admission {
                parent: parent.identity(limits()).unwrap(),
                exam: cohort_pin(data),
                evaluator: Digest::of(b"independent examiner"),
                independent_control: control.identity(limits()).unwrap(),
                exposed_families: exposed,
                exposed_cases: exposed,
            },
        }
    }
    fn predict(s: Snapshot<'_>, input: &[u8], regression: bool) -> Observation {
        let is_candidate = s.weights == CAND || s.links == CAND_GRAPH;
        let prediction = match input {
            b"fr gain" | b"en gain" => {
                if is_candidate {
                    0
                } else {
                    1
                }
            }
            b"fr stable" => {
                if is_candidate && regression {
                    0
                } else {
                    2
                }
            }
            _ => 1,
        };
        Observation {
            snapshot: s.identity(limits()).unwrap(),
            evaluator: Digest::of(b"independent examiner"),
            case: Digest::of(input),
            prediction,
            operations: 4,
        }
    }
    #[test]
    fn auto_accept_weights_with_fresh_exam_and_keep_parent_immutable() {
        let parent = snap(&BASE, &GRAPH);
        let candidate = snap(&CAND, &GRAPH);
        let control = snap(&CTRL, &GRAPH);
        let cases = cases();
        let excluded = BTreeSet::new();
        let mut lineage = Lineage::new(parent, limits()).unwrap();
        let t = trial(
            parent,
            candidate,
            control,
            Change::Weights,
            &cases,
            &excluded,
        );
        let mut calls = 0;
        let d = lineage
            .qualify(
                t,
                &cases,
                |s, i| {
                    calls += 1;
                    Ok(predict(s, i, false))
                },
                || false,
            )
            .unwrap();
        assert_eq!(calls, 16);
        assert!(d.accepted_in_sandbox);
        assert_eq!(d.gains, [1, 1]);
        assert_eq!(d.losses, [0; 2]);
        assert_eq!(d.changed_bytes, 1);
        assert_eq!(lineage.current(), candidate.identity(limits()).unwrap());
        assert_eq!(parent.weights, BASE);
        // Old parent cannot be used after selection.
        assert!(lineage
            .qualify(
                trial(
                    parent,
                    candidate,
                    control,
                    Change::Weights,
                    &cases,
                    &excluded
                ),
                &cases,
                |_, _| panic!("stale parent"),
                || false
            )
            .is_err());
    }
    #[test]
    fn candidate_link_can_be_retained_without_changing_weights() {
        let parent = snap(&BASE, &GRAPH);
        let candidate = snap(&BASE, &CAND_GRAPH);
        let control = snap(&BASE, &CTRL_GRAPH);
        let cases = cases();
        let excluded = BTreeSet::new();
        let mut lineage = Lineage::new(parent, limits()).unwrap();
        let d = lineage
            .qualify(
                trial(
                    parent,
                    candidate,
                    control,
                    Change::Link(CAND_GRAPH[1]),
                    &cases,
                    &excluded,
                ),
                &cases,
                |s, i| Ok(predict(s, i, false)),
                || false,
            )
            .unwrap();
        assert!(d.accepted_in_sandbox);
        assert_eq!(d.changed_bytes, 0);
        assert_eq!(d.parent.weights, d.candidate.weights);
    }
    #[test]
    fn reject_regression_despite_net_gain_and_consume_exam() {
        let parent = snap(&BASE, &GRAPH);
        let candidate = snap(&CAND, &GRAPH);
        let control = snap(&CTRL, &GRAPH);
        let cases = cases();
        let excluded = BTreeSet::new();
        let mut lineage = Lineage::new(parent, limits()).unwrap();
        let d = lineage
            .qualify(
                trial(
                    parent,
                    candidate,
                    control,
                    Change::Weights,
                    &cases,
                    &excluded,
                ),
                &cases,
                |s, i| Ok(predict(s, i, true)),
                || false,
            )
            .unwrap();
        assert_eq!(d.gains, [1, 1]);
        assert_eq!(d.losses, [1, 0]);
        assert!(!d.accepted_in_sandbox);
        assert_eq!(lineage.current(), parent.identity(limits()).unwrap());
        assert!(lineage
            .qualify(
                trial(
                    parent,
                    candidate,
                    control,
                    Change::Weights,
                    &cases,
                    &excluded
                ),
                &cases,
                |_, _| panic!("exam reused"),
                || false
            )
            .is_err());
    }
    #[test]
    fn reject_control_equivalence_and_mixed_mutation() {
        let parent = snap(&BASE, &GRAPH);
        let candidate = snap(&CAND, &GRAPH);
        let control = snap(&CTRL, &GRAPH);
        let cases = cases();
        let excluded = BTreeSet::new();
        let mut lineage = Lineage::new(parent, limits()).unwrap();
        let mixed = snap(&CAND, &CAND_GRAPH);
        assert!(lineage
            .qualify(
                trial(parent, mixed, control, Change::Weights, &cases, &excluded),
                &cases,
                |_, _| panic!("mixed mutation"),
                || false
            )
            .is_err());
        let d = lineage
            .qualify(
                trial(
                    parent,
                    candidate,
                    control,
                    Change::Weights,
                    &cases,
                    &excluded,
                ),
                &cases,
                |s, i| {
                    let mut o = predict(s, i, false);
                    if s.weights == CTRL && i.ends_with(b"gain") {
                        o.prediction = 0;
                    }
                    Ok(o)
                },
                || false,
            )
            .unwrap();
        assert!(!d.accepted_in_sandbox);
        assert_eq!(d.control_gains, [0; 2]);
    }
    #[test]
    fn reject_leakage_wrong_receipts_and_overbudget() {
        let parent = snap(&BASE, &GRAPH);
        let candidate = snap(&CAND, &GRAPH);
        let control = snap(&CTRL, &GRAPH);
        let cases = cases();
        let excluded = BTreeSet::from([cases[0].family]);
        let mut lineage = Lineage::new(parent, limits()).unwrap();
        assert!(lineage
            .qualify(
                trial(
                    parent,
                    candidate,
                    control,
                    Change::Weights,
                    &cases,
                    &excluded
                ),
                &cases,
                |_, _| panic!("leaked"),
                || false
            )
            .is_err());
        let excluded = BTreeSet::new();
        let mut t = trial(
            parent,
            candidate,
            control,
            Change::Weights,
            &cases,
            &excluded,
        );
        t.admission.exam = Digest::of(b"wrong cohort");
        assert!(lineage
            .qualify(t, &cases, |_, _| panic!("wrong pin"), || false)
            .is_err());
        for corrupt in [0, 1, 2, 3] {
            let mut l = Lineage::new(parent, limits()).unwrap();
            assert!(l
                .qualify(
                    trial(
                        parent,
                        candidate,
                        control,
                        Change::Weights,
                        &cases,
                        &excluded
                    ),
                    &cases,
                    |s, i| {
                        let mut o = predict(s, i, false);
                        match corrupt {
                            0 => o.snapshot = candidate.identity(limits()).unwrap(),
                            1 => o.evaluator = Digest::ZERO,
                            2 => o.case = Digest::ZERO,
                            _ => o.operations = 11,
                        };
                        Ok(o)
                    },
                    || false
                )
                .is_err());
            assert_eq!(l.current(), parent.identity(limits()).unwrap());
            assert!(l
                .qualify(
                    trial(
                        parent,
                        candidate,
                        control,
                        Change::Weights,
                        &cases,
                        &excluded
                    ),
                    &cases,
                    |_, _| panic!("retry"),
                    || false
                )
                .is_err());
        }
    }
    #[test]
    fn ablation_mismatch_and_cancel_cannot_change_parent() {
        let parent = snap(&BASE, &GRAPH);
        let candidate = snap(&CAND, &GRAPH);
        let control = snap(&CTRL, &GRAPH);
        let cases = cases();
        let excluded = BTreeSet::new();
        let mut lineage = Lineage::new(parent, limits()).unwrap();
        let mut calls = 0;
        assert!(lineage
            .qualify(
                trial(
                    parent,
                    candidate,
                    control,
                    Change::Weights,
                    &cases,
                    &excluded
                ),
                &cases,
                |s, i| {
                    calls += 1;
                    let mut o = predict(s, i, false);
                    if calls == 4 {
                        o.prediction = 2;
                    }
                    Ok(o)
                },
                || false
            )
            .is_err());
        assert_eq!(lineage.current(), parent.identity(limits()).unwrap());
        let mut lineage = Lineage::new(parent, limits()).unwrap();
        assert!(lineage
            .qualify(
                trial(
                    parent,
                    candidate,
                    control,
                    Change::Weights,
                    &cases,
                    &excluded
                ),
                &cases,
                |_, _| panic!("cancelled"),
                || true
            )
            .is_err());
        assert_eq!(lineage.current(), parent.identity(limits()).unwrap());
    }
}
