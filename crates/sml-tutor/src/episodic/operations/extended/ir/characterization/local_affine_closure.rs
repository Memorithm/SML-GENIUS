//! Source-linked affine closure of the independent local relation reader.
//! This is an opt-in diagnostic. All source clauses must be accounted for;
//! arithmetic uniqueness is conditional on the exact named-entity binding.
use super::super::super::super::number::N;
use super::super::problem::{
    proof_wire, Certificate, Domain, Evidence, Problem, ProblemError, Relation, Term, Variable,
};
use super::{
    action, name_prefix, object, quantity, read_sentence, words, LocalCertificate, Scope, W,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
#[path = "source_affine_program.rs"]
pub(super) mod symbolic;
use symbolic::{CueKind, Formula, SourceProgram, SourceRow};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    UnsupportedGoal,
    UnreadClause,
    ContextRequired,
    IncompatibleFrame,
    BudgetExhausted,
    UnboundGoal,
    ConditionalAlgebraError,
    UniqueWithinClosedFragment,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalFailure {
    QuestionBoundary,
    UnsupportedTokens,
    UnsupportedFamily,
    MissingAuxiliary,
    UnresolvedItem,
    UnresolvedOwner,
    MissingAction,
    UnsupportedAction,
    UnresolvedScope,
    AmbiguousOwners,
    OwnerBudget,
}
#[derive(Debug, Serialize)]
pub struct ClosureReport {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal_failure: Option<GoalFailure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conditional_premise: Option<Evidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distinct_frames: Option<usize>,
    pub source_clauses: usize,
    pub relations: usize,
    pub problem: Option<Problem>,
    pub certificate: Option<Certificate>,
    pub algebra_error: Option<ProblemError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_program: Option<SourceProgram>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_program_error: Option<ProblemError>,
    pub admissible: bool,
}
impl ClosureReport {
    fn new(status: Status) -> Self {
        Self {
            status,
            goal_failure: None,
            conditional_premise: None,
            distinct_frames: None,
            source_clauses: 0,
            relations: 0,
            problem: None,
            certificate: None,
            algebra_error: None,
            source_program: None,
            source_program_error: None,
            admissible: false,
        }
    }
}
#[derive(Debug)]
struct Goal<'a> {
    owners: Vec<(&'a str, N)>,
    item: &'a str,
    act: &'static str,
    evidence: Vec<Evidence>,
    premise: Option<[usize; 2]>,
}
fn source(s: &str, span: [usize; 2]) -> Option<&str> {
    s.get(span[0]..span[1])
}
fn ev(span: [usize; 2], question: bool) -> Evidence {
    Evidence {
        question,
        start: span[0],
        end: span[1],
    }
}
fn query(q: &str) -> Result<Goal<'_>, GoalFailure> {
    use GoalFailure::*;
    let q0 = q.strip_suffix('?').ok_or(QuestionBoundary)?;
    // Only an explicit conditional operator may introduce a premise here.
    // The entire prefix remains material to proof; it cannot be ignored.
    let (body, base, premise) = if let Some(prefix) = q0.strip_prefix("If ") {
        let (p, b) = prefix.rsplit_once(", ").ok_or(UnresolvedScope)?;
        if p.is_empty() || b.contains(',') {
            return Err(UnresolvedScope);
        }
        let start = 3 + p.len() + 2;
        (b, start, Some([3, 3 + p.len()]))
    } else {
        (q0, 0, None)
    };
    let t = words(body, base).ok_or(UnsupportedTokens)?;
    if !matches!(t.first().ok_or(UnsupportedFamily)?.s, "How" | "how")
        || t.get(1).ok_or(UnsupportedFamily)?.s != "many"
    {
        return Err(UnsupportedFamily);
    }
    let i = t
        .iter()
        .position(|w| matches!(w.s, "do" | "does" | "did"))
        .ok_or(MissingAuxiliary)?;
    let difference = t.get(2).ok_or(UnresolvedItem)?.s == "more";
    let item_span = object(
        t.get(if difference { 3 } else { 2 }..i)
            .ok_or(UnresolvedItem)?,
    )
    .ok_or(UnresolvedItem)?;
    let item = source(q, item_span).ok_or(UnresolvedItem)?;
    let mut pos = i + 1;
    let mut owners = vec![];
    let mut evidence = vec![ev([base, q.len()], true), ev(item_span, true)];
    loop {
        let (owner, used) =
            name_prefix(t.get(pos..).ok_or(UnresolvedOwner)?).ok_or(UnresolvedOwner)?;
        owners.push((source(q, owner).ok_or(UnresolvedOwner)?, N::ONE));
        evidence.push(ev(owner, true));
        pos += used;
        if owners.len() > 8 {
            return Err(OwnerBudget);
        }
        if t.get(pos).ok_or(MissingAction)?.s != "and" {
            break;
        }
        pos += 1;
    }
    let v = t.get(pos).ok_or(MissingAction)?;
    let tail = t.get(pos + 1..).ok_or(UnresolvedScope)?;
    evidence.push(ev(v.span, true));
    if difference {
        if owners.len() != 1 || tail.first().ok_or(UnresolvedScope)?.s != "than" {
            return Err(UnresolvedScope);
        }
        let (rhs, n) = name_prefix(tail.get(1..).ok_or(UnresolvedOwner)?).ok_or(UnresolvedOwner)?;
        if n + 1 != tail.len() {
            return Err(UnresolvedScope);
        }
        owners.push((source(q, rhs).ok_or(UnresolvedOwner)?, N::int(-1)));
        evidence.push(ev(rhs, true));
    } else if owners.len() > 1 {
        if !matches!(tail, [a] if a.s=="together")
            && !matches!(tail,[a,b] if a.s=="in" && b.s=="total")
        {
            return Err(UnresolvedScope);
        }
    } else if !tail.is_empty() {
        return Err(UnresolvedScope);
    }
    if owners.iter().map(|x| x.0).collect::<BTreeSet<_>>().len() != owners.len() {
        return Err(AmbiguousOwners);
    }
    let act = if t[i].s == "did" {
        match v.s {
            "have" => "have_past",
            "sell" => "sell_past",
            "collect" => "collect_past",
            "win" => "win_past",
            "buy" => "buy_past",
            "catch" => "catch_past",
            "plant" => "plant_past",
            "earn" => "earn_past",
            _ => return Err(UnsupportedAction),
        }
    } else {
        match v.s {
            "have" => "have_present",
            "sell" => "sell_present",
            "collect" => "collect_present",
            "win" => "win_present",
            "buy" => "buy_present",
            "catch" => "catch_present",
            "plant" => "plant_present",
            "earn" => "earn_present",
            "own" => "own_present",
            _ => return Err(UnsupportedAction),
        }
    };
    Ok(Goal {
        owners,
        item,
        act,
        evidence,
        premise,
    })
}
/// Independent exact goal review for diagnostics. A typed source frame is
/// still conditional on passage binding and a separately checked program.
pub fn review_goal(q: &str) -> Option<super::super::goal_join::Frame> {
    let g = query(q).ok()?;
    if let Some(span) = g.premise {
        let closed = read_sentence(q, 0, true).is_some_and(|cs| {
            !cs.is_empty() && cs.iter().all(|c| comparison(q, c, true).is_some())
        }) || source(q, span)
            .and_then(|body| words(body, span[0]))
            .and_then(|t| absolute(q, &t, true))
            .is_some();
        if !closed {
            return None;
        }
    }
    let base = g.evidence.first()?.start;
    let body = q.get(base..)?.strip_suffix('?')?;
    let t = words(body, base)?;
    let difference = g.owners.get(1).is_some_and(|x| x.1 == N::int(-1));
    let operator = [
        t.first()?.span[0],
        t.get(if difference { 2 } else { 1 })?.span[1],
    ];
    let span = |e: Evidence| [e.start, e.end];
    let item = span(*g.evidence.get(1)?);
    let (mut owners, action) = if difference {
        (
            vec![span(*g.evidence.get(2)?), span(*g.evidence.get(4)?)],
            span(*g.evidence.get(3)?),
        )
    } else {
        (
            g.evidence
                .get(2..2 + g.owners.len())?
                .iter()
                .copied()
                .map(span)
                .collect::<Vec<_>>(),
            span(*g.evidence.last()?),
        )
    };
    owners.sort_unstable();
    Some(super::super::goal_join::Frame {
        slots: [vec![operator], vec![item], owners, vec![action]],
        prefix: (base > 0).then_some([0, base]),
        admissible: false,
    })
}
#[derive(Debug)]
struct Claim<'a> {
    owners: Vec<(&'a str, N)>,
    item: &'a str,
    act: &'static str,
    constant: N,
    formulae: Vec<Formula>,
    constant_formula: Formula,
    evidence: Vec<Evidence>,
}
fn comparison<'a>(p: &'a str, c: &LocalCertificate, question: bool) -> Option<Claim<'a>> {
    let expected = if question {
        Scope::ConditionalPremise
    } else {
        Scope::AssertedLocal
    };
    if c.context_required
        || c.scope != expected
        || c.partitive.is_some()
        || !c.adjuncts.is_empty()
        || c.admissible
    {
        return None;
    }
    let factor = match &c.factor {
        Some(x) => N::parse(&x.value, false)?,
        None => N::ONE,
    };
    let offset = match &c.offset {
        Some(x) => N::parse(&x.value, false)?,
        None => N::ZERO,
    };
    let lhs = source(p, c.lhs)?;
    let rhs = source(p, c.rhs)?;
    if lhs == rhs {
        return None;
    }
    let owners = vec![(lhs, N::ONE), (rhs, N::ZERO.sub(factor)?)];
    let f = if let Some(cue) = &c.factor {
        let raw = source(p, cue.evidence)?;
        Formula::Source {
            evidence: ev(cue.evidence, question),
            cue: if raw.contains('%') {
                CueKind::PercentFactor
            } else {
                CueKind::Ratio
            },
            negate: true,
        }
    } else {
        Formula::MinusOne
    };
    let formulae = vec![Formula::One, f];
    let constant_formula = c
        .offset
        .as_ref()
        .map_or(Formula::Zero, |cue| Formula::Source {
            evidence: ev(cue.evidence, question),
            cue: CueKind::SignedDelta,
            negate: false,
        });
    let mut evidence = vec![
        ev(c.clause, question),
        ev(c.lhs, question),
        ev(c.rhs, question),
        ev(c.item, question),
    ];
    for cue in [c.factor.as_ref(), c.offset.as_ref()].into_iter().flatten() {
        evidence.push(ev(cue.evidence, question));
    }
    Some(Claim {
        owners,
        item: source(p, c.item)?,
        act: c.action,
        constant: offset,
        formulae,
        constant_formula,
        evidence,
    })
}
fn absolute<'a>(p: &'a str, t: &[W<'_>], question: bool) -> Option<Claim<'a>> {
    // All owners must be explicit, distinct and connected by "and".
    // Multiple owners require the explicit "in total" marker.
    let mut owners = vec![];
    let mut pos = 0;
    let mut evidence = vec![ev([t.first()?.span[0], t.last()?.span[1]], question)];
    loop {
        let (span, n) = name_prefix(t.get(pos..)?)?;
        owners.push((source(p, span)?, N::ONE));
        evidence.push(ev(span, question));
        pos += n;
        if owners.len() > 8 {
            return None;
        }
        if t.get(pos)?.s != "and" {
            break;
        }
        pos += 1;
    }
    let act = action(t.get(pos)?.s)?;
    let n = quantity(*t.get(pos + 1)?)?;
    if n < N::ZERO || n.rational_pair().1 != 1 {
        return None;
    }
    let tail = t.get(pos + 2..)?;
    let total =
        tail.len() >= 2 && tail[tail.len() - 2].s == "in" && tail[tail.len() - 1].s == "total";
    if owners.len() > 1 && !total {
        return None;
    }
    let noun = if total { &tail[..tail.len() - 2] } else { tail };
    let item_span = object(noun)?;
    let item = source(p, item_span)?;
    evidence.extend([
        ev(item_span, question),
        ev(t.get(pos)?.span, question),
        ev(t.get(pos + 1)?.span, question),
    ]);
    if owners.iter().map(|x| x.0).collect::<BTreeSet<_>>().len() != owners.len() {
        return None;
    }
    let formulae = vec![Formula::One; owners.len()];
    let constant_formula = Formula::Source {
        evidence: ev(t.get(pos + 1)?.span, question),
        cue: CueKind::Quantity,
        negate: false,
    };
    Some(Claim {
        owners,
        item,
        act,
        constant: n,
        formulae,
        constant_formula,
        evidence,
    })
}
/// Compose closed source relations as exact affine rows. The arithmetic
/// verifier separately substitutes all rows and the target certificate.
/// This does not certify external identity or linguistic scope.
pub fn inspect(q: &str, p: &str) -> ClosureReport {
    let mut r = ClosureReport::new(Status::UnsupportedGoal);
    if q.len() > 2048 || p.len() > 16384 {
        r.status = Status::BudgetExhausted;
        return r;
    }
    let goal = match query(q) {
        Ok(g) => g,
        Err(reason) => {
            r.goal_failure = Some(reason);
            return r;
        }
    };
    let mut start = 0;
    let mut claims = vec![];
    for (i, c) in p.char_indices() {
        let end = i + c.len_utf8();
        if c != '.' || p[end..].chars().next().is_some_and(|x| !x.is_whitespace()) {
            continue;
        }
        r.source_clauses += 1;
        if r.source_clauses > 32 {
            r.status = Status::BudgetExhausted;
            return r;
        }
        let s = &p[start..end];
        let base = start + s.len() - s.trim_start().len();
        let body = s.trim().strip_suffix('.').unwrap_or("");
        if let Some(cs) = read_sentence(s, start, false) {
            for c in cs {
                if c.context_required || c.partitive.is_some() || !c.adjuncts.is_empty() {
                    r.status = Status::ContextRequired;
                    return r;
                }
                let Some(claim) = comparison(p, &c, false) else {
                    r.status = Status::UnreadClause;
                    return r;
                };
                claims.push(claim);
            }
        } else if let Some(claim) = words(body, base).and_then(|t| absolute(p, &t, false)) {
            claims.push(claim);
        } else {
            r.status = Status::UnreadClause;
            return r;
        }
        start = end;
    }
    if let Some(span) = goal.premise {
        r.conditional_premise = Some(ev(span, true));
        r.source_clauses += 1;
        // Parse the full antecedent independently. Neither the punctuation
        // nor any unresolved event in it may vanish from the proof.
        if let Some(cs) = read_sentence(q, 0, true) {
            for c in cs {
                if c.context_required || c.partitive.is_some() || !c.adjuncts.is_empty() {
                    r.status = Status::ContextRequired;
                    return r;
                }
                let Some(claim) = comparison(q, &c, true) else {
                    r.status = Status::UnreadClause;
                    return r;
                };
                claims.push(claim);
            }
        } else if let Some(claim) = source(q, span)
            .and_then(|body| words(body, span[0]))
            .and_then(|t| absolute(q, &t, true))
        {
            claims.push(claim);
        } else {
            r.status = Status::UnreadClause;
            return r;
        }
    }
    if !p[start..].trim().is_empty() || claims.is_empty() {
        r.status = Status::UnreadClause;
        return r;
    }
    r.relations = claims.len();
    if claims.len() > 64 {
        r.status = Status::BudgetExhausted;
        return r;
    }
    // Identity is typed by exact owner, item and action/tense. A distinct
    // completely read frame is retained as a feasibility constraint, not
    // silently discarded and not allowed to share the requested variable.
    let frames: BTreeSet<_> = claims.iter().map(|c| (c.item, c.act)).collect();
    let homogeneous = frames.len() == 1 && frames.contains(&(goal.item, goal.act));
    if !homogeneous {
        r.distinct_frames = Some(frames.len());
    }
    let ids: BTreeMap<(&str, &str, &str), usize> = claims
        .iter()
        .flat_map(|c| c.owners.iter().map(move |x| (x.0, c.item, c.act)))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .enumerate()
        .map(|(i, k)| (k, i))
        .collect();
    if ids.len() + usize::from(goal.owners.len() > 1) > 32
        || claims.len() + usize::from(goal.owners.len() > 1) > 64
    {
        r.status = Status::BudgetExhausted;
        return r;
    }
    if goal
        .owners
        .iter()
        .any(|(owner, _)| !ids.contains_key(&(*owner, goal.item, goal.act)))
    {
        r.status = Status::UnboundGoal;
        return r;
    }
    let dimension = format!("count:{}", goal.item);
    let mut variables: Vec<_> = ids
        .keys()
        .map(|&(owner, item, act)| Variable {
            identity: if homogeneous {
                owner.to_owned()
            } else {
                format!("{owner}|{item}|{act}")
            },
            dimension: format!("count:{item}"),
            domain: Domain::NonnegativeInteger,
        })
        .collect();
    let mut symbolic_rows: Vec<_> = claims
        .iter()
        .map(|c| SourceRow {
            terms: c
                .owners
                .iter()
                .zip(&c.formulae)
                .map(|((owner, _), f)| (ids[&(*owner, c.item, c.act)], *f))
                .collect(),
            constant: c.constant_formula,
        })
        .collect();
    let mut relations: Vec<_> = claims
        .into_iter()
        .map(|c| Relation {
            terms: c
                .owners
                .into_iter()
                .filter(|(_, n)| *n != N::ZERO)
                .map(|(owner, n)| Term {
                    variable: ids[&(owner, c.item, c.act)],
                    coefficient: proof_wire(n),
                })
                .collect(),
            constant: proof_wire(c.constant),
            evidence: c.evidence,
        })
        .collect();
    let target = if goal.owners.len() == 1 {
        ids[&(goal.owners[0].0, goal.item, goal.act)]
    } else {
        let target = variables.len();
        variables.push(Variable {
            identity: "__goal__".to_owned(),
            dimension,
            domain: Domain::NonnegativeInteger,
        });
        let mut source_terms = vec![(target, Formula::One)];
        let mut terms = vec![Term {
            variable: target,
            coefficient: "1".to_owned(),
        }];
        // Goal row is source-linked and distinct from a statement fact.
        // Query signs are structural; no quantity is invented.
        for (owner, n) in goal.owners {
            source_terms.push((
                ids[&(owner, goal.item, goal.act)],
                if n == N::ONE {
                    Formula::MinusOne
                } else {
                    Formula::One
                },
            ));
            terms.push(Term {
                variable: ids[&(owner, goal.item, goal.act)],
                coefficient: if n == N::ONE { "-1" } else { "1" }.to_owned(),
            });
        }
        symbolic_rows.push(SourceRow {
            terms: source_terms,
            constant: Formula::Zero,
        });
        relations.push(Relation {
            terms,
            constant: "0".to_owned(),
            evidence: goal.evidence.clone(),
        });
        target
    };
    let model = Problem {
        variables,
        relations,
        target,
        target_evidence: goal.evidence[0],
    };
    match model.solve(q, p).and_then(|cert| {
        model.verify(q, p, &cert)?;
        Ok(cert)
    }) {
        Ok(cert) => {
            r.status = Status::UniqueWithinClosedFragment;
            match symbolic::emit(q, p, &model, &cert, &symbolic_rows) {
                Ok(program) => r.source_program = Some(program),
                Err(e) => r.source_program_error = Some(e),
            }
            r.certificate = Some(cert);
        }
        Err(e) => {
            r.status = Status::ConditionalAlgebraError;
            r.algebra_error = Some(e);
        }
    }
    r.problem = Some(model);
    r
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generic_chain_and_total() {
        for (q,p,value) in [
            ("How many apples does Ada have?","Cara has 7 apples. Bea has 3 more apples than Cara. Ada has twice as many apples as Bea.","20"),
            ("How many apples does Ada have?","Ada and Bea have 15 apples in total. Ada has 3 more apples than Bea.","9"),
            ("How many apples did Bea have?","Ada had 5 apples. Bea had 4 more apples than Ada.","9"),
        ] {
            let r=inspect(q,p);assert_eq!(r.status,Status::UniqueWithinClosedFragment,"{r:?}");assert_eq!(r.certificate.unwrap().value,value);assert!(!r.admissible);
        }
    }
    #[test]
    fn rejects_scope_and_unbound_or_inconsistent() {
        let q = "How many apples does Ada have?";
        for p in [
            "Ada and Bea have 15 apples. Ada has 3 more apples than Bea.",
            "Ada has 5 apples. Bea has 3 more oranges than Ada.",
            "Ada had 5 apples. Bea has 3 more apples than Ada.",
            "Ada has 5 apples. She gives 2 apples to Bea.",
            "Ada has 5 apples. Ada has 6 apples.",
            "Ada has 3 more apples than Bea.",
            "Bea has 5 apples.",
            "In the morning, Ada has 3 more apples than Bea.",
        ] {
            let r = inspect(q, p);
            assert_ne!(r.status, Status::UniqueWithinClosedFragment, "{p}");
            assert!(!r.admissible);
        }
    }
    #[test]
    fn exact_goal_total_difference_and_provenance() {
        let p = "Ada has 7 apples. Bea has 3 more apples than Ada.";
        for (q, expected) in [
            ("How many apples do Ada and Bea have together?", "17"),
            ("How many more apples does Bea have than Ada?", "3"),
        ] {
            let r = inspect(q, p);
            assert_eq!(r.status, Status::UniqueWithinClosedFragment, "{r:?}");
            let m = r.problem.unwrap();
            let c = r.certificate.unwrap();
            assert_eq!(c.value, expected);
            assert!(m.relations[0].evidence.len() >= 4);
            assert!(m
                .relations
                .last()
                .unwrap()
                .evidence
                .iter()
                .all(|e| e.question));
            assert!(m.verify(q, p, &c).is_ok());
            assert!(m.verify(q, &p.replace("3 more", "4 more"), &c).is_err());
        }
        assert_ne!(
            inspect("How many apples do Ada and Bea have?", p).status,
            Status::UniqueWithinClosedFragment
        );
        assert_ne!(
            inspect("How many more apples does Ada have than Bea?", p).status,
            Status::UniqueWithinClosedFragment
        );
    }
    #[test]
    fn goal_refusals_are_typed_not_negative_facts() {
        let p = "Ada has 5 apples.";
        for (q, reason) in [
            (
                "How many apples does she have?",
                GoalFailure::UnresolvedOwner,
            ),
            ("What is the total?", GoalFailure::UnsupportedFamily),
            ("How many apples are there?", GoalFailure::MissingAuxiliary),
            (
                "How many apples does Ada eat?",
                GoalFailure::UnsupportedAction,
            ),
            (
                "How many apples does Ada have now?",
                GoalFailure::UnresolvedScope,
            ),
        ] {
            let r = inspect(q, p);
            assert_eq!(r.goal_failure, Some(reason));
            assert_eq!(r.status, Status::UnsupportedGoal);
            assert!(!r.admissible);
        }
    }
    #[test]
    fn conditional_question_preserves_all_constraints() {
        let p = "Ada has 6 washers.";
        let q = "If Bea has 2 fewer washers than Ada, how many washers does Bea have?";
        let r = inspect(q, p);
        assert_eq!(r.status, Status::UniqueWithinClosedFragment, "{r:?}");
        let m = r.problem.unwrap();
        let c = r.certificate.unwrap();
        assert_eq!(c.value, "4");
        let span = r.conditional_premise.unwrap();
        assert_eq!(&q[span.start..span.end], "Bea has 2 fewer washers than Ada");
        assert!(m.relations[1].evidence.iter().all(|e| e.question));
        assert!(m.verify(q, p, &c).is_ok());
        assert!(m.verify(&q.replace("2 fewer", "3 fewer"), p, &c).is_err());
        let a = inspect(
            "If Bea has 3 washers, how many washers do Ada and Bea have together?",
            p,
        );
        assert_eq!(a.certificate.unwrap().value, "9");
        for bad in [
            "If Bea gives Ada 2 washers, how many washers does Bea have?",
            "If Bea has 2 fewer washers than Ada or Bea has 1 washer, how many washers does Bea have?",
            "If Ada has 7 washers, how many washers does Ada have?",
            "Bea has 2 fewer washers than Ada, how many washers does Bea have?",
        ]{
            let r=inspect(bad,p);
            assert_ne!(r.status,Status::UniqueWithinClosedFragment,"{bad}");
            assert!(!r.admissible);
        }
    }
    #[test]
    fn equal_answers_do_not_prove_equal_goals() {
        let p = "Ada has 6 washers. Bea has 3 washers.";
        let changed = "Ada has 7 washers. Bea has 3 washers.";
        let stock = "How many washers does Bea have?";
        let lead = "How many more washers does Ada have than Bea?";
        let rewrite = "how many washers does Bea have?";
        for (q, a, b) in [(stock, "3", "3"), (lead, "3", "4"), (rewrite, "3", "3")] {
            let r = inspect(q, p);
            let t = inspect(q, changed);
            assert_eq!(r.certificate.as_ref().unwrap().value, a);
            assert_eq!(t.certificate.as_ref().unwrap().value, b);
            assert!(r
                .problem
                .unwrap()
                .verify(q, changed, &r.certificate.unwrap())
                .is_err());
            assert!(!r.admissible && !t.admissible);
        }
        let a = inspect(stock, p);
        let b = inspect(lead, p);
        assert_ne!(
            a.problem.as_ref().unwrap().target,
            b.problem.as_ref().unwrap().target
        );
        assert!(a
            .problem
            .unwrap()
            .verify(lead, p, &a.certificate.unwrap())
            .is_err());
        assert!(inspect("How many more washers does Bea have than Ada?", p)
            .certificate
            .is_none());
        assert!(inspect("?", p).certificate.is_none());
    }
    #[test]
    fn source_parametric_program_keeps_coefficients_and_premises() {
        let q = "If Ada has 100 washers, how many washers does Cara have?";
        let p = "Bea has 80% fewer washers than Ada. Cara has twice as many washers as Bea.";
        let r = inspect(q, p);
        let program = r.source_program.as_ref().expect("source program");
        let proof = r.certificate.as_ref().unwrap();
        let model = r.problem.as_ref().unwrap();
        assert_eq!(proof.value, "40");
        assert!(program.verify(q, p, model, proof).is_ok());
        assert!(program
            .verify(&q.replace("100", "110"), p, model, proof)
            .is_err());
        let next = inspect(&q.replace("100", "110"), p);
        assert_eq!(next.certificate.as_ref().unwrap().value, "44");
        assert!(next.source_program.is_some());
        // All earlier proofs still conditional, not a production admission.
        assert!(!r.admissible && !next.admissible);
    }
    #[test]
    fn typed_frames_preserve_distractors_and_all_constraints() {
        let q = "How many washers does Ada have?";
        let p = "Ada has 6 washers. Ada has 100 bolts. Bea has 3 washers.";
        let r = inspect(q, p);
        let c = r.certificate.as_ref().unwrap();
        let model = r.problem.as_ref().unwrap();
        assert_eq!(c.value, "6");
        assert_eq!(r.distinct_frames, Some(2));
        assert_eq!(model.relations.len(), 3);
        assert_eq!(c.multipliers[1], "0");
        assert!(r.source_program.is_some());
        // Distinct times do not share one identity.
        let t = inspect(q, "Ada had 6 washers. Ada has 3 washers.");
        assert_eq!(t.certificate.unwrap().value, "3");
        // Even a disconnected inconsistent frame blocks a complete proof.
        let bad = inspect(q, "Ada has 6 washers. Ada has 7 bolts. Ada has 8 bolts.");
        assert!(bad.certificate.is_none());
        let unbound = inspect(q, "Ada had 6 washers. Bea has 3 more washers than Ada.");
        assert!(unbound.certificate.is_none());
        let x = inspect("How many more washers does Ada have than Bea?", p);
        assert_eq!(x.certificate.unwrap().value, "3");
        assert!(!r.admissible);
    }
    #[test]
    fn closed_goal_review_preserves_prefix_and_difference_roles() {
        let q = "If Ada has 6 washers, how many more washers does Ada have than Bea?";
        let r = review_goal(q).unwrap();
        let prefix = r.prefix.unwrap();
        assert_eq!(&q[prefix[0]..prefix[1]], "If Ada has 6 washers, ");
        assert_eq!(&q[r.slots[0][0][0]..r.slots[0][0][1]], "how many more");
        assert_eq!(r.slots[2].len(), 2);
        assert!(review_goal("If Ada gives 6 washers, how many washers does Bea have?").is_none());
        assert!(!r.admissible);
    }
}
