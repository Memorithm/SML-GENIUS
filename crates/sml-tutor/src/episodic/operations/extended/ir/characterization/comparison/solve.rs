//! Backward path selection, checked independently by propagation from all
//! observed stocks. No candidate can use its numerical result to pick a path.
use super::{Fact, Link, Mode, Plan, Refusal, Relation, Target};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) fn plan(facts: Vec<Fact>, target: Target, mode: Mode) -> Result<Plan, Refusal> {
    if !facts.iter().any(|f| f.parent.is_some()) {
        return Err(Refusal::Missing);
    }
    let mut paths = Vec::new();
    let mut needed = BTreeSet::new();
    for goal in &target.accounts {
        let mut queue = VecDeque::from([(goal.clone(), Vec::<Link>::new())]);
        let mut seen = BTreeSet::new();
        let mut solved = None;
        while let Some((at, back)) = queue.pop_front() {
            if !seen.insert(at.clone()) {
                return Err(Refusal::Conflict);
            }
            for (row, f) in facts.iter().enumerate() {
                if back.last().is_some_and(|x| x.row == row) {
                    continue;
                }
                let Some(peer) = &f.parent else {
                    if at == f.owner {
                        let mut path = back.clone();
                        path.push(Link {
                            row,
                            from: at.clone(),
                            to: at.clone(),
                            inverse: false,
                        });
                        path.reverse();
                        if solved.replace(path).is_some() {
                            return Err(Refusal::Ambiguous);
                        }
                    }
                    continue;
                };
                let (from, inverse) = if f.owner == at {
                    (peer, false)
                } else if *peer == at && mode == Mode::Both {
                    (&f.owner, true)
                } else {
                    continue;
                };
                let mut next = back.clone();
                next.push(Link {
                    row,
                    from: from.clone(),
                    to: at.clone(),
                    inverse,
                });
                queue.push_back((from.clone(), next));
            }
        }
        let path = solved.ok_or(Refusal::Missing)?;
        needed.extend(path.iter().map(|x| x.row));
        paths.push(path);
    }
    Ok(Plan {
        facts,
        target,
        paths,
        needed: needed.into_iter().collect(),
    })
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Amount {
    pub shift: Option<(u64, bool)>,
    pub numerator: u64,
    pub denominator: u64,
}

// Exact positive ratio of the two account values, including relative
// increases and reductions. Scalar reference only, never an answer source.
fn derive(stock: u64, role: Relation, a: Amount, inverse: bool) -> Option<u64> {
    let move_by = |x: u128, undo: bool| match a.shift {
        None => Some(x),
        Some((v, add)) if add ^ undo => x.checked_add(u128::from(v)),
        Some((v, _)) => x.checked_sub(u128::from(v)),
    };
    let x = if inverse {
        move_by(stock.into(), true)?
    } else {
        stock.into()
    };
    let n = u128::from(a.numerator);
    let d = u128::from(a.denominator);
    let result = match role {
        Relation::Stock => return None,
        Relation::Plus | Relation::Minus => {
            if d != 1 {
                return None;
            }
            if (role == Relation::Plus) ^ inverse {
                x + n
            } else {
                x.checked_sub(n)?
            }
        }
        _ => {
            let factor = match role {
                Relation::Raise => d + n,
                Relation::Reduce => d.checked_sub(n)?,
                _ => n,
            };
            if factor == 0 {
                return None;
            }
            let (m, k) = if inverse { (d, factor) } else { (factor, d) };
            if x * m % k != 0 {
                return None;
            }
            x * m / k
        }
    };
    let result = if inverse {
        result
    } else {
        move_by(result, false)?
    };
    (result <= 1_000_000_000_000).then_some(result as u64)
}

pub(super) fn check(plan: &Plan, amounts: &[Amount]) -> Result<u64, Refusal> {
    if amounts.len() != plan.facts.len() || plan.paths.len() != plan.target.accounts.len() {
        return Err(Refusal::Proof);
    }
    let mut known = BTreeMap::new();
    let mut pending = BTreeSet::new();
    for (i, f) in plan.facts.iter().enumerate() {
        if f.relation == Relation::Stock {
            if f.parent.is_some()
                || amounts[i].denominator != 1
                || known
                    .insert(f.owner.as_str(), (amounts[i].numerator, vec![(i, false)]))
                    .is_some()
            {
                return Err(Refusal::Conflict);
            }
        } else {
            pending.insert(i);
        }
    }
    while !pending.is_empty() {
        let mut step = None;
        for &i in &pending {
            let f = &plan.facts[i];
            let a = f.owner.as_str();
            let b = f.parent.as_deref().ok_or(Refusal::Source)?;
            match (known.get(a), known.get(b)) {
                (Some(_), Some(_)) => return Err(Refusal::Conflict),
                (Some(x), None) => step = Some((i, b, x, true)),
                (None, Some(x)) => step = Some((i, a, x, false)),
                _ => continue,
            }
            break;
        }
        let (i, name, (stock, history), inverse) = step.ok_or(Refusal::Missing)?;
        let n =
            derive(*stock, plan.facts[i].relation, amounts[i], inverse).ok_or(Refusal::Domain)?;
        let mut path = history.clone();
        path.push((i, inverse));
        known.insert(name, (n, path));
        pending.remove(&i);
    }
    let mut support = BTreeSet::new();
    let mut total = 0u64;
    for (k, name) in plan.target.accounts.iter().enumerate() {
        let (value, path) = known.get(name.as_str()).ok_or(Refusal::Missing)?;
        let proposed = &plan.paths[k];
        if proposed.len() != path.len() {
            return Err(Refusal::Proof);
        }
        for (&(i, inverse), link) in path.iter().zip(proposed) {
            let f = &plan.facts[i];
            let peer = f.parent.as_ref().unwrap_or(&f.owner);
            let (from, to) = if inverse {
                (&f.owner, peer)
            } else {
                (peer, &f.owner)
            };
            if (link.row, link.inverse, &link.from, &link.to) != (i, inverse, from, to) {
                return Err(Refusal::Proof);
            }
            support.insert(i);
        }
        total = if plan.target.difference && k > 0 {
            total.checked_sub(*value)
        } else {
            total.checked_add(*value)
        }
        .ok_or(Refusal::Domain)?;
    }
    if support.into_iter().ne(plan.needed.iter().copied()) {
        return Err(Refusal::Proof);
    }
    Ok(total)
}
