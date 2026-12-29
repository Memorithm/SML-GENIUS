//! Independent, closed grammar for the inventory experiment. Reconstruct the
//! question, accounts, transfers and source offsets before looking at a proposal.
//! No learner keys, lessons, arithmetic results or reference answers enter here.
use super::*;
use std::collections::BTreeMap;

struct Goal<'a> {
    owner: &'a str,
    item: &'a str,
    quantifier: &'a str,
    time: &'a str,
    french: bool,
    form: Form,
}

pub(super) fn name(s: &str) -> Result<(), Refusal> {
    let mut chars = s.chars();
    if s.len() > 64
        || !chars.next().is_some_and(char::is_uppercase)
        || chars.as_str().is_empty()
        || !chars.all(char::is_lowercase)
        || matches!(
            s,
            "He" | "She"
                | "They"
                | "It"
                | "We"
                | "You"
                | "Him"
                | "Her"
                | "Them"
                | "Someone"
                | "Somebody"
                | "Everyone"
                | "Nobody"
                | "Each"
                | "Il"
                | "Elle"
                | "Ils"
                | "Elles"
                | "On"
                | "Je"
                | "Tu"
                | "Nous"
                | "Vous"
                | "Lui"
                | "Eux"
                | "Personne"
                | "Chacun"
                | "Chacune"
                | "Unknown"
                | "Inconnu"
                | "File"
                | "Dossier"
                | "Total"
                | "Maybe"
                | "Perhaps"
                | "Environ"
        )
    {
        return Err(Refusal::Ambiguous);
    }
    Ok(())
}

pub(super) fn count_noun(s: &str) -> Result<(), Refusal> {
    if s.len() > 64
        || !s.chars().all(char::is_lowercase)
        || super::super::Unit::from(s).is_some()
        || matches!(
            s,
            "percent"
                | "pourcent"
                | "percentage"
                | "times"
                | "fois"
                | "dozen"
                | "dozens"
                | "douzaine"
                | "douzaines"
                | "hundred"
                | "thousand"
                | "million"
                | "mille"
                | "approximately"
                | "about"
                | "environ"
                | "more"
                | "less"
                | "plus"
                | "moins"
                | "now"
                | "maintenant"
                | "initially"
                | "each"
                | "chacun"
                | "chacune"
        )
    {
        return Err(Refusal::Dimension);
    }
    Ok(())
}

fn question(q: &str) -> Result<Goal<'_>, Refusal> {
    let words: Vec<_> = q
        .trim()
        .strip_suffix('?')
        .ok_or(Refusal::Missing)?
        .split_whitespace()
        .collect();
    let (owner, item, french, form) = match *words.as_slice() {
        ["How", "many", x, "does", who, "have" | "own" | "hold", "now"] => {
            (who, x, false, Form::Forward)
        }
        ["How", "many", x, "did", who, "have" | "own" | "hold", "initially"] => {
            (who, x, false, Form::Inverse)
        }
        ["Combien", "de", x, "possède" | "a", who, "maintenant"]
        | ["Combien", "de", x, who, "a-t-il" | "a-t-elle" | "possède-t-il" | "possède-t-elle", "maintenant"] => {
            (who, x, true, Form::Forward)
        }
        ["Combien", "de", x, "avait" | "possédait", who, "au", "départ"]
        | ["Combien", "de", x, who, "avait-il" | "avait-elle" | "possédait-il" | "possédait-elle", "au", "départ"] => {
            (who, x, true, Form::Inverse)
        }
        _ => return Err(Refusal::Unsupported),
    };
    name(owner)?;
    count_noun(item)?;
    Ok(Goal {
        owner,
        item,
        quantifier: words[usize::from(!french)],
        time: words[words.len() - 1],
        french,
        form,
    })
}

pub(super) fn forward_subject(q: &str) -> Result<(&str, &str, bool), Refusal> {
    let goal = question(q)?;
    if goal.form != Form::Forward {
        return Err(Refusal::Unsupported);
    }
    Ok((goal.owner, goal.item, goal.french))
}

// A transfer has exactly two participants. Direction here is always relative
// to the grammatical subject, before selection of the requested account.
pub(super) struct Entry<'a> {
    pub(super) actor: &'a str,
    pub(super) verb: &'a str,
    pub(super) item: &'a str,
    pub(super) partner: Option<&'a str>,
    pub(super) direction: Edge,
    pub(super) connector: Option<&'a str>,
}

pub(super) fn clause(sentence: &str, french: bool) -> Result<(&str, Option<Entry<'_>>), Refusal> {
    use Edge::*;
    let words: Vec<_> = sentence.split_whitespace().collect();
    let (actor, verb, number, item, partner, direction) = match (french, words.as_slice()) {
        (_, ["File", "number", n] | ["Dossier", n]) => return Ok((n, None)),
        (false, [a, v @ ("had" | "owned" | "held"), n, x])
        | (false, [a, "initially", v @ ("had" | "owned" | "held"), n, x])
        | (false, [a, v @ ("had" | "owned" | "held"), n, x, "initially"])
        | (true, [a, v @ ("avait" | "possédait"), n, x])
        | (true, [a, v @ ("avait" | "possédait"), n, x, "au", "départ"]) => {
            (a, v, n, x, None, Opening)
        }
        (false, [a, "now", v @ ("has" | "owns" | "holds"), n, x])
        | (false, [a, v @ ("has" | "owns" | "holds"), n, x, "now"])
        | (true, [a, "maintenant", v @ ("a" | "possède"), n, x])
        | (true, [a, v @ ("a" | "possède"), n, x, "maintenant"]) => (a, v, n, x, None, Closing),
        (false, [a, v @ ("gave" | "sent" | "sold"), n, x, "to", b])
        | (true, [a, v @ ("donne" | "vend" | "cède"), n, x, "à", b]) => {
            (a, v, n, x, Some(*b), Outflow)
        }
        (false, [a, v @ ("received" | "bought" | "obtained"), n, x, "from", b])
        | (true, [a, v @ ("reçoit" | "achète"), n, x, "de", b]) => (a, v, n, x, Some(*b), Inflow),
        _ => return Err(Refusal::Unsupported),
    };
    name(actor)?;
    count_noun(item)?;
    if let Some(other) = partner {
        name(other)?;
        if *actor == other {
            return Err(Refusal::Conflict);
        }
    }
    Ok((
        number,
        Some(Entry {
            actor,
            verb,
            item,
            partner,
            direction,
            connector: partner.map(|_| words[4]),
        }),
    ))
}

// Inputs are always direct subslices of the passage, including accented text.
pub(super) fn span(p: &str, part: &str) -> Span {
    let start = part.as_ptr() as usize - p.as_ptr() as usize;
    Span {
        source: Source::Passage,
        start,
        end: start + part.len(),
    }
}

struct Row<'a> {
    number: Span,
    entry: Option<Entry<'a>>,
    selected: Option<Fact>,
}

// A non-target account must admit a nonnegative history. A closing
// observation determines the missing opening, including for a recipient.
// Retaining the minimum prefix catches an overdraft later repaid.
#[derive(Default)]
struct Account {
    opening: Option<i128>,
    net: i128,
    minimum: i128,
    moved: bool,
    closed: bool,
}

impl Account {
    fn record(&mut self, edge: Edge, raw: &str) -> Result<(), Refusal> {
        let n = raw.parse::<i128>().map_err(|_| Refusal::Domain)?;
        if self.closed {
            return Err(Refusal::Conflict);
        }
        match edge {
            Edge::Opening if !self.moved && self.opening.is_none() => self.opening = Some(n),
            Edge::Closing => {
                let initial = n.checked_sub(self.net).ok_or(Refusal::Domain)?;
                if self.opening.is_some_and(|known| known != initial) {
                    return Err(Refusal::Conflict);
                }
                self.opening = Some(initial);
                self.closed = true;
            }
            Edge::Inflow | Edge::Outflow => {
                self.moved = true;
                let change = if edge == Edge::Inflow { n } else { -n };
                self.net = self.net.checked_add(change).ok_or(Refusal::Domain)?;
                self.minimum = self.minimum.min(self.net);
            }
            _ => return Err(Refusal::Conflict),
        }
        if let Some(start) = self.opening {
            if start.checked_add(self.minimum).ok_or(Refusal::Domain)? < 0 {
                return Err(Refusal::Domain);
            }
        }
        Ok(())
    }
}

fn reconstruct<'q, 'p>(q: &'q str, p: &'p str) -> Result<(Goal<'q>, Vec<Row<'p>>), Refusal> {
    use Edge::*;
    super::super::source_bounds(q, p).map_err(|_| Refusal::Source)?;
    let goal = question(q)?;
    let mut rows = Vec::new();
    let mut accounts = BTreeMap::<_, Account>::new();
    let mut anchor = None;
    let mut transfer = false;
    let body = p.trim_end().strip_suffix('.').ok_or(Refusal::Source)?;
    for (index, sentence) in body.split('.').enumerate() {
        if index >= 256 {
            return Err(Refusal::Budget);
        }
        let (raw, entry) = clause(sentence, goal.french)?;
        if raw.len() > 155
            || !raw.bytes().all(|c| c.is_ascii_digit())
            || (raw.len() > 1 && raw.starts_with('0'))
        {
            return Err(Refusal::Domain);
        }
        let number = span(p, raw);
        let mut selected = None;
        if let Some(e) = &entry {
            // Validate chronology on both sides, even when a row is unrelated.
            for owner in [Some(e.actor), e.partner].into_iter().flatten() {
                let edge = match (owner == e.actor, e.direction) {
                    (false, Inflow) => Outflow,
                    (false, Outflow) => Inflow,
                    (_, d) => d,
                };
                if owner != goal.owner || e.item != goal.item {
                    accounts
                        .entry((owner, e.item))
                        .or_default()
                        .record(edge, raw)?;
                    continue;
                }
                if anchor == Some(Closing) || (transfer && edge == Opening) {
                    return Err(Refusal::Conflict);
                }
                if matches!(edge, Opening | Closing) {
                    if anchor.replace(edge).is_some() {
                        return Err(Refusal::Conflict);
                    }
                } else {
                    transfer = true;
                }
                selected = Some(Fact {
                    number,
                    item: span(p, e.item),
                    owner: span(p, owner),
                    edge,
                    index,
                });
            }
        }
        rows.push(Row {
            number,
            entry,
            selected,
        });
    }
    match (anchor, goal.form) {
        (None, _) => return Err(Refusal::Missing),
        (Some(Opening), Form::Forward) | (Some(Closing), Form::Inverse) if transfer => (),
        _ => return Err(Refusal::Unsupported),
    }
    Ok((goal, rows))
}

type Binding = (Vec<Fact>, Vec<(usize, Exclusion)>);
// Compare source boundaries as well as roles. Repeated counts at different
// offsets cannot be exchanged, even when the arithmetic would be unchanged.
pub(super) fn check(
    q: &str,
    p: &str,
    obs: &[Observation],
    roles: &[Edge],
    form: Form,
    target: &Target,
) -> Result<Binding, Refusal> {
    let (goal, rows) = reconstruct(q, p)?;
    let ask = |part: &str| Span {
        source: Source::Question,
        ..span(q, part)
    };
    if form != goal.form || roles.len() != rows.len() || obs.len() != rows.len() {
        return Err(Refusal::Proof);
    }
    if target.question != Some(ask(q))
        || target.owner != Some(ask(goal.owner))
        || target.item != Some(ask(goal.item))
        || target.quantifiers != [ask(goal.quantifier)]
        || target
            .temporal
            .iter()
            .filter(|s| s.source == Source::Question)
            .copied()
            .ne([ask(goal.time)])
        || !target.qualifications.is_empty()
    {
        return Err(Refusal::Source);
    }
    let mut facts = Vec::new();
    let mut excluded = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        let o = &obs[index];
        if roles[index] != row.selected.map_or(Edge::Other, |f| f.edge) {
            return Err(Refusal::Proof);
        }
        if o.number != row.number
            || o.sentence != Some(index)
            || o.magnitude != p[row.number.start..row.number.end]
            || o.ratio
            || o.percent
            || o.spelled
            || o.unit_kind.is_some()
            || o.scale.is_some()
        {
            return Err(Refusal::Source);
        }
        if row.selected.is_none() {
            let reason = match &row.entry {
                None => Exclusion::Identifier,
                Some(e) if e.item != goal.item => Exclusion::OtherItem,
                Some(_) => Exclusion::OtherOwner,
            };
            excluded.push((index, reason));
        }
        if let Some(e) = row.entry {
            let at = |s| span(p, s);
            if o.subject != Some(at(e.actor))
                || o.predicate != Some(at(e.verb))
                || o.counterparty != e.partner.map(at)
                || o.connector != e.connector.map(at)
                || o.item != Some(at(e.item))
            {
                return Err(Refusal::Source);
            }
        }
        facts.extend(row.selected);
    }
    Ok((facts, excluded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverted_direction_with_utf8_and_document_metadata() {
        let q = "Combien de jetons Léa avait-elle au départ ?";
        let p = "Dossier 75. Éva donne 3 jetons à Léa. Léa possède 9 jetons maintenant.";
        let (target, observed, _) = observe::extract(q, p).unwrap();
        let roles = [Edge::Other, Edge::Inflow, Edge::Closing];
        let (facts, excluded) = check(q, p, &observed, &roles, Form::Inverse, &target).unwrap();
        assert!(matches!(excluded.as_slice(), [(0, Exclusion::Identifier)]));
        assert_eq!(facts.len(), 2);
        let owner = facts[0].owner;
        assert_eq!(&p[owner.start..owner.end], "Léa");
        assert_eq!((facts[0].index, facts[1].index), (1, 2));
        let reversed = [Edge::Other, Edge::Outflow, Edge::Closing];
        assert!(check(q, p, &observed, &reversed, Form::Inverse, &target).is_err());
    }

    #[test]
    fn mutations_do_not_borrow_a_valid_proof() {
        let q = "How many rings does Ada have now?";
        let p = "Ada had 5 rings. Bea received 5 rings from Ada.";
        let (mut target, mut observed, _) = observe::extract(q, p).unwrap();
        let roles = [Edge::Opening, Edge::Outflow];
        check(q, p, &observed, &roles, Form::Forward, &target).unwrap();
        assert!(check(q, p, &observed, &roles, Form::Inverse, &target).is_err());
        let first = observed[0].number;
        observed[0].number = observed[1].number;
        assert!(check(q, p, &observed, &roles, Form::Forward, &target).is_err());
        observed[0].number = first;
        target.owner = observed[0].subject;
        assert!(check(q, p, &observed, &roles, Form::Forward, &target).is_err());
    }

    #[test]
    fn all_wrong_direction_masks_fail_after_correct_reading() {
        // Unlike the suggested triplet, the forward grammar accepts exactly
        // one observed endpoint for the requested account. Keep both transfers
        // in the same lexical item and use the accepted source-bound observer.
        let q = "How many rings does Ada have now?";
        let p = "Ada had 8 rings. Ada gave 3 rings to Bea. Bea gave 2 rings to Ada.";
        let (target, observed, _) = observe::extract(q, p).unwrap();
        let correct = [Edge::Opening, Edge::Outflow, Edge::Inflow];
        let (facts, excluded) = check(q, p, &observed, &correct, Form::Forward, &target)
            .expect("closed-fragment positive control");
        assert_eq!(facts.len(), 3);
        assert!(excluded.is_empty());
        for mask in 1..4 {
            let mut mutated = correct;
            if mask & 1 != 0 {
                mutated[1] = Edge::Inflow;
            }
            if mask & 2 != 0 {
                mutated[2] = Edge::Outflow;
            }
            assert!(
                matches!(
                    check(q, p, &observed, &mutated, Form::Forward, &target),
                    Err(Refusal::Proof)
                ),
                "mask {mask}"
            );
        }
        let p = "Ada had 5 rings. Bea received 5 rings from Ada.";
        let (target, observed, _) = observe::extract(q, p).unwrap();
        check(
            q,
            p,
            &observed,
            &[Edge::Opening, Edge::Outflow],
            Form::Forward,
            &target,
        )
        .unwrap();
        assert!(matches!(
            check(
                q,
                p,
                &observed,
                &[Edge::Opening, Edge::Inflow],
                Form::Forward,
                &target
            ),
            Err(Refusal::Proof)
        ));
    }

    #[test]
    fn non_target_balances_must_admit_every_prefix() {
        let q = "How many rings does Ada have now?";
        for raw in [
            "Ada had 5 rings. Bea had 1 rings. Bea gave 2 rings to Ada.",
            "Ada had 5 rings. Bea had 1 rings. Ada bought 2 rings from Bea.",
            "Ada had 5 rings. Ada sent 3 rings to Bea. Bea now has 2 rings.",
            "Ada had 5 rings. Bea gave 4 rings to Ada. Ada gave 3 rings to Bea. Bea now has 2 rings.",
            "Ada had 5 rings. Bea had 3 rings. Bea gave 2 rings to Ada. Bea now has 4 rings.",
            "Ada had 5 rings. Bea now has 3 rings. Bea gave 2 rings to Ada.",
        ] {
            assert!(reconstruct(q, raw).is_err());
        }
        // Opening inferred from closing is exactly enough at the lowest prefix.
        let feasible = "Ada had 5 rings. Bea gave 4 rings to Ada. Ada gave 3 rings to Bea. Bea now has 3 rings.";
        assert!(reconstruct(q, feasible).is_ok());
    }

    #[test]
    fn unsupported_or_ambiguous_raw_sources_fail_closed() {
        let q = "How many rings does Ada have now?";
        for raw in [
            "Ada had 3 rings. Ada gave 2 rings to Ada.",
            "Ada had 3 rings. She gave 2 rings to Bea.",
            "Ada had about 3 rings. Ada gave 2 rings to Bea.",
            "Ada had 3 rings. Ada gave 2 rings.",
            "Ada had 3 rings. Ada gave 1.5 rings to Bea.",
            "Ada had 3 rings. Ada had 4 rings. Ada gave 2 rings to Bea.",
            "Ada gave 2 rings to Bea. Ada had 3 rings.",
            "Ada had 5 rings. Ada gave 2 rings to Bea. Ada now has 3 rings.",
            "Ada had 3 rings. Ada gave 2 rings to Bea. Ada had 2 kg.",
        ] {
            assert!(reconstruct(q, raw).is_err());
        }
    }
}
