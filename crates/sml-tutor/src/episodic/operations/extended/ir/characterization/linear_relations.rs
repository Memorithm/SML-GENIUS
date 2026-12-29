//! Coupled-total candidate compiler: a joint total and a sourced affine
//! comparison can determine one participant without enumerating expressions.
//! All lexical bindings are still hypotheses, not a semantic certificate.
use super::super::{Source, Span};
use super::{
    goal_contract::GoalContract,
    grounded_problem::{
        GroundedCertificate, GroundedProblem, GroundedRelation, GroundedScalar, GroundedTerm,
        ScalarInventory, ScalarSource,
    },
    grounded_program::{GroundedProgram, Op, ProgramCertificate, ProgramNode},
    problem::{Domain, Evidence, Variable},
};
use crate::episodic::text::{tokenize, Token};
use serde::Serialize;
#[derive(Debug, Serialize)]
pub struct CoupledTotal {
    pub first: Span,
    pub second: Span,
    pub total: Span,
    pub multiplier: Span,
    pub offset: Span,
    pub model: GroundedProblem,
    pub proof: GroundedCertificate,
    pub program: GroundedProgram,
    pub program_proof: ProgramCertificate,
    pub symbolic_program: Option<super::affine_projection::ExecutableProjection>,
    pub closed_reference: Option<super::coupled_witness::ClosedReference>,
    pub semantic_verified: bool,
    pub admissible: bool,
}
fn at(t: &Token, source: Source) -> Span {
    Span {
        source,
        start: t.lo,
        end: t.hi,
    }
}
fn ev(s: Span) -> Evidence {
    Evidence {
        question: s.source == Source::Question,
        start: s.start,
        end: s.end,
    }
}
fn scalar(s: &ScalarInventory, sp: Span) -> Option<GroundedScalar> {
    let c = s.candidates.iter().find(|c| c.observation.number == sp)?;
    let x = c.candidate?;
    (!x.negate
        && c.dimension.as_deref() == Some("scalar")
        && matches!(
            x.source,
            ScalarSource::Number { .. } | ScalarSource::NumberWord { .. }
        ))
    .then_some(x)
}
fn one(negate: bool) -> GroundedScalar {
    GroundedScalar {
        source: ScalarSource::One {},
        negate,
    }
}
fn simple_name(t: &Token, original: &str) -> bool {
    super::relation_frames::looks_named(&original[t.lo..t.hi])
}
/// Two claims are constructed separately (total equality and directed
/// comparison equality). The emitted DAG keeps the text-sourced multiplier as
/// a leaf, rather than freezing its numerical value in the projection.
#[must_use]
pub fn suggest(q: &str, p: &str, s: &ScalarInventory, goal: &GoalContract) -> Option<CoupledTotal> {
    let prefix = goal.premise_prefix?;
    let t = tokenize(&q[prefix.start..prefix.end]);
    let end = tokenize(&q[goal.query.start..goal.query.end]);
    let pt = tokenize(p);
    // Supported conditional comparative frame: If A V d more/less than m
    // times the amount/number of OBJ that B V, how many OBJ did A/B V?
    // The tokens are candidate evidence; unsupported layouts fail closed.
    let [if_, a, verb, offset, sign, than, mult, times, the, amount, of, obj, that, b, verb2] =
        t.as_slice()
    else {
        return None;
    };
    if if_.lower != "if"
        || !simple_name(a, q)
        || !simple_name(b, q)
        || a.lower == b.lower
        || verb.lemma != verb2.lemma
        || !matches!(sign.lower.as_str(), "more" | "less" | "fewer")
        || than.lower != "than"
        || times.lower != "times"
        || the.lower != "the"
        || !matches!(amount.lower.as_str(), "amount" | "number")
        || of.lower != "of"
        || that.lower != "that"
    {
        return None;
    }
    let [how, many, goal_obj, aux, owner, goal_verb] = end.as_slice() else {
        return None;
    };
    if how.lower != "how"
        || many.lower != "many"
        || goal_obj.lemma != obj.lemma
        || !matches!(aux.lower.as_str(), "did" | "does" | "do")
        || goal_verb.lemma != verb.lemma
    {
        return None;
    }
    let target = if owner.lower == a.lower {
        0
    } else if owner.lower == b.lower {
        1
    } else {
        return None;
    };
    let names: Vec<_> = pt.iter().filter(|x| simple_name(x, p)).collect();
    if !names.iter().any(|x| x.lower == a.lower)
        || !names.iter().any(|x| x.lower == b.lower)
        || names
            .iter()
            .any(|x| x.lower != a.lower && x.lower != b.lower)
    {
        return None;
    }
    if !pt.iter().any(|x| {
        matches!(
            x.lower.as_str(),
            "together" | "total" | "altogether" | "combined"
        )
    }) {
        return None;
    }
    let passage_numbers: Vec<_> = s
        .candidates
        .iter()
        .filter(|c| c.observation.number.source == Source::Passage)
        .collect();
    if passage_numbers.len() != 1 || s.candidates.len() != 3 || !s.unparsed.is_empty() {
        return None;
    }
    let total = passage_numbers[0].observation.number;
    let number_item = passage_numbers[0].observation.item?;
    if tokenize(&p[number_item.start..number_item.end])
        .first()?
        .lemma
        != obj.lemma
    {
        return None;
    }
    let a_span = at(a, Source::Question);
    let b_span = at(b, Source::Question);
    let mult_span = at(mult, Source::Question);
    let offset_span = at(offset, Source::Question);
    let amount0 = scalar(s, total)?;
    let m = scalar(s, mult_span)?;
    let mut d = scalar(s, offset_span)?;
    d.negate = sign.lower != "more";
    let mut minus_m = m;
    minus_m.negate = true;
    let vars = vec![
        Variable {
            identity: a.lower.clone(),
            dimension: "scalar".into(),
            domain: Domain::NonnegativeInteger,
        },
        Variable {
            identity: b.lower.clone(),
            dimension: "scalar".into(),
            domain: Domain::NonnegativeInteger,
        },
    ];
    let model = GroundedProblem {
        french: false,
        variables: vars,
        relations: vec![
            GroundedRelation {
                terms: vec![
                    GroundedTerm {
                        variable: 0,
                        coefficient: one(false),
                    },
                    GroundedTerm {
                        variable: 1,
                        coefficient: one(false),
                    },
                ],
                constant: amount0,
                evidence: vec![Evidence {
                    question: false,
                    start: 0,
                    end: p.len(),
                }],
            },
            GroundedRelation {
                terms: vec![
                    GroundedTerm {
                        variable: 0,
                        coefficient: one(false),
                    },
                    GroundedTerm {
                        variable: 1,
                        coefficient: minus_m,
                    },
                ],
                constant: d,
                evidence: vec![ev(prefix)],
            },
        ],
        target,
        target_evidence: ev(goal.query),
    };
    let proof = model.solve(q, p).ok()?;
    model.verify(q, p, &proof).ok()?;
    // y=(total-d)/(1+m), x=total-y. The same expression works for a
    // negative offset, and the denominator uses the original multiplier leaf.
    let mut nodes = vec![
        ProgramNode::Source { scalar: amount0 },
        ProgramNode::Source { scalar: d },
        ProgramNode::Binary {
            op: Op::Sub,
            left: 0,
            right: 1,
        },
        ProgramNode::Source { scalar: one(false) },
        ProgramNode::Source { scalar: m },
        ProgramNode::Binary {
            op: Op::Add,
            left: 3,
            right: 4,
        },
        ProgramNode::Binary {
            op: Op::Div,
            left: 2,
            right: 5,
        },
    ];
    if target == 0 {
        nodes.push(ProgramNode::Binary {
            op: Op::Sub,
            left: 0,
            right: 6,
        });
    }
    let program = GroundedProgram {
        french: false,
        root: nodes.len() - 1,
        nodes,
    };
    let program_proof = program.solve(q, p).ok()?;
    program.verify(q, p, &program_proof).ok()?;
    let x = super::super::super::number::N::parse(&proof.arithmetic.value, false)?;
    if super::super::super::number::N::parse(&program_proof.values[program.root].value, false)? != x
    {
        return None;
    }
    let symbolic_program = super::symbolic_affine::emit(&model, q, p, &proof).ok();
    let mut result = CoupledTotal {
        first: a_span,
        second: b_span,
        total,
        multiplier: mult_span,
        offset: offset_span,
        model,
        proof,
        program,
        program_proof,
        symbolic_program,
        closed_reference: None,
        semantic_verified: false,
        admissible: false,
    };
    result.closed_reference = super::coupled_witness::verify(q, p, &result);
    Some(result)
}
