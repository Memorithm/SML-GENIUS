//! Independent closed-fragment reader for a joint-total and directional
//! affine comparison. Does not use the proposal parser, tokeniser, candidate
//! rankings or gold answers. Agreement is fragment-relative, not global NLP.
use super::super::{Source, Span};
use super::{
    grounded_problem::{
        GroundedProblem, GroundedRelation, GroundedScalar, GroundedTerm, ScalarSource,
    },
    grounded_program::{GroundedProgram, Op, ProgramNode},
    linear_relations::CoupledTotal,
    problem::{Domain, Evidence, Variable},
};
use serde::Serialize;
#[derive(Debug, Serialize)]
pub struct ClosedReference {
    pub fragment: &'static str,
    pub question_sha256: String,
    pub passage_sha256: String,
    pub program_sha256: String,
    pub reference_value: String,
    pub complete_within_fragment: bool,
    pub admissible: bool,
}
#[derive(Clone, Copy)]
struct Word<'a> {
    text: &'a str,
    span: Span,
}
fn words(s: &str, source: Source) -> Option<Vec<Word<'_>>> {
    if !s.is_ascii() {
        return None;
    }
    let mut at = 0;
    let mut result = vec![];
    for raw in s.split_ascii_whitespace() {
        let start = at + s.get(at..)?.find(raw)?;
        at = start + raw.len();
        let text = raw.trim_end_matches([',', '.', '?']);
        if text.is_empty() {
            return None;
        }
        result.push(Word {
            text,
            span: Span {
                source,
                start,
                end: start + text.len(),
            },
        });
    }
    Some(result)
}
fn ev(s: Span) -> Evidence {
    Evidence {
        question: s.source == Source::Question,
        start: s.start,
        end: s.end,
    }
}
fn name(w: Word<'_>) -> bool {
    let bytes = w.text.as_bytes();
    bytes.len() > 1
        && bytes[0].is_ascii_uppercase()
        && bytes[1..].iter().all(u8::is_ascii_lowercase)
}
fn number(w: Word<'_>) -> Option<GroundedScalar> {
    if w.text.is_empty()
        || w.text.len() > 18
        || !w.text.bytes().all(|b| b.is_ascii_digit())
        || w.text.len() > 1 && w.text.starts_with('0')
    {
        return None;
    }
    Some(GroundedScalar {
        source: ScalarSource::Number { number: ev(w.span) },
        negate: false,
    })
}
fn action(s: &str) -> Option<&str> {
    match s {
        "pick" | "picked" => Some("pick"),
        "collect" | "collected" => Some("collect"),
        "gather" | "gathered" => Some("gather"),
        _ => None,
    }
}
fn one(negate: bool) -> GroundedScalar {
    GroundedScalar {
        source: ScalarSource::One {},
        negate,
    }
}
pub fn verify(q: &str, p: &str, c: &CoupledTotal) -> Option<ClosedReference> {
    if q.matches(',').count() != 1
        || q.matches('?').count() != 1
        || q.contains('.')
        || p.matches('.').count() != 1
        || p.contains([',', '?'])
    {
        return None;
    }
    let qw = words(q, Source::Question)?;
    let pw = words(p, Source::Passage)?;
    let [if_, a, v, d, sign, than, m, times, the, amount, of, obj, that, b, v2, how, many, item, aux, owner, v3] =
        qw.as_slice()
    else {
        return None;
    };
    if if_.text != "If"
        || !name(*a)
        || !name(*b)
        || a.text == b.text
        || action(v.text).is_none()
        || action(v.text) != action(v2.text)
        || action(v.text) != action(v3.text)
        || !matches!(sign.text, "more" | "less" | "fewer")
        || than.text != "than"
        || times.text != "times"
        || the.text != "the"
        || !matches!(amount.text, "amount" | "number")
        || of.text != "of"
        || that.text != "that"
        || !how.text.eq_ignore_ascii_case("how")
        || many.text != "many"
        || obj.text != item.text
        || !matches!(aux.text, "did" | "does" | "do")
        || !q[v2.span.end..how.span.start].trim().eq(",")
        || !q.trim_end().ends_with('?')
    {
        return None;
    }
    let target = if owner.text == a.text {
        0
    } else if owner.text == b.text {
        1
    } else {
        return None;
    };
    // Independently consume the full joint-total sentence, not a local keyword.
    let (u, w, verb, object, total, tobj, final_word) = match pw.as_slice() {
        [u, and, w, verb, obj, together, and2, collect, total, tobj, last]
            if and.text == "and"
                && together.text == "together"
                && and2.text == "and"
                && matches!(collect.text, "collect" | "gather" | "have") =>
        {
            (u, w, verb, obj, total, tobj, last)
        }
        [u, and, w, verb, obj, together, and2, take, home, total, tobj, last]
            if and.text == "and"
                && together.text == "together"
                && and2.text == "and"
                && take.text == "take"
                && home.text == "home" =>
        {
            (u, w, verb, obj, total, tobj, last)
        }
        _ => return None,
    };
    if !((u.text == a.text && w.text == b.text) || (u.text == b.text && w.text == a.text))
        || action(verb.text) != action(v.text)
        || object.text != obj.text
        || tobj.text != obj.text
        || final_word.text != "total"
        || !p.trim_end().ends_with('.')
    {
        return None;
    }
    let sum = number(*total)?;
    let multiplier = number(*m)?;
    let mut offset = number(*d)?;
    offset.negate = sign.text != "more";
    let mut negative_multiplier = multiplier;
    negative_multiplier.negate = true;
    // This verifier reconstructs exact original source occurrence identities
    // and both equations from the independent parse. All relations matter.
    let model = GroundedProblem {
        french: false,
        variables: vec![
            Variable {
                identity: a.text.to_ascii_lowercase(),
                dimension: "scalar".into(),
                domain: Domain::NonnegativeInteger,
            },
            Variable {
                identity: b.text.to_ascii_lowercase(),
                dimension: "scalar".into(),
                domain: Domain::NonnegativeInteger,
            },
        ],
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
                constant: sum,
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
                        coefficient: negative_multiplier,
                    },
                ],
                constant: offset,
                evidence: vec![Evidence {
                    question: true,
                    start: 0,
                    end: how.span.start,
                }],
            },
        ],
        target,
        target_evidence: Evidence {
            question: true,
            start: how.span.start,
            end: q.len(),
        },
    };
    if model != c.model
        || c.first != a.span
        || c.second != b.span
        || c.total != total.span
        || c.multiplier != m.span
        || c.offset != d.span
    {
        return None;
    }
    // Symbolically compare the complete DAG, not only its final number. This
    // intentionally refuses equivalent encodings outside this exact normal form.
    let mut nodes = vec![
        ProgramNode::Source { scalar: sum },
        ProgramNode::Source { scalar: offset },
        ProgramNode::Binary {
            op: Op::Sub,
            left: 0,
            right: 1,
        },
        ProgramNode::Source { scalar: one(false) },
        ProgramNode::Source { scalar: multiplier },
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
    if program != c.program {
        return None;
    }
    model.verify(q, p, &c.proof).ok()?;
    program.verify(q, p, &c.program_proof).ok()?;
    use super::super::super::number::N;
    if N::parse(&c.proof.arithmetic.value, false)?
        != N::parse(&c.program_proof.values[program.root].value, false)?
    {
        return None;
    }
    Some(ClosedReference {
        fragment: "explicit_joint_total_conditional_comparison_v1",
        question_sha256: c.program_proof.question_sha256.clone(),
        passage_sha256: c.program_proof.passage_sha256.clone(),
        program_sha256: c.program_proof.program_sha256.clone(),
        reference_value: c.proof.arithmetic.value.clone(),
        complete_within_fragment: true,
        admissible: false,
    })
}
