//! Independent veto. Rebind the complete source using the inventory
//! witness, then walk each account from its observed endpoint.
use super::*;
use std::collections::BTreeMap;

fn natural(word: &str) -> Result<(), Refusal> {
    if word.is_empty()
        || word.len() > 18
        || !word.bytes().all(|c| c.is_ascii_digit())
        || (word.len() > 1 && word.starts_with('0'))
    {
        return Err(Refusal::Domain);
    }
    Ok(())
}

fn question(q: &str) -> Result<(Goal, bool), Refusal> {
    let words: Vec<_> = q
        .trim()
        .strip_suffix('?')
        .ok_or(Refusal::Missing)?
        .split_whitespace()
        .collect();
    let (fr, item, verb, a, b, when) = match *words.as_slice() {
        ["How", "many", x, v, a, "have", ref tail @ ..] => (false, x, v, a, None, tail),
        ["How", "many", x, v, a, "and", b, "have", ref tail @ ..] => {
            (false, x, v, a, Some(b), tail)
        }
        ["Combien", "de", x, v, a, "et", b, ref tail @ ..] => (true, x, v, a, Some(b), tail),
        ["Combien", "de", x, v, a, ref tail @ ..] => (true, x, v, a, None, tail),
        _ => return Err(Refusal::Unsupported),
    };
    witness::count_noun(item)?;
    witness::name(a)?;
    if let Some(b) = b {
        witness::name(b)?;
        if a == b {
            return Err(Refusal::Ambiguous);
        }
    }
    let moment = match (fr, when) {
        (false, ["now"]) | (true, ["maintenant"]) => Moment::Now,
        (false, ["initially"]) | (true, ["au", "départ"]) => Moment::Initial,
        (false, ["after", "transfer", n]) | (true, ["après", "le", "transfert", n]) => {
            natural(n)?;
            Moment::After(n.parse().map_err(|_| Refusal::Domain)?)
        }
        _ => return Err(Refusal::Unsupported),
    };
    let expected = match (fr, b.is_some(), moment == Moment::Now) {
        (true, true, true) => "ont",
        (true, false, true) => "a",
        (true, true, false) => "avaient",
        (true, false, false) => "avait",
        (false, true, true) => "do",
        (false, false, true) => "does",
        (false, _, false) => "did",
    };
    if verb != expected {
        return Err(Refusal::Conflict);
    }
    let pos = |s| question_span(q, s);
    Ok((
        Goal {
            owners: std::iter::once(a).chain(b).map(pos).collect(),
            item: pos(item),
            time: pos(when[when.len() - 1]),
            moment,
        },
        fr,
    ))
}

#[derive(Default)]
struct Account {
    anchor: Option<(usize, Edge)>,
    // Global rank, passage row, direction for this account.
    changes: Vec<(usize, usize, i8)>,
}
type Book<'a> = BTreeMap<(&'a str, &'a str), Account>;

impl Account {
    fn record(&mut self, row: usize, edge: Edge) -> Result<(), Refusal> {
        if self.anchor.is_some() || (edge == Edge::Opening && !self.changes.is_empty()) {
            return Err(Refusal::Conflict);
        }
        self.anchor = Some((row, edge));
        Ok(())
    }
    fn change(&mut self, ordinal: usize, row: usize, sign: i8) -> Result<(), Refusal> {
        if matches!(self.anchor, Some((_, Edge::Closing))) {
            return Err(Refusal::Conflict);
        }
        self.changes.push((ordinal, row, sign));
        Ok(())
    }
    fn project(&self, cut: usize, len: usize) -> Result<Vec<i8>, Refusal> {
        let mut path = vec![0; len];
        let (row, edge) = self.anchor.ok_or(Refusal::Missing)?;
        path[row] = 1;
        if edge == Edge::Opening {
            for &(t, i, s) in &self.changes {
                if t > cut {
                    break;
                }
                path[i] = s;
            }
        } else {
            for &(t, i, s) in self.changes.iter().rev() {
                if t <= cut {
                    break;
                }
                path[i] = -s;
            }
        }
        Ok(path)
    }

    // At most 128 rows of at most 18 digits, even a unit perturbation
    // and reconstruction of both endpoints fit comfortably into i128.
    fn balance(&self, values: &[i128], cut: usize) -> Option<i128> {
        let (i, edge) = self.anchor?;
        let mut value = values[i];
        if edge == Edge::Closing {
            for &(_, j, s) in &self.changes {
                value -= i128::from(s) * values[j]
            }
        }
        if value < 0 {
            return None;
        }
        let mut at = value;
        for &(rank, j, s) in &self.changes {
            value += i128::from(s) * values[j];
            if value < 0 {
                return None;
            }
            if rank <= cut {
                at = value
            }
        }
        Some(at)
    }
}

fn bind<'a>(p: &'a str, fr: bool, rows: &[Observation]) -> Result<(Book<'a>, usize), Refusal> {
    let mut book = Book::new();
    let mut rank = 0;
    let mut clauses = p
        .trim()
        .strip_suffix('.')
        .ok_or(Refusal::Source)?
        .split('.');
    let pos = |s| witness::span(p, s);
    for (i, row) in rows.iter().enumerate() {
        let (n, event) = witness::clause(clauses.next().ok_or(Refusal::Missing)?, fr)?;
        natural(n)?;
        let mut expected = Observation {
            number: pos(n),
            actor: None,
            item: None,
            predicate: None,
            peer: None,
            connector: None,
            role: Edge::Other,
        };
        if let Some(e) = event {
            expected.actor = Some(pos(e.actor));
            expected.item = Some(pos(e.item));
            expected.predicate = Some(pos(e.verb));
            expected.peer = e.partner.map(pos);
            expected.connector = e.connector.map(pos);
            expected.role = e.direction;
            let subject = book.entry((e.actor, e.item)).or_default();
            if let Some(peer) = e.partner {
                rank += 1;
                let s = if e.direction == Edge::Inflow { 1 } else { -1 };
                subject.change(rank, i, s)?;
                book.entry((peer, e.item))
                    .or_default()
                    .change(rank, i, -s)?;
            } else {
                subject.record(i, e.direction)?;
            }
        }
        if &expected != row {
            return Err(Refusal::Conflict);
        }
    }
    if clauses.next().is_some() {
        return Err(Refusal::Source);
    }
    Ok((book, rank))
}

fn partition(paths: &[Vec<i8>], coefficients: &[i8], len: usize) -> Result<Certificate, Refusal> {
    if coefficients.len() != len {
        return Err(Refusal::Proof);
    }
    let mut cert = Certificate {
        support: vec![],
        cancelled: vec![],
        outside: vec![],
        indispensable: vec![],
        locked: vec![],
        unobserved_accounts: 0,
    };
    for (i, &c) in coefficients.iter().enumerate() {
        if c != paths.iter().map(|path| path[i]).sum::<i8>() || !(-1..=1).contains(&c) {
            return Err(Refusal::Conflict);
        }
        if c != 0 {
            cert.support.push(i)
        } else if paths.iter().any(|path| path[i] != 0) {
            cert.cancelled.push(i)
        } else {
            cert.outside.push(i)
        }
    }
    Ok(cert)
}

pub(super) fn certify(
    q: &str,
    p: &str,
    plan: &Plan,
) -> Result<(Certificate, Vec<Fact>, i128), Refusal> {
    let (goal, fr) = question(q)?;
    if goal != plan.goal {
        return Err(Refusal::Source);
    }
    let (book, total) = bind(p, fr, &plan.rows)?;
    let cut = match goal.moment {
        Moment::Initial => 0,
        Moment::Now => total,
        Moment::After(i) if i > 0 && i <= total => i,
        _ => return Err(Refusal::Missing),
    };
    let text = |s: Span| &q[s.start..s.end];
    let mut targets = Vec::new();
    let mut paths = Vec::new();
    for &owner in &goal.owners {
        let account = book
            .get(&(text(owner), text(goal.item)))
            .ok_or(Refusal::Missing)?;
        paths.push(account.project(cut, plan.rows.len())?);
        targets.push(account);
    }
    if plan.paths != paths {
        return Err(Refusal::Conflict);
    }
    let mut cert = partition(&paths, &plan.coefficients, plan.rows.len())?;

    // Selection is now complete. Reconstruct physical histories separately
    // from the reduced program, including unrelated or cancelled transfers.
    let mut values: Vec<i128> = plan
        .rows
        .iter()
        .map(|r| {
            p[r.number.start..r.number.end]
                .parse()
                .map_err(|_| Refusal::Domain)
        })
        .collect::<Result<_, _>>()?;
    // A free external opening may always cover a finite sequence of debits.
    cert.unobserved_accounts = book.values().filter(|a| a.anchor.is_none()).count();
    let valid = |v: &[i128]| {
        book.values()
            .all(|a| a.anchor.is_none() || a.balance(v, cut).is_some())
    };
    if !valid(&values) {
        return Err(Refusal::Domain);
    }
    let expected = targets
        .iter()
        .map(|a| a.balance(&values, cut))
        .sum::<Option<i128>>()
        .ok_or(Refusal::Domain)?;
    let mut terms = Vec::new();
    for &i in &cert.support {
        // With all other observations fixed every balance is affine in
        // this coordinate. Its feasible integers form an interval.
        let old = values[i];
        let movable = [old - 1, old + 1].into_iter().any(|alt| {
            values[i] = alt;
            alt >= 0 && valid(&values)
        });
        values[i] = old;
        if movable {
            cert.indispensable.push(i)
        } else {
            cert.locked.push(i)
        }
        let r = &plan.rows[i];
        let k = paths
            .iter()
            .position(|path| path[i] != 0)
            .ok_or(Refusal::Proof)?;
        let actor = r.actor.ok_or(Refusal::Source)?;
        let owner = if p[actor.start..actor.end] == *text(goal.owners[k]) {
            actor
        } else {
            r.peer.ok_or(Refusal::Source)?
        };
        let edge = match r.role {
            Edge::Opening | Edge::Closing => r.role,
            _ if plan.coefficients[i] == 1 => Edge::Inflow,
            _ => Edge::Outflow,
        };
        terms.push(Fact {
            index: i,
            number: r.number,
            item: r.item.ok_or(Refusal::Dimension)?,
            owner,
            edge,
        });
    }
    terms.sort_by_key(|f| f.edge == Edge::Outflow);
    Ok((cert, terms, expected))
}
/// Reconstruct the reference goal from the already existing independent closed
/// transfer witness. No learned plan, candidate expression or answer is read.
pub(super) fn reference_plan(q: &str, p: &str) -> Result<(Plan, Certificate, i128), Refusal> {
    let (goal, fr) = question(q)?;
    let mut rows = Vec::new();
    // This closed English/French reference has no cross-script identity resolver.
    // Restrict certification, not source ingestion, to its supported Latin names.
    let latin_name = |name: &str| {
        name.chars().all(|c| {
            matches!(c,
        'A'..='Z' | 'a'..='z' | '\u{00c0}'..='\u{00d6}' | '\u{00d8}'..='\u{00f6}' |
        '\u{00f8}'..='\u{024f}' | '\u{1e00}'..='\u{1eff}')
        })
    };
    if goal.owners.iter().any(|s| !latin_name(&q[s.start..s.end])) {
        return Err(Refusal::Ambiguous);
    }
    // This diagnostic reference does not prove event identity or morphology.
    // Refuse rather than attach a certificate to an unresolved split account
    // or to two potentially co-referent descriptions of one movement.
    let mut items = std::collections::BTreeMap::new();
    let target_item = &q[goal.item.start..goal.item.end];
    let lemma = |item: &str| {
        crate::episodic::text::tokenize(item)
            .first()
            .map(|t| t.lemma.clone())
            .unwrap_or_default()
    };
    items.insert(lemma(target_item), target_item);
    let mut movements = std::collections::BTreeSet::new();
    let pos = |s| witness::span(p, s);
    for clause in p
        .trim()
        .strip_suffix('.')
        .ok_or(Refusal::Source)?
        .split('.')
    {
        if rows.len() == 128 {
            return Err(Refusal::Budget);
        }
        let (n, event) = witness::clause(clause, fr)?;
        natural(n)?;
        let mut row = Observation {
            number: pos(n),
            actor: None,
            item: None,
            predicate: None,
            peer: None,
            connector: None,
            role: Edge::Other,
        };
        if let Some(e) = event {
            if !latin_name(e.actor) || e.partner.is_some_and(|peer| !latin_name(peer)) {
                return Err(Refusal::Ambiguous);
            }
            let object = lemma(e.item);
            if items.get(&object).is_some_and(|&old| old != e.item) {
                return Err(Refusal::Ambiguous);
            }
            items.insert(object, e.item);
            if let Some(peer) = e.partner {
                let (from, to) = match e.direction {
                    Edge::Outflow => (e.actor, peer),
                    Edge::Inflow => (peer, e.actor),
                    _ => return Err(Refusal::Unsupported),
                };
                if !movements.insert((from, to, e.item, n)) {
                    return Err(Refusal::Ambiguous);
                }
            }
            row.actor = Some(pos(e.actor));
            row.item = Some(pos(e.item));
            row.predicate = Some(pos(e.verb));
            row.peer = e.partner.map(pos);
            row.connector = e.connector.map(pos);
            row.role = e.direction;
        }
        rows.push(row);
    }
    let (book, total) = bind(p, fr, &rows)?;
    let cut = match goal.moment {
        Moment::Initial => 0,
        Moment::Now => total,
        Moment::After(i) if i > 0 && i <= total => i,
        _ => return Err(Refusal::Missing),
    };
    let text = |s: Span| &q[s.start..s.end];
    // An unqualified ordinal could count all transfers, only this object,
    // or only changes involving the requested owners. Never silently choose
    // when the resulting source polynomial differs or the rank is undefined.
    let mut alternate_cuts = Vec::new();
    if let Moment::After(i) = goal.moment {
        let mut object_ranks = std::collections::BTreeSet::new();
        let mut account_ranks = std::collections::BTreeSet::new();
        for (&(owner, item), account) in &book {
            if item == text(goal.item) {
                object_ranks.extend(account.changes.iter().map(|&(rank, _, _)| rank));
                if goal.owners.iter().any(|&span| text(span) == owner) {
                    account_ranks.extend(account.changes.iter().map(|&(rank, _, _)| rank));
                }
            }
        }
        for ranks in [&object_ranks, &account_ranks] {
            alternate_cuts.push(*ranks.iter().nth(i - 1).ok_or(Refusal::Ambiguous)?);
        }
    }
    let mut paths = Vec::new();
    for &owner in &goal.owners {
        let account = book
            .get(&(text(owner), text(goal.item)))
            .ok_or(Refusal::Missing)?;
        let path = account.project(cut, rows.len())?;
        for &alternate in &alternate_cuts {
            if account.project(alternate, rows.len())? != path {
                return Err(Refusal::Ambiguous);
            }
        }
        paths.push(path);
    }
    let coefficients: Vec<i8> = (0..rows.len())
        .map(|i| paths.iter().map(|path| path[i]).sum())
        .collect();
    let plan = Plan {
        goal,
        rows,
        paths,
        coefficients,
    };
    let (certificate, _, expected) = certify(q, p, &plan)?;
    Ok((plan, certificate, expected))
}

pub(super) fn goal_reference(q: &str, p: &str) -> Result<(Vec<(Span, i8)>, i128), Refusal> {
    let (plan, _, expected) = reference_plan(q, p)?;
    let terms = plan
        .rows
        .iter()
        .zip(plan.coefficients)
        .filter_map(|(r, c)| (c != 0).then_some((r.number, c)))
        .collect();
    Ok((terms, expected))
}
