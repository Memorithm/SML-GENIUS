//! Closed, single-account witness. The learned graph must already identify
//! all dependencies and signs. Re-parse the raw premise; never repair it.
use super::super::witness;
use super::{Edge, Fact, Graph, Kind, Refusal, Source, Span};

fn at(doc: &str, s: &str) -> Span {
    // All callers pass direct slices of the original passage.
    let start = s.as_ptr() as usize - doc.as_ptr() as usize;
    Span {
        source: Source::Passage,
        start,
        end: start + s.len(),
    }
}

pub(super) fn check(q: &str, p: &str, g: &Graph) -> Result<Vec<Fact>, Refusal> {
    if let Some(e) = g.refusal {
        return Err(e);
    }
    let (owner, item, fr) = witness::forward_subject(q)?;
    let mut clauses = p
        .trim()
        .strip_suffix('.')
        .ok_or(Refusal::Source)?
        .split('.');
    let anchor = clauses
        .next()
        .ok_or(Refusal::Missing)?
        .split_whitespace()
        .collect::<Vec<_>>();
    let [who, verb, n, object] = *anchor.as_slice() else {
        return Err(Refusal::Source);
    };
    if who != owner
        || item != object
        || !matches!(
            (fr, verb),
            (false, "had" | "owned") | (true, "avait" | "possédait")
        )
    {
        return Err(Refusal::Source);
    }
    let mut expected = vec![(verb, n, Edge::Opening)];
    let mut pronoun = None;
    for s in clauses {
        let words = s.split_whitespace().collect::<Vec<_>>();
        let (actor, v, num, edge) = match (fr, words.as_slice()) {
            (false, [a, v @ ("lost" | "used" | "sold"), n, "of", "them" | "those"]) => {
                (*a, *v, *n, Edge::Outflow)
            }
            (false, [a, v @ ("gained" | "received"), n, "more"]) => (*a, *v, *n, Edge::Inflow),
            (true, [a, "en", v @ ("donne" | "vend" | "perd"), n]) => (*a, *v, *n, Edge::Outflow),
            (true, [a, "en", v @ ("reçoit" | "gagne"), n]) => (*a, *v, *n, Edge::Inflow),
            _ => return Err(Refusal::Unsupported),
        };
        if actor != owner {
            if !matches!((fr, actor), (true, "Elle" | "Il") | (false, "She" | "He"))
                || pronoun.is_some_and(|earlier| earlier != actor)
            {
                return Err(Refusal::Ambiguous);
            }
            pronoun = Some(actor);
        }
        expected.push((v, num, edge));
    }
    if expected.len() < 2
        || expected.len() != g.nodes.len()
        || g.needed.iter().copied().ne(0..expected.len())
    {
        return Err(Refusal::Missing);
    }
    let mut facts = vec![];
    for (index, ((pred, raw, edge), node)) in expected.into_iter().zip(&g.nodes).enumerate() {
        if !raw.bytes().all(|b| b.is_ascii_digit())
            || node.number != at(p, raw)
            || node.sentence != index
            || node.predicate != Some(at(p, pred))
        {
            return Err(Refusal::Source);
        }
        if node.effect != Some(edge) {
            return Err(Refusal::Conflict);
        }
        if index == 0 {
            if node.kind != Some(Kind::Direct)
                || node.head != Some(at(p, object))
                || node.parent.is_some()
                || !node.seed
            {
                return Err(Refusal::Proof);
            }
        } else if node.kind != Some(Kind::Reference) || node.parent != Some(0) {
            return Err(Refusal::Proof);
        }
        facts.push(Fact {
            number: node.number,
            item: at(p, object),
            owner: at(p, who),
            edge,
            index,
        });
    }
    Ok(facts)
}
