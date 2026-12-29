//! Independent source-bound subset count graph. Exact present-tense closed
//! groups only. A property and its denominator are distinct variable roles.
use super::super::super::super::number::N;
use super::super::problem::{
    proof_wire, Certificate, Domain, Evidence, Problem, ProblemError, Relation, Term, Variable,
};
use super::closure::symbolic::{self, CueKind, Formula, SourceProgram, SourceRow};
use super::{object, quantity, read_sentence, words, PartitiveKind, Scope};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    UnsupportedGoal,
    UnreadClause,
    UnresolvedGroup,
    AmbiguousGroup,
    Budget,
    AlgebraError,
    UniqueWithinClosedSubset,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClauseFailure {
    Unread,
    WrongRelationKind,
    ContextRequired,
    TemporalOrEventPredicate,
    MissingEvidence,
    TrailingClause,
}
#[derive(Clone, Debug, Serialize)]
pub struct Failure {
    pub reason: ClauseFailure,
    pub evidence: Evidence,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
    pub problem: Option<Problem>,
    pub certificate: Option<Certificate>,
    pub source_program: Option<SourceProgram>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_program_error: Option<ProblemError>,
    pub error: Option<ProblemError>,
    pub admissible: bool,
}
impl Report {
    fn unread(&mut self, reason: ClauseFailure, span: [usize; 2]) {
        self.status = Status::UnreadClause;
        self.failure = Some(Failure {
            reason,
            evidence: ev(span, false),
        });
    }
    fn new() -> Self {
        Self {
            status: Status::UnsupportedGoal,
            failure: None,
            problem: None,
            certificate: None,
            source_program: None,
            source_program_error: None,
            error: None,
            admissible: false,
        }
    }
}
fn ev(span: [usize; 2], question: bool) -> Evidence {
    Evidence {
        question,
        start: span[0],
        end: span[1],
    }
}
fn raw(s: &str, span: [usize; 2]) -> Option<&str> {
    s.get(span[0]..span[1])
}
#[derive(Debug)]
struct Root<'a> {
    name: &'a str,
    value: N,
    formula: Formula,
    evidence: Vec<Evidence>,
}
fn absolute<'a>(s: &'a str, body: &str, base: usize, question: bool) -> Option<Root<'a>> {
    let t = words(body, base)?;
    if !matches!(t.first()?.s, "There" | "there") || t.get(1)?.s != "are" {
        return None;
    }
    let n = quantity(*t.get(2)?)?;
    if n < N::ZERO || n.rational_pair().1 != 1 {
        return None;
    }
    let name = object(t.get(3..)?)?;
    let cue = ev(t[2].span, question);
    Some(Root {
        name: raw(s, name)?,
        value: n,
        formula: Formula::Source {
            evidence: cue,
            cue: CueKind::Quantity,
            negate: false,
        },
        evidence: vec![
            ev([base, base + body.len()], question),
            ev(name, question),
            cue,
        ],
    })
}
#[derive(Debug)]
struct Goal<'a> {
    group: &'a str,
    property: Option<&'a str>,
    evidence: Evidence,
    premise: Option<Root<'a>>,
}
fn goal(q: &str) -> Option<Goal<'_>> {
    let q0 = q.strip_suffix('?')?;
    let (b, base, premise) = if let Some(prefix) = q0.strip_prefix("If ") {
        let (p, b) = prefix.rsplit_once(", ")?;
        (b, 3 + p.len() + 2, Some(absolute(q, p, 3, true)?))
    } else {
        (q0, 0, None)
    };
    let t = words(b, base)?;
    if !matches!(t.first()?.s, "How" | "how") || t.get(1)?.s != "many" {
        return None;
    }
    let mut a = 2;
    if t.get(a)?.s == "of" && t.get(a + 1)?.s == "the" {
        a += 2;
    }
    let i = t.iter().position(|w| w.s == "are")?;
    let group = raw(q, object(t.get(a..i)?)?)?;
    let tail = t.get(i + 1..)?;
    let property = if matches!(tail,[w]if w.s=="there") {
        None
    } else {
        Some(raw(q, object(tail)?)?)
    };
    Some(Goal {
        group,
        property,
        evidence: ev([base, q.len()], true),
        premise,
    })
}
struct Pending<'a> {
    group: &'a str,
    property: &'a str,
    factor: N,
    formula: Formula,
    evidence: Vec<Evidence>,
}
struct Group {
    identity: String,
    root: String,
}
pub fn inspect(q: &str, p: &str) -> Report {
    let mut r = Report::new();
    if q.len() > 2048 || p.len() > 16384 {
        r.status = Status::Budget;
        return r;
    }
    let Some(goal) = goal(q) else {
        return r;
    };
    let mut roots = vec![];
    let mut pending = vec![];
    if let Some(root) = goal.premise {
        roots.push(root);
    }
    let mut start = 0;
    for (i, c) in p.char_indices() {
        let end = i + c.len_utf8();
        if c != '.' || p[end..].chars().next().is_some_and(|x| !x.is_whitespace()) {
            continue;
        }
        let s = &p[start..end];
        let base = start + s.len() - s.trim_start().len();
        let body = s.trim().strip_suffix('.').unwrap_or("");
        if let Some(root) = absolute(p, body, base, false) {
            roots.push(root);
        } else if let Some(cs) = read_sentence(s, start, false) {
            for cert in cs {
                if cert.scope != Scope::AssertedLocal
                    || cert.context_required
                    || !cert.adjuncts.is_empty()
                {
                    r.unread(ClauseFailure::ContextRequired, cert.clause);
                    return r;
                }
                if cert.partitive != Some(PartitiveKind::SubsetCount) {
                    r.unread(ClauseFailure::WrongRelationKind, cert.clause);
                    return r;
                }
                // Only present copular membership. Preserve temporal state;
                // do not treat past or action predicates as a stock count.
                if p.get(..cert.lhs[0])
                    .and_then(|x| x.split_whitespace().last())
                    != Some("are")
                {
                    r.unread(ClauseFailure::TemporalOrEventPredicate, cert.clause);
                    return r;
                }
                let (Some(group), Some(property), Some(cue)) =
                    (raw(p, cert.rhs), raw(p, cert.lhs), cert.factor)
                else {
                    r.unread(ClauseFailure::MissingEvidence, cert.clause);
                    return r;
                };
                let Some(factor) = N::parse(&cue.value, false) else {
                    r.status = Status::AlgebraError;
                    return r;
                };
                pending.push(Pending {
                    group,
                    property,
                    factor,
                    formula: Formula::Source {
                        evidence: ev(cue.evidence, false),
                        cue: CueKind::PartitiveFraction,
                        negate: true,
                    },
                    evidence: vec![
                        ev(cert.clause, false),
                        ev(cert.rhs, false),
                        ev(cert.lhs, false),
                        ev(cue.evidence, false),
                    ],
                });
            }
        } else {
            r.unread(ClauseFailure::Unread, [base, end]);
            return r;
        }
        if roots.len() + pending.len() > 64 {
            r.status = Status::Budget;
            return r;
        }
        start = end;
    }
    if !p[start..].trim().is_empty() {
        r.unread(ClauseFailure::TrailingClause, [start, p.len()]);
        return r;
    }
    let mut groups = Vec::<Group>::new();
    let mut aliases = BTreeMap::<String, usize>::new();
    let mut properties = BTreeMap::<(usize, String), usize>::new();
    let mut relations = vec![];
    let mut rows = vec![];
    for root in roots {
        let id = if let Some(&id) = aliases.get(root.name) {
            id
        } else {
            let id = groups.len();
            groups.push(Group {
                identity: root.name.into(),
                root: root.name.into(),
            });
            aliases.insert(root.name.into(), id);
            id
        };
        relations.push(Relation {
            terms: vec![Term {
                variable: id,
                coefficient: "1".into(),
            }],
            constant: proof_wire(root.value),
            evidence: root.evidence,
        });
        rows.push(SourceRow {
            terms: vec![(id, Formula::One)],
            constant: root.formula,
        });
    }
    // Resolve only exact lexical group mentions; never assume a pronoun or
    // phenotype means a group in another source frame. No dropped premises.
    while !pending.is_empty() {
        let prior = pending.len();
        let mut rest = vec![];
        for x in pending {
            let Some(&parent) = aliases.get(x.group) else {
                rest.push(x);
                continue;
            };
            let key = (parent, x.property.to_owned());
            let child = if let Some(&id) = properties.get(&key) {
                id
            } else {
                let id = groups.len();
                let identity = format!("{}|{}", groups[parent].identity, x.property);
                let root = groups[parent].root.clone();
                groups.push(Group { identity, root });
                properties.insert(key, id);
                // Only an explicitly matching lexical modifier+group may
                // serve as a later denominator; collisions are refused.
                if x.property.bytes().all(|b| b.is_ascii_lowercase()) {
                    let alias = format!("{} {}", x.property, x.group);
                    if aliases.insert(alias, id).is_some() {
                        r.status = Status::AmbiguousGroup;
                        return r;
                    }
                }
                id
            };
            let mut terms = vec![Term {
                variable: child,
                coefficient: "1".into(),
            }];
            if x.factor != N::ZERO {
                terms.push(Term {
                    variable: parent,
                    coefficient: match N::ZERO.sub(x.factor) {
                        Some(n) => proof_wire(n),
                        None => {
                            r.status = Status::AlgebraError;
                            r.error = Some(ProblemError::Arithmetic);
                            return r;
                        }
                    },
                });
            }
            relations.push(Relation {
                terms,
                constant: "0".into(),
                evidence: x.evidence,
            });
            rows.push(SourceRow {
                terms: vec![(child, Formula::One), (parent, x.formula)],
                constant: Formula::Zero,
            });
        }
        if rest.len() == prior {
            r.status = Status::UnresolvedGroup;
            return r;
        }
        pending = rest;
    }
    if groups.len() > 32 || relations.len() > 64 {
        r.status = Status::Budget;
        return r;
    }
    let Some(&base) = aliases.get(goal.group) else {
        r.status = Status::UnresolvedGroup;
        return r;
    };
    let target = if let Some(prop) = goal.property {
        let Some(&id) = properties.get(&(base, prop.to_owned())) else {
            r.status = Status::UnresolvedGroup;
            return r;
        };
        id
    } else {
        base
    };
    let variables = groups
        .into_iter()
        .map(|g| Variable {
            identity: g.identity,
            dimension: format!("count:{}", g.root),
            domain: Domain::NonnegativeInteger,
        })
        .collect();
    let model = Problem {
        variables,
        relations,
        target,
        target_evidence: goal.evidence,
    };
    match model.solve(q, p).and_then(|c| {
        model.verify(q, p, &c)?;
        Ok(c)
    }) {
        Ok(c) => {
            r.status = Status::UniqueWithinClosedSubset;
            match symbolic::emit(q, p, &model, &c, &rows) {
                Ok(program) => r.source_program = Some(program),
                Err(e) => r.source_program_error = Some(e),
            }
            r.certificate = Some(c);
        }
        Err(e) => {
            r.status = Status::AlgebraError;
            r.error = Some(e);
        }
    }
    r.problem = Some(model);
    r
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subset_chain_exact_group_denominator() {
        let q = "How many black pigeons are male?";
        let p="There are 40 pigeons. Half of the pigeons are black. 20% of the black pigeons are male.";
        let r = inspect(q, p);
        assert_eq!(r.status, Status::UniqueWithinClosedSubset, "{r:?}");
        assert_eq!(r.certificate.as_ref().unwrap().value, "4");
        assert!(r.source_program.is_some());
        assert!(!r.admissible);
        let q = "If there are 20 students, how many of the students are girls?";
        let p = "Half of the students are girls.";
        let r = inspect(q, p);
        assert_eq!(r.certificate.unwrap().value, "10");
        assert!(r.source_program.is_some());
    }
    #[test]
    fn reject_cross_group_and_time() {
        for p in [
            "There are 40 pigeons. Half of pigeons were black. 20% of black pigeons are male.",
            "There are 40 pigeons. Half of pigeons are black. 20% of black ducks are male.",
            "There are 40 pigeons. There are 12 black pigeons. Half of pigeons are black. 20% of black pigeons are male.",
            "There are 41 pigeons. Half of pigeons are black. 20% of black pigeons are male.",
        ]{let r=inspect("How many black pigeons are male?",p);assert_ne!(r.status,Status::UniqueWithinClosedSubset,"{p}");assert!(!r.admissible);}
    }
    #[test]
    fn first_failure_retains_source_span() {
        let q = "How many black pigeons are male?";
        let p = "There are 40 pigeons. Half of pigeons were black. 20% of black pigeons are male.";
        let r = inspect(q, p);
        let f = r.failure.unwrap();
        assert_eq!(f.reason, ClauseFailure::TemporalOrEventPredicate);
        assert_eq!(
            &p[f.evidence.start..f.evidence.end],
            "Half of pigeons were black"
        );
        assert!(!r.admissible);
    }
}
