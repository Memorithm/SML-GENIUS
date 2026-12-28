//! Clause-composed affine comparison hypotheses. Independent of answer
//! values and expression enumeration. Candidate only, not a semantic witness.
use super::super::Source;
use super::{
    affine_projection::ExecutableProjection,
    grounded_problem::{
        GroundedCertificate, GroundedProblem, GroundedRelation, GroundedScalar, GroundedTerm,
        ScalarSource,
    },
    problem::{Domain, Evidence, Variable},
};
use crate::episodic::text::{prose_sentences, tokenize, Token};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ComparisonLedger {
    pub model: GroundedProblem,
    pub proof: GroundedCertificate,
    pub program: ExecutableProjection,
    pub group_evidence: Vec<Evidence>,
    pub unresolved_clauses: Vec<Evidence>,
    pub collective_reference_hypothesis: bool,
    pub semantic_verified: bool,
    pub admissible: bool,
}
fn span(t: &Token, source: Source) -> Evidence {
    Evidence {
        question: source == Source::Question,
        start: t.lo,
        end: t.hi,
    }
}
fn scalar(source: ScalarSource, negate: bool) -> GroundedScalar {
    GroundedScalar { source, negate }
}
fn unit(negate: bool) -> GroundedScalar {
    scalar(ScalarSource::One {}, negate)
}
fn zero() -> GroundedScalar {
    scalar(ScalarSource::Zero {}, false)
}
fn number(t: &Token, negate: bool) -> Option<GroundedScalar> {
    if !t.lower.bytes().all(|b| b.is_ascii_digit()) || t.lower.len() > 18 {
        return None;
    }
    Some(scalar(
        ScalarSource::Number {
            number: span(t, Source::Passage),
        },
        negate,
    ))
}
fn ratio(t: &Token) -> Option<GroundedScalar> {
    if matches!(
        t.lower.as_str(),
        "twice" | "double" | "triple" | "half" | "quarter" | "third"
    ) {
        Some(scalar(
            ScalarSource::RatioWord {
                word: span(t, Source::Passage),
            },
            true,
        ))
    } else {
        None
    }
}
fn name(t: &Token, p: &str) -> bool {
    super::relation_frames::looks_named(&p[t.lo..t.hi])
}
fn action(t: &Token) -> bool {
    matches!(
        t.lemma.as_str(),
        "have" | "sell" | "collect" | "pick" | "gather" | "watch" | "catch" | "score"
    )
}
fn term(i: usize, c: GroundedScalar) -> GroundedTerm {
    GroundedTerm {
        variable: i,
        coefficient: c,
    }
}
#[derive(Clone)]
struct Compare {
    a: String,
    b: String,
    item: String,
    verb: String,
    m: GroundedScalar,
    d: GroundedScalar,
    source: Evidence,
}
/// Parse a directed comparative clause as A = m*B+d; each coefficient is
/// either a structural constant or an exact source token.
fn comparative(t: &[Token], p: &str, source: Evidence) -> Option<Compare> {
    let [a, v, tail @ ..] = t else { return None };
    if !name(a, p) || !action(v) {
        return None;
    }
    let mut m = unit(true);
    let mut d = zero();
    let (tail, offset) = match tail {
        [n, sign, than, rest @ ..]
            if matches!(sign.lower.as_str(), "more" | "less" | "fewer") && than.lower == "than" =>
        {
            d = number(n, sign.lower != "more")?;
            (rest, true)
        }
        _ => (tail, false),
    };
    let (item, b) = match tail {
        [coef, as_, many, item, as2, b] | [coef, as_, many, item, as2, b, _]
            if as_.lower == "as"
                && matches!(many.lower.as_str(), "many" | "much")
                && as2.lower == "as" =>
        {
            if tail.len() == 7 && !tail[6].lemma.eq(&v.lemma) && tail[6].lemma != "do" {
                return None;
            }
            m = ratio(coef)?;
            (item, b)
        }
        [n, sign, item, than, b]
            if !offset
                && matches!(sign.lower.as_str(), "more" | "less" | "fewer")
                && than.lower == "than" =>
        {
            d = number(n, sign.lower != "more")?;
            (item, b)
        }
        _ => return None,
    };
    if !name(b, p) || a.lower == b.lower || !item.lower.chars().all(char::is_alphabetic) {
        return None;
    }
    Some(Compare {
        a: a.lower.clone(),
        b: b.lower.clone(),
        item: item.lemma.clone(),
        verb: v.lemma.clone(),
        m,
        d,
        source,
    })
}
#[derive(Clone)]
struct Total {
    owners: Vec<String>,
    item: String,
    verb: String,
    amount: GroundedScalar,
    source: Evidence,
    pronoun: bool,
}
fn collective(t: &[Token], p: &str, source: Evidence) -> Option<Total> {
    let (prefix, tail) = if t.first()?.lower == "together" {
        (true, &t[1..])
    } else if t.first()?.lower == "in" && t.get(1)?.lower == "total" {
        (true, &t[2..])
    } else {
        (false, t)
    };
    let (owners, pronoun, rest) = match tail {
        [they, rest @ ..] if they.lower == "they" && prefix => (vec![], true, rest),
        [a, and, b, rest @ ..]
            if name(a, p) && name(b, p) && and.lower == "and" && a.lower != b.lower =>
        {
            (vec![a.lower.clone(), b.lower.clone()], false, rest)
        }
        _ => return None,
    };
    let (v, n, item) = match rest {
        [v, n, item] if prefix => (v, n, item),
        [v, n, item, marker]
            if matches!(marker.lower.as_str(), "combined" | "altogether" | "total") =>
        {
            (v, n, item)
        }
        _ => return None,
    };
    if !action(v) || !item.lower.chars().all(char::is_alphabetic) {
        return None;
    }
    Some(Total {
        owners,
        item: item.lemma.clone(),
        verb: v.lemma.clone(),
        amount: number(n, false)?,
        source,
        pronoun,
    })
}
/// Assemble complete equation hypotheses from independent clauses, never
/// infer zero stock or treat a scope/pronoun candidate as proved.
pub fn suggest(q: &str, p: &str) -> Option<ComparisonLedger> {
    if q.len() > 16384 || p.len() > 16384 {
        return None;
    }
    let qt = tokenize(q);
    let [how, many, item, aux, owner, v] = qt.as_slice() else {
        return None;
    };
    if how.lower != "how"
        || many.lower != "many"
        || aux.lemma != "do"
        || !action(v)
        || !name(owner, q)
    {
        return None;
    }
    let mut comparisons = Vec::new();
    let mut totals = Vec::new();
    let mut unresolved_clauses = Vec::new();
    let mut group_evidence = Vec::new();
    let mut explicit_groups = Vec::new();
    for (lo, hi) in prose_sentences(p) {
        let clause = Evidence {
            question: false,
            start: lo,
            end: hi,
        };
        let mut t = tokenize(p.get(lo..hi)?);
        for x in &mut t {
            x.lo += lo;
            x.hi += lo;
        }
        if let Some(c) = comparative(&t, p, clause) {
            comparisons.push(c)
        } else if let Some(sum) = collective(&t, p, clause) {
            totals.push(sum)
        } else {
            // A group declaration can license a *candidate* antecedent,
            // but its remaining content is not interpreted here.
            if let [a, and, b, ..] = t.as_slice() {
                if and.lower == "and" && name(a, p) && name(b, p) && a.lower != b.lower {
                    explicit_groups.push(vec![a.lower.clone(), b.lower.clone()]);
                    group_evidence.push(clause);
                }
            }
            unresolved_clauses.push(clause)
        }
    }
    let [mut total] = totals.try_into().ok()?;
    if total.pronoun {
        let [group] = explicit_groups.as_slice() else {
            return None;
        };
        total.owners = group.clone();
    }
    if total.item != item.lemma
        || total.verb != v.lemma
        || comparisons.len() != total.owners.len() - 1
    {
        return None;
    }
    let owners = &total.owners;
    let target = owners.iter().position(|x| *x == owner.lower)?;
    let mut relations = vec![GroundedRelation {
        terms: (0..owners.len()).map(|i| term(i, unit(false))).collect(),
        constant: total.amount,
        evidence: vec![total.source],
    }];
    for c in comparisons {
        if c.item != total.item || c.verb != total.verb {
            return None;
        }
        let a = owners.iter().position(|x| *x == c.a)?;
        let b = owners.iter().position(|x| *x == c.b)?;
        relations.push(GroundedRelation {
            terms: vec![term(a, unit(false)), term(b, c.m)],
            constant: c.d,
            evidence: vec![c.source],
        });
    }
    let model = GroundedProblem {
        french: false,
        variables: owners
            .iter()
            .map(|identity| Variable {
                identity: identity.clone(),
                dimension: "scalar".into(),
                domain: Domain::NonnegativeInteger,
            })
            .collect(),
        target,
        target_evidence: Evidence {
            question: true,
            start: 0,
            end: q.len(),
        },
        relations,
    };
    let proof = model.solve(q, p).ok()?;
    model.verify(q, p, &proof).ok()?;
    let program = super::symbolic_affine::emit(&model, q, p, &proof).ok()?;
    Some(ComparisonLedger {
        model,
        proof,
        program,
        group_evidence,
        unresolved_clauses,
        collective_reference_hypothesis: total.pronoun,
        semantic_verified: false,
        admissible: false,
    })
}
