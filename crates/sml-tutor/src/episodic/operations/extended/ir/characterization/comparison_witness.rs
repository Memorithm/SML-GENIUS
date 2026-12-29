//! Independent, closed-fragment reading of a two-owner total and comparison.
//! Only the complete sentences below are accepted. No shared proposal tokenizer,
//! answer labels, quantity ranker, or implicit initial stock is used.
use super::{
    comparison_ledger::ComparisonLedger,
    grounded_problem::{
        GroundedProblem, GroundedRelation, GroundedScalar, GroundedTerm, ScalarSource,
    },
    problem::{Domain, Evidence, Variable},
};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ComparisonReference {
    pub fragment: &'static str,
    pub question_sha256: String,
    pub passage_sha256: String,
    pub program_sha256: String,
    pub reference_value: String,
    pub group_reference_resolved: bool,
    pub complete_within_fragment: bool,
    pub admissible: bool,
}

#[derive(Clone, Copy)]
struct W<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}
fn words(s: &str, base: usize) -> Option<Vec<W<'_>>> {
    if !s.is_ascii() {
        return None;
    }
    let mut at = 0;
    let mut out = vec![];
    for token in s.split_ascii_whitespace() {
        let start = at + s.get(at..)?.find(token)?;
        at = start + token.len();
        if !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'\'' || b == b',')
        {
            return None;
        }
        out.push(W {
            text: token,
            start: base + start,
            end: base + at,
        });
    }
    Some(out)
}
fn named(w: W<'_>) -> bool {
    let b = w.text.as_bytes();
    b.len() > 1 && b[0].is_ascii_uppercase() && b[1..].iter().all(u8::is_ascii_lowercase)
}
fn noun(w: W<'_>) -> bool {
    !w.text.is_empty() && w.text.bytes().all(|b| b.is_ascii_lowercase())
}
fn verb(s: &str) -> Option<&'static str> {
    match s {
        "sell" | "sells" | "sold" | "selling" => Some("sell"),
        "have" | "has" => Some("have"),
        "collect" | "collects" | "collected" | "collecting" => Some("collect"),
        _ => None,
    }
}
fn ev(w: W<'_>) -> Evidence {
    Evidence {
        question: false,
        start: w.start,
        end: w.end,
    }
}
fn scalar(source: ScalarSource, negate: bool) -> GroundedScalar {
    GroundedScalar { source, negate }
}
fn one(negate: bool) -> GroundedScalar {
    scalar(ScalarSource::One {}, negate)
}
fn num(w: W<'_>, negate: bool) -> Option<GroundedScalar> {
    let s = w.text;
    if s.len() > 18
        || s.is_empty()
        || !s.bytes().all(|b| b.is_ascii_digit())
        || (s.len() > 1 && s.starts_with('0'))
    {
        return None;
    }
    Some(scalar(ScalarSource::Number { number: ev(w) }, negate))
}
fn ratio(w: W<'_>) -> Option<GroundedScalar> {
    matches!(
        w.text,
        "twice" | "double" | "triple" | "half" | "quarter" | "third"
    )
    .then(|| scalar(ScalarSource::RatioWord { word: ev(w) }, true))
}
fn term(variable: usize, coefficient: GroundedScalar) -> GroundedTerm {
    GroundedTerm {
        variable,
        coefficient,
    }
}
fn clauses(p: &str) -> Option<Vec<(Evidence, Vec<W<'_>>)>> {
    if !p.is_ascii() || !p.ends_with('.') || p.len() > 16384 {
        return None;
    }
    let mut result = vec![];
    let mut at = 0;
    for raw in p.split_inclusive('.') {
        if result.len() >= 3 {
            return None;
        }
        let s = raw.trim_start_matches(' ');
        let start = at + raw.len() - s.len();
        let end = at + raw.len();
        at = end;
        let body = s.strip_suffix('.')?;
        result.push((
            Evidence {
                question: false,
                start,
                end,
            },
            words(body, start)?,
        ));
    }
    Some(result)
}
fn place(t: &[W<'_>]) -> bool {
    // A small neutral location phrase, not an unrestricted ignored suffix.
    let [at, the, loc @ ..] = t else { return false };
    if at.text != "at" || the.text != "the" {
        return false;
    }
    match loc {
        [w] => matches!(
            w.text,
            "market" | "store" | "shop" | "fair" | "stall" | "farm"
        ),
        [poss, w] => {
            poss.text
                .strip_suffix("'s")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase()))
                && matches!(
                    w.text,
                    "market" | "store" | "shop" | "fair" | "stall" | "farm"
                )
        }
        _ => false,
    }
}
pub fn verify(q: &str, p: &str, c: &ComparisonLedger) -> Option<ComparisonReference> {
    if q.len() > 16384 || !q.ends_with('?') || q.trim() != q || c.admissible {
        return None;
    }
    let qw = words(q.strip_suffix('?')?, 0)?;
    let [how, many, item, aux, target, qv] = qw.as_slice() else {
        return None;
    };
    if how.text != "How"
        || many.text != "many"
        || !noun(*item)
        || !matches!(aux.text, "did" | "does" | "do")
        || !named(*target)
    {
        return None;
    }
    let action = verb(qv.text)?;
    let sentences = clauses(p)?;
    let (a, b, total, total_ev, cmp, cmp_ev, group) = match sentences.as_slice() {
        [(sum_ev, sum), (cmp_ev, cmp)] => {
            let [a, and, b, v, n, obj, marker] = sum.as_slice() else {
                return None;
            };
            if and.text != "and"
                || verb(v.text) != Some(action)
                || obj.text != item.text
                || !matches!(marker.text, "combined" | "altogether" | "total")
            {
                return None;
            }
            (*a, *b, *n, *sum_ev, cmp, *cmp_ev, None)
        }
        [(intro_ev, intro), (cmp_ev, cmp), (sum_ev, sum)] => {
            let [a, and, b, have @ ..] = intro.as_slice() else {
                return None;
            };
            if and.text != "and" {
                return None;
            }
            let (v, obj, loc) = match have {
                [are, v, obj, loc @ ..] if are.text == "are" && v.text.ends_with("ing") => {
                    (*v, *obj, loc)
                }
                [v, obj, loc @ ..] => (*v, *obj, loc),
                _ => return None,
            };
            if verb(v.text) != Some(action)
                || obj.text != item.text
                || (!loc.is_empty() && !place(loc))
            {
                return None;
            }
            let [in_, total_, they, sv, n, sobj] = sum.as_slice() else {
                return None;
            };
            if in_.text != "In"
                || total_.text != "total,"
                || they.text != "they"
                || verb(sv.text) != Some(action)
                || sobj.text != item.text
            {
                return None;
            }
            (*a, *b, *n, *sum_ev, cmp, *cmp_ev, Some(*intro_ev))
        }
        _ => return None,
    };
    if !named(a) || !named(b) || a.text == b.text {
        return None;
    }
    let owner = |w: W<'_>| {
        if w.text == a.text {
            Some(0)
        } else if w.text == b.text {
            Some(1)
        } else {
            None
        }
    };
    let [ca, cv, tail @ ..] = cmp.as_slice() else {
        return None;
    };
    if verb(cv.text) != Some(action) {
        return None;
    }
    let (m, d, cb) = match tail {
        [r, as1, many, obj, as2, cb]
            if as1.text == "as"
                && many.text == "many"
                && obj.text == item.text
                && as2.text == "as" =>
        {
            (ratio(*r)?, scalar(ScalarSource::Zero {}, false), *cb)
        }
        [r, as1, many, obj, as2, cb, did]
            if as1.text == "as"
                && many.text == "many"
                && obj.text == item.text
                && as2.text == "as"
                && (did.text == "did" || verb(did.text) == Some(action)) =>
        {
            (ratio(*r)?, scalar(ScalarSource::Zero {}, false), *cb)
        }
        [n, sign, than, r, as1, many, obj, as2, cb]
            if matches!(sign.text, "more" | "less" | "fewer")
                && than.text == "than"
                && as1.text == "as"
                && many.text == "many"
                && obj.text == item.text
                && as2.text == "as" =>
        {
            (ratio(*r)?, num(*n, sign.text != "more")?, *cb)
        }
        [n, sign, obj, than, cb]
            if matches!(sign.text, "more" | "less" | "fewer")
                && obj.text == item.text
                && than.text == "than" =>
        {
            (one(true), num(*n, sign.text != "more")?, *cb)
        }
        _ => return None,
    };
    let (x, y) = (owner(*ca)?, owner(cb)?);
    if x == y {
        return None;
    }
    let model = GroundedProblem {
        french: false,
        variables: [a, b]
            .iter()
            .map(|w| Variable {
                identity: w.text.to_ascii_lowercase(),
                dimension: "scalar".into(),
                domain: Domain::NonnegativeInteger,
            })
            .collect(),
        target: owner(*target)?,
        target_evidence: Evidence {
            question: true,
            start: 0,
            end: q.len(),
        },
        relations: vec![
            GroundedRelation {
                terms: vec![term(0, one(false)), term(1, one(false))],
                constant: num(total, false)?,
                evidence: vec![total_ev],
            },
            GroundedRelation {
                terms: vec![term(x, one(false)), term(y, m)],
                constant: d,
                evidence: vec![cmp_ev],
            },
        ],
    };
    let expected_group: Vec<_> = group.into_iter().collect();
    if model != c.model
        || c.group_evidence != expected_group
        || c.unresolved_clauses != expected_group
        || c.collective_reference_hypothesis != group.is_some()
    {
        return None;
    }
    model.verify(q, p, &c.proof).ok()?;
    // Check source identity and full canonical program, not just value agreement.
    // The compiler is shared, but the complete relation parse is independent.
    let canonical = super::symbolic_affine::emit(&model, q, p, &c.proof).ok()?;
    if canonical.program != c.program.program
        || canonical.certificate != c.program.certificate
        || c.program.admissible
    {
        return None;
    }
    Some(ComparisonReference {
        fragment: "closed_two_owner_total_comparison_v1",
        question_sha256: c.proof.arithmetic.question_sha256.clone(),
        passage_sha256: c.proof.arithmetic.passage_sha256.clone(),
        program_sha256: c.program.certificate.program_sha256.clone(),
        reference_value: c.proof.arithmetic.value.clone(),
        group_reference_resolved: group.is_some(),
        complete_within_fragment: true,
        admissible: false,
    })
}
