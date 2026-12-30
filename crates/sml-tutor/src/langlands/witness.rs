//! Closed, typed fragment for proposing and replaying small Lean proof terms.
//! A score cannot admit a step. Each rule is checked against earlier facts,
//! then the resulting closed lambda is available for independent Lean replay.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_STEPS: usize = 32;
const MAX_TRIALS: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Term {
    pub sort: u16,
    pub id: u16,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Prop {
    Atom(u16),
    Eq(Term, Term),
    Pred(u16, Term),
    Imp(Box<Prop>, Box<Prop>),
    Iff(Box<Prop>, Box<Prop>),
    EqProp(Box<Prop>, Box<Prop>),
}

impl Prop {
    pub fn imp(a: Self, b: Self) -> Self {
        Self::Imp(Box::new(a), Box::new(b))
    }
    pub fn iff(a: Self, b: Self) -> Self {
        Self::Iff(Box::new(a), Box::new(b))
    }
    pub fn eq_prop(a: Self, b: Self) -> Self {
        Self::EqProp(Box::new(a), Box::new(b))
    }

    fn lean(&self) -> String {
        match self {
            Self::Atom(a) => format!("a{a}"),
            Self::Eq(a, b) => format!("(x{} = x{})", a.id, b.id),
            Self::Pred(p, t) => format!("(p{p} x{})", t.id),
            Self::Imp(a, b) => format!("({} → {})", a.lean(), b.lean()),
            Self::Iff(a, b) => format!("({} ↔ {})", a.lean(), b.lean()),
            Self::EqProp(a, b) => format!("({} = {})", a.lean(), b.lean()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal {
    pub hypotheses: Vec<Prop>,
    pub target: Prop,
}

/// Hyp indexes the original hypothesis list. Every other index points to
/// a strictly earlier step, including steps that introduce hypotheses.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Step {
    Hyp(usize),
    Mp(usize, usize),
    IffMp(usize, usize),
    IffMpr(usize, usize),
    EqMp(usize, usize),
    EqMpr(usize, usize),
    Symm(usize),
    Trans(usize, usize),
    Subst(usize, usize),
    ToIff(usize),
    PropExt(usize),
}

#[derive(Default)]
struct Context {
    sorts: BTreeSet<u16>,
    atoms: BTreeSet<u16>,
    terms: BTreeMap<u16, u16>,
    predicates: BTreeMap<u16, u16>,
    nodes: usize,
}

impl Context {
    fn term(&mut self, t: Term) -> Result<(), String> {
        self.sorts.insert(t.sort);
        if self.terms.insert(t.id, t.sort).is_some_and(|s| s != t.sort) {
            return Err("term used at two different sorts".into());
        }
        Ok(())
    }

    fn visit(&mut self, p: &Prop, depth: usize) -> Result<(), String> {
        self.nodes += 1;
        if depth > 24 || self.nodes > 1024 {
            return Err("formula budget exceeded".into());
        }
        match p {
            Prop::Atom(a) => {
                self.atoms.insert(*a);
            }
            Prop::Eq(a, b) => {
                if a.sort != b.sort {
                    return Err("heterogeneous equality".into());
                }
                self.term(*a)?;
                self.term(*b)?;
            }
            Prop::Pred(id, t) => {
                self.term(*t)?;
                if self
                    .predicates
                    .insert(*id, t.sort)
                    .is_some_and(|s| s != t.sort)
                {
                    return Err("predicate applied outside its domain".into());
                }
            }
            Prop::Imp(a, b) | Prop::EqProp(a, b) | Prop::Iff(a, b) => {
                self.visit(a, depth + 1)?;
                self.visit(b, depth + 1)?;
            }
        }
        Ok(())
    }
}

fn context(goal: &Goal) -> Result<Context, String> {
    if goal.hypotheses.len() > MAX_STEPS {
        return Err("hypothesis budget exceeded".into());
    }
    let mut ctx = Context::default();
    for p in goal.hypotheses.iter().chain([&goal.target]) {
        ctx.visit(p, 0)?;
    }
    Ok(ctx)
}

fn binders(goal: &Goal) -> Result<String, String> {
    let c = context(goal)?;
    Ok(c.sorts
        .iter()
        .map(|s| format!("(s{s} : Type)"))
        .chain(c.terms.iter().map(|(i, s)| format!("(x{i} : s{s})")))
        .chain(
            c.predicates
                .iter()
                .map(|(i, s)| format!("(p{i} : s{s} → Prop)")),
        )
        .chain(c.atoms.iter().map(|i| format!("(a{i} : Prop)")))
        .chain(
            goal.hypotheses
                .iter()
                .enumerate()
                .map(|(i, p)| format!("(_h{i} : {})", p.lean())),
        )
        .collect::<Vec<_>>()
        .join(" "))
}

/// Universally quantified type of the emitted term, with exactly the supplied
/// hypotheses. All names are derived from typed numeric identifiers.
pub fn statement(goal: &Goal) -> Result<String, String> {
    Ok(format!("∀ {}, {}", binders(goal)?, goal.target.lean()))
}

// Only this code determines the type of a new fact. No target, search rank,
// fitted weights or caller-supplied conclusion participates in inference.
fn infer(hypotheses: &[Prop], facts: &[Prop], step: Step) -> Result<(Prop, String), String> {
    use Prop::*;
    use Step::*;
    let get = |i: usize| facts.get(i).ok_or_else(|| format!("unavailable step {i}"));
    let bad = || format!("invalid premises for {step:?}");
    let result = match step {
        Hyp(i) => (hypotheses.get(i).ok_or_else(bad)?.clone(), format!("_h{i}")),
        Mp(i, j) => match get(i)? {
            Imp(a, b) if get(j)? == a.as_ref() => ((**b).clone(), format!("_w{i} _w{j}")),
            _ => return Err(bad()),
        },
        IffMp(i, j) | IffMpr(i, j) | EqMp(i, j) | EqMpr(i, j) => {
            let (a, b, op, reverse) = match (step, get(i)?) {
                (IffMp(..), Iff(a, b)) => (a, b, "Iff.mp", false),
                (IffMpr(..), Iff(a, b)) => (a, b, "Iff.mpr", true),
                (EqMp(..), EqProp(a, b)) => (a, b, "Eq.mp", false),
                (EqMpr(..), EqProp(a, b)) => (a, b, "Eq.mpr", true),
                _ => return Err(bad()),
            };
            let (from, to) = if reverse { (b, a) } else { (a, b) };
            if get(j)? != from.as_ref() {
                return Err(bad());
            }
            (
                (**to).clone(),
                format!("@{op} {} {} _w{i} _w{j}", a.lean(), b.lean()),
            )
        }
        Symm(i) => match get(i)? {
            Eq(a, b) => (
                Eq(*b, *a),
                format!("@Eq.symm s{} x{} x{} _w{i}", a.sort, a.id, b.id),
            ),
            EqProp(a, b) => (
                EqProp(b.clone(), a.clone()),
                format!("@Eq.symm Prop {} {} _w{i}", a.lean(), b.lean()),
            ),
            Iff(a, b) => (
                Iff(b.clone(), a.clone()),
                format!("@Iff.symm {} {} _w{i}", a.lean(), b.lean()),
            ),
            _ => return Err(bad()),
        },
        Trans(i, j) => match (get(i)?, get(j)?) {
            (Eq(a, b), Eq(c, d)) if b == c => (
                Eq(*a, *d),
                format!(
                    "@Eq.trans s{} x{} x{} x{} _w{i} _w{j}",
                    a.sort, a.id, b.id, d.id
                ),
            ),
            (EqProp(a, b), EqProp(c, d)) if b == c => (
                EqProp(a.clone(), d.clone()),
                format!(
                    "@Eq.trans Prop {} {} {} _w{i} _w{j}",
                    a.lean(),
                    b.lean(),
                    d.lean()
                ),
            ),
            (Iff(a, b), Iff(c, d)) if b == c => (
                Iff(a.clone(), d.clone()),
                format!(
                    "@Iff.trans {} {} {} _w{i} _w{j}",
                    a.lean(),
                    b.lean(),
                    d.lean()
                ),
            ),
            (Imp(a, b), Imp(c, d)) if b == c => (
                Imp(a.clone(), d.clone()),
                format!(
                    "@Function.comp {} {} {} _w{j} _w{i}",
                    a.lean(),
                    b.lean(),
                    d.lean()
                ),
            ),
            _ => return Err(bad()),
        },
        Subst(i, j) => match (get(i)?, get(j)?) {
            (Eq(a, b), Pred(p, c)) if a == c => (
                Pred(*p, *b),
                format!("@Eq.subst s{} p{p} x{} x{} _w{i} _w{j}", a.sort, a.id, b.id),
            ),
            _ => return Err(bad()),
        },
        ToIff(i) => match get(i)? {
            EqProp(a, b) => (
                Iff(a.clone(), b.clone()),
                format!("@Iff.of_eq {} {} _w{i}", a.lean(), b.lean()),
            ),
            _ => return Err(bad()),
        },
        PropExt(i) => match get(i)? {
            Iff(a, b) => (
                EqProp(a.clone(), b.clone()),
                format!("@propext {} {} _w{i}", a.lean(), b.lean()),
            ),
            _ => return Err(bad()),
        },
    };
    Ok(result)
}

fn replay(goal: &Goal, steps: &[Step]) -> Result<(Vec<Prop>, String), String> {
    let mut facts = Vec::new();
    let mut proof = String::new();
    for (i, &step) in steps.iter().enumerate() {
        let (p, term) = infer(&goal.hypotheses, &facts, step)?;
        proof.push_str(&format!("let _w{i} : {} := {term}; ", p.lean()));
        facts.push(p);
    }
    Ok((facts, proof))
}

/// Sequential verification rejects forward edges and cycles by construction.
/// Rendering uses no tactics, supplied source text or implicit proof holes.
pub fn check(goal: &Goal, steps: &[Step]) -> Result<String, String> {
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err("invalid proof length".into());
    }
    let args = binders(goal)?;
    let (facts, proof) = replay(goal, steps)?;
    if facts.last() != Some(&goal.target) {
        return Err("conclusion mismatch".into());
    }
    Ok(format!("fun {args} => ({proof}_w{})", steps.len() - 1))
}

/// Distinguish an invalid inference from a legal intermediate fact.
pub fn derive(goal: &Goal, steps: &[Step]) -> Result<Prop, String> {
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err("invalid derivation length".into());
    }
    context(goal)?;
    let (mut facts, _) = replay(goal, steps)?;
    Ok(facts.pop().expect("nonempty trace"))
}

type Symbols = BTreeSet<(u8, u16)>;

fn symbols(p: &Prop) -> Symbols {
    let mut keys = Symbols::new();
    let mut todo = vec![p];
    while let Some(p) = todo.pop() {
        match p {
            Prop::Atom(i) => {
                keys.insert((0, *i));
            }
            Prop::Eq(a, b) => {
                keys.extend([(1, a.id), (1, b.id)]);
            }
            Prop::Pred(p, a) => {
                keys.extend([(2, *p), (1, a.id)]);
            }
            Prop::Imp(a, b) | Prop::EqProp(a, b) | Prop::Iff(a, b) => {
                todo.extend([a.as_ref(), b.as_ref()])
            }
        }
    }
    keys
}

impl Step {
    // Features 0..9 encode the family of the proposed action. No hypothesis
    // number, proof label, target id or correctness bit enters the signature.
    fn parts(self) -> (u32, usize, Option<usize>) {
        use Step::*;
        match self {
            Hyp(i) => (0, i, None),
            Mp(i, j) => (1, i, Some(j)),
            IffMp(i, j) => (2, i, Some(j)),
            IffMpr(i, j) => (3, i, Some(j)),
            EqMp(i, j) => (4, i, Some(j)),
            EqMpr(i, j) => (5, i, Some(j)),
            Symm(i) => (6, i, None),
            Trans(i, j) => (7, i, Some(j)),
            Subst(i, j) => (8, i, Some(j)),
            ToIff(i) | PropExt(i) => (9, i, None),
        }
    }

    fn shifted(self, n: usize) -> Self {
        use Step::*;
        match self {
            Hyp(_) => self,
            Mp(i, j) => Mp(i + n, j + n),
            IffMp(i, j) => IffMp(i + n, j + n),
            IffMpr(i, j) => IffMpr(i + n, j + n),
            EqMp(i, j) => EqMp(i + n, j + n),
            EqMpr(i, j) => EqMpr(i + n, j + n),
            Symm(i) => Symm(i + n),
            Trans(i, j) => Trans(i + n, j + n),
            Subst(i, j) => Subst(i + n, j + n),
            PropExt(i) => PropExt(i + n),
            ToIff(i) => ToIff(i + n),
        }
    }
}

/// Features before executing the final proposal. The preceding facts must be
/// legal and both operands available. The final action itself can be wrong.
pub fn features(goal: &Goal, steps: &[Step]) -> Result<u64, String> {
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err("invalid prefix length".into());
    }
    context(goal)?;
    let (&last, prefix) = steps.split_last().expect("nonempty trace");
    let (facts, _) = replay(goal, prefix)?;
    let (op, i, j) = last.parts();
    let get = |k: usize| facts.get(k).ok_or_else(|| format!("unavailable step {k}"));
    let left = if let Step::Hyp(h) = last {
        goal.hypotheses.get(h).ok_or("unavailable hypothesis")?
    } else {
        get(i)?
    };
    let right = j.map(get).transpose()?;
    let a = symbols(left);
    let b = right.map(symbols).unwrap_or_default();
    let target = symbols(&goal.target);
    let mut x = 1u64 << op;
    let flags = [
        std::mem::discriminant(left) == std::mem::discriminant(&goal.target),
        !a.is_disjoint(&target),
        !b.is_disjoint(&target),
        !a.is_disjoint(&b),
        op != 0
            && [Some(i), j]
                .into_iter()
                .flatten()
                .any(|k| !matches!(prefix[k], Step::Hyp(_))),
        goal.hypotheses
            .iter()
            .enumerate()
            .any(|(h, p)| !steps.contains(&Step::Hyp(h)) && !a.is_disjoint(&symbols(p))),
    ];
    for (bit, flag) in flags.into_iter().enumerate() {
        x |= u64::from(flag) << (10 + bit);
    }
    Ok(x)
}

// Saturate in a stable order. Only the first derivation of each fact seeds
// further inferences. Alternate paths and failed final applications remain
// available for evaluation, without an unbounded loop through symmetries.
#[derive(Default)]
struct Search {
    seen: BTreeSet<Prop>,
    facts: Vec<(Prop, Vec<Step>)>,
    trials: Vec<Vec<Step>>,
}

impl Search {
    fn attempt(&mut self, goal: &Goal, proof: Vec<Step>) {
        if let Ok(p) = derive(goal, &proof) {
            if self.seen.insert(p.clone()) {
                self.facts.push((p, proof.clone()));
            }
        }
        self.trials.push(proof);
    }
}

/// Deterministic proposal set independent of all learned scores. Hypothesis
/// loads count as steps. The cap counts failed applications as well as facts.
pub fn proposals(
    goal: &Goal,
    max_steps: usize,
    max_trials: usize,
) -> Result<Vec<Vec<Step>>, String> {
    use Prop::*;
    use Step::*;
    context(goal)?;
    if max_steps > MAX_STEPS || max_trials > MAX_TRIALS {
        return Err("search budget exceeded".into());
    }
    if max_steps == 0 || max_trials == 0 {
        return Ok(Vec::new());
    }
    let mut search = Search::default();
    for h in 0..goal.hypotheses.len().min(max_trials) {
        search.attempt(goal, vec![Hyp(h)]);
    }
    let mut cursor = 0;
    while cursor < search.facts.len() && search.trials.len() < max_trials {
        let (p, proof) = &search.facts[cursor];
        let i = proof.len() - 1;
        let unary = match p {
            Eq(..) => vec![Symm(i)],
            Iff(..) => vec![Symm(i), PropExt(i)],
            EqProp(..) => vec![Symm(i), ToIff(i)],
            _ => Vec::new(),
        };
        if proof.len() < max_steps {
            for op in unary {
                let mut candidate = search.facts[cursor].1.clone();
                candidate.push(op);
                search.attempt(goal, candidate);
                if search.trials.len() == max_trials {
                    return Ok(search.trials);
                }
            }
        }
        for other in 0..=cursor {
            for (index, (l, r)) in [(cursor, other), (other, cursor)].into_iter().enumerate() {
                if index == 1 && l == r {
                    continue;
                }
                let (a, left) = &search.facts[l];
                let (b, right) = &search.facts[r];
                if left.len() + right.len() + 1 > max_steps {
                    continue;
                }
                let i = left.len() - 1;
                let j = left.len() + right.len() - 1;
                let mut ops = match a {
                    Imp(..) => vec![Mp(i, j)],
                    Iff(..) => vec![IffMp(i, j), IffMpr(i, j)],
                    EqProp(..) => vec![EqMp(i, j), EqMpr(i, j)],
                    Eq(..) if matches!(b, Pred(..)) => vec![Subst(i, j)],
                    Eq(..) => Vec::new(),
                    _ => continue,
                };
                if std::mem::discriminant(a) == std::mem::discriminant(b) {
                    ops.push(Trans(i, j));
                }
                if ops.is_empty() {
                    continue;
                }
                let mut joined = left.clone();
                joined.extend(right.iter().map(|s| s.shifted(left.len())));
                for op in ops {
                    let mut candidate = joined.clone();
                    candidate.push(op);
                    search.attempt(goal, candidate);
                    if search.trials.len() == max_trials {
                        return Ok(search.trials);
                    }
                }
            }
        }
        cursor += 1;
    }
    Ok(search.trials)
}

/// Replayable accepted subset of the identical bounded proposal stream.
pub fn enumerate(
    goal: &Goal,
    max_steps: usize,
    max_trials: usize,
) -> Result<Vec<Vec<Step>>, String> {
    let mut trials = proposals(goal, max_steps, max_trials)?;
    trials.retain(|p| check(goal, p).is_ok());
    Ok(trials)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Prop::*;
    use Step::*;

    fn term(id: u16) -> Term {
        Term { id, sort: 0 }
    }

    fn task(hypotheses: Vec<Prop>, target: Prop) -> Goal {
        Goal { hypotheses, target }
    }

    #[test]
    fn typed_composition_checks_every_intermediate_against_the_previous_facts() {
        let (a, b, c) = (term(0), term(1), term(2));
        let g = task(vec![Eq(a, b), Eq(b, c), Pred(7, a)], Pred(7, c));
        let steps = [Hyp(0), Hyp(1), Trans(0, 1), Hyp(2), Subst(2, 3)];
        assert_eq!(derive(&g, &steps[..3]).unwrap(), Eq(a, c));
        assert!(check(&g, &steps[..3]).is_err());
        let proof = check(&g, &steps).unwrap();
        assert!(proof.contains("@Eq.trans s0 x0 x1 x2 _w0 _w1"));
        assert!(statement(&g).unwrap().ends_with("(_h2 : (p7 x0)), (p7 x2)"));
        let mut bad = g.clone();
        bad.target = Pred(8, c);
        assert!(check(&bad, &steps).is_err());
        assert!(derive(&g, &[Hyp(1), Hyp(0), Trans(0, 1)]).is_err());
        assert!(derive(&g, &[Hyp(1), Hyp(2), Subst(0, 1)]).is_err());
        assert!(derive(&g, &[Hyp(0), Hyp(1), Trans(0, 2)]).is_err());
        assert!(derive(&g, &[Symm(1), Symm(0)]).is_err());
        assert!(check(&g, &[Hyp(3)]).is_err());
        assert!(check(&g, &[]).is_err());
        let other = Term { sort: 1, id: 3 };
        for impossible in [
            task(vec![Eq(a, other)], Eq(a, other)),
            task(vec![Pred(7, a)], Pred(7, other)),
            task(vec![Pred(7, a)], Pred(9, Term { sort: 1, id: a.id })),
        ] {
            assert!(statement(&impossible).is_err());
            assert!(check(&impossible, &[Hyp(0)]).is_err());
        }
    }

    #[test]
    fn oriented_elimination_and_representation_changes_require_the_right_types() {
        for (relation, forward, reverse) in [
            (Prop::iff(Atom(0), Atom(1)), IffMp(0, 1), IffMpr(0, 1)),
            (Prop::eq_prop(Atom(0), Atom(1)), EqMp(0, 1), EqMpr(0, 1)),
        ] {
            for (i, yes, no) in [(0, forward, reverse), (1, reverse, forward)] {
                let g = task(vec![relation.clone(), Atom(i)], Atom(1 - i));
                let good = [Hyp(0), Hyp(1), yes];
                let bad = [Hyp(0), Hyp(1), no];
                assert!(check(&g, &good).is_ok());
                assert!(check(&g, &bad).is_err());
                assert!(features(&g, &bad).unwrap() < 1 << 16);
                assert!(features(&g, &[Hyp(0), yes]).is_err());
                assert!(derive(&g, &[Hyp(0), Hyp(1), Mp(0, 1)]).is_err());
            }
        }
        let g = task(
            vec![Prop::iff(Atom(0), Atom(1))],
            Prop::iff(Atom(1), Atom(0)),
        );
        assert!(check(&g, &[Hyp(0), PropExt(0), Symm(1), ToIff(2)]).is_ok());
        assert!(check(&g, &[Hyp(0), ToIff(0)]).is_err());
    }

    #[test]
    fn enumeration_is_bounded_replayable_and_independent_of_the_target_label() {
        let g = task(
            vec![
                Prop::imp(Atom(0), Atom(1)),
                Prop::imp(Atom(1), Atom(2)),
                Atom(0),
            ],
            Atom(2),
        );
        let trials = proposals(&g, 5, 256).unwrap();
        let proofs = enumerate(&g, 5, 256).unwrap();
        assert!(!proofs.is_empty());
        assert!(proofs.len() < trials.len());
        assert!(proofs.iter().all(|p| check(&g, p).is_ok()));
        let mut bad = g.clone();
        bad.target = Atom(9);
        assert_eq!(trials, proposals(&bad, 5, 256).unwrap());
        assert!(enumerate(&bad, 5, 256).unwrap().is_empty());
        assert!(proposals(&g, 33, 1).is_err());
        assert!(proposals(&g, 1, 4097).is_err());
        assert_eq!(proposals(&g, 1, 2).unwrap().len(), 2);
    }
}
