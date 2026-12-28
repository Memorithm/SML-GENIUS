//! Closed source check independent of lexical votes. Parse every count and
//! rate, propagate from all roots, then compare the proof to the proposal.
use super::{raw, Checked, Plan, Refusal, Role, Source, Span, Step};
use crate::episodic::operations::extended::ir::{scoped::decimal_oracle, whole_numeric_span};
use sml_core::anf_integer::natural::{Arithmetic, Natural, RowCircuit};
use std::collections::BTreeMap;

fn span(source: Source, doc: &str, word: &str) -> Span {
    // All tokens are borrowed slices of doc, never normalized copies.
    let start = word.as_ptr() as usize - doc.as_ptr() as usize;
    Span {
        source,
        start,
        end: start + word.len(),
    }
}

fn noun(s: &str) -> Result<(), Refusal> {
    if s.len() < 2
        || matches!(
            s,
            "each"
                | "every"
                | "any"
                | "few"
                | "many"
                | "several"
                | "equal"
                | "different"
                | "other"
                | "per"
                | "chaque"
                | "autres"
                | "at"
                | "most"
                | "least"
                | "maximum"
                | "minimum"
        )
    {
        return Err(Refusal::Dimension);
    }
    super::super::witness::count_noun(s)
}

struct Fact<'a> {
    number: Span,
    verb: Span,
    from: Option<Span>,
    unit: Span,
    input: Option<String>,
    output: &'a str,
}

fn fact<'a>(source: Source, doc: &'a str, s: &'a str, fr: bool) -> Result<Fact<'a>, Refusal> {
    let tokens = s.split_whitespace().collect::<Vec<_>>();
    let question = source == Source::Question;
    let (parent, verb, n, out) = match (fr, question, tokens.as_slice()) {
        (false, false, ["There", v @ "are", n, o])
        | (false, true, ["there", v @ "are", n, o])
        | (true, false, ["Il", "y", v @ "a", n, o])
        | (true, true, ["il", "y", v @ "a", n, o]) => (None, *v, *n, *o),
        (
            false,
            false,
            ["Every" | "Each", a, v @ ("contains" | "holds" | "has" | "carries"), n, o],
        )
        | (
            false,
            true,
            ["every" | "each", a, v @ ("contains" | "holds" | "has" | "carries"), n, o],
        )
        | (true, false, ["Chaque", a, v @ ("contient" | "comprend" | "renferme"), n, o])
        | (true, true, ["chaque", a, v @ ("contient" | "comprend" | "renferme"), n, o]) => {
            (Some(*a), *v, *n, *o)
        }
        _ => return Err(Refusal::Unsupported),
    };
    noun(out)?;
    if !out.ends_with('s') || n.len() > 155 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Refusal::Source);
    }
    let input = if let Some(a) = parent {
        noun(a)?;
        // Contract restricted to regular plurals. Fail closed on ambiguous
        // inflections instead of consulting the numeric proposals.
        let suffix = if !fr && ["ch", "sh", "ss", "x"].iter().any(|tail| a.ends_with(tail)) {
            "es"
        } else {
            "s"
        };
        Some(format!("{a}{suffix}"))
    } else {
        None
    };
    let mark = |word| span(source, doc, word);
    Ok(Fact {
        number: mark(n),
        verb: mark(verb),
        from: parent.map(mark),
        unit: mark(out),
        input,
        output: out,
    })
}

fn condition(q: &str) -> Result<(&str, &str, bool), Refusal> {
    let body = q
        .trim()
        .strip_suffix('?')
        .ok_or(Refusal::Source)?
        .trim_end();
    let (hyp, goal, fr, front) = if let Some((a, b)) = body.split_once(',') {
        let c = if let Some(x) = a.strip_prefix("If ") {
            (x, false)
        } else if let Some(x) = a.strip_prefix("Si ") {
            (x, true)
        } else if let Some(x) = a
            .strip_prefix("S’")
            .or_else(|| a.strip_prefix("S'"))
            .filter(|s| s.starts_with("il "))
        {
            (x, true)
        } else {
            return Err(Refusal::Source);
        };
        (c.0, b.trim_start(), c.1, true)
    } else if let Some((a, b)) = body.split_once(" if ") {
        (b, a, false, false)
    } else if let Some((a, b)) = body.split_once(" si ") {
        (b, a, true, false)
    } else if let Some((a, b)) = body
        .split_once(" s’")
        .or_else(|| body.split_once(" s'"))
        .filter(|(_, b)| b.starts_with("il "))
    {
        (b, a, true, false)
    } else {
        return Err(Refusal::Unsupported);
    };
    let words = goal.split_whitespace().collect::<Vec<_>>();
    let item = match (fr, front, words.as_slice()) {
        (false, false, ["How", "many", x, "are", "there"])
        | (false, true, ["how", "many", x, "are", "there"])
        | (true, false, ["Combien", "de", x, "y", "a-t-il"])
        | (true, true, ["combien", "de", x, "y", "a-t-il"]) => *x,
        _ => return Err(Refusal::Unsupported),
    };
    noun(item)?;
    Ok((hyp, item, fr))
}

pub(super) fn check(q: &str, p: &str, d: &Plan) -> Result<Vec<usize>, Refusal> {
    checked_path(q, p, d, None).map(|(path, _)| path)
}

/// The execution path always passes None. An audit can record absent
/// off-path votes, never conflicts, independently of the proposed mask.
pub(super) fn checked_path(
    q: &str,
    p: &str,
    d: &Plan,
    audit: Option<&super::Model>,
) -> Result<(Vec<usize>, Vec<usize>), Refusal> {
    let mut isolated = Vec::new();
    if let Some(e) = d.refusal {
        return Err(e);
    }
    let (hyp, item, fr) = condition(q)?;
    if d.target != Some(span(Source::Question, q, item)) {
        return Err(Refusal::Proof);
    }
    let mut facts = Vec::new();
    for clause in p
        .trim()
        .strip_suffix('.')
        .ok_or(Refusal::Source)?
        .split('.')
    {
        if facts.len() >= 63 {
            return Err(Refusal::Budget);
        }
        facts.push(fact(Source::Passage, p, clause, fr)?);
    }
    facts.push(fact(Source::Question, q, hyp, fr)?);
    if facts.len() != d.mentions.len() {
        return Err(Refusal::Proof);
    }
    let mut definitions = BTreeMap::new();
    let mut paths = BTreeMap::new();
    for (i, (f, m)) in facts.iter().zip(&d.mentions).enumerate() {
        if definitions.insert(f.output, i).is_some() {
            return Err(Refusal::Ambiguous);
        }
        let kind = if f.input.is_some() {
            Role::Rate
        } else {
            paths.insert(f.output, vec![i]);
            Role::Base
        };
        if (m.number, m.before, m.output) != (f.number, Some(f.verb), Some(f.unit)) {
            return Err(Refusal::Conflict);
        }
        if (m.input, m.role) != (f.from, Some(kind)) {
            let model = audit.ok_or(Refusal::Conflict)?;
            if m.role.is_some() || m.input.is_some() || model.has_vote(raw(f.verb, q, p)?) {
                return Err(Refusal::Conflict);
            }
            isolated.push(i);
        }
        let literal = whole_numeric_span(f.number, q, p).map_err(|_| Refusal::Source)?;
        if literal.len() > 1 && literal.starts_with('0') {
            return Err(Refusal::Source);
        }
        // An oversized late factor or even an unrelated malformed literal
        // must not be discovered after an earlier gate has already run.
        Natural::from_decimal(literal).map_err(|_| Refusal::Domain)?;
    }
    // A disconnected contradiction, missing parent or cycle poisons the
    // entire contract even if the answer path happens to be unambiguous.
    while paths.len() < facts.len() {
        let old = paths.len();
        for (i, f) in facts.iter().enumerate() {
            if paths.contains_key(f.output) {
                continue;
            }
            if let Some(prev) = f.input.as_ref().and_then(|u| paths.get(u.as_str())) {
                let mut next = prev.clone();
                next.push(i);
                paths.insert(f.output, next);
            }
        }
        if old == paths.len() {
            return Err(Refusal::Missing);
        }
    }
    let path = paths.remove(item).ok_or(Refusal::Missing)?;
    if path.len() < 2 {
        return Err(Refusal::Unsupported);
    }
    let mut required = path.clone();
    required.sort_unstable();
    if path != d.path || required != d.needed {
        return Err(Refusal::Proof);
    }
    if isolated.iter().any(|i| path.contains(i)) {
        return Err(Refusal::Conflict);
    }
    Ok((path, isolated))
}

pub(super) fn execute(q: &str, p: &str, d: &mut Checked) -> Result<String, Refusal> {
    let path = d.verified_path.as_ref().ok_or(Refusal::Proof)?;
    let mut remaining = d.gate_budget;
    let number = |i: usize| {
        let s = raw(d.plan.mentions[i].number, q, p)?;
        Natural::from_decimal(s).map_err(|_| Refusal::Domain)
    };
    let mut total = number(path[0])?;
    for &i in &path[1..] {
        let factor = number(i)?;
        let op = Arithmetic::Product;
        let work = total.work(op, &factor).map_err(|_| Refusal::Domain)?;
        if work.gates > remaining {
            return Err(Refusal::Budget);
        }
        let mut circuit =
            RowCircuit::compile(op, work.width, remaining).map_err(|_| Refusal::Proof)?;
        let (output, receipt) = circuit
            .evaluate(&total, &factor, &mut remaining)
            .map_err(|_| Refusal::Proof)?;
        let value = output.decimal();
        d.gates += receipt.gates;
        let native_parity = decimal_oracle(&total.decimal(), &factor.decimal(), true) == value
            && receipt.gates == work.gates
            && d.gates == d.gate_budget - remaining;
        d.steps.push(Step {
            operand: i,
            width: receipt.width,
            gates: receipt.gates,
            passes: receipt.passes,
            value,
            native_parity,
        });
        if !native_parity {
            return Err(Refusal::Proof);
        }
        total = output;
    }
    Ok(total.decimal())
}
